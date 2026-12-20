//! Campaign bindings for world types.
use super::*;

#[derive(Clone,Debug,Eq,PartialEq, serde::Serialize, serde::Deserialize)]
pub struct VoxelImpact {
    pub sequence:u64,pub projectile_slot:u16,pub slot_generation:u32,pub model:u8,
    pub from:crate::voxel_world::Point,pub at:crate::voxel_world::Point,
    pub velocity:crate::voxel_world::Point,pub normal:crate::voxel_world::Point,
    pub impact_child:Option<(u16,u32)>,
    pub revision:u64,pub target:Option<u16>,pub geometry_changed:bool,
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(in crate::native_world) struct VoxelBuildingContact {
    pub projectile_position:Position,
    pub surface:crate::voxel_world::Point,
    pub normal:crate::voxel_world::Point,
}

#[derive(Clone,Debug,Eq,PartialEq, serde::Serialize, serde::Deserialize)]
pub(in crate::native_world) struct SessionVoxels {
    pub(in crate::native_world) world:crate::voxel_world::VoxelWorld,
    pub(in crate::native_world) deaths:super::super::voxel_deaths::DeathJournal,
    pub(in crate::native_world) impacts:Arc<Vec<VoxelImpact>>,
    next_impact:u64,
    source_terrain_sequence:u64,
}

impl NativeWorldInspection {
    #[must_use]
    pub fn house_build_footprint(&self,selector:u8)->Option<&CastleBuildFootprint>{
        self.campaign_house_build_footprints.get(&selector)
    }
}

impl Mc2Simulation {
    /// Install an explicitly authored voxel view on the one live terrain owner.
    /// Configuration is replayed by the owning backend at its operation boundary.
    pub fn install_voxel_seed(&mut self,seed:&crate::voxel_world::VoxelWorldSeed,generation:u64)->std::result::Result<(),String>{
        if seed.height_plane.as_slice()!=self.canonical_terrain().ground_heights(){
            return Err("voxel seed does not match current native terrain".to_owned());
        }
        if self.canonical_terrain().voxel_world().is_some(){
            return Err("voxel geometry is already enabled for this session".to_owned());
        }
        let world=seed.build_world(generation).map_err(str::to_owned)?;
        self.session.state.terrain_mut().install_voxel_world(world)
            .map_err(|error| error.to_string())?;
        Ok(())
    }
}

/// Resolve House properties from the full owner table when the package
/// declares it. Earlier qualified package schemas retain only the BUILD
/// construction subset; use that subset only when the full member is absent
/// from the validated descriptor, never when a declared member fails to read.
fn campaign_house_parameters(
    definition: &ValidatedCampaignDefinition,
) -> Result<BTreeMap<u8, HouseParameter>> {
    if definition.has_member("building-parameters.bin") {
        let owner = definition
            .read_member("building-parameters.bin")
            .map_err(|error| NativeWorldError::new(error.to_string()))?;
        crate::campaign::source_facts::decode_building_parameters(&owner)
            .map_err(NativeWorldError::new)
    } else {
        let inputs = definition
            .read_member("feature-construction-inputs.bin")
            .map_err(|error| NativeWorldError::new(error.to_string()))?;
        decode_campaign_house_parameters(&inputs).map_err(NativeWorldError::new)
    }
}

/// Qualified owner bytes for MC2's stage-1 Castle BUILD record. The same
/// 128-byte payload is validated from `castle-stage-1.cells.u8` by the Level 1
/// owner-cache loader (SHA-256
/// `f9fb9d8a5c6d2841849bba03479e6503966fa4ec14020508c343296602aa8ae3`).
/// Descriptor campaign packages do not retain that presentation-cache file,
/// so the private adapter binds the already-qualified bytes here rather than
/// inventing an empty footprint or making gameplay depend on a client cache.
const CAMPAIGN_CASTLE_STAGE_ONE_OWNER_CELLS: [u8; 128] = [
    0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00,
    0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00,
    0xff, 0x00, 0xff, 0x00, 0x10, 0x00, 0x10, 0x00, 0x10, 0x00, 0x10, 0x00, 0xff, 0x00, 0xff, 0x00,
    0xff, 0x00, 0xff, 0x00, 0x10, 0x00, 0x10, 0x28, 0x10, 0x28, 0x10, 0x28, 0xff, 0x00, 0xff, 0x00,
    0xff, 0x00, 0xff, 0x00, 0x10, 0x00, 0x10, 0x28, 0x10, 0x30, 0x10, 0x28, 0xff, 0x00, 0xff, 0x00,
    0xff, 0x00, 0xff, 0x00, 0x10, 0x00, 0x12, 0x28, 0x10, 0x28, 0x10, 0x28, 0xff, 0x00, 0xff, 0x00,
    0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00,
    0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00,
];

const CAMPAIGN_CASTLE_STAGE_TWO_OWNER_CELLS_HEX: &str = concat!(
    "ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff001000100010001000ff00ff00ff00ff00",
    "ff00ff00ff00ff00ff00ff001000100010001000ff00ff00ff001000102810281028ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00100010281028",
    "1028ff00ff00ff001000102810301028ff00ff00ff00ff00ff00ff00ff00ff00ff00ff001000102810301028ff00ff00ff001000102810281028ff00",
    "ff00ff00ff00ff00ff00ff00ff00ff00ff001000102810281028ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00",
    "ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ffffffffffffffffffffffffffffffffff00ff00ff00ff00ff00ff00ff00ff00ff00ff00",
    "ff00ff00ff00ffffffffffffffffffffffffffffffffff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ffffffffffffffffffffffff",
    "ffffffffff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ffffffffffffffffffffffffffffffffff00ff00ff00ff00ff00ff00ff00",
    "ff00ff00ff00ff00ff00ff00ffffffffffffffffffffffffffffffffff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ffffffffffff",
    "ffffffffffffffffffffff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ffffffffffffffffffffffffffffffffff00ff00ff00ff00",
    "ff00ff00ff00ff00ff00ff00ff00ff00ff00ffffffffffffffffffffffffffffffffff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00",
    "ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff001000100010001000ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00",
    "1000100010001000ff00ff00ff001000102810281028ff00ff00ff00ff00ff00ff00ff00ff00ff00ff001000102810281028ff00ff00ff0010001028",
    "10301028ff00ff00ff00ff00ff00ff00ff00ff00ff00ff001000102810301028ff00ff00ff001000102810281028ff00ff00ff00ff00ff00ff00ff00",
    "ff00ff00ff001000102810281028ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00",
    "ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00ff00"
);

const CAMPAIGN_CASTLE_STAGE_THREE_OWNER_CELLS_HEX: &str = concat!(
    "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
    "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff10001000100010001000100010001000100010001000ffffffff",
    "ffffffffffffffffffffffffffffffff10201020101810181020102010201018101810201020ffffffffffffffffffffffffffffffffffffffff1020",
    "1020101810181020102010201018101810201020ffffffffffffffffffffffffffff1000102010201110111011101110111011101110111011101110",
    "101010201020ffffffffffffffffffff1000102010201110101010101010101010101010101010101110101010201020ffffffffffffffffffff1000",
    "1018101811101010ff00ff00ff00ff00ff00ff0010001110101010181018ffffffffffffffffffff10001018101811101010ff00ffffffffffffffff",
    "ff0010001110101010181018ffffffffffffffffffff10001020102011101010ff00ffffffffffffffffff0010001110101010201020ffffffffffff",
    "ffffffff10001020102011101010ff00ffffffffffffffffff0010001110101010201020ffffffffffffffffffff10001020102011101010ff00ffff",
    "ffffffffffff100010001110101010201020ffffffffffffffffffff10001018101811101010ff00ff00ff00110011041108110c1110101010181018",
    "ffffffffffffffffffff10001018101811101010100010001000100010041008100c1110101010181018ffffffffffffffffffff1000102010201110",
    "111011101110111011101110111011101110101010201020ffffffffffffffffffff1000102010201010101010101010101010101010101010101010",
    "101010201020ffffffffffffffffffffffffffffffff10201020101810181020102010201018101810201020ffffffffffffffffffffffffffffffff",
    "ffffffff10201020101810181020102010201018101810201020ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
    "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
    "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"
);

fn decode_campaign_castle_cells(hex: &str, expected_hash: &str) -> Result<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return Err(NativeWorldError::new(
            "qualified campaign Castle BUILD hex has an odd length",
        ));
    }
    let nibble = |byte: u8| -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            _ => None,
        }
    };
    let bytes = hex
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            Some(
                nibble(pair[0])?
                    .wrapping_mul(16)
                    .wrapping_add(nibble(pair[1])?),
            )
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| NativeWorldError::new("qualified campaign Castle BUILD hex is invalid"))?;
    if sha256_hex(&bytes) != expected_hash {
        return Err(NativeWorldError::new(
            "qualified campaign Castle BUILD bytes changed",
        ));
    }
    Ok(bytes)
}

pub(crate) fn campaign_castle_stage_footprints()
-> std::result::Result<BTreeMap<u8, CastleBuildFootprint>, NativeWorldError> {
    let mut footprints = BTreeMap::new();
    footprints.insert(1, campaign_castle_stage_one_footprint()?);
    for (stage, hex, hash) in [
        (
            2,
            CAMPAIGN_CASTLE_STAGE_TWO_OWNER_CELLS_HEX,
            "b0f95d3d845c6113b3c5e2c5a138de716d48e2bfb65866eec8626b8f6ed2cbb6",
        ),
        (
            3,
            CAMPAIGN_CASTLE_STAGE_THREE_OWNER_CELLS_HEX,
            "8961e77f7e12599c6841bdf4d81acffde2077add37aca47c680798eefb96a6d2",
        ),
    ] {
        let cells = decode_campaign_castle_cells(hex, hash)?;
        let footprint = CastleBuildFootprint::from_owner_cells(stage, 21, 21, &cells)
            .map_err(NativeWorldError::new)?;
        footprints.insert(stage, footprint);
    }
    Ok(footprints)
}

pub(crate) fn campaign_castle_stage_one_footprint()
-> std::result::Result<CastleBuildFootprint, NativeWorldError> {
    if sha256_hex(&CAMPAIGN_CASTLE_STAGE_ONE_OWNER_CELLS)
        != "f9fb9d8a5c6d2841849bba03479e6503966fa4ec14020508c343296602aa8ae3"
    {
        return Err(NativeWorldError::new(
            "qualified campaign Castle BUILD bytes changed",
        ));
    }
    CastleBuildFootprint::from_owner_cells(1, 8, 8, &CAMPAIGN_CASTLE_STAGE_ONE_OWNER_CELLS)
        .map_err(NativeWorldError::new)
}

/// The owner-package profile selects both the schema member set and the
/// external/internal level identity. It is deliberately typed so a Level 2
/// package cannot flow through the sealed Level 1 loader by accident.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OwnerPackageProfile {
    Level1,
    Level2,
    /// A validated campaign-v1 descriptor selects the exact member schema and
    /// identity. This is intentionally not a Level-N variant: additional
    /// campaigns reuse the same decoder/materializer.
    Campaign,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OwnerPackageSchema {
    V2,
    V3,
    V4,
    V5,
    CampaignPlayerV5,
}

/// Resolve the single Level 1 presentation-cache root used by Rust fixtures.
///
/// `private_root` is the repository's `research/private` directory.  The
/// environment override is intentionally common to sim-core and sim-capi;
/// without it, the sealed PLAN29 final cache is selected.
#[must_use]
pub fn resolve_level1_presentation_cache_root(private_root: impl AsRef<Path>) -> PathBuf {
    std::env::var_os("MC_OWNER_ASSET_CACHE").map_or_else(
        || {
            private_root
                .as_ref()
                .join("generated")
                .join(FINAL_LEVEL1_CACHE_DIRECTORY)
        },
        PathBuf::from,
    )
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LevelMetadata {
    pub external_level: u16,
    pub internal_level: u16,
    pub map_type: MapType,
    pub capture_site: String,
    pub capture_frame: u32,
    pub vga_resolution_selector: u8,
}

/// One Level 2 class-2/model-3/action-9 bad stone.  The package already
/// contains the post-`GenerateEvents_49290` reset rows; this wrapper keeps the
/// source row lossless while giving the production Level 2 session the exact
/// action-9 terrain-snap seam from remc2 `sub_65110`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BadStone {
    pub(in crate::native_world) baseline: EntitySnapshot,
    pub(in crate::native_world) entity: EntitySnapshot,
    pub(in crate::native_world) map_cell: (u8, u8),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BadStoneStep {
    pub source_slot: u16,
    pub previous_position: Position,
    pub position: Position,
    pub previous_control_flags: u32,
    pub control_flags: u32,
    pub previous_phase: u8,
    pub phase: u8,
}

impl BadStone {
    pub(in crate::native_world) fn from_entity(entity: &EntitySnapshot, planes: &TerrainPlanes) -> Result<Self> {
        let Some(ordinal) = LEVEL2_BAD_STONE_SLOTS
            .iter()
            .position(|slot| *slot == entity.index)
        else {
            return Err(NativeWorldError::new(format!(
                "Level 2 bad stone source slot {} is not one of 33..=36",
                entity.index
            )));
        };
        if !entity.active
            || entity.class != LEVEL2_BAD_STONE_CLASS
            || entity.model != LEVEL2_BAD_STONE_MODEL
            || entity.action != LEVEL2_BAD_STONE_ACTION
        {
            return Err(NativeWorldError::new(format!(
                "Level 2 bad stone {} has class/model/action {}/{}/{}",
                entity.index, entity.class, entity.model, entity.action
            )));
        }
        if entity.max_life != 300
            || entity.life != 300
            || entity.actual_speed != 16
            || entity.source_word_10() != entity.index % 11
            || entity.control_flags & 4 == 0
            || entity.control_flags & 0x0002_0000 == 0
            || entity.particle_parameter_index != Some(LEVEL2_BAD_STONE_PARTICLE)
            || entity.parameter_relation != Some(LEVEL2_BAD_STONE_PARAMETER - 1)
            || entity.special_relation != EntitySpecialRelation::GlobalSpecialState
            || entity.old_map_entity() != 0
            || entity.next_entity() != 0
        {
            return Err(NativeWorldError::new(format!(
                "Level 2 bad stone {} constructor fields do not match pinned sub_4AE80",
                entity.index
            )));
        }
        let map_cell = (
            (entity.position.x >> 8) as u8,
            (entity.position.y >> 8) as u8,
        );
        let map_index = terrain_index(map_cell.0, map_cell.1);
        if planes.entity_indices[map_index] != entity.index as i16 {
            return Err(NativeWorldError::new(format!(
                "Level 2 bad stone {} is not the head of its authored terrain map cell",
                entity.index
            )));
        }
        let record_hash = sha256_hex(entity.record_bytes());
        if record_hash != LEVEL2_BAD_STONE_RECORD_SHA256[ordinal] {
            return Err(NativeWorldError::new(format!(
                "Level 2 bad stone {} record hash changed: {record_hash}",
                entity.index
            )));
        }
        Ok(Self {
            baseline: entity.clone(),
            entity: entity.clone(),
            map_cell,
        })
    }

    #[must_use]
    pub fn entity(&self) -> &EntitySnapshot {
        &self.entity
    }

    #[must_use]
    pub const fn map_cell(&self) -> (u8, u8) {
        self.map_cell
    }

    #[must_use]
    pub fn source_record_sha256(&self) -> String {
        sha256_hex(self.entity.record_bytes())
    }

    /// Apply the exact class-2 action-9 body: set source control byte 2 bit 1,
    /// snap Z to the shared terrain query, then advance the source action
    /// cadence byte. No movement, RNG draw, or allocation is performed.
    pub fn step_action_9(&mut self, terrain: &SessionTerrain) -> BadStoneStep {
        let previous_position = self.entity.position;
        let previous_control_flags = self.entity.control_flags;
        let previous_phase = self.entity.phase;
        self.entity.record[18] |= 2;
        self.entity.control_flags = u32::from_le_bytes([
            self.entity.record[16],
            self.entity.record[17],
            self.entity.record[18],
            self.entity.record[19],
        ]);
        self.entity.position.z = FlightWorld::ground_height(terrain, self.entity.position);
        self.entity.record[84..86].copy_from_slice(&self.entity.position.z.to_le_bytes());
        self.entity.phase = self.entity.phase.wrapping_add(1);
        self.entity.record[66] = self.entity.phase;
        BadStoneStep {
            source_slot: self.entity.index,
            previous_position,
            position: self.entity.position,
            previous_control_flags,
            control_flags: self.entity.control_flags,
            previous_phase,
            phase: self.entity.phase,
        }
    }

    pub fn reset(&mut self) {
        self.entity = self.baseline.clone();
    }
}

/// One Level 2 class-2/model-2/action-6 dolmen.  `sub_4ADF0` installs the
/// same map-linked constructor state as the bad-stone family, while
/// `AddDolmen02_02_65080` marks player proximity and snaps the entity to the
/// shared terrain altitude.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Dolmen {
    pub(in crate::native_world) baseline: EntitySnapshot,
    pub(in crate::native_world) entity: EntitySnapshot,
    pub(in crate::native_world) map_cell: (u8, u8),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DolmenStep {
    pub source_slot: u16,
    pub previous_position: Position,
    pub position: Position,
    pub previous_control_flags: u32,
    pub control_flags: u32,
    pub previous_phase: u8,
    pub phase: u8,
}

pub(in crate::native_world) fn source_intersects(left: &EntitySnapshot, right: &EntitySnapshot) -> bool {
    let i16_at = |entity: &EntitySnapshot, offset: usize| {
        i16::from_le_bytes([entity.record[offset], entity.record[offset + 1]])
    };
    let dx = i32::from(right.position.x.wrapping_sub(left.position.x).cast_signed());
    let dy = i32::from(right.position.y.wrapping_sub(left.position.y).cast_signed());
    let dz = i32::from(left.position.z) + i32::from(i16_at(left, 86))
        - i32::from(right.position.z)
        - i32::from(i16_at(right, 86));
    dx.abs() < i32::from(i16_at(left, 88)) + i32::from(i16_at(right, 88))
        && dy.abs() < i32::from(i16_at(left, 90)) + i32::from(i16_at(right, 90))
        && dz.abs() < i32::from(i16_at(left, 92)) + i32::from(i16_at(right, 92))
}

pub(in crate::native_world) fn sync_spell_candidate_projection(
    target: &mut EntitySnapshot,
    source: &EntitySnapshot,
) {
    target.active = source.active;
    target.model = source.model;
    target.life = source.life;
    target.position = source.position;
    target.record[2] = source.record[2];
    target.record[12..16].copy_from_slice(&source.record[12..16]);
    target.record[67..69].copy_from_slice(&source.record[67..69]);
    target.record[80..86].copy_from_slice(&source.record[80..86]);
}

pub(in crate::native_world) fn experience_scroll_overlap(scroll: Position, player: Position) -> bool {
    let dx = i32::from(player.x.wrapping_sub(scroll.x).cast_signed()).abs();
    let dy = i32::from(player.y.wrapping_sub(scroll.y).cast_signed()).abs();
    let scroll_z = scroll
        .z
        .wrapping_add(SCROLL_COLLISION_VERTICAL_OFFSET);
    let player_z = player
        .z
        .wrapping_add(PLAYER_COLLISION_VERTICAL_OFFSET);
    let dz = i32::from(player_z.wrapping_sub(scroll_z)).abs();
    dx < i32::from(SCROLL_COLLISION_HALF_WIDTH + PLAYER_COLLISION_HALF_WIDTH)
        && dy < i32::from(SCROLL_COLLISION_HALF_WIDTH + PLAYER_COLLISION_HALF_WIDTH)
        && dz < i32::from(SCROLL_COLLISION_HALF_HEIGHT + PLAYER_COLLISION_HALF_HEIGHT)
}

pub(in crate::native_world) fn wrapping_xy_distance(left: Position, right: Position) -> u32 {
    let dx = i32::from(right.x.wrapping_sub(left.x).cast_signed());
    let dy = i32::from(right.y.wrapping_sub(left.y).cast_signed());
    dx.wrapping_mul(dx)
        .wrapping_add(dy.wrapping_mul(dy))
        .cast_unsigned()
}

/// Pinned signed-16 XY distance used by `Maths::EuclideanDistXYZ_58490` in
/// `AddBallon_60AB0` before its class-3 target gate.  The helper's recovered
/// cutoff path ignores Z; the holder's Z participates only in the later
/// terrain gate.
pub(in crate::native_world) fn wrapping_target_distance(left: Position, right: Position) -> u32 {
    let dx = i32::from(right.x.wrapping_sub(left.x).cast_signed());
    let dy = i32::from(right.y.wrapping_sub(left.y).cast_signed());
    crate::legacy_sqrt(
        dx.wrapping_mul(dx)
            .wrapping_add(dy.wrapping_mul(dy))
            .cast_unsigned(),
    )
}

/// `sub_4ABA0` installs the defender's source collision axes through
/// `SetEntityIndexAndRot_49CD0(169)`.  The qualified particle row 169 is
/// speed 545 / rotation 800, so the source stores 272 for X/Y and 400 for
/// the vertical offset/extent.  Keep these separate from the holder's
/// movement speed: `sub_106C0` consumes the collision axes, not `actSpeed`.
pub(in crate::native_world) const CASTLE_DEFENDER_COLLISION_HALF_WIDTH: i16 = crate::world::mana::MANA_CARRIER_COLLISION_HALF_WIDTH;

pub(in crate::native_world) const CASTLE_DEFENDER_COLLISION_VERTICAL_OFFSET: i16 = crate::world::mana::MANA_CARRIER_COLLISION_VERTICAL_OFFSET;

/// Pinned `sub_106C0(sphere, defender)` strict AABB.  All source axis fields
/// are signed 16-bit values, while the additions are performed in the
/// promoted integer domain before the strict `<` comparison.
pub(in crate::native_world) fn castle_defender_sphere_overlap(
    defender_position: Position,
    sphere: &ManaSphere,
) -> bool {
    let defender_width = i32::from(CASTLE_DEFENDER_COLLISION_HALF_WIDTH);
    let dx = i32::from(
        sphere
            .position
            .x
            .wrapping_sub(defender_position.x)
            .cast_signed(),
    );
    let dy = i32::from(
        sphere
            .position
            .y
            .wrapping_sub(defender_position.y)
            .cast_signed(),
    );
    let dz = i32::from(sphere.position.z) + i32::from(sphere.collision_yaw)
        - i32::from(defender_position.z)
        - i32::from(CASTLE_DEFENDER_COLLISION_VERTICAL_OFFSET);
    dx.abs() < i32::from(sphere.collision_pitch) + defender_width
        && dy.abs() < i32::from(sphere.collision_roll) + defender_width
        && dz.abs()
            < i32::from(sphere.collision_fov)
                + i32::from(CASTLE_DEFENDER_COLLISION_VERTICAL_OFFSET)
}

/// Pinned `sub_108B0` derives its maximum SEARCH.DAT class from the
/// Possession flyer's 180-unit horizontal half-width: `(180 + 255) >> 8`
/// selects class 1, so the four class-0 cells precede all twelve class-1
/// cells in the collision walk.
pub(in crate::native_world) const POSSESSION_PROJECTILE_SEARCH_OFFSETS: [(i8, i8); 16] =
    MANA_SPHERE_SEARCH_OFFSETS;

pub(in crate::native_world) fn first_colliding_mana_sphere_slot(
    map_chains: &RenderableMapChains,
    spheres: &[ManaSphere],
    source_slot: u16,
    sphere: ManaSphere,
) -> Option<u16> {
    super::super::mana_sphere::first_overlap(map_chains, source_slot, sphere, |slot| {
        spheres.iter().find(|row| row.active && row.source_entity_index == slot).copied()
    })
}

/// Sphere-only fixture adapter for the shared `sub_108B0` map-chain walk.
#[cfg(test)]
pub(in crate::native_world) fn first_possession_target_sphere_slot(
    map_chains: &RenderableMapChains,
    spheres: &[ManaSphere],
    projectile: PossessionProjectileRow,
) -> Option<u16> {
    first_possession_target(map_chains, spheres, &[], projectile).map(|(slot, _)| slot)
}

fn possession_house_target_top(house: &HouseState) -> Position {
    Position {
        z: house
            .position
            .z
            .wrapping_add(house.collision_vertical_offset),
        ..house.position
    }
}

fn possession_house_eligible(house: &HouseState, owner: u16) -> bool {
    house.source_retained()
        && house.control_flags & 8 != 0
        && !house.parameter.possession_blocked()
        && house.source_id != owner
        && house.owner_entity_index != owner
}

pub(in crate::native_world) fn possession_house_overlap(
    house: &HouseState,
    position: Position,
    half_width: i16,
    vertical_offset: i16,
    half_height: i16,
) -> bool {
    crate::combat::collision::source_entities_overlap_xy(
        position,
        half_width,
        half_width,
        house.position,
        house.collision_half_width,
        house.collision_half_depth,
    ) && (i32::from(position.z) + i32::from(vertical_offset)
        - i32::from(house.position.z)
        - i32::from(house.collision_vertical_offset))
    .abs()
        < i32::from(half_height) + i32::from(house.collision_half_height)
}

/// Source `sub_108B0` returns the first eligible strict overlap in map-chain
/// order. Houses share this scan with mana; a nearest-target or separate House
/// pass would change which row absorbs a flyer.
pub(in crate::native_world) fn first_possession_target(
    map_chains: &RenderableMapChains,
    spheres: &[ManaSphere],
    houses: &[HouseState],
    projectile: PossessionProjectileRow,
) -> Option<(u16, Position)> {
    let half_height = if projectile.source_model == 17 {
        2 * POSSESSION_PROJECTILE_COLLISION_VERTICAL_OFFSET
    } else {
        POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT
    };
    for candidate_slot in source_map_search_slots(
        map_chains,
        projectile.position,
        &POSSESSION_PROJECTILE_SEARCH_OFFSETS,
    ) {
        if let Some(candidate) = spheres.iter().find(|candidate| {
            candidate.active
                && !candidate.pending_delete
                && candidate.source_entity_index == candidate_slot
                && u16::try_from(candidate.id).ok() != Some(projectile.source_id_entity_index)
                && candidate.player_entity_index != projectile.source_id_entity_index
        }) && candidate.overlaps_source_axes(
            projectile.position,
            POSSESSION_PROJECTILE_COLLISION_HALF_WIDTH,
            POSSESSION_PROJECTILE_COLLISION_HALF_WIDTH,
            POSSESSION_PROJECTILE_COLLISION_VERTICAL_OFFSET,
            half_height,
        ) {
            return Some((
                candidate_slot,
                Position {
                    z: candidate
                        .position
                        .z
                        .wrapping_add(candidate.collision_yaw),
                    ..candidate.position
                },
            ));
        }
        if let Some(house) = houses.iter().find(|house| {
            house.entity_index == candidate_slot
                && possession_house_eligible(house, projectile.source_id_entity_index)
        }) && possession_house_overlap(
            house,
            projectile.position,
            POSSESSION_PROJECTILE_COLLISION_HALF_WIDTH,
            POSSESSION_PROJECTILE_COLLISION_VERTICAL_OFFSET,
            half_height,
        ) {
            return Some((candidate_slot, possession_house_target_top(house)));
        }
    }
    None
}

pub(in crate::native_world) fn possession_guidance_target_top(sphere: &ManaSphere) -> Position {
    Position {
        z: sphere.position.z.wrapping_add(sphere.collision_yaw),
        ..sphere.position
    }
}

/// `sub_67CB0`'s model-1/0x11 acquisition visits mana, then the frozen House
/// list. Strict-lower replacement preserves earlier candidates on ties.
pub(in crate::native_world) fn possession_guidance_target(
    spheres: &[ManaSphere],
    source_slots: &[u16],
    houses: &[HouseState],
    house_slots: &[u16],
    entities: &[EntitySnapshot],
    projectile: PossessionProjectileRow,
) -> Option<(u16, Position)> {
    let mut selected = None;
    let mut selected_score = u32::MAX;
    for source_slot in source_slots {
        let Some(sphere) = spheres.iter().find(|sphere| {
            sphere.source_entity_index == *source_slot
                && (sphere.active || sphere.pending_delete)
                && sphere.player_entity_index != projectile.source_id_entity_index
        }) else {
            continue;
        };
        let target_top = possession_guidance_target_top(sphere);
        let Some(score) = projectile_target_score(
            projectile.position,
            projectile.yaw,
            projectile.pitch,
            target_top,
        ) else {
            continue;
        };
        if score < selected_score {
            selected = Some((sphere.source_entity_index, target_top));
            selected_score = score;
        }
    }
    for slot in house_slots {
        let Some(house) = houses.iter().find(|house| {
            house.entity_index == *slot
                && possession_house_eligible(house, projectile.source_id_entity_index)
                && entities
                    .get(usize::from(*slot))
                    .is_some_and(|row| row.record[61] != 0)
        }) else {
            continue;
        };
        let target_top = possession_house_target_top(house);
        if let Some(score) = projectile_target_score(
            projectile.position,
            projectile.yaw,
            projectile.pitch,
            target_top,
        ) && score < selected_score
        {
            selected = Some((house.entity_index, target_top));
            selected_score = score;
        }
    }
    selected
}

/// Resolve an already-installed source slot without a generation guard.
/// If a model-39 row reuses that slot, source follows the reused row; if the
/// slot is absent, the one-shot acquisition bit prevents retargeting.
pub(in crate::native_world) fn possession_guidance_relation(
    spheres: &[ManaSphere],
    houses: &[HouseState],
    possession_projectiles: &[PossessionProjectileRow],
    stale_source_records: &BTreeMap<u16, Position>,
    target_source_entity_index: u16,
) -> Option<Position> {
    spheres
        .iter()
        .find(|sphere| sphere.source_entity_index == target_source_entity_index)
        .map(possession_guidance_target_top)
        .or_else(|| {
            houses
                .iter()
                .find(|house| house.entity_index == target_source_entity_index)
                .map(possession_house_target_top)
        })
        .or_else(|| {
            possession_projectiles
                .iter()
                .find(|projectile| projectile.source_entity_index == target_source_entity_index)
                // A freshly constructed model-1 row has source array-yaw 0,
                // so `sub_65580` uses its stored position without a Z offset.
                .map(|projectile| projectile.position)
        })
        .or_else(|| {
            stale_source_records
                .get(&target_source_entity_index)
                .copied()
        })
}

pub(in crate::native_world) fn carrier_sphere_overlap(carrier: Position, sphere: &ManaSphere) -> bool {
    let dx = i32::from(sphere.position.x.wrapping_sub(carrier.x).cast_signed());
    let dy = i32::from(sphere.position.y.wrapping_sub(carrier.y).cast_signed());
    // `sub_106C0(sphere, carrier)` compares the source sphere axis (including
    // its mana-sized yaw/fov extent) against the carrier's 272/400/400
    // collision axes.  Keep the strict signed source expression rather than
    // treating the sphere as a point at its centre.
    let dz = i32::from(sphere.position.z) + i32::from(sphere.collision_yaw)
        - i32::from(carrier.z)
        - i32::from(MANA_CARRIER_COLLISION_VERTICAL_OFFSET);
    dx.abs() < i32::from(MANA_CARRIER_COLLISION_HALF_WIDTH) + i32::from(sphere.collision_pitch)
        && dy.abs()
            < i32::from(MANA_CARRIER_COLLISION_HALF_WIDTH) + i32::from(sphere.collision_roll)
        && dz.abs()
            < i32::from(MANA_CARRIER_COLLISION_HALF_HEIGHT) + i32::from(sphere.collision_fov)
}

/// `AddBallon_60AB0` compares a class-10 target's raw
/// `playerEntityIndex_0x94` with the carrier's raw `id_0x1A` relation. The
/// Level 2 projection stores that raw carrier relation in
/// `owner_entity_index`; `ManaCarrier::id` remains the presentation/source
/// slot identity and must not be used for this gate.
pub(in crate::native_world) fn carrier_sphere_relation_matches(
    carrier: &ManaCarrier,
    sphere: &ManaSphere,
) -> bool {
    sphere.owner_entity_index == carrier.owner_entity_index
}

pub(in crate::native_world) fn castle_sphere_overlap(
    castle: &CastleState,
    sphere: &crate::campaign::source_arena::SourceManaRow,
) -> bool {
    let dx = i32::from(sphere.position.x.wrapping_sub(castle.position.x).cast_signed());
    let dy = i32::from(sphere.position.y.wrapping_sub(castle.position.y).cast_signed());
    dx.abs() < i32::from(castle.shift_pitch) + i32::from(sphere.collision_pitch)
        && dy.abs() < i32::from(castle.shift_roll) + i32::from(sphere.collision_roll)
}

/// `sub_60810`'s stage table with the imported player spell coefficient
/// normalised to 256 (the Level 2 economy projection has no live spell-tier
/// mutator yet). The returned pair is `(max_life, mana_capacity)`.
pub(in crate::native_world) fn castle_stage_stats(level: u8) -> (i32, i32) {
    match level {
        0 => (0, 5_000),
        1 => (20_000, 8_500),
        2 => (40_000, 18_000),
        3 => (40_000, 38_800),
        4 => (60_000, 78_600),
        5 => (60_000, 158_200),
        6 => (80_000, 317_400),
        _ => (80_000, 300_000_000),
    }
}

/// `sub_60400`'s model-3 action-9 defender-holder count consumed by
/// `sub_5FF50`. The source's stage-0/default path has no children to maintain.
pub(in crate::native_world) const fn castle_defender_count(level: u8) -> u8 {
    match level {
        1 | 2 | 3 => 1,
        4 | 5 => 2,
        6 | 7 => 3,
        _ => 0,
    }
}

/// `sub_60400`'s `array_0x5C_92` model-15 tail count consumed by
/// `sub_5FF50`.  The source has no tail entries for stages 1/2, then grows
/// the authored rows as 4/6/14/18/34 through stage 7.
pub(in crate::native_world) const fn castle_auxiliary_count(level: u8) -> u8 {
    match level {
        3 => 4,
        4 => 6,
        5 => 14,
        6 => 18,
        7 => 34,
        _ => 0,
    }
}

/// `sub_60400`'s stage-controller counts and the corresponding model-79
/// placement points from `x_BYTE_DB038` (pinned `EventsFunctions.cpp`).  The
/// source stores this as one compact count/offset table; spelling it out here
/// keeps source order stable and makes allocation failure observable after any
/// committed prefix.
pub(in crate::native_world) fn castle_controller_points(level: u8) -> &'static [(i8, i8)] {
    match level {
        1 => &[(4, 4)],
        2 | 3 => &[(3, 3), (17, 3), (3, 17), (17, 17)],
        4 | 5 => &[(3, 3), (31, 3), (3, 31), (31, 31)],
        6 | 7 => &[
            (3, 3),
            (24, 3),
            (45, 3),
            (3, 24),
            (45, 24),
            (3, 45),
            (24, 45),
            (45, 45),
        ],
        _ => &[],
    }
}

/// BUILD00DATTAB dimensions consumed by `sub_613D0` on the fixed 320x200
/// path.  The source TAB bytes are `[8, 21, 21, 35, 35, 48, 48]`; the
/// runtime loader doubles them and the Castle controller halves them again
/// under VGA selector 1, yielding the same effective values.  Keep the
/// asymmetrical 21/35 entries even though integer centring shares coordinates
/// with 20/34.
pub(in crate::native_world) fn castle_controller_dimensions(level: u8) -> (u8, u8) {
    match level {
        1 => (8, 8),
        2 | 3 => (21, 21),
        4 | 5 => (35, 35),
        6 | 7 => (48, 48),
        // 11A10 probes stage+1 even at stage7. Owner BUILD00 TAB entries
        // 8/9 are real 1x1 rows, rather than the absent-selector fallback.
        8 | 9 => (1, 1),
        _ => (0, 0),
    }
}

/// Effective BUILD dimensions after the source VGA selector-1 half-size
/// conversion used by `RemoveCastleStage_385C0`.  The pinned runtime records
/// are 16/42/42/70/70/96/96, yielding the same effective values as the
/// controller-offset table after the single source half-size conversion.
pub(in crate::native_world) const fn castle_removal_dimensions(level: u8) -> (u8, u8) {
    match level {
        1 => (8, 8),
        2 | 3 => (21, 21),
        4 | 5 => (35, 35),
        6 | 7 => (48, 48),
        _ => (0, 0),
    }
}

/// Source `sub_613D0` backs down from the current Castle level while the
/// player's `array_0x24E[9 + level]` coefficient is zero. The selected level,
/// rather than the requested level, controls both DB038 geometry and model-79
/// word `0x4A`; an all-zero prefix emits no controllers.
pub(in crate::native_world) fn castle_controller_selection(
    level: u8,
    coefficients: &[u8; 8],
) -> Option<(u8, u8)> {
    let mut selected = level.min(7);
    while selected > 0 {
        let coefficient = coefficients[usize::from(selected)];
        if coefficient != 0 {
            return Some((selected, coefficient));
        }
        selected -= 1;
    }
    None
}

/// `SetShiftByCastle_49EC0`'s fixed 320x200/VGA selector-1 result. The
/// controller dimensions are already the effective post-VGA values, so the
/// source half-size must not be applied a second time here.
pub(in crate::native_world) fn castle_shift_axes(level: u8) -> (i16, i16) {
    let (width, height) = castle_controller_dimensions(level);
    let width = i32::from(width);
    let height = i32::from(height);
    (
        i16::try_from(((width << 8) + 1_280) >> 1).expect("Castle shift pitch fits i16"),
        i16::try_from(((height << 8) + 1_280) >> 1).expect("Castle shift roll fits i16"),
    )
}

/// Port of `sub_4AA40`'s Castle root/`axis_0x9A_154x` placement split. The
/// caller supplies the validated owner BUILD footprint; Level 2's legacy
/// compatibility `build_castle` path still uses the projectile position as
/// both values when no footprint is available.
#[must_use]
pub fn castle_root_positions<W: FlightWorld>(
    world: &W,
    footprint: &CastleBuildFootprint,
    projectile_position: Position,
) -> (Position, Position) {
    // `CastleBuildFootprint` is already the consumer-effective 8x8 BUILD
    // footprint (the raw/runtime descriptor widths are normalized at load),
    // so do not apply the source VGA half-size a second time here.
    castle_root_positions_with_resolution(world, footprint, projectile_position, false)
}

/// Derive the Castle root and `axis_0x9A_154x` anchor exactly as
/// `sub_4AA40` does, including the source's VGA-size split. The explicit
/// selector is retained for callers that still provide raw BUILD dimensions;
/// production Level 2 calls pass `false` because the validated footprint is
/// already normalized to consumer-effective dimensions.
#[must_use]
pub fn castle_root_positions_with_resolution<W: FlightWorld>(
    world: &W,
    footprint: &CastleBuildFootprint,
    projectile_position: Position,
    low_resolution: bool,
) -> (Position, Position) {
    let mut root_position = Position {
        x: projectile_position.x & 0xff00,
        y: projectile_position.y & 0xff00,
        z: world.ground_height(projectile_position),
    };
    if ((root_position.x >> 8) + (root_position.y >> 8)) & 1 != 0 {
        root_position.x = root_position.x.wrapping_add(256);
    }
    let center_x = (root_position.x >> 8) as u8;
    let center_y = (root_position.y >> 8) as u8;
    let width = if low_resolution {
        footprint.width >> 1
    } else {
        footprint.width
    };
    let height = if low_resolution {
        footprint.height >> 1
    } else {
        footprint.height
    };
    let start_x = center_x.wrapping_sub(width / 2);
    let start_y = center_y.wrapping_sub(height / 2);
    let mut minimum = 250_u8;
    let mut sample = |x: u8, y: u8| {
        let height = world.ground_height(Position {
            x: u16::from(x) << 8,
            y: u16::from(y) << 8,
            z: 0,
        });
        // `sub_48E60` scans the byte height plane, not the interpolated
        // world-height result.  At an exact tile corner the interpolation
        // is exactly `32 * mapHeightmap`; retain the source byte boundary
        // while making the conversion explicit for generic FlightWorlds.
        let cell_height = (i32::from(height) >> 5).clamp(0, i32::from(u8::MAX)) as u8;
        minimum = minimum.min(cell_height);
    };
    for offset in 0..width {
        let x = start_x.wrapping_add(offset);
        sample(x, start_y);
        sample(x, start_y.wrapping_add(height));
    }
    for offset in 0..height {
        let y = start_y.wrapping_add(offset);
        sample(start_x.wrapping_add(width), y);
        sample(start_x, y);
    }
    let construction_anchor = Position {
        z: i16::from(minimum) * 32,
        ..root_position
    };
    (root_position, construction_anchor)
}

impl Dolmen {
    /// Apply the semantic dimensions to both the live and reset carriers.
    fn bind_definition(&mut self, definition: crate::level_definition::DolmenDefinition) {
        for entity in [&mut self.entity, &mut self.baseline] {
            bind_dolmen_extents(entity, definition);
        }
    }

    /// Adopt one source-valid Dolmen from a campaign reset without assuming a
    /// profile-specific slot list or frozen record hash.
    pub(in crate::native_world) fn from_campaign_entity(
        entity: &EntitySnapshot,
        planes: &TerrainPlanes,
    ) -> Result<Self> {
        if !entity.active
            || entity.class != 2
            || entity.model != 2
            || entity.action != 6
            || entity.max_life != 300
            || entity.life != 300
            || entity.actual_speed != 16
            || entity.source_word_10() != entity.index % 11
            || entity.control_flags & 4 == 0
            || entity.particle_parameter_index != Some(39)
            || entity.parameter_relation != Some(59)
            || entity.special_relation != EntitySpecialRelation::GlobalSpecialState
            || entity.old_map_entity() != 0
            || entity.next_entity() != 0
        {
            return Err(NativeWorldError::new(format!(
                "campaign dolmen {} constructor fields do not match pinned sub_4ADF0",
                entity.index
            )));
        }
        let map_cell = (
            (entity.position.x >> 8) as u8,
            (entity.position.y >> 8) as u8,
        );
        if planes.entity_indices[terrain_index(map_cell.0, map_cell.1)] != entity.index as i16 {
            return Err(NativeWorldError::new(format!(
                "campaign dolmen {} is not the head of its authored terrain map cell",
                entity.index
            )));
        }
        Ok(Self {
            baseline: entity.clone(),
            entity: entity.clone(),
            map_cell,
        })
    }

    pub(in crate::native_world) fn from_entity(entity: &EntitySnapshot, planes: &TerrainPlanes) -> Result<Self> {
        let Some(ordinal) = [108_u16, 109, 110]
            .iter()
            .position(|slot| *slot == entity.index)
        else {
            return Err(NativeWorldError::new(format!(
                "Level 2 dolmen source slot {} is not one of 108..=110",
                entity.index
            )));
        };
        let campaign = Self::from_campaign_entity(entity, planes)?;
        let record_hash = sha256_hex(entity.record_bytes());
        if record_hash != LEVEL2_DOLMEN_RECORD_SHA256[ordinal] {
            return Err(NativeWorldError::new(format!(
                "Level 2 dolmen {} record hash changed: {record_hash}",
                entity.index
            )));
        }
        Ok(campaign)
    }

    #[must_use]
    pub fn entity(&self) -> &EntitySnapshot {
        &self.entity
    }

    #[must_use]
    pub const fn map_cell(&self) -> (u8, u8) {
        self.map_cell
    }

    /// Apply `AddDolmen02_02_65080`: the source mutates a nearby player
    /// entity's byte-1 interaction flag, then only snaps the dolmen Z to the
    /// shared terrain altitude.  It does not advance the dolmen phase or set
    /// any dolmen control bit.
    pub fn step_action_6(&mut self, terrain: &SessionTerrain) -> DolmenStep {
        let previous_position = self.entity.position;
        let previous_control_flags = self.entity.control_flags;
        let previous_phase = self.entity.phase;
        self.entity.position.z = FlightWorld::ground_height(terrain, self.entity.position);
        self.entity.record[84..86].copy_from_slice(&self.entity.position.z.to_le_bytes());
        DolmenStep {
            source_slot: self.entity.index,
            previous_position,
            position: self.entity.position,
            previous_control_flags,
            control_flags: self.entity.control_flags,
            previous_phase,
            phase: self.entity.phase,
        }
    }

    pub fn reset(&mut self) {
        self.entity = self.baseline.clone();
    }
}

fn bind_dolmen_extents(entity: &mut EntitySnapshot, definition: crate::level_definition::DolmenDefinition) {
    entity.set_source_overlap_half_extents(definition.horizontal_half_extent, definition.horizontal_half_extent);
    entity.record[92..94].copy_from_slice(&definition.vertical_half_extent.to_le_bytes());
}

/// The exact fixed-width Type_str_164 fields needed by the open Level 2
/// Nyphur/common-upkeep and terminal seams.  This is a carrier only: policy
/// remains source-backed work for a later slice, and no defaults are generated
/// when the owner package omits these bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TypeStr164Auxiliary {
    pub word_0x26_38: [i16; 8],
    pub byte_0x154_340: u8,
    pub dword_0x16D_365: i32,
    pub word_0x1A2_418: i16,
    pub array_0x1FC_508: [u16; 32],
    /// The three words of source `stubm` at 0x23c. Historical player arenas
    /// omit them, so each remains unknown until a source callback writes it.
    pub padding_words_0x23c: [Option<u16>; 3],
    pub word_0x242_578: i16,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PlayerSnapshot {
    pub slot: u8,
    pub is_ai: bool,
    pub entity_index: u16,
    pub active_player_index: i16,
    pub turn: i32,
    pub left_spell_slot: u8,
    pub right_spell_slot: u8,
    /// Raw signed selectors. Level 2 uses -1/-1 for an empty local hand;
    /// Level 1's normalized selectors remain available through the legacy
    /// `left_spell_slot`/`right_spell_slot` fields.
    pub left_spell_slot_raw: i16,
    pub right_spell_slot_raw: i16,
    pub left_subspell_index: i8,
    pub right_subspell_index: i8,
    pub selected_spell_ui_index: u8,
    pub selected_subspell_index: i8,
    pub enabled_spell_holders: [u16; PLAYER_SPELL_COUNT],
    pub spell_hand_eligibility: [u8; PLAYER_SPELL_COUNT],
    /// Source `array_0x3CF` spell-blocking flags (record 424..450), kept
    /// distinct from the hand-side bytes at record 398..424.
    pub learned_spell_flags: [u8; PLAYER_SPELL_COUNT],
    /// Source `array_0x3E9` ownership projection (record 450..476).
    /// This is distinct from the hand-side eligibility bytes at record
    /// 398..424 and the holder relations above.
    pub spell_enabled_flags: [u8; PLAYER_SPELL_COUNT],
    /// Source `array_0x403` learned/acquired flags (record 476..502).
    /// `sub_68FF0` sets this byte only after binding the live holder relation.
    pub acquired_spell_flags: [u8; PLAYER_SPELL_COUNT],
    pub family_selected_tiers: [i8; PLAYER_SPELL_COUNT],
    /// Source `SpellExperience_0x263_611x`, stored after the 60-byte player
    /// prefix. This persistent row is distinct from the runtime family-12
    /// award buffer below.
    pub persistent_spell_experience: [i32; PLAYER_SPELL_COUNT],
    /// Source `spellsExperience_0x2CB_715x`, the runtime experience buffer.
    pub runtime_spell_experience: [i32; PLAYER_SPELL_COUNT],
    /// Source `SpellLevels_0x41D_1053z`, recomputed from persistent plus
    /// runtime experience at the family threshold table.
    pub spell_unlocked_levels: [i8; PLAYER_SPELL_COUNT],
    /// Source-exact Level 2 Type_str_164 carrier. Level 1 deliberately has no
    /// corresponding field because its sealed player record remains v2.
    pub type_str_164_auxiliary: Option<TypeStr164Auxiliary>,
    /// Level 1's source `word_0x26_38` matrix is omitted from its sealed
    /// player row. The decoder initializes this sidecar only for a verified
    /// fresh Level 1 slot; missing state stays missing for other profiles.
    pub(in crate::native_world) level1_source_kill_score_matrix:
        Option<super::super::source_kill_score::SourceKillScoreMatrix>,
    /// Source `array_0x2BDE[playerColorIndex].byte_0x006_2BE4_11236`.
    ///
    /// This carrier is separate from compact ActPlayerIndex bytes 6..8.
    /// Qualified Level 2 records provide its initial value; legacy records
    /// retain `None` until an explicit PlayerEvents case0x1D write. Missing
    /// initial state still cannot admit a mutable Level 2 type-3 objective.
    pub banishment_state_0x006: Option<u8>,
    /// Source sub_65780 accuracy counters (A4 0x165/0x169). These are not
    /// offsets into the exporter's compact player record.
    pub projectile_attempts: u32,
    pub projectile_hits: u32,
    /// Source A4 PlayerHitFrameTime_406. The compact exporter record's byte
    /// 406 belongs to spell hand eligibility, not this omitted HUD field.
    pub hit_frame_time: u8,
    /// Source player A4 signed byte197, distinct from NewEvent's shared A4.
    /// Ordinary Castle collectors retain that shared A4 and never set this.
    pub balloon_hit_frame_time: i8,
    /// Source A4 byte_0x1BE_446, consulted by GetSpellManaCost after a
    /// level-one Castle is abandoned. It is absent from compact players.bin.
    pub castle_destroyed: u8,
    /// Source player A4 byte_0x1BF_447; distinct from a nonplayer holder's
    /// GlobalSpecialState and from compact spell-blocked byte 447.
    pub visibility_mode: u8,
    /// Source A4 word0x36, omitted by the compact player export. Nonlocal
    /// A4 writes remain here; the local FlightState owns its live countdown.
    /// An omitted imported value stays unknown until a source write occurs.
    pub source_music_countdown: Option<i16>,
    pub(in crate::native_world) record: Box<[u8]>,
}

impl PlayerSnapshot {
    pub(crate) fn append_omitted_state_hash(&self, hasher: &mut Sha256) {
        if self.balloon_hit_frame_time != 0 {
            hasher.update(b"source-player-balloon-hit-frame-v1");
            hasher.update(self.balloon_hit_frame_time.to_le_bytes());
        }
        if let Some(countdown) = self.source_music_countdown {
            hasher.update(b"source-player-a4-music-countdown-v1");
            hasher.update(countdown.to_le_bytes());
        }
        if let Some(auxiliary) = self.type_str_164_auxiliary.as_ref()
            && auxiliary.padding_words_0x23c.iter().any(Option::is_some)
        {
            hasher.update(b"source-player-padding-0x23c-v1");
            for word in auxiliary.padding_words_0x23c {
                if let Some(word) = word {
                    hasher.update([1]);
                    hasher.update(word.to_le_bytes());
                } else {
                    hasher.update([0]);
                }
            }
        }
        if self.hit_frame_time != 0 || self.castle_destroyed != 0 || self.visibility_mode != 0 {
            hasher.update(b"source-player-omitted-state-v1");
            hasher.update([
                self.hit_frame_time,
                self.castle_destroyed,
                self.visibility_mode,
            ]);
        }
        if let Some(matrix) = self.level1_source_kill_score_matrix {
            if matrix.words().iter().any(|score| *score != 0) {
                hasher.update(b"source-player-kill-score-matrix-v1");
                for score in matrix.words() {
                    hasher.update(score.to_le_bytes());
                }
            }
        }
    }

    #[must_use]
    pub fn record_bytes(&self) -> &[u8] {
        &self.record
    }

    #[must_use]
    pub(in crate::native_world) fn legacy_record_bytes(&self) -> &[u8] {
        &self.record[..PLAYER_LEGACY_RECORD_BYTES]
    }

    #[must_use]
    pub const fn type_str_164_auxiliary(&self) -> Option<&TypeStr164Auxiliary> {
        self.type_str_164_auxiliary.as_ref()
    }

    /// Commit source A4 byte 0x154 to its typed and encoded carriers. Sealed
    /// legacy player rows omit this field; do not invent an extension for them.
    pub(crate) fn set_source_cast_auxiliary(&mut self, value: u8) -> bool {
        let Some(auxiliary) = self.type_str_164_auxiliary.as_mut() else {
            return false;
        };
        // A present carrier is decoded only from an extended player record.
        // Keep that invariant strict instead of dropping an encoded write.
        self.record[PLAYER_LEGACY_RECORD_BYTES + 16] = value;
        auxiliary.byte_0x154_340 = value;
        true
    }

    /// Read the authoritative source kill-score matrix. Level 2 carries it
    /// inside Type_str_164; Level 1 carries the field omitted from its sealed
    /// row only after the source constructor has established its value.
    #[must_use]
    pub fn source_kill_scores(&self) -> Option<[i16; 8]> {
        if let Some(auxiliary) = self.type_str_164_auxiliary.as_ref() {
            return Some(auxiliary.word_0x26_38);
        }
        self.level1_source_kill_score_matrix
            .map(|matrix| *matrix.words())
    }

    /// Read one source `Type_str_164::array_0x1FC` word without exposing the
    /// exporter-specific compact-record offset to campaign behavior code.
    #[must_use]
    pub(crate) fn type_str_164_array_word(&self, index: usize) -> Option<u16> {
        let auxiliary = self.type_str_164_auxiliary.as_ref()?;
        if (32..35).contains(&index) {
            auxiliary.padding_words_0x23c[index - 32]
        } else {
            auxiliary.array_0x1FC_508.get(index).copied()
        }
    }

    /// Keep the typed and compact-record projections of one
    /// `Type_str_164::array_0x1FC` word in lockstep.
    pub(crate) fn set_type_str_164_array_word(&mut self, index: usize, value: u16) -> bool {
        let Some(auxiliary) = self.type_str_164_auxiliary.as_mut() else {
            return false;
        };
        if (32..35).contains(&index) {
            auxiliary.padding_words_0x23c[index - 32] = Some(value);
            if self.record.len() == super::super::PLAYER_CAMPAIGN_V5_RECORD_BYTES {
                let offset = super::super::PLAYER_LEVEL2_RECORD_BYTES + (index - 32) * 2;
                self.record[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
            }
            return true;
        }
        let Some(word) = auxiliary.array_0x1FC_508.get_mut(index) else {
            return false;
        };
        *word = value;
        let offset = PLAYER_LEGACY_RECORD_BYTES + 23 + index * 2;
        self.record[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        true
    }

    /// Source `playerColorIndex_0x38_56` from the linked player-state record.
    /// `sub_68FF0` reads this dword_0xA4 field while walking model-0 entities;
    /// it is not the entity's unrelated byte at record offset 60.
    #[must_use]
    pub fn player_color_index(&self) -> u8 {
        self.record[40]
    }

    /// Source `array_0x2BDE[color].byte_0x006`, consumed by objective kind 3
    /// (the banished-player predicate). This is distinct from both the linked
    /// entity's life/drawing state and ActPlayerIndex record[6..8].
    #[must_use]
    pub(in crate::native_world) fn objective_player_state(&self) -> Option<u8> {
        self.banishment_state_0x006
    }

    /// Commit the source `array_0x2BDE[color].byte_0x006` banishment flag.
    /// Only qualified Level-2 player carriers own this byte; older inspection
    /// records remain closed instead of acquiring mutable objective state.
    pub(in crate::native_world) fn set_banishment_state(&mut self, value: u8) -> bool {
        let (Some(state), Some(byte)) = (
            self.banishment_state_0x006.as_mut(),
            self.record.get_mut(PLAYER_LEVEL2_BANISHMENT_STATE_OFFSET),
        ) else {
            return false;
        };
        *state = value;
        *byte = value;
        true
    }

    /// Both abandonment and castleless arena recovery explicitly record banishment.
    /// A legacy compact record omits its initial value, but this admitted
    /// source write makes it known without guessing or extending that record.
    pub(in crate::native_world) fn record_human_banishment(&mut self) {
        self.banishment_state_0x006 = Some(0);
        if let Some(byte) = self.record.get_mut(PLAYER_LEVEL2_BANISHMENT_STATE_OFFSET) {
            *byte = 0;
        }
    }

    /// Apply `sub_5E310`'s released-holder sentinel while keeping the typed
    /// relation and compact player record in lockstep.
    pub(in crate::native_world) fn set_enabled_spell_holder_index(&mut self, family: usize, value: u16) -> bool {
        let Some(holder) = self.enabled_spell_holders.get_mut(family) else {
            return false;
        };
        *holder = value;
        let offset = 268 + family * std::mem::size_of::<u16>();
        self.record[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        true
    }

    /// Source `roll_0x155_341`, exported at the compact player-state offset
    /// used by the Level 2 reset projection.
    pub(in crate::native_world) fn roll_0x155(&self) -> i16 {
        i16::from_le_bytes([self.record[46], self.record[47]])
    }

    /// Keep the linked player-state roll feedback in lockstep with source
    /// `sub_33340` writes.
    pub(in crate::native_world) fn set_roll_0x155(&mut self, value: i16) {
        self.record[46..48].copy_from_slice(&value.to_le_bytes());
    }

    pub(in crate::native_world) fn set_pitch_0x157(&mut self, value: i16) {
        self.record[48..50].copy_from_slice(&value.to_le_bytes());
    }

    /// Commit only the player fields owned by `sub_68FF0` spell acquisition.
    ///
    /// The shared spell view is a callback projection, not a second complete
    /// player authority. Copying the entire projection back would overwrite
    /// unrelated movement, objective, score, and camera fields that earlier
    /// source slots changed in the same pass.
    pub(crate) fn sync_spell_acquisition_from(&mut self, source: &Self) {
        debug_assert_eq!(self.entity_index, source.entity_index);
        self.enabled_spell_holders = source.enabled_spell_holders;
        self.acquired_spell_flags = source.acquired_spell_flags;
        self.left_spell_slot = source.left_spell_slot;
        self.right_spell_slot = source.right_spell_slot;
        self.left_spell_slot_raw = source.left_spell_slot_raw;
        self.right_spell_slot_raw = source.right_spell_slot_raw;
        self.left_subspell_index = source.left_subspell_index;
        self.right_subspell_index = source.right_subspell_index;
        self.record[268..320].copy_from_slice(&source.record[268..320]);
        self.record[476..502].copy_from_slice(&source.record[476..502]);
        self.record[554..560].copy_from_slice(&source.record[554..560]);
    }

    /// Commit the three player fields owned by one `sub_6D8B0`/
    /// `sub_6D9C0` spell-experience update without replaying unrelated
    /// movement or objective state from the shared spell projection.
    pub(crate) fn sync_spell_progression_family_from(&mut self, source: &Self, family: usize) {
        debug_assert_eq!(self.entity_index, source.entity_index);
        self.runtime_spell_experience[family] = source.runtime_spell_experience[family];
        self.spell_unlocked_levels[family] = source.spell_unlocked_levels[family];
        self.family_selected_tiers[family] = source.family_selected_tiers[family];
        let experience_offset = 164 + family * std::mem::size_of::<i32>();
        self.record[experience_offset..experience_offset + std::mem::size_of::<i32>()]
            .copy_from_slice(
                &source.record[experience_offset..experience_offset + std::mem::size_of::<i32>()],
            );
        self.record[502 + family] = source.record[502 + family];
        self.record[528 + family] = source.record[528 + family];
    }

    /// Apply the linked player-state writes made by the human banished
    /// camera: clear moveBoost, roll feedback, and pitch feedback.
    pub(in crate::native_world) fn clear_banished_camera_feedback(&mut self) {
        self.record[32..34].fill(0);
        self.record[46..48].fill(0);
        self.record[48..50].fill(0);
    }

    pub(in crate::native_world) fn increment_kill_score_for_color(&mut self, color: usize) -> bool {
        if let Some(auxiliary) = self.type_str_164_auxiliary.as_mut() {
            let Some(score) = auxiliary.word_0x26_38.get_mut(color) else {
                return false;
            };
            *score = score.wrapping_add(1);
            let offset = PLAYER_LEGACY_RECORD_BYTES + color * 2;
            self.record[offset..offset + 2].copy_from_slice(&score.to_le_bytes());
            return true;
        }
        self.level1_source_kill_score_matrix
            .as_mut()
            .is_some_and(|matrix| matrix.increment_for_color(color))
    }
}

pub(crate) fn apply_level1_load_path_point(
    planes: &mut TerrainPlanes,
    x: u8,
    y: u8,
    terrain_rng: &mut u16,
) {
    let index = terrain_index(x, y);
    planes.angles[index] = (planes.angles[index] & 0xf0) | 1;
    rebuild_building_topology(planes, x, y, x, y, MapType::Night, terrain_rng);
}

pub(crate) fn level1_load_house_base(
    planes: &TerrainPlanes,
    tile_x: u8,
    tile_y: u8,
    footprint: &CastleBuildFootprint,
) -> (u8, u8, i16) {
    let mut center_x = tile_x;
    let center_y = tile_y;
    let mut start_x = center_x.wrapping_sub(footprint.width / 2);
    let start_y = center_y.wrapping_sub(footprint.height / 2);
    if start_x.wrapping_add(start_y) & 1 != 0 {
        center_x = center_x.wrapping_add(1);
        start_x = start_x.wrapping_add(1);
    }
    let corner_sum = u16::from(planes.ground_heights[terrain_index(start_x, start_y)])
        + u16::from(
            planes.ground_heights[terrain_index(start_x.wrapping_add(footprint.width), start_y)],
        )
        + u16::from(
            planes.ground_heights[terrain_index(
                start_x.wrapping_add(footprint.width),
                start_y.wrapping_add(footprint.height),
            )],
        )
        + u16::from(
            planes.ground_heights[terrain_index(start_x, start_y.wrapping_add(footprint.height))],
        );
    (
        center_x,
        center_y,
        i16::try_from((corner_sum >> 2) * 32).expect("average u8 corner height fits i16"),
    )
}

pub(crate) fn apply_level1_load_house_sweep(
    planes: &mut TerrainPlanes,
    terrain_rng: &mut u16,
    position: Position,
    footprint: &CastleBuildFootprint,
    remaining: u8,
) {
    apply_house_sweep(
        planes,
        terrain_rng,
        position,
        footprint,
        remaining,
        MapType::Night,
        false,
    );
}

pub(crate) fn apply_level1_load_house_edge_smoothing(
    planes: &mut TerrainPlanes,
    position: Position,
    footprint: &CastleBuildFootprint,
) {
    apply_house_edge_smoothing(planes, position, footprint, MapType::Night);
}

pub(in crate::native_world) fn apply_level1_house_material(
    planes: &mut TerrainPlanes,
    x: u8,
    y: u8,
    column: u8,
    material: u8,
    terrain_rng: &mut u16,
) {
    apply_house_material(planes, x, y, column, material, terrain_rng, MapType::Night);
}

pub(crate) fn level1_feature_ground_height(planes: &TerrainPlanes, x: u16, y: u16) -> i16 {
    let bytes = interpolate_ground(&planes.ground_heights, x, y).to_le_bytes();
    i16::from_le_bytes([bytes[0], bytes[1]])
}

pub(in crate::native_world) fn apply_castle_material(
    planes: &mut TerrainPlanes,
    x: u8,
    y: u8,
    material: u8,
    map_type: MapType,
) {
    let index = terrain_index(x, y);
    let preserve_existing_material =
        material == 0x10 && matches!(planes.terrain_types[index], 10 | 11 | 12);
    if !preserve_existing_material {
        let corner = classify_castle_corner(planes, x, y, 7);
        let table_offset = match material {
            0x10 => 2 * corner,
            0x11 => 0x40 + 2 * corner,
            0x12 => 0x50 + 2 * (8 * usize::from(x.wrapping_add(y) & 1) + corner),
            _ => {
                // Level 2's qualified BUILD stages use only the admitted
                // 0x10, 0x11, and 0x12 controls here.
                return;
            }
        };
        planes.terrain_types[index] = TERRAIN_GENERATION_TABLE_PREFIX[table_offset];
        planes.angles[index] =
            (planes.angles[index] & 0x8f) | TERRAIN_GENERATION_TABLE_PREFIX[table_offset + 1];
    }
    planes.angles[index] |= 0x80;
    if map_type == MapType::Cave {
        for (corner_x, corner_y) in [
            (x, y),
            (x.wrapping_add(1), y),
            (x.wrapping_add(1), y.wrapping_add(1)),
            (x, y.wrapping_add(1)),
        ] {
            normalize_cave_clearance(planes, terrain_index(corner_x, corner_y));
        }
    } else {
        for (corner_x, corner_y) in [
            (x, y),
            (x.wrapping_add(1), y),
            (x.wrapping_add(1), y.wrapping_add(1)),
            (x, y.wrapping_add(1)),
        ] {
            planes.angles[terrain_index(corner_x, corner_y)] &= 0xf7;
        }
    }
}

pub(in crate::native_world) fn apply_ambient_collision(
    planes: &mut TerrainPlanes,
    position: Position,
    height_delta: i8,
    map_type: MapType,
    terrain_rng: &mut u16,
) {
    let base_x = (position.x as i16).wrapping_add(128) >> 8;
    let base_y = (position.y as i16).wrapping_add(128) >> 8;
    for (offset_x, offset_y) in [(0_i16, 0_i16), (1, 0), (0, 1), (1, 1)] {
        let signed_x = base_x.wrapping_add(offset_x);
        let signed_y = base_y.wrapping_add(offset_y);
        let x = signed_x as u8;
        let y = signed_y as u8;
        let index = terrain_index(x, y);
        if planes.angles[index] & 0x80 != 0 {
            break;
        }
        let unclamped = i16::from(planes.ground_heights[index]) + i16::from(height_delta);
        let height = unclamped.clamp(0, 200) as u8;
        planes.ground_heights[index] = height;
        if map_type == MapType::Cave {
            let secondary = i16::from(planes.secondary_heights[index]) - i16::from(height_delta);
            planes.secondary_heights[index] = if secondary >= 255 {
                u8::MAX
            } else {
                secondary as u8
            };
        }
        if height != 0 {
            planes.angles[index] = (planes.angles[index] & 0xf8) | 1;
        } else {
            let allowed = [
                (x.wrapping_sub(1), y.wrapping_sub(1)),
                (x, y.wrapping_sub(1)),
                (x.wrapping_add(1), y.wrapping_sub(1)),
                (x.wrapping_add(1), y),
                (x.wrapping_sub(1), y),
                (x.wrapping_sub(1), y.wrapping_add(1)),
                (x, y.wrapping_add(1)),
                (x.wrapping_add(1), y.wrapping_add(1)),
            ]
            .into_iter()
            .all(|(x, y)| {
                let angle = planes.angles[terrain_index(x, y)] & 7;
                !matches!(angle, 2 | 3 | 5)
            });
            if allowed {
                planes.angles[index] &= 0xf0;
            }
        }
        add_building_to_terrain(planes, x, y, map_type, terrain_rng);
        if !(0..=200).contains(&unclamped) && signed_x == 0 && signed_y == 0 {
            break;
        }
    }
}

pub(in crate::native_world) fn remove_castle_stage(
    planes: &mut TerrainPlanes,
    start_x: u8,
    start_y: u8,
    footprint: &CastleBuildFootprint,
    map_type: MapType,
    terrain_rng: &mut u16,
    mut entity_rng: u16,
) -> u16 {
    for row in 0..footprint.height {
        for column in 0..footprint.width {
            let cell = footprint.cells()
                [usize::from(row) * usize::from(footprint.width) + usize::from(column)];
            if cell[0] == 0xff && cell[1] == 0xff {
                continue;
            }
            let x = start_x.wrapping_add(column);
            let y = start_y.wrapping_add(row);
            let index = terrain_index(x, y);
            planes.angles[index] = (planes.angles[index] & 0x70) | 1;
            add_building_to_terrain(planes, x, y, map_type, terrain_rng);
            if cell[1] == 0xff {
                continue;
            }
            let offset = cell[1];
            let height = planes.ground_heights[index];
            if offset >= height {
                planes.ground_heights[index] = 0;
                continue;
            }
            entity_rng = entity_rng.wrapping_mul(9_377).wrapping_add(9_439);
            if entity_rng % 50 <= 20 {
                planes.ground_heights[index] = height.wrapping_sub(offset);
            } else {
                entity_rng = entity_rng.wrapping_mul(9_377).wrapping_add(9_439);
                planes.ground_heights[index] = height
                    .wrapping_sub(offset)
                    .wrapping_add((entity_rng % 20) as u8);
            }
        }
    }
    for row in 0..footprint.height {
        for column in 0..footprint.width {
            smooth_building_height(
                planes,
                start_x.wrapping_add(column),
                start_y.wrapping_add(row),
                map_type,
            );
        }
    }
    entity_rng
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RuntimeStage {
    pub kind: i8,
    pub flags: i8,
    pub axis_x: i16,
    pub axis_y: i16,
    pub relation: RuntimeRelation,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RuntimeSnapshot {
    pub global_turn: u32,
    pub random_state: u32,
    pub local_player_slot: u8,
    pub player_count: u8,
    pub maptype_music: i32,
    pub objective_state: crate::campaign::objectives::ObjectiveState,
    pub stages: Box<[RuntimeStage]>,
    pub stage_variables: Box<[RuntimeStageVariable]>,
    /// Source `countStageVars_0x36E00`: the last active authored index, not a
    /// count of nonzero rows. StageVar rows beyond it remain preserved.
    pub(crate) active_stage_variable_count: u8,
    pub player_inputs: [PlayerCommand; PLAYER_COUNT],
    pub(in crate::native_world) bytes: Box<[u8]>,
}

// `exporter_main.cpp` emits `countStageVars_0x36E00` at MCR1 byte 66.
const SOURCE_ACTIVE_STAGE_VARIABLE_COUNT_OFFSET: usize = 66;

impl std::ops::Deref for RuntimeSnapshot {
    type Target = crate::campaign::objectives::ObjectiveState;

    fn deref(&self) -> &Self::Target {
        &self.objective_state
    }
}

impl std::ops::DerefMut for RuntimeSnapshot {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.objective_state
    }
}

impl RuntimeSnapshot {
    #[must_use]
    pub(crate) const fn active_stage_variable_count(&self) -> u8 {
        self.active_stage_variable_count
    }

    /// Publish a source count to both the typed view and its exported MCR1
    /// byte. A zero count remains authoritative even when rows are populated.
    pub(crate) fn set_active_stage_variable_count(&mut self, count: u8) -> bool {
        if usize::from(count) > 10
            || usize::from(count) > self.stage_variables.len().saturating_sub(1)
        {
            return false;
        }
        let Some(raw_count) = self
            .bytes
            .get_mut(SOURCE_ACTIVE_STAGE_VARIABLE_COUNT_OFFSET)
        else {
            return false;
        };
        *raw_count = count;
        self.active_stage_variable_count = count;
        true
    }

    /// Source sub_21490 clears only `countStageVars_0x36E00`; keep every
    /// imported row intact and update the same raw byte used by reset/hash.
    pub(crate) fn clear_active_stage_variable_count(&mut self) -> bool {
        self.set_active_stage_variable_count(0)
    }

    /// Borrow only source-visible StageVars 1..=count. Index zero is the
    /// reserved row, and a cleared count yields an empty view.
    pub(crate) fn active_stage_variables(&self) -> &[RuntimeStageVariable] {
        let start = if self.stage_variables.is_empty() { 0 } else { 1 };
        let count = usize::from(self.active_stage_variable_count)
            .min(self.stage_variables.len().saturating_sub(start))
            .min(10);
        &self.stage_variables[start..start + count]
    }

    pub(crate) fn active_stage_variables_mut(&mut self) -> &mut [RuntimeStageVariable] {
        let start = if self.stage_variables.is_empty() { 0 } else { 1 };
        let count = usize::from(self.active_stage_variable_count)
            .min(self.stage_variables.len().saturating_sub(start))
            .min(10);
        &mut self.stage_variables[start..start + count]
    }

    /// The direct-reference publication in source sub_12100's second loop.
    /// Matching the full authored relation word belongs to the content owner.
    pub(crate) fn bind_authored_stage_variable_entity(&mut self, index: u8, slot: u16) -> bool {
        if !(1..=self.active_stage_variable_count).contains(&index)
            || !(1..1000).contains(&slot)
        {
            return false;
        }
        let Some(stage) = self.stage_variables.get_mut(usize::from(index)) else {
            return false;
        };
        if !matches!(stage.kind, 3 | 4 | 5 | 8 | 9) || stage.flags & 2 != 0 {
            return false;
        }
        let offset = 392 + 12 * usize::from(index);
        let Some(bytes) = self.bytes.get_mut(offset..offset + 12) else {
            return false;
        };
        stage.relation = RuntimeRelation::LiveEntity(slot);
        stage.flags &= !4;
        bytes[1] = stage.flags as u8;
        bytes[4] = 1;
        bytes[5..8].fill(0);
        bytes[8..12].copy_from_slice(&(u32::from(slot) + 1).to_le_bytes());
        true
    }

    /// Consume the source pending-completion bit in both the live stage and
    /// its retained MCR1 row. Other source flag bits remain untouched.
    pub(crate) fn consume_pending_stage_completion(
        &mut self,
        index: usize,
    ) -> std::result::Result<bool, String> {
        let Some(stage) = self.stages.get_mut(index) else {
            return Err(format!("objective stage {index} is missing"));
        };
        if stage.flags & 2 == 0 {
            return Ok(false);
        }
        let raw = self.bytes.get_mut(192 + 14 * index + 1)
            .ok_or_else(|| format!("objective stage {index} raw flags are missing"))?;
        stage.flags &= !2;
        *raw = stage.flags as u8;
        Ok(true)
    }

    /// Follow remc2 `sub_59760` when a bound kind-2 objective target is
    /// converted into another runtime entity. Only open, nonterminal owner
    /// rows can move the relation; the typed stage and raw snapshot bytes are
    /// updated together.
    pub(crate) fn replace_open_type2_target(
        &mut self,
        converted_entity_slot: u16,
        replacement_entity_slot: u16,
    ) -> usize {
        let mut replaced = 0;
        // Campaign sessions are single-player: sub_59760 visits only source
        // objective owner 0, and only stages below stageIndex. Retained rival
        // rows and inactive stage suffixes must not retarget a live objective.
        for stage_index in 0..usize::from(self.stage_index).min(self.stages.len()) {
            let is_open_target = self.objectives.iter().take(1).any(|objective| {
                objective.is_level_end == 0
                    && objective.stage_selectors.get(stage_index) == Some(&1)
            });
            if !is_open_target {
                continue;
            }
            let offset = 192 + stage_index * 14;
            if self.bytes.get(offset..offset + 14).is_none() {
                continue;
            }
            let stage = &mut self.stages[stage_index];
            if stage.kind != 2
                || stage.flags & 1 == 0
                || stage.relation != RuntimeRelation::LiveEntity(converted_entity_slot)
            {
                continue;
            }
            stage.relation = RuntimeRelation::LiveEntity(replacement_entity_slot);
            let raw_stage = &mut self.bytes[offset..offset + 14];
            raw_stage[1] = stage.flags as u8;
            raw_stage[6] = 2;
            raw_stage[10..14].copy_from_slice(
                &u32::from(replacement_entity_slot)
                    .wrapping_add(1)
                    .to_le_bytes(),
            );
            replaced += 1;
        }
        replaced
    }

    /// Exact reset-time source counters. Legacy captures did not export them.
    pub(in crate::native_world) fn constructor_counters(&self) -> Option<&[u8; 29]> {
        self.bytes.get(RUNTIME_BYTES..)?.try_into().ok()
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Source `D41A0_0.word_0x36546`, the final encounter's pressure speed.
    /// The exported runtime buffer remains the reset and hash authority.
    pub(crate) fn final_boss_pressure_speed(&self) -> Option<i16> {
        let bytes: [u8; 2] = self.bytes.get(186..188)?.try_into().ok()?;
        Some(i16::from_le_bytes(bytes))
    }

    /// Publish a source pressure-speed update into the retained runtime word.
    #[must_use]
    pub(crate) fn set_final_boss_pressure_speed(&mut self, value: i16) -> bool {
        let Some(bytes) = self.bytes.get_mut(186..188) else {
            return false;
        };
        bytes.copy_from_slice(&value.to_le_bytes());
        true
    }

    /// Source `D41A0_0.word_0x36548`, immediately before the runtime stage
    /// table at byte 192. Keep this view backed by the raw buffer so reset,
    /// hash, and save consumers retain the same authoritative carrier.
    #[must_use]
    pub(crate) fn final_boss_active_counter(&self) -> Option<i16> {
        let bytes: [u8; 2] = self.bytes.get(188..190)?.try_into().ok()?;
        Some(i16::from_le_bytes(bytes))
    }

    /// Write the source final-boss lifecycle word into its raw runtime carrier.
    #[must_use]
    pub(crate) fn set_final_boss_active_counter(&mut self, value: i16) -> bool {
        let Some(bytes) = self.bytes.get_mut(188..190) else {
            return false;
        };
        bytes.copy_from_slice(&value.to_le_bytes());
        true
    }

    /// Source word3654A is a fixed arena address registered by BUILD68.
    /// It remains in the runtime buffer across ordinary hide/reclaim; only
    /// the source constructor and demolition branch write this relation.
    pub(crate) fn registered_protection_slot(&self) -> Option<u16> {
        let bytes: [u8; 2] = self.bytes.get(190..192)?.try_into().ok()?;
        Some(u16::from_le_bytes(bytes))
    }

    #[must_use]
    pub(crate) fn set_registered_protection_slot(&mut self, slot: u16) -> bool {
        if usize::from(slot) >= ENTITY_COUNT {
            return false;
        }
        let Some(bytes) = self.bytes.get_mut(190..192) else {
            return false;
        };
        bytes.copy_from_slice(&slot.to_le_bytes());
        true
    }

    /// Source word31/word33, retained in the validated MCR1 prefix. These
    /// reset relations initialize the effect owner's mutable arena state.
    pub(crate) fn effect_globals(&self) -> (u16, u16) {
        (
            u16::from_le_bytes([self.bytes[24], self.bytes[25]]),
            u16::from_le_bytes([self.bytes[26], self.bytes[27]]),
        )
    }

    /// Source byte36E03, distinct from the objective textbox byte at69.
    pub(crate) fn alternate_volcano(&self) -> bool {
        self.bytes[68] != 0
    }

    /// A successful source9 constructor clears the actual retained global.
    pub(crate) fn clear_alternate_volcano(&mut self) {
        self.bytes[68] = 0;
    }

    /// ProcessKeyboardPresses_17190 retains held O independently of the
    /// UpdateEntities pause gate. PresentObjective decrements this once later
    /// in the same outer frame, so holding shows one tick and release hides it.
    pub(crate) fn apply_objective_input(&mut self, held: bool) {
        if held {
            self.objective_textbox_ticks = 2;
            self.bytes[69] = 2;
        }
    }

    /// PauseUnpauseGame_18BB0 and opening an options/confirmation menu hide
    /// the current objective without changing its pending speech phase.
    pub(crate) fn clear_objective_textbox(&mut self) {
        self.objective_textbox_ticks = 0;
        self.bytes[69] = 0;
    }

    /// Read the source `sub_88BA0` callback at the imminent 1 -> 0 edge.
    /// Pending popup selection/consumption belongs to the presentation owner.
    pub(in crate::native_world) fn objective_expiry_help(
        &self,
        show_help: bool,
        objective: RuntimeObjective,
    ) -> Option<crate::campaign::objective_speech::ObjectiveContextHelp> {
        (show_help && self.objective_textbox_ticks == 1).then(|| {
            crate::campaign::objective_speech::ObjectiveContextHelp::for_stage(
                objective.is_level_end != 0,
                self.stages
                    .get(usize::from(objective.text_selector))
                    .map(|stage| stage.kind),
            )
        })
    }

    /// Service the source-visible objective presentation cadence that remains
    /// outside the paused `UpdateEntities` gate. This changes presentation
    /// carriers only; it never advances the gameplay turn or player input.
    pub(in crate::native_world) fn service_campaign_objective_presentation(
        &mut self,
        mut input: crate::campaign::objective_speech::ObjectivePresentationInput,
        source_palette_phase: Option<u8>,
    ) -> crate::campaign::objective_speech::ObjectivePresentationActions {
        self.objective_presentation_palette_mod = self
            .objective_presentation_palette_mod
            .saturating_add(1)
            .min(3);
        if self.objective_textbox_ticks != 0 {
            self.objective_textbox_ticks -= 1;
            self.bytes[69] = self.objective_textbox_ticks;
        }
        input.palette_mod = source_palette_phase.unwrap_or(self.objective_presentation_palette_mod);
        let actions = crate::campaign::objective_speech::service_objective_presentation(
            &mut self.objective_presentation_phase,
            input,
        );
        self.bytes[67] = self.objective_presentation_phase;
        if let Some(ticks) = actions.textbox_ticks {
            self.objective_textbox_ticks = ticks;
            self.bytes[69] = ticks;
        }
        actions
    }

    pub(in crate::native_world) fn request_objective_presentation(&mut self) {
        self.objective_presentation_phase = 1;
        self.bytes[67] = 1;
    }

    /// Successful AddSwitch31atyp only; failed/suppressed allocations never
    /// publish the source flag or restart the objective phase.
    pub(in crate::native_world) fn request_secret_announcement(&mut self) {
        self.secret_announcement.active = true;
        self.request_objective_presentation();
    }

    /// `sub_12330` advances only the high byte of the selected runtime
    /// StageVar's word before applying its thinning rule. Keep the decoded
    /// record and the lossless runtime byte carrier synchronized so reset and
    /// campaign hashing observe the same construction cadence. The source
    /// helper is direct-indexed and does not test `countStageVars`; count-bound
    /// callers are gated by their own active-row scans.
    pub(in crate::native_world) fn advance_stage_variable_counter(&mut self, stage_var_index: u8) -> bool {
        let Some(stage_var) = self.stage_variables.get_mut(usize::from(stage_var_index)) else {
            return false;
        };
        let counter = (stage_var.word_2 >> 8) as u8;
        stage_var.word_2 = (stage_var.word_2 & 0x00ff) | (u16::from(counter.wrapping_add(1)) << 8);
        let offset = 392 + usize::from(stage_var_index) * 12 + 2;
        let Some(bytes) = self.bytes.get_mut(offset..offset + 2) else {
            return false;
        };
        bytes.copy_from_slice(&stage_var.word_2.to_le_bytes());
        true
    }

    /// Apply remc2 `sub_122C0(group)` to the live StageVar table before an
    /// authored group is scanned. Kind-7 rows store the group selector in the
    /// low signed word of their axis relation; matching rows publish bits
    /// `0x18` in the source flags byte even when the group has no remaining
    /// authored rows.
    pub(in crate::native_world) fn broadcast_authored_group(&mut self, group: i16) {
        let active_count = usize::from(self.active_stage_variable_count());
        for index in 1..=active_count {
            let stage_var = &mut self.stage_variables[index];
            let RuntimeRelation::AxisScalar(value) = stage_var.relation else {
                continue;
            };
            if stage_var.kind != 7 || (value as u16) as i16 != group {
                continue;
            }
            stage_var.flags = (stage_var.flags as u8 | 0x18) as i8;
            if let Some(raw_flags) = self.bytes.get_mut(392 + index * 12 + 1) {
                *raw_flags = stage_var.flags as u8;
            }
        }
    }

    pub(in crate::native_world) fn set_objective_stage_selector_for(
        &mut self,
        objective_index: usize,
        stage_index: usize,
        state: u8,
    ) {
        if let Some(objective) = self.objectives.get_mut(objective_index) {
            if let Some(selector) = objective.stage_selectors.get_mut(stage_index) {
                *selector = state;
                self.bytes[304 + objective_index * 11 + stage_index + 3] = state;
            }
        }
    }

    pub(in crate::native_world) fn set_objective_stage_selector(&mut self, stage_index: usize, state: u8) {
        self.set_objective_stage_selector_for(0, stage_index, state);
    }

    #[cfg(test)]
    pub(in crate::native_world) fn set_objective_text_selector(&mut self, stage_index: usize) {
        self.set_objective_text_selector_for(0, stage_index);
    }

    pub(crate) fn set_objective_text_selector_for(
        &mut self,
        objective_index: usize,
        stage_index: usize,
    ) {
        if let Some(objective) = self.objectives.get_mut(objective_index) {
            if let Ok(selector) = u8::try_from(stage_index) {
                objective.text_selector = selector;
                self.bytes[304 + objective_index * 11 + 1] = selector;
            }
        }
    }

    pub(in crate::native_world) fn set_objective_stage_state(&mut self, state: u8) {
        self.set_objective_stage_selector(LEVEL2_SELECTED_OBJECTIVE_STAGE_INDEX, state);
    }

    pub(in crate::native_world) fn set_objective_level_end_for(&mut self, objective_index: usize, state: u8) {
        if let Some(objective) = self.objectives.get_mut(objective_index) {
            objective.is_level_end = state;
            self.bytes[304 + objective_index * 11] = state;
        }
    }

    /// Bind an authored event into the stage table as remc2 `sub_58DA0` does
    /// for stage kinds 1/2/4/6.  The exported runtime uses an authored-feature
    /// relation for the pre-construction pointer; after construction kinds
    /// 1/2/4 retain a one-based live-entity relation while kind 6 stores the
    /// zero-based entity index.  The source also sets the stage's bound flag.
    pub(in crate::native_world) fn bind_authored_stage_entity(
        &mut self,
        authored_index: u16,
        source_slot: u16,
    ) -> usize {
        let mut bound = 0;
        let stage_count = usize::from(self.stage_index).min(self.stages.len());
        for (stage_index, stage) in self.stages.iter_mut().take(stage_count).enumerate() {
            if !matches!(stage.kind, 1 | 2 | 4 | 6)
                || stage.relation != RuntimeRelation::AuthoredFeature(authored_index)
            {
                continue;
            }
            stage.relation = if stage.kind == 6 {
                RuntimeRelation::LiveEntityIndex(source_slot)
            } else {
                RuntimeRelation::LiveEntity(source_slot)
            };
            stage.flags |= 1;
            let offset = 192 + stage_index * 14;
            self.bytes[offset + 1] = stage.flags as u8;
            if stage.kind == 6 {
                self.bytes[offset + 6] = 3;
                self.bytes[offset + 10..offset + 14]
                    .copy_from_slice(&u32::from(source_slot).to_le_bytes());
            } else {
                self.bytes[offset + 6] = 2;
                self.bytes[offset + 10..offset + 14]
                    .copy_from_slice(&u32::from(source_slot).wrapping_add(1).to_le_bytes());
            }
            bound += 1;
        }
        bound
    }

    pub(in crate::native_world) fn mark_level2_objective_done_for(&mut self, player_color_index: u8) {
        let index = usize::from(player_color_index);
        if let Some(objective) = self.objectives.get_mut(index) {
            objective.done = 1;
            self.bytes[304 + index * 11 + 2] = 1;
        }
    }

    /// Consume one owner's frame-local ObjectiveDone pause. remc2's
    /// `sub_58F00_game_objectives` decrements this byte and skips that owner's
    /// objective predicates for the same post-UpdateEntities visit.
    pub(in crate::native_world) fn consume_objective_done_pause_for(&mut self, index: usize) {
        let Some(objective) = self.objectives.get_mut(index) else {
            return;
        };
        if objective.done == 0 {
            return;
        }
        objective.done = objective.done.wrapping_sub(1);
        self.bytes[304 + index * 11 + 2] = objective.done;
    }

    #[cfg(test)]
    pub(in crate::native_world) fn set_is_level_end(&mut self, state: u8) {
        if let Some(objective) = self.objectives.get_mut(0) {
            objective.is_level_end = state;
            self.bytes[304] = state;
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RuntimeObjective {
    pub is_level_end: u8,
    pub text_selector: u8,
    pub done: u8,
    pub stage_selectors: [u8; 8],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PresentationSelectors {
    pub particles: Box<[ParticleParameter]>,
    pub level_sprite_selectors: Box<[u8]>,
    pub entity_parameters: Box<[[u8; ENTITY_PARAMETER_BYTES]]>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrameObservation {
    pub ordinal: u16,
    pub category: String,
    pub hook: String,
    pub stage: Option<String>,
    pub selector: Value,
    pub event_sha256: String,
    pub event: Value,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssetRef {
    pub asset_id: String,
    pub content_address: String,
    pub owner_asset_ids: Box<[String]>,
    pub observation: FrameObservation,
}

/// An immutable, validated owner-data world.
#[derive(Clone, Debug)]
pub struct NativeWorld {
    pub(in crate::native_world) metadata: LevelMetadata,
    pub(in crate::native_world) package_sha256: String,
    pub(in crate::native_world) closure_sha256: String,
    pub(in crate::native_world) profile: FlightProfile,
    pub(in crate::native_world) terrain_planes: TerrainPlanes,
    pub(in crate::native_world) terrain: Mc2Terrain,
    pub(in crate::native_world) entities: Box<[EntitySnapshot]>,
    pub(in crate::native_world) players: Box<[PlayerSnapshot]>,
    pub(in crate::native_world) runtime: RuntimeSnapshot,
    pub(in crate::native_world) presentation: PresentationSelectors,
    pub(in crate::native_world) asset_refs: Box<[AssetRef]>,
    pub(in crate::native_world) sound_asset_refs: BTreeMap<u16, u32>,
    pub(in crate::native_world) music_asset_ref: Option<u32>,
    pub(in crate::native_world) goat_tmap_bank: Option<GoatTmapBank>,
    pub(in crate::native_world) source_sprite_tmap_bank: Option<SourceSpriteTmapBank>,
    pub(in crate::native_world) reset_source_map_chains: RenderableMapChains,
    pub(in crate::native_world) raw_source_entity_indices: Box<[u16]>,
    pub(in crate::native_world) house_build_footprints: BTreeMap<u8, CastleBuildFootprint>,
    pub(in crate::native_world) reset_state: FlightState,
    pub(in crate::native_world) reset_context: FlightContext,
    pub(in crate::native_world) goat_stage_point: Position,
    pub(in crate::native_world) goat_config: GoatBehaviorConfig,
    pub(in crate::native_world) reset_live_world: LiveWorldState,
    pub(in crate::native_world) level1_mission: Level1MissionTemplate,
}

/// Common owner data decoded for a profile before mission-specific behavior is
/// constructed. Level 2 uses this inspection seam while its mission dispatch
/// remains intentionally unsupported; it shares the same typed component
/// arenas and parsers as Level 1.
#[derive(Clone, Debug)]
pub struct NativeWorldInspection {
    pub(in crate::native_world) profile: OwnerPackageProfile,
    pub(in crate::native_world) schema: OwnerPackageSchema,
    pub(in crate::native_world) metadata: LevelMetadata,
    pub(in crate::native_world) package_sha256: String,
    pub(in crate::native_world) terrain_planes: TerrainPlanes,
    pub(in crate::native_world) terrain: Mc2Terrain,
    pub(in crate::native_world) entities: Box<[EntitySnapshot]>,
    pub(in crate::native_world) players: Box<[PlayerSnapshot]>,
    pub(in crate::native_world) runtime: RuntimeSnapshot,
    pub(in crate::native_world) presentation: PresentationSelectors,
    pub(in crate::native_world) terrain_rng: u16,
    pub(in crate::native_world) dynamic_lighting: crate::dynamic_lighting::DynamicLightingState,
    pub(in crate::native_world) dynamic_lighting_enabled: bool,
    pub(in crate::native_world) reset_state: Option<FlightState>,
    pub(in crate::native_world) authored_level: Box<[u8]>,
    pub(in crate::native_world) collision_masks: Option<CollisionMaskBank>,
    pub(in crate::native_world) campaign_castle_stage_footprints: BTreeMap<u8, CastleBuildFootprint>,
    pub(in crate::native_world) campaign_house_build_footprints: BTreeMap<u8, CastleBuildFootprint>,
}

impl NativeWorldInspection {
    #[must_use]
    pub const fn schema(&self) -> OwnerPackageSchema {
        self.schema
    }

    #[must_use]
    pub const fn profile(&self) -> OwnerPackageProfile {
        self.profile
    }

    #[must_use]
    pub const fn metadata(&self) -> &LevelMetadata {
        &self.metadata
    }

    #[must_use]
    pub const fn package_sha256(&self) -> &str {
        self.package_sha256.as_str()
    }

    #[must_use]
    pub const fn terrain_planes(&self) -> &TerrainPlanes {
        &self.terrain_planes
    }

    #[must_use]
    pub const fn terrain(&self) -> &Mc2Terrain {
        &self.terrain
    }

    #[must_use]
    pub fn entities(&self) -> &[EntitySnapshot] {
        &self.entities
    }

    #[must_use]
    pub fn players(&self) -> &[PlayerSnapshot] {
        &self.players
    }

    #[must_use]
    pub const fn runtime(&self) -> &RuntimeSnapshot {
        &self.runtime
    }

    #[must_use]
    pub const fn presentation(&self) -> &PresentationSelectors {
        &self.presentation
    }

    #[must_use]
    pub const fn terrain_rng(&self) -> u16 {
        self.terrain_rng
    }

    #[must_use]
    pub const fn reset_state(&self) -> Option<&FlightState> {
        self.reset_state.as_ref()
    }

    /// Borrow the immutable source-exact Level 2 collision bank. Historical
    /// v3 packages intentionally return `None`; they are not collision
    /// authority and cannot be upgraded by inference.
    #[must_use]
    pub const fn collision_mask_bank(&self) -> Option<&CollisionMaskBank> {
        self.collision_masks.as_ref()
    }

    /// Query remc2 model-45 occupancy through the validated Level 2 carrier.
    pub fn model45_occupancy(&self, selector: u16, x: i32, y: i32) -> Result<bool> {
        let bank = self.collision_mask_bank().ok_or_else(|| {
            NativeWorldError::new("Level 2 collision occupancy requires a qualified v5 package")
        })?;
        bank.model45_occupancy(selector, x, y)
            .map_err(|error: CollisionMaskLookupError| {
                NativeWorldError::new(format!("model-45 occupancy lookup failed: {error:?}"))
            })
    }

    /// Select the typed mission profile from metadata already checked by the
    /// owner-package loader. Unknown metadata cannot fall back to Level 1.
    pub fn mission_content_profile(&self) -> Result<MissionContentProfile> {
        MissionContentProfile::from_metadata(
            self.metadata.external_level,
            self.metadata.internal_level,
            self.metadata.map_type.id(),
        )
        .map_err(|error| NativeWorldError::new(error.to_string()))
    }

    /// Build the generic authored/reset template from the qualified package.
    /// This retains all 1,200 authored records and all 1,000 reset slots before
    /// any Level 2 behavior dispatcher is selected.
    pub fn mission_content_template(&self) -> Result<MissionContentTemplate> {
        let profile = self.mission_content_profile()?;
        let slots = self.mission_reset_slots();
        MissionContentTemplate::decode(
            profile,
            &self.authored_level,
            &slots,
            self.runtime.random_state,
        )
        .map_err(|error| NativeWorldError::new(error.to_string()))
    }

    /// Build the mission template selected by a validated campaign
    /// definition. The descriptor identity and package hash, rather than the
    /// compatibility `OwnerPackageProfile`, choose the compiled decoder.
    pub(crate) fn mission_content_template_from_definition(
        &self,
        definition: &ValidatedCampaignDefinition,
    ) -> Result<MissionContentTemplate> {
        self.validate_campaign_definition_binding(definition)?;
        MissionContentTemplate::decode_campaign_definition(
            definition,
            &self.authored_level,
            &self.mission_reset_slots(),
            self.runtime.random_state,
        )
        .map_err(|error| NativeWorldError::new(error.to_string()))
    }

    fn mission_reset_slots(&self) -> Vec<SourceSlot> {
        self.entities
            .iter()
            .map(|entity| SourceSlot {
                index: entity.index,
                active: entity.active,
                class: entity.class,
                model: entity.model,
                action: entity.action,
                phase: entity.phase,
                entity_rng: entity.entity_rng,
                control_flags: entity.control_flags,
            })
            .collect()
    }

    fn validate_campaign_definition_binding(
        &self,
        definition: &ValidatedCampaignDefinition,
    ) -> Result<()> {
        let owner_export_package_sha256 = definition
            .owner_export_package_sha256()
            .map_err(|error| NativeWorldError::new(error.to_string()))?;
        if self.package_sha256 != owner_export_package_sha256
            || self.metadata.external_level != definition.identity.external_level
            || self.metadata.internal_level != definition.identity.internal_level
            || self.metadata.map_type.id() != definition.identity.map_type_id
        {
            return Err(NativeWorldError::new(
                "campaign definition identity/package does not match decoded inspection",
            ));
        }
        Ok(())
    }

    /// Construct an isolated deterministic session from the generic profile.
    pub fn mission_content_session(&self) -> Result<MissionContentSession> {
        Ok(self.mission_content_template()?.session())
    }

    /// Build the profile-specific Level 2 frame-zero session. All mutable
    /// state is cloned from this validated inspection; no implementation
    /// fixture or stale Level 1 reset projection is consulted.
    pub fn level2_reset_session(&self) -> Result<Mc2Simulation> {
        let mission = self.mission_content_template()?.session();
        self.build_level2_reset_session(mission, None)
    }

/// Construct the one descriptor-backed campaign authority. Optional
    /// behavior families are selected from observed reset carriers, never
    /// from an external/internal level-number branch.
    pub(crate) fn campaign_reset_session_from_definition(
        &self,
        definition: &ValidatedCampaignDefinition,
    ) -> Result<Mc2Simulation> {
        self.campaign_reset_session_with_spell_entry(definition, None)
    }

    pub(crate) fn campaign_reset_session_with_spell_entry(
        &self,
        definition: &ValidatedCampaignDefinition,
        learned_spells: Option<&[u8]>,
    ) -> Result<Mc2Simulation> {
        let mission = self
            .mission_content_template_from_definition(definition)?
            .session();
        let mut session = self.build_campaign_reset_session(definition, mission, learned_spells)?;
        session.session.state.live.arena.dynamic_lighting = self.dynamic_lighting.clone();
        session.session.state.live.arena.dynamic_lighting_enabled = self.dynamic_lighting_enabled;
        {
            let live = &mut session.session.state.live;
            crate::native_world::creatures::firefly::adopt_imported_fireflies(
                &mut live.arena,
                &live.core.runtime,
            )
            .map_err(NativeWorldError::new)?;
        }
        // Both reset builders expose the definition's exact BUILD parameter
        // bank. The qualified Day bundle also needs retained authored houses
        // and their destruction successors for later activation groups.
        session.ordinary_mut().house_parameters = campaign_house_parameters(definition)?;
        session.session.rebase();
        // Every campaign boot path needs the same Castle construction data.
        // The qualified Day capability bundle takes a different reset builder
        // from descriptor-only worlds, so bind missing footprints here before
        // exposing either session or sealing its replay/reset baseline.
        let shared = session.shared_spells();
        let castle_holder_slot = shared.local_player().enabled_spell_holders[2];
        let has_starting_castle = shared
            .pickups()
            .iter()
            .chain(shared.holders())
            .chain(shared.dynamic_pickups())
            .any(|holder| {
                holder.index == castle_holder_slot
                    && holder.active
                    && holder.class == 15
                    && holder.model == CASTLE_SPELL_FAMILY
                    && holder.source_spell_parent_entity_index()
                        == shared.local_player().entity_index
            });
        // Imported rival Castles need the same BUILD bank even when the
        // local inventory and authored pickups contain no Castle spell.
        let has_imported_castle = session.world_objects().live_castles().next().is_some();
        if (definition
            .level_definition()
            .spell_kinds()
            .any(|kind| kind == SpellKind::Castle)
            || has_starting_castle
            || has_imported_castle)
            && (1..=3).any(|stage| !session.world_objects().has_castle_stage_footprint(stage))
        {
            for (stage, footprint) in campaign_castle_stage_footprints()? {
                if !session.world_objects().has_castle_stage_footprint(stage)
                    && !session
                        .source_arena_mut()
                        .objects
                        .set_castle_stage_footprint(stage, footprint)
                {
                    return Err(NativeWorldError::new(format!(
                        "qualified campaign Castle stage-{stage} footprint was rejected"
                    )));
                }
            }
            session.session.rebase();
        }
        let rival_wizard_by_id = definition
            .rival_wizard_selectors()
            .iter()
            .map(|(id, selector)| {
                let target =
                    crate::campaign::objectives::rival_wizard::target_from_selector(*selector)
                        .map_err(|error| NativeWorldError::new(error.to_string()))?;
                if target.id() != id {
                    return Err(NativeWorldError::new(
                        "rival-wizard semantic identity disagrees with its source selector",
                    ));
                }
                let bound = crate::campaign::objectives::rival_wizard::bind_target(
                    &target,
                    session.players(),
                    &session.source_arena().entities,
                )
                .map_err(|error| NativeWorldError::new(error.to_string()))?;
                Ok((bound.id, bound.entity_index))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        session.bind_semantic_level_definition(crate::campaign::state::SemanticLevelBindings {
            level: definition.level_definition().clone(),
            authored_creature_kinds: definition.creature_bindings().clone(),
            authored_creature_entities: definition.authored_creature_entity_bindings(),
            initial_source_creatures: definition.initial_creature_bindings().clone(),
            creature_models: definition.creature_models().clone(),
            authored_spells: definition.spell_bindings().clone(),
            spell_families: definition.spell_families().clone(),
            authored_buildings: definition.building_bindings().clone(),
            authored_building_entities: definition.authored_building_entity_bindings(),
            initial_source_buildings: definition.initial_building_bindings().clone(),
            authored_scenery: definition.scenery_bindings().clone(),
            authored_scenery_entities: definition.authored_scenery_entity_bindings(),
            initial_source_scenery: definition.initial_scenery_bindings().clone(),
            authored_items: definition.item_bindings().clone(),
            authored_item_entities: definition.item_entity_bindings(),
            authored_switches: definition.switch_bindings().clone(),
            authored_switch_entities: definition.authored_switch_entity_bindings(),
            initial_source_switches: definition.initial_switch_bindings().clone(),
            initial_source_switch_entities: definition.initial_switch_entity_bindings().clone(),
            authored_mechanics: definition.mechanic_bindings().clone(),
            initial_source_mechanics: definition.initial_mechanic_bindings().clone(),
            authored_mechanic_entities: definition.mechanic_entity_bindings().clone(),
            initial_source_mechanic_entities: definition.initial_mechanic_entity_bindings().clone(),
            standing_building_chains: definition.standing_building_chains().clone(),
            rival_wizard_by_id,
        });
        let initial_scrolls = crate::world::items::initial_scroll_bindings(
            definition.level_definition(), definition.item_entity_bindings(), &self.entities,
        )
        .map_err(NativeWorldError::new)?;
        std::sync::Arc::make_mut(&mut session.session.definition)
            .bind_initial_scroll_entities(initial_scrolls);
        let mut bound_scenery = false;
        for entity in definition.level_definition().entities() {
            if entity.mushroom().is_none() && entity.ballistic_scenery().is_none() && entity.dolmen().is_none() && entity.static_scenery().is_none() {
                continue;
            }
            let initial_source_slot = if entity.ballistic_scenery().is_some() || entity.dolmen().is_some() || entity.static_scenery().is_some() {
                definition.initial_scenery_property_source(entity.id())
            } else {
                match definition.movable_entity_binding(entity.id()) {
                    Some(crate::campaign::spec::Mc2EntityRuntimeBinding::InitialSource { initial_source_slot, .. }) => Some(*initial_source_slot),
                    _ => None,
                }
            };
            let Some(initial_source_slot) = initial_source_slot
            else {
                // Later authored groups bind their properties at construction.
                continue;
            };
            let source = session
                .source_arena_mut()
                .entities
                .get_mut(usize::from(initial_source_slot))
                .ok_or_else(|| NativeWorldError::new("initial scenery source slot is absent"))?;
            if let Some(properties) = entity.mushroom() {
                crate::world::scenery::mushrooms::bind_initial(source, properties)
                    .map_err(NativeWorldError::new)?;
            }
            if let Some(properties) = entity.ballistic_scenery() {
                crate::world::scenery::ballistic::bind_initial(source, properties)
                    .map_err(NativeWorldError::new)?;
            }
            if let Some(properties) = entity.static_scenery() {
                crate::world::scenery::static_objects::bind_initial(source, properties)
                    .map_err(NativeWorldError::new)?;
            }
            if let Some(properties) = entity.dolmen() {
                properties.validate().map_err(NativeWorldError::new)?;
                if !source.active || (source.class, source.model, source.action) != (2, 2, 6) {
                    return Err(NativeWorldError::new("initial dolmen binding lost its active source carrier"));
                }
                bind_dolmen_extents(source, properties);
                let dolmen = session.session.state.live.ordinary.dolmens.iter_mut()
                    .find(|dolmen| dolmen.entity.index == initial_source_slot)
                    .ok_or_else(|| NativeWorldError::new("initial dolmen binding lost its typed carrier"))?;
                dolmen.bind_definition(properties);
            }
            bound_scenery = true;
        }
        if bound_scenery {
            session.session.rebase();
        }
        Ok(session)
    }

    fn build_campaign_reset_session(
        &self,
        definition: &ValidatedCampaignDefinition,
        mission: MissionContentSession,
        learned_spells: Option<&[u8]>,
    ) -> Result<Mc2Simulation> {
        if self.has_qualified_level2_capability_bundle() {
            return self.build_level2_reset_session(mission, learned_spells);
        }
        self.build_descriptor_reset_session(definition, mission, learned_spells)
    }

    fn has_qualified_level2_capability_bundle(&self) -> bool {
        // The historical snapshot was taken after the first wizard update.
        // The full campaign arena starts at the constructor boundary and
        // uses the descriptor path, even when its entity slots coincide.
        self.schema == OwnerPackageSchema::V5
            && self.runtime.player_count == 2
            && self.players.get(1).is_some_and(|player| player.is_ai)
            && self
                .entities
                .get(111)
                .is_some_and(|entity| entity.active && entity.class == 3 && entity.model == 0)
            && LEVEL2_SHARED_SPELL_PICKUP_SLOTS
                .into_iter()
                .chain(LEVEL2_SHARED_SPELL_HOLDER_SLOTS)
                .all(|slot| {
                    self.entities
                        .get(usize::from(slot))
                        .is_some_and(|row| row.active)
                })
    }

    fn build_descriptor_reset_session(
        &self,
        definition: &ValidatedCampaignDefinition,
        mission: MissionContentSession,
        learned_spells: Option<&[u8]>,
    ) -> Result<Mc2Simulation> {
        let state = self
            .reset_state
            .ok_or_else(|| NativeWorldError::new("validated campaign has no reset state"))?;
        let local_player = self
            .players
            .get(usize::from(self.runtime.local_player_slot))
            .ok_or_else(|| NativeWorldError::new("campaign local player row is absent"))?;
        let player_entity = self
            .entities
            .get(usize::from(local_player.entity_index))
            .filter(|row| row.active && row.class == 3)
            .ok_or_else(|| NativeWorldError::new("campaign local player entity is absent"))?;
        let mut castle_stage_footprints = self.campaign_castle_stage_footprints.clone();
        // MCI3 retains the exact initial Castle BUILD records alongside the
        // house construction inputs. Bind their typed footprints to the
        // ordinary Castle consumer too; a stage-1 presence does not imply
        // that an imported stage-5 root has its later construction data.
        for (&stage, footprint) in &self.campaign_house_build_footprints {
            if (1..=7).contains(&stage) {
                castle_stage_footprints
                    .entry(stage)
                    .or_insert_with(|| footprint.clone());
            }
        }
        if definition
            .level_definition()
            .spell_kinds()
            .any(|kind| kind == SpellKind::Castle)
            && (1..=3).any(|stage| !castle_stage_footprints.contains_key(&stage))
        {
            for (stage, footprint) in campaign_castle_stage_footprints()? {
                castle_stage_footprints.entry(stage).or_insert(footprint);
            }
        }
        let mut economy = WorldObjectState::from_parts_with_castle_stage_footprints(
            SessionTerrain::from_inspection(self),
            &self.entities,
            player_entity.mana,
            player_entity.model,
            0,
            local_player.enabled_spell_holders[2],
            self.runtime.random_state,
            castle_stage_footprints,
            self.runtime.constructor_counters(),
        )?;
        economy.bind_local_castle_owner(local_player.entity_index);
        economy.bind_source_wizard_mana_bases(&self.players, &self.entities);
        let mut shared_spells = CampaignSpellState::from_campaign_parts(
            &self.entities,
            &self.players,
            &self.runtime,
            self.metadata.map_type,
        )?;
        if let Some(learned_spells) = learned_spells {
            let wizard = definition
                .wizard_settings
                .get(usize::from(player_entity.model))
                .ok_or_else(|| NativeWorldError::new("local wizard map settings are absent"))?;
            shared_spells.materialize_continuation_spell_entry(
                &mut economy,
                learned_spells,
                &wizard.blocked_spells,
                definition.identity == CampaignSelection::LEVEL1,
            )?;
        }
        let house_parameters = campaign_house_parameters(definition)?;
        let ordinary = SettlementState::from_campaign_parts(
            &self.entities,
            &self.players,
            &self.runtime,
            &self.presentation,
            &self.terrain_planes,
            self.campaign_house_build_footprints.clone(),
            &house_parameters,
        )?;
        let goats =
            if self.entities.iter().any(|entity| {
                entity.active && entity.class == GOAT_CLASS && entity.model == GOAT_MODEL
            }) {
                let config = GoatBehaviorConfig::from_parameter_record(
                    self.presentation.entity_parameters.get(98).ok_or_else(|| {
                        NativeWorldError::new("campaign Goat parameter row 98 is absent")
                    })?,
                )
                .map_err(NativeWorldError::new)?;
                // Ordinary missions bind each Goat through its own StageVar.
                // The sealed Level 1 slot-3 waypoint is not a generic reset
                // requirement: later missions also use entity-follow routes.
                GoatFamily::from_campaign_entities(
                    &self.entities,
                    &self.runtime.stage_variables,
                    config,
                )
                .map_err(NativeWorldError::new)?
            } else {
                GoatFamily::empty(
                    &self.entities,
                    GOAT_STAGE_POINT,
                    GoatBehaviorConfig::LEVEL_ONE,
                )
            };
        Mc2Simulation::new(
            self.metadata.map_type.profile(),
            self.package_sha256.clone(),
            state,
            SessionTerrain::from_inspection(self),
            self.entities.clone(),
            self.players.clone(),
            self.runtime.clone(),
            self.presentation.clone(),
            definition.campaign_spec.presentation_recipe.terrain_graphics_flags,
            Box::new([]),
            shared_spells,
            economy,
            ordinary,
            goats,
            mission,
            self.collision_masks.clone(),
        )
    }

    fn build_level2_reset_session(
        &self,
        mission: MissionContentSession,
        learned_spells: Option<&[u8]>,
    ) -> Result<Mc2Simulation> {
        if !matches!(
            self.profile,
            OwnerPackageProfile::Level2 | OwnerPackageProfile::Campaign
        ) {
            return Err(NativeWorldError::new(
                "Level 2 reset session requested for a non-Level 2 package",
            ));
        }
        // Inspection deliberately accepts historical v3/v4 package rows, but
        // they have no source-backed type-3 banishment carrier.  Reject before
        // constructing any mutable mission/session state rather than creating
        // a `None` session that merely suppresses objective completion.
        let stage_count = usize::from(self.runtime.stage_index).min(self.runtime.stages.len());
        if self
            .runtime
            .stages
            .iter()
            .take(stage_count)
            .any(|stage| stage.kind == 3)
            && self
                .players
                .iter()
                .any(|player| player.banishment_state_0x006.is_none())
        {
            return Err(NativeWorldError::new(
                "Level 2 type-3 objective requires a source banishment-state carrier before session creation",
            ));
        }
        let state = self
            .reset_state
            .ok_or_else(|| NativeWorldError::new("validated Level 2 package has no reset state"))?;
        RivalWizardDispatcher::from_qualified_reset(
            &self.players,
            &self.entities,
            &self.runtime,
            &mission,
        )?;
        let bad_stones = level2_bad_stones(&self.entities, &self.terrain_planes)?;
        let mut economy = WorldObjectState::from_parts_with_castle_stage_footprints(
            SessionTerrain::from_inspection(self),
            &self.entities,
            self.entities[usize::from(self.players[0].entity_index)].mana,
            self.entities[usize::from(self.players[0].entity_index)].model,
            0,
            self.players[0].enabled_spell_holders[2],
            self.runtime.random_state,
            self.campaign_castle_stage_footprints.clone(),
            self.runtime.constructor_counters(),
        )?;
        economy.bind_local_castle_owner(self.players[0].entity_index);
        economy.bind_source_wizard_mana_bases(&self.players, &self.entities);
        let wizard = mission
            .wizard_map_settings()
            .first()
            .ok_or_else(|| NativeWorldError::new("Level 2 Wizard 0 settings are absent"))?;
        let starting_spells = learned_spells.is_none().then_some((&mut economy, wizard));
        let mut shared_spells = CampaignSpellState::from_parts_with_starting_spells(
            SessionTerrain::from_inspection(self),
            &self.entities,
            &self.players,
            &self.presentation,
            starting_spells,
        )?;
        if let Some(learned_spells) = learned_spells {
            shared_spells.materialize_continuation_spell_entry(
                &mut economy,
                learned_spells,
                &wizard.blocked_spells,
                false,
            )?;
        }
        let castle_holder = shared_spells
            .dynamic_pickups
            .iter()
            .find(|holder| holder.model == CASTLE_SPELL_FAMILY);
        economy.initialize_player_spell_cleanup_context(
            self.entities[usize::from(self.players[0].entity_index)].model,
            0,
            castle_holder.map_or(0, |holder| holder.index),
            castle_holder.map_or(0, |holder| holder.active_value.cast_unsigned()),
            castle_holder.map_or(0, |holder| holder.activation_value),
        );
        let ordinary = SettlementState::from_parts(
            SessionTerrain::from_inspection(self),
            self.entities.clone(),
            self.players.clone(),
            self.presentation.clone(),
            self.campaign_house_build_footprints.clone(),
        )?;
        let goat_config = GoatBehaviorConfig::from_level_two_parameter_record(
            self.presentation
                .entity_parameters
                .get(98)
                .ok_or_else(|| NativeWorldError::new("Level 2 Goat parameter row 98 is absent"))?,
        )
        .map_err(NativeWorldError::new)?;
        let goats =
            GoatFamily::from_level_two_entities(&self.entities, GOAT_STAGE_POINT, goat_config)
                .map_err(NativeWorldError::new)?;
        Mc2Simulation::new(
            self.metadata.map_type.profile(),
            self.package_sha256.clone(),
            state,
            SessionTerrain::from_inspection(self),
            self.entities.clone(),
            self.players.clone(),
            self.runtime.clone(),
            self.presentation.clone(),
            0,
            bad_stones,
            shared_spells,
            economy,
            ordinary,
            goats,
            mission,
            self.collision_masks.clone(),
        )
    }

    /// Mission construction is intentionally fail-closed until the Level 2
    /// content profile is implemented by the mission runtime.
    pub fn mission_unimplemented(&self) -> Result<()> {
        Err(NativeWorldError::new(format!(
            "mission behavior is unsupported for {:?} owner profile",
            self.profile
        )))
    }
}

/// Production Level 2 reset projection for the ordinary resident/static
/// families.  It owns the shared `HouseFamily`/`VillagerFamily` behavior and
/// the three typed dolmens; no Level 1 slot assumptions are consulted.
pub(in crate::native_world) const LEVEL2_SHARED_SPELL_PICKUP_SLOTS: [u16; 2] = [38, 75];

pub(in crate::native_world) const LEVEL2_SHARED_SPELL_HOLDER_SLOTS: [u16; 2] = [113, 114];

/// Authored Level 2 spell pickups which are materialised by the source event
/// constructors rather than occupying a frame-zero reset slot.  The indices
/// are the pinned authored-level rows (155/156); row 38 is the active reset
/// pickup for family 12.  Keeping these source rows explicit lets the generic
/// `sub_68FF0` acquisition seam be reached from the production reset session
/// without pretending that the authored rows are already live entities.
pub(in crate::native_world) const LEVEL2_GENERIC_SPELL_PICKUPS: [(u8, u16, u8); 3] =
    [(6, 155, 19), (11, 156, 34), (12, 38, 37)];

pub(in crate::native_world) const LEVEL2_SHARED_SPELL_ENTITY_SHA256: [&str; 4] = [
    "21f016732b7a687ac53cd9fc452a148dce204e4944b30755abc2f312c5460182",
    "899b6f9f0c614cdb77c1c7c3e7922ac6eadd03391fdd252f347b29d93fee3e81",
    "9312c195108896b32d553bdce73a43484bf80e010fcf762fc7c01d7f7ecca954",
    "fedeb2b2fbe40c6ec72614bc4a971e2e826d52a8348156040e872c14a7c0a80e",
];

pub(in crate::native_world) const LEVEL2_SHARED_SPELL_PLAYER_ENTITY_SHA256: &str =
    "b5234d405349902b3ef653ed52ac175c929b6024a19869a503fbe65f190d3834";

pub(in crate::native_world) const LEVEL2_NYPHUR_ENTITY_INDEX: u16 = 112;

pub(in crate::native_world) const LEVEL2_NYPHUR_FIREBALL_HOLDER_INDEX: u16 = 113;

pub(in crate::native_world) const LEVEL2_NYPHUR_POSSESSION_HOLDER_INDEX: u16 = 114;

/// The qualified Level 2 objective ledger selects stage index 3 for the
/// first type-5 point objective.  Model-32's switch consumes this exact
/// stage byte after the objective evaluator writes the source completion
/// sentinel.
pub(in crate::native_world) const LEVEL2_SELECTED_OBJECTIVE_STAGE_INDEX: usize = 3;

#[cfg(test)]
pub(in crate::native_world) const LEVEL2_BEE_OBJECTIVE_STAGE_INDEX: usize = 2;

pub(in crate::native_world) const LEVEL2_BEE_OBJECTIVE_AUTHORED_INDEX: u16 = 229;

/// `str_D7BD6[73]` values consumed by `sub_1BF90`'s class-3 target scan.
pub(in crate::native_world) const LEVEL2_BEE_AWARENESS_RADIUS: i64 = 0x1400;

pub(in crate::native_world) const LEVEL2_BEE_AWARENESS_HALF_ANGLE: i32 = 0x02AA;

/// `sub_1CE80` accepts a strict 3-D contact only below 1024 source units.
pub(in crate::native_world) const LEVEL2_BEE_CONTACT_RADIUS: u32 = 1024;

/// Row-229's constructor subspell (`subSpellIndex_0x2A_42`) is 200 in the
/// qualified Day package; the live source field remains authoritative below.
#[cfg(test)]
pub(in crate::native_world) const LEVEL2_BEE_CONTACT_SUBSPELL: i32 = 200;

/// Descriptor-73 movement values consumed by `sub_1B8C0` before the action-17
/// cadence scan. These are source fields, not tuning constants: the Bee
/// settles to 51 units above terrain, relaxes by -32 while airborne, probes
/// a 128-unit collision footprint, and rejects a tile slope of 20 or more.
pub(in crate::native_world) const LEVEL2_BEE_GROUND_CLEARANCE: i16 = 0x0033;

pub(in crate::native_world) const LEVEL2_BEE_GROUND_RELAXATION: i16 = -32;

/// Campaign uses the same source Fireball collision dimensions as the spell
/// owner; the live projectile still retains any per-instance collision axes.
pub(in crate::native_world) const LEVEL2_FIREBALL_COLLISION_HALF_WIDTH: i16 =
    crate::spells::fireball::FIREBALL_COLLISION_HALF_WIDTH;

pub(in crate::native_world) const LEVEL2_FIREBALL_COLLISION_VERTICAL_OFFSET: i16 =
    crate::spells::fireball::FIREBALL_COLLISION_VERTICAL_OFFSET;

pub(in crate::native_world) const LEVEL2_FIREBALL_COLLISION_HALF_HEIGHT: i16 =
    crate::spells::fireball::FIREBALL_COLLISION_HALF_HEIGHT;

pub(in crate::native_world) const LEVEL2_BEE_TERRAIN_THRESHOLD: i32 = 20;

pub(in crate::native_world) const LEVEL2_BEE_TURN_LIMIT: i16 = 0x0071;

pub(in crate::native_world) const LEVEL2_BEE_MOVEMENT_SKIP_BIT: u32 = 0x0000_0800;

pub(in crate::native_world) const LEVEL2_BEE_OBSTRUCTION_BIT: u32 = 0x0004_0000;

pub(in crate::native_world) const LEVEL2_OBJECTIVE_POINT_RADIUS: i32 = 768;

pub(in crate::native_world) const LEVEL2_NYPHUR_ENTITY_SHA256: &str =
    "a240c8711868a249b2e3ebb43c59613dc88d979a07de279ece869f14ffcf888e";

/// Qualified frame-zero `byte_0x3E_62` for the Nyphur entity. The source
/// dispatcher increments this byte after its callback, so the census hash
/// below normalizes only this known mutable field.
pub(in crate::native_world) const LEVEL2_NYPHUR_INITIAL_PHASE: u8 = 113;

pub(in crate::native_world) const LEVEL2_NYPHUR_PLAYER_SHA256: &str =
    "3859adcd13d8f32f27220c29e678581f4563fd051275ecc8b48390352dda5159";

pub(in crate::native_world) const LEVEL2_NYPHUR_FIREBALL_SHA256: &str =
    "9312c195108896b32d553bdce73a43484bf80e010fcf762fc7c01d7f7ecca954";

pub(in crate::native_world) const LEVEL2_NYPHUR_POSSESSION_SHA256: &str =
    "fedeb2b2fbe40c6ec72614bc4a971e2e826d52a8348156040e872c14a7c0a80e";

impl SessionTerrain {
    pub(crate) fn validate_snapshot_voxel_terrain(&self) -> std::result::Result<(), String> {
        if let Some(voxel) = &self.voxel {
            // An unequal epoch is a real pending source publication; only an
            // equal epoch promises that the voxel plane is already current.
            if voxel.source_terrain_sequence == self.mutation_sequence
                && !voxel.world.source_terrain_matches(&self.planes.ground_heights)
            {
                return Err("snapshot voxel terrain claims an inconsistent source publication".into());
            }
        }
        Ok(())
    }

    pub(crate) fn set_legacy_cave_interpolation(&mut self, historical: bool) {
        self.legacy_cave_interpolation = historical;
    }

    pub(crate) fn observe_window(&self, window: TerrainWindowRequest) -> Vec<TerrainSample> {
        window
            .tiles()
            .map(|(x, y)| {
                let position = Position {
                    x: u16::from(x) << 8,
                    y: u16::from(y) << 8,
                    z: 0,
                };
                TerrainSample {
                    ground_height: self.ground_height(position),
                    ceiling_height: self.ceiling_height(position),
                    material_mask: self.material_mask(position),
                    // The same terrain protection flag used by the guarded
                    // relative-height writes in world::terrain::disasters.
                    height_edit_protected: self.angle_flags(crate::Tile { x, y }) & 0x80 != 0,
                }
            })
            .collect()
    }

    #[must_use]
    pub fn voxel_world(&self)->Option<&crate::voxel_world::VoxelWorld>{self.voxel.as_ref().map(|v|&v.world)}

    pub fn voxel_deaths(&self)->Option<&super::super::voxel_deaths::DeathJournal>{self.voxel.as_ref().map(|v|&v.deaths)}
    pub(crate) fn voxel_deaths_mut(&mut self)->Option<&mut super::super::voxel_deaths::DeathJournal>{self.voxel.as_mut().map(|v|&mut v.deaths)}
    pub fn voxel_impacts(&self)->&[VoxelImpact]{self.voxel.as_ref().map_or(&[],|v|v.impacts.as_slice())}
    pub fn voxel_impact_head(&self)->u64{self.voxel.as_ref().map_or(0,|v|v.next_impact)}

    pub(crate) fn voxelized_building(&self,slot:u16,generation:u32,class:u8,model:u8)->bool {
        generation==0 && (class,model)==(10,45) && self.voxel_world().is_some_and(|world|
            world.volumes().iter().any(|volume|volume.id==crate::voxel_world::VolumeId::Building(slot)))
    }

    pub(crate) fn install_voxel_world(&mut self,mut world:crate::voxel_world::VoxelWorld) -> Result<()> {
        world.bind_source_terrain(&self.planes.ground_heights).map_err(NativeWorldError::new)?;
        self.mutation_sequence=self.mutation_sequence.wrapping_add(1);
        self.voxel=Some(SessionVoxels{world,deaths:Default::default(),impacts:Arc::new(Vec::new()),next_impact:0,
            source_terrain_sequence:self.mutation_sequence});
        Ok(())
    }

    /// Publish source height mutations before the next scheduled consumer.
    /// Ordinary callbacks pay only a sequence comparison when terrain is unchanged.
    pub(crate) fn sync_source_voxels(&mut self) -> Result<bool> {
        let Some(session) = self.voxel.as_mut() else { return Ok(false) };
        if session.source_terrain_sequence == self.mutation_sequence {
            return Ok(false);
        }
        let changed = session.world.sync_source_terrain(&self.planes.ground_heights)
            .map_err(NativeWorldError::new)?;
        session.source_terrain_sequence = self.mutation_sequence;
        Ok(changed)
    }

    pub(crate) fn voxel_contact(&self,from:Position,to:Position)->Result<Option<Position>> {
        use crate::voxel_world::Point;
        let Some(session)=&self.voxel else{return Ok(None)};
        let world=&session.world;
        let start=Point{x:i32::from(from.x),y:i32::from(from.y),z:i32::from(from.z)};
        let end=Point{x:start.x+i32::from(to.x.wrapping_sub(from.x) as i16),y:start.y+i32::from(to.y.wrapping_sub(from.y) as i16),z:i32::from(to.z)};
        world.segment_contact(start,end).map(|hit|hit.map(|(at,_)|Position{x:at.x as u16,y:at.y as u16,z:at.z as i16}))
            .map_err(|error|NativeWorldError::new(error))
    }

    pub(crate) fn voxel_building_contact(&self,from:Position,to:Position,half_width:i32,half_height:i32,vertical_offset:i32)->Result<Option<VoxelBuildingContact>>{
        use crate::voxel_world::Point;
        let Some(world)=self.voxel_world() else{return Ok(None)};
        let start=Point{x:i32::from(from.x),y:i32::from(from.y),z:i32::from(from.z)+vertical_offset};
        let end=Point{x:start.x+i32::from(to.x.wrapping_sub(from.x) as i16),y:start.y+i32::from(to.y.wrapping_sub(from.y) as i16),z:i32::from(to.z)+vertical_offset};
        world.building_sweep_contact(start,end,half_width,half_height)
            .map(|hit|hit.map(|(at,cell)|{
                let grid=world.volumes().iter().find(|volume|volume.id==cell.volume).expect("sweep cell belongs to a world volume").grid;
                let size=i64::from(grid.cell_size);
                let low=[i64::from(grid.origin.x)+i64::from(cell.x)*size,
                    i64::from(grid.origin.y)+i64::from(cell.y)*size,
                    i64::from(grid.origin.z)+i64::from(cell.z)*size];
                let p=[i64::from(at.x),i64::from(at.y),i64::from(at.z)];
                let a=[i64::from(start.x),i64::from(start.y),i64::from(start.z)];
                let b=[i64::from(end.x),i64::from(end.y),i64::from(end.z)];
                let ext=[i64::from(half_width),i64::from(half_width),i64::from(half_height)];
                let mut normal=[0_i32;3]; let mut entry=(0_i64,1_i64);
                for axis in 0..3 {
                    let delta=b[axis]-a[axis];
                    if delta==0 {continue;}
                    let numerator=if delta>0 {low[axis]-ext[axis]-a[axis]} else {a[axis]-(low[axis]+size+ext[axis])};
                    let denominator=delta.abs();
                    let left=i128::from(numerator)*i128::from(entry.1);
                    let right=i128::from(entry.0)*i128::from(denominator);
                    if left>right || (left==right && numerator==0 && normal==[0;3]) {
                        entry=(numerator,denominator);normal=[0;3];normal[axis]=-delta.signum() as i32;
                    }
                }
                VoxelBuildingContact{
                    projectile_position:Position{x:at.x as u16,y:at.y as u16,z:(at.z-vertical_offset).clamp(i32::from(i16::MIN),i32::from(i16::MAX)) as i16},
                    surface:Point{x:p[0].clamp(low[0],low[0]+size) as i32,y:p[1].clamp(low[1],low[1]+size) as i32,z:p[2].clamp(low[2],low[2]+size) as i32},
                    normal:Point{x:normal[0],y:normal[1],z:normal[2]},
                }
            }))
            .map_err(NativeWorldError::new)
    }

    pub(crate) fn voxel_impact(&mut self,from:Position,at:crate::voxel_world::Point,velocity:crate::voxel_world::Point,normal:crate::voxel_world::Point,projectile_slot:u16,slot_generation:u32,model:u8,target:Option<u16>)->Option<u64> {
        use crate::voxel_world::Point;
        let session=self.voxel.as_mut()?;
        // Exhausting the bounded edit store leaves a valid source impact and
        // unchanged geometry; it never errors after combat has committed.
        let changed=session.world.remove_sphere(at,106).is_ok_and(|edit|!edit.removed.is_empty());
        if changed{self.mutation_sequence=self.mutation_sequence.wrapping_add(1);}
        session.next_impact=session.next_impact.wrapping_add(1);
        let impacts=Arc::make_mut(&mut session.impacts);
        if impacts.len()==1024{impacts.remove(0);}
        impacts.push(VoxelImpact{sequence:session.next_impact,projectile_slot,slot_generation,model,
            from:Point{x:i32::from(from.x),y:i32::from(from.y),z:i32::from(from.z)},at,
            velocity,normal,impact_child:None,revision:session.world.revision(),target,geometry_changed:changed});
        Some(session.next_impact)
    }

    pub(crate) fn bind_voxel_impact_child(&mut self,sequence:u64,slot:u16,generation:u32) {
        let Some(session)=self.voxel.as_mut() else{return};
        if let Some(impact)=Arc::make_mut(&mut session.impacts).iter_mut().find(|entry|entry.sequence==sequence) {
            impact.impact_child=Some((slot,generation));
        }
    }

    #[must_use]
    pub fn from_inspection(inspection: &NativeWorldInspection) -> Self {
        Self {
            map_type: inspection.metadata.map_type,
            planes: inspection.terrain_planes.clone(),
            legacy_cave_interpolation: false,
            // Level 2 preserves the post-feature terrain RNG boundary.
            terrain_rng: inspection.terrain_rng,
            mutation_sequence: 0,
            source_predicted_position: SourceMovementProposal::default(),
            #[cfg(feature = "mc2")]
            voxel: None,
        }
    }

    #[must_use]
    pub fn from_world(world: &NativeWorld) -> Self {
        Self {
            map_type: world.metadata.map_type,
            planes: world.terrain_planes.clone(),
            legacy_cave_interpolation: false,
            // Exact post-generation `rand2_17B4E0` observed at the qualified
            // Package-M export seam. Castle topology variants continue this
            // independent 16-bit terrain stream.
            terrain_rng: 39_663,
            mutation_sequence: 0,
            source_predicted_position: SourceMovementProposal::default(),
            #[cfg(feature = "mc2")]
            voxel: None,
        }
    }

    /// Borrow the immutable ground plane and mutable shading plane together
    /// for the source outer-turn dynamic-light subtraction/service boundary.
    pub fn dynamic_lighting_planes(&mut self) -> (&[u8], &mut [u8]) {
        (
            self.planes.ground_heights.as_ref(),
            self.planes.shading.as_mut(),
        )
    }

    /// Canonical content hash for the six mutable source terrain planes.
    ///
    /// FNV-1a is applied to the schema domain, little-endian dimensions, five
    /// byte planes, then every signed entity index in little-endian form.
    /// The mutation sequence is intentionally separate from content identity.
    #[must_use]
    pub fn deterministic_hash(&self) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        let mut append = |bytes: &[u8]| {
            for byte in bytes {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        append(b"mc2-session-terrain-v1\0");
        append(&256_u16.to_le_bytes());
        append(&256_u16.to_le_bytes());
        append(&self.planes.terrain_types);
        append(&self.planes.ground_heights);
        append(&self.planes.shading);
        append(&self.planes.angles);
        append(&self.planes.secondary_heights);
        for entity_index in &self.planes.entity_indices {
            append(&entity_index.to_le_bytes());
        }
        if let Some(session)=&self.voxel {
            append(b"mc2-voxel-world-v1\0");
            append(&session.world.deterministic_hash().to_le_bytes());
        }
        hash
    }

    /// Apply one source-ordered BUILD[1] terrain update.
    ///
    /// # Errors
    ///
    /// Returns an error for a malformed timer. Mutation is transactional: an
    /// error leaves all six terrain planes, the terrain RNG, and the mutation
    /// sequence unchanged.
    pub fn apply_castle_update(
        &mut self,
        update: CastleTerrainUpdate,
        footprint: &CastleBuildFootprint,
    ) -> std::result::Result<(), String> {
        if update.is_ambient() {
            return self.apply_ambient_update(update);
        }
        let mut staged = self.clone();
        staged.apply_castle_update_inner(update, footprint)?;
        staged.mutation_sequence = staged.mutation_sequence.wrapping_add(1);
        staged.sync_source_voxels().map_err(|error| error.to_string())?;
        *self = staged;
        Ok(())
    }

    /// 37BC0 visits every retained stage cell before the separate current
    /// stage height pass. The callback supplies source57390's actor domain.
    pub(crate) fn apply_castle_construction(
        &mut self,
        position: Position,
        remaining: i16,
        stages: &[CastleBuildFootprint],
        visit: impl FnMut(u8, u8, u8) -> std::result::Result<(), String>,
    ) -> std::result::Result<(), String> {
        let mut staged = self.clone();
        staged.apply_castle_construction_inner(position, remaining, stages, visit)?;
        staged.mutation_sequence = staged.mutation_sequence.wrapping_add(1);
        staged.sync_source_voxels().map_err(|error| error.to_string())?;
        *self = staged;
        Ok(())
    }

    fn apply_castle_construction_inner(
        &mut self,
        position: Position,
        remaining: i16,
        stages: &[CastleBuildFootprint],
        mut visit: impl FnMut(u8, u8, u8) -> std::result::Result<(), String>,
    ) -> std::result::Result<(), String> {
        if !(1..=18).contains(&remaining) {
            return Err(format!("Castle construction remaining count {remaining} is outside 1..=18"));
        }
        let current = stages.last().ok_or("Castle construction has no BUILD stages")?;
        let width = usize::from(current.width);
        let height = usize::from(current.height);
        // Validate the source scratch addresses before any actor callback.
        // Source swaps the prior width/height axes, including tuple stride.
        for prior in stages {
            let first = i32::from(current.width)
                * (i32::from(current.height >> 1) - i32::from(prior.width >> 1))
                + i32::from(current.width >> 1) - i32::from(prior.height >> 1);
            let last = first + (i32::from(prior.width) - 1) * i32::from(current.width)
                + i32::from(prior.height) - 1;
            if prior.width == 0 || prior.height == 0 || first < 0 || last >= (width * height) as i32 {
                return Err(format!("BUILD{} exceeds BUILD{} source scratch geometry", prior.index, current.index));
            }
        }
        let center_x = position.x.wrapping_add(128).to_be_bytes()[0];
        let center_y = position.y.wrapping_add(128).to_be_bytes()[0];
        let base = i16::from(position.z >> 5);
        let mut deltas = vec![0_i16; width * height];
        for prior in stages {
            let start_x = center_x.wrapping_sub(prior.height >> 1);
            let start_y = center_y.wrapping_sub(prior.width >> 1);
            let scratch_start = i32::from(current.width)
                * (i32::from(current.height >> 1) - i32::from(prior.width >> 1))
                + i32::from(current.width >> 1) - i32::from(prior.height >> 1);
            for row in 0..prior.width {
                for column in 0..prior.height {
                    let x = start_x.wrapping_add(column);
                    let y = start_y.wrapping_add(row);
                    visit(prior.index, x, y)?;
                    let cell = prior.cells()[usize::from(row) * usize::from(prior.height) + usize::from(column)];
                    if cell[1] != 0xff {
                        let target = base + i16::from(cell[1]);
                        let scratch = scratch_start + i32::from(row) * i32::from(current.width) + i32::from(column);
                        deltas[usize::try_from(scratch).expect("prevalidated source scratch address")] =
                            target - i16::from(self.planes.ground_heights[terrain_index(x, y)]);
                    }
                    if (remaining % 7 == 0 || remaining == 1) && cell[0] != 0xff {
                        apply_castle_material(&mut self.planes, x, y, cell[0], self.map_type);
                    }
                }
            }
        }
        let start_x = center_x.wrapping_sub(current.width >> 1);
        let start_y = center_y.wrapping_sub(current.height >> 1);
        for row in 0..current.height {
            for column in 0..current.width {
                let x = start_x.wrapping_add(column);
                let y = start_y.wrapping_add(row);
                let index = terrain_index(x, y);
                let delta = deltas[usize::from(row) * width + usize::from(column)];
                if delta != 0 {
                    let ground = i16::from(self.planes.ground_heights[index]);
                    if ground == 0 || building_topology_rebuild_required(self.planes.terrain_types[index]) {
                        self.planes.angles[index] = (self.planes.angles[index] & 0xf8) | 1;
                        add_building_to_terrain(&mut self.planes, x, y, self.map_type, &mut self.terrain_rng);
                    }
                    self.planes.ground_heights[index] = ground.wrapping_add(delta / remaining) as u8;
                    if remaining == 1 && self.planes.angles[index].cast_signed() < 0 {
                        self.planes.angles[index] &= 0x7f;
                        if self.map_type != MapType::Cave {
                            self.planes.angles[index] |= 0x08;
                        }
                    }
                }
                // Source applies clearance even to ff/ff and zero-delta cells.
                if self.map_type == MapType::Cave {
                    let desired = base.max(i16::from(self.planes.ground_heights[index]))
                        .saturating_add(100).min(255);
                    let secondary = i16::from(self.planes.secondary_heights[index]);
                    if desired > secondary {
                        self.planes.secondary_heights[index] =
                            secondary.wrapping_add((desired - secondary) / remaining) as u8;
                    }
                    normalize_cave_clearance(&mut self.planes, index);
                } else if remaining == 2 {
                    self.planes.angles[index] &= 0xf7;
                }
            }
        }
        Ok(())
    }

    pub fn apply_ambient_update(
        &mut self,
        update: CastleTerrainUpdate,
    ) -> std::result::Result<(), String> {
        let mut staged = self.clone();
        match update {
            CastleTerrainUpdate::AmbientMaterial {
                position,
                in_type,
                target_type,
            } => {
                let x = position.x.wrapping_add(128).to_be_bytes()[0];
                let y = position.y.wrapping_add(128).to_be_bytes()[0];
                apply_ambient_material(
                    &mut staged.planes,
                    x,
                    y,
                    in_type,
                    target_type,
                    staged.map_type,
                )?;
            }
            CastleTerrainUpdate::AmbientCollision {
                position,
                height_delta,
            } => apply_ambient_collision(
                &mut staged.planes,
                position,
                height_delta,
                staged.map_type,
                &mut staged.terrain_rng,
            ),
            _ => {
                return Err("non-ambient update requires a Castle BUILD footprint".to_owned());
            }
        }
        staged.mutation_sequence = staged.mutation_sequence.wrapping_add(1);
        staged.sync_source_voxels().map_err(|error| error.to_string())?;
        *self = staged;
        Ok(())
    }

    pub(in crate::native_world) fn clear_replaced_house_protection(
        &mut self,
        position: Position,
        footprint: &CastleBuildFootprint,
        historical: bool,
    ) {
        let x = position.x.wrapping_add(128).to_be_bytes()[0].wrapping_sub(footprint.width / 2);
        let y = position.y.wrapping_add(128).to_be_bytes()[0].wrapping_sub(footprint.height / 2);
        // In RemoveCastleStage's successor branch locData2 advances through
        // BUILD, while the mapAngle store always addresses locAxis1.
        if !historical {
            if footprint.cells().iter().any(|cell| *cell != [0xff, 0xff]) {
                self.planes.angles[terrain_index(x, y)] &= 0x7f;
            }
            return;
        }
        for row in 0..footprint.height {
            for column in 0..footprint.width {
                let cell = footprint.cells()
                    [usize::from(row) * usize::from(footprint.width) + usize::from(column)];
                if cell != [0xff, 0xff] {
                    self.planes.angles[terrain_index(x.wrapping_add(column), y.wrapping_add(row))] &=
                        0x7f;
                }
            }
        }
    }

    /// Terrain part of `sub_36FC0`: initial Castle stages use an absolute
    /// BUILD stamp before the first ordinary numeric callback. Occupant
    /// contacts belong to the actor/arena owner; this method neither allocates
    /// an event nor runs the distinct timed model42 construction callback.
    pub(crate) fn apply_initial_castle_stage(
        &mut self,
        position: Position,
        footprint: &CastleBuildFootprint,
        open_ceiling: bool,
    ) -> std::result::Result<(), String> {
        let mut staged = self.clone();
        let start_x =
            position.x.wrapping_add(128).to_be_bytes()[0].wrapping_sub(footprint.width / 2);
        let start_y =
            position.y.wrapping_add(128).to_be_bytes()[0].wrapping_sub(footprint.height / 2);
        let base = position.z >> 5;
        // Source first writes every height/ceiling cell in row-major order,
        // then performs a separate material pass with the literal column0.
        for row in 0..footprint.height {
            for column in 0..footprint.width {
                let x = start_x.wrapping_add(column);
                let y = start_y.wrapping_add(row);
                let index = terrain_index(x, y);
                let cell = footprint.cells()
                    [usize::from(row) * usize::from(footprint.width) + usize::from(column)];
                if cell[1] != 0xff {
                    staged.planes.ground_heights[index] =
                        i16::from(cell[1]).wrapping_add(base) as u8;
                    if staged.planes.angles[index] & 7 == 0 {
                        staged.planes.angles[index] = (staged.planes.angles[index] & 0xf8) | 1;
                        rebuild_building_topology(
                            &mut staged.planes,
                            x,
                            y,
                            x,
                            y,
                            staged.map_type,
                            &mut staged.terrain_rng,
                        );
                    }
                }
                if staged.map_type == MapType::Cave && open_ceiling {
                    let desired =
                        (i16::from(staged.planes.ground_heights[index]).max(base) + 80).min(255);
                    if desired > i16::from(staged.planes.secondary_heights[index]) {
                        staged.planes.secondary_heights[index] = desired as u8;
                    }
                    normalize_cave_clearance(&mut staged.planes, index);
                }
            }
        }
        for row in 0..footprint.height {
            for column in 0..footprint.width {
                let cell = footprint.cells()
                    [usize::from(row) * usize::from(footprint.width) + usize::from(column)];
                if cell[0] != 0xff {
                    apply_house_material(
                        &mut staged.planes,
                        start_x.wrapping_add(column),
                        start_y.wrapping_add(row),
                        0,
                        cell[0],
                        &mut staged.terrain_rng,
                        staged.map_type,
                    );
                }
            }
        }
        staged.mutation_sequence = staged.mutation_sequence.wrapping_add(1);
        staged.sync_source_voxels().map_err(|error| error.to_string())?;
        *self = staged;
        Ok(())
    }

    /// Apply one source action-51 BUILD terrain event transactionally.
    pub fn apply_house_construction(
        &mut self,
        position: Position,
        remaining: Option<i32>,
        footprint: &CastleBuildFootprint,
    ) -> std::result::Result<(), String> {
        self.apply_house_construction_with_clearance(position, remaining, footprint, false)
    }

    pub(in crate::native_world) fn apply_castle_update_inner(
        &mut self,
        update: CastleTerrainUpdate,
        footprint: &CastleBuildFootprint,
    ) -> std::result::Result<(), String> {
        if let CastleTerrainUpdate::AmbientMaterial {
            position,
            in_type,
            target_type,
        } = update
        {
            let x = position.x.wrapping_add(128).to_be_bytes()[0];
            let y = position.y.wrapping_add(128).to_be_bytes()[0];
            apply_ambient_material(&mut self.planes, x, y, in_type, target_type, self.map_type)?;
            return Ok(());
        }
        if let CastleTerrainUpdate::AmbientCollision {
            position,
            height_delta,
        } = update
        {
            apply_ambient_collision(
                &mut self.planes,
                position,
                height_delta,
                self.map_type,
                &mut self.terrain_rng,
            );
            return Ok(());
        }
        let position = match update {
            CastleTerrainUpdate::ConstructionPass { position, .. }
            | CastleTerrainUpdate::ConstructionCompleted { position }
            | CastleTerrainUpdate::StageDestroyed { position, .. } => position,
            CastleTerrainUpdate::AmbientMaterial { .. }
            | CastleTerrainUpdate::AmbientCollision { .. } => {
                unreachable!("ambient update returned above")
            }
        };
        let center_x = position.x.wrapping_add(128).to_be_bytes()[0];
        let center_y = position.y.wrapping_add(128).to_be_bytes()[0];
        let start_x = center_x.wrapping_sub(footprint.width / 2);
        let start_y = center_y.wrapping_sub(footprint.height / 2);

        match update {
            CastleTerrainUpdate::ConstructionPass { remaining, .. } => {
                self.apply_castle_construction_inner(
                    position, remaining, std::slice::from_ref(footprint), |_, _, _| Ok(()),
                )?;
            }
            CastleTerrainUpdate::ConstructionCompleted { .. } => {
                if self.map_type != MapType::Cave {
                    for row in 0..footprint.height {
                        for column in 0..footprint.width {
                            let index = terrain_index(
                                start_x.wrapping_add(column),
                                start_y.wrapping_add(row),
                            );
                            if self.planes.angles[index] & 0x08 != 0 {
                                self.planes.angles[index] |= 0x80;
                                self.planes.angles[index] &= 0xf7;
                            }
                        }
                    }
                }
            }
            CastleTerrainUpdate::StageDestroyed { entity_rng, .. } => {
                remove_castle_stage(
                    &mut self.planes,
                    start_x,
                    start_y,
                    footprint,
                    self.map_type,
                    &mut self.terrain_rng,
                    entity_rng,
                );
            }
            CastleTerrainUpdate::AmbientMaterial { .. }
            | CastleTerrainUpdate::AmbientCollision { .. } => {
                unreachable!("ambient update returned above")
            }
        }
        Ok(())
    }
}

impl EntitySnapshot {

    /// Apply the already-qualified `SetSpell_6D5E0` profile to an AI holder.
    /// The active-holder branch only queues `tier + 1` in word 0x2C; the
    /// cold branch carries the complete authored subspell/mana payload.
    pub(in crate::native_world) fn apply_nyphur_spell_profile(&mut self, profile: SpellTierProfile, tier: u8) {
        let active_word_2e = u16::from_le_bytes([self.record[50], self.record[51]]);
        if active_word_2e != 0 {
            self.record[48..50].copy_from_slice(&u16::from(tier + 1).to_le_bytes());
            return;
        }
        self.subspell_index = profile.subspell_index;
        self.record[46..48].copy_from_slice(&profile.subspell_index.to_le_bytes());
        self.activation_value = profile.word_0x30;
        self.record[52..54].copy_from_slice(&profile.word_0x30.to_le_bytes());
        self.byte_3b = profile.byte_0x3b;
        self.record[63] = profile.byte_0x3b;
        self.byte_3c = 0;
        self.record[64] = 0;
        self.action_marker = 0;
        self.record[65] = 0;
        self.font_type_index = 0;
        self.mana_regen = profile.mana_regen;
        self.record[140..144].copy_from_slice(&profile.mana_regen.to_le_bytes());
        self.max_mana = profile.max_mana;
        self.mana_cost = profile.max_mana;
        self.record[144..148].copy_from_slice(&profile.max_mana.to_le_bytes());
        self.mana = profile.mana;
        self.record[148..152].copy_from_slice(&profile.mana.to_le_bytes());
        self.level_gate = tier.cast_signed();
        self.record[74] = tier;
    }

    /// Install the two-word source relation written by the pinned target
    /// selectors. The relation stays in the lossless entity record; the
    /// common carrier does not invent a second target identity.
    pub(in crate::native_world) fn set_source_relation(&mut self, target: &EntitySnapshot) {
        self.record[154..156].copy_from_slice(&target.index.to_le_bytes());
        self.record[156..158].copy_from_slice(&rival_wizard_source_identity(target).to_le_bytes());
    }

    #[must_use]
    pub(in crate::native_world) fn castle_placement_blocker(&self) -> CastlePlacementBlocker {
        CastlePlacementBlocker {
            source_entity_index: self.index,
            position: self.position,
            // Exported axis_4d pitch/roll retain original record offsets
            // 0x58/0x5a. They are distinct from the orientation fields.
            half_x: i16::from_le_bytes([self.record[88], self.record[89]]),
            half_y: i16::from_le_bytes([self.record[90], self.record[91]]),
        }
    }

    pub(in crate::native_world) fn ambient_entity(&self) -> Option<Level1AmbientEntity> {
        if !self.active
            || self.class != 10
            || !matches!(
                (self.model, self.action),
                (0, 0) | (1, 1) | (14, 14) | (60, 65)
            )
        {
            return None;
        }
        let read_u16 = |offset| u16::from_le_bytes([self.record[offset], self.record[offset + 1]]);
        let read_i16 = |offset| i16::from_le_bytes([self.record[offset], self.record[offset + 1]]);
        let read_u32 = |offset| {
            u32::from_le_bytes([
                self.record[offset],
                self.record[offset + 1],
                self.record[offset + 2],
                self.record[offset + 3],
            ])
        };
        Some(Level1AmbientEntity {
            source_entity_index: self.index,
            parent_entity_index: 0,
            source_id: self.source_id,
            position: self.position,
            max_life: self.max_life,
            life: self.life,
            control_flags: self.control_flags,
            search_radius: read_u32(20),
            entity_rng: read_u16(24),
            class: self.class,
            model: self.model,
            action: self.action,
            phase: self.phase,
            yaw: self.yaw,
            // Particle `array_0x52` axes, distinct from orientation yaw/pitch.
            pitch: read_i16(88),
            fov: read_i16(92),
            vertical_velocity: read_i16(48),
            actual_speed: self.actual_speed,
            max_speed: read_i16(138),
            render_parameter_index: self.particle_parameter_index.unwrap_or(0),
            animation_frame: self.animation_frame(),
            animation_limit: i8::from_le_bytes([self.record[97]]),
            active: true,
            map_linked: self.control_flags & 4 != 0,
            last_material_effect: None,
            collision_probe_ran: false,
        })
    }
}
