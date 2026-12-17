//! Decode and compare the opening mission’s source load fixtures.

use super::authored_load::{
    Level1LoadFeaturePlan, Level1LoadHouse, plan_level1_load_features_with,
};
use crate::Position;
use crate::house::HouseParameter;
use crate::native_world::{
    TerrainPlanes, apply_level1_load_house_edge_smoothing, apply_level1_load_house_sweep,
    apply_level1_load_path_point, level1_feature_ground_height, level1_load_house_base,
};
use crate::spells::castle::source::CastleBuildFootprint;
use std::collections::BTreeMap;

pub(super) const LEVEL1_FEATURE_TERRAIN_BYTES: usize = 0x70_000;
pub(super) const LEVEL1_FEATURE_ENTITY_RECORD_BYTES: usize = 176;
pub(super) const LEVEL1_FEATURE_ENTITY_COUNT: usize = 1_000;
pub(super) const LEVEL1_FEATURE_START_GLOBAL_RNG: u32 = 0x0000_bfca;
pub(super) const LEVEL1_FEATURE_END_GLOBAL_RNG: u32 = 0xdb82_8483;

#[cfg(test)]
pub(super) const LEVEL1_FEATURE_GLOBAL_RNG_BARRIERS: [u32; 7] = [
    0x1b71_2ae9,
    0x2c34_e568,
    0x3d87_0b47,
    0xaf84_3886,
    0xfa1a_8925,
    0x05f9_9924,
    0xdb82_8483,
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Level1FeatureConstruction {
    selector: u8,
    raw_width: u8,
    raw_height: u8,
    parameter: HouseParameter,
    footprint: CastleBuildFootprint,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Level1FeatureInputs {
    pub authored: Vec<u8>,
    pub pre_terrain: Vec<u8>,
    pub start_terrain_rng: u16,
    pub start_global_rng: u32,
    pub construction: BTreeMap<u8, Level1FeatureConstruction>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Level1FeatureOracle {
    pub post_terrain: Vec<u8>,
    pub end_terrain_rng: u16,
    pub end_global_rng: u32,
    pub entities: Vec<u8>,
    pub allocator: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Level1FeatureGenerated {
    pub post_terrain: Vec<u8>,
    pub end_terrain_rng: u16,
    pub end_global_rng: u32,
    pub entities: Vec<u8>,
    pub allocator: Vec<u8>,
    pub plan: Level1LoadFeaturePlan,
    pub path_tiles: Vec<(u8, u8)>,
}

#[derive(Clone, Debug)]
pub(super) struct Level1FeatureHouseRuntime {
    plan: Level1LoadHouse,
    position: Position,
    footprint: CastleBuildFootprint,
    record: [u8; LEVEL1_FEATURE_ENTITY_RECORD_BYTES],
}

pub(crate) fn decode_level1_feature_inputs(
    authored: Vec<u8>,
    pre_terrain: Vec<u8>,
    feature_start: &[u8],
    construction: &[u8],
) -> Result<Level1FeatureInputs, String> {
    let (start_terrain_rng, start_global_rng) =
        decode_level1_feature_boundary(feature_start, *b"MFS3")?;
    if pre_terrain.len() != LEVEL1_FEATURE_TERRAIN_BYTES {
        return Err(format!(
            "Level 1 pre-feature terrain has {} bytes, expected {LEVEL1_FEATURE_TERRAIN_BYTES}",
            pre_terrain.len()
        ));
    }
    if pre_terrain[0x50_000..].iter().any(|byte| *byte != 0) {
        return Err("Level 1 pre-feature map-head plane is not empty".to_owned());
    }
    if start_global_rng != LEVEL1_FEATURE_START_GLOBAL_RNG {
        return Err(format!(
            "Level 1 feature-start global RNG is {start_global_rng:#010x}, expected {LEVEL1_FEATURE_START_GLOBAL_RNG:#010x}"
        ));
    }
    Ok(Level1FeatureInputs {
        authored,
        pre_terrain,
        start_terrain_rng,
        start_global_rng,
        construction: decode_level1_feature_construction(construction)?,
    })
}

pub(crate) fn decode_level1_feature_oracle(
    post_terrain: Vec<u8>,
    feature_end: &[u8],
    entities: Vec<u8>,
    allocator: Vec<u8>,
) -> Result<Level1FeatureOracle, String> {
    if post_terrain.len() != LEVEL1_FEATURE_TERRAIN_BYTES {
        return Err(format!(
            "Level 1 post-feature terrain has {} bytes, expected {LEVEL1_FEATURE_TERRAIN_BYTES}",
            post_terrain.len()
        ));
    }
    let (end_terrain_rng, end_global_rng) = decode_level1_feature_boundary(feature_end, *b"MFE3")?;
    validate_level1_feature_entities_header(&entities)?;
    validate_level1_feature_allocator_header(&allocator)?;
    Ok(Level1FeatureOracle {
        post_terrain,
        end_terrain_rng,
        end_global_rng,
        entities,
        allocator,
    })
}

pub(super) fn decode_level1_feature_boundary(
    bytes: &[u8],
    magic: [u8; 4],
) -> Result<(u16, u32), String> {
    if bytes.len() != 16
        || bytes[..4] != magic
        || read_feature_u16(bytes, 4)? != 1
        || read_feature_u16(bytes, 6)? != 16
        || read_feature_u16(bytes, 10)? != 0
    {
        return Err(format!(
            "Level 1 {} feature boundary is malformed",
            std::str::from_utf8(&magic).unwrap_or("unknown")
        ));
    }
    Ok((read_feature_u16(bytes, 8)?, read_feature_u32(bytes, 12)?))
}

pub(super) fn decode_level1_feature_construction(
    bytes: &[u8],
) -> Result<BTreeMap<u8, Level1FeatureConstruction>, String> {
    if bytes.len() < 16
        || bytes[..4] != *b"MCI3"
        || read_feature_u16(bytes, 4)? != 1
        || read_feature_u16(bytes, 6)? != 16
        || read_feature_u16(bytes, 10)? != 1
        || read_feature_u32(bytes, 12)? != 0
    {
        return Err("Level 1 feature construction header is malformed".to_owned());
    }
    let count = usize::from(read_feature_u16(bytes, 8)?);
    let mut offset = 16_usize;
    let mut result = BTreeMap::new();
    for _ in 0..count {
        let header_end = offset
            .checked_add(12)
            .filter(|end| *end <= bytes.len())
            .ok_or_else(|| "Level 1 feature construction row is truncated".to_owned())?;
        let selector_word = read_feature_u16(bytes, offset)?;
        let selector = u8::try_from(selector_word)
            .map_err(|_| format!("BLDGPRM selector {selector_word} exceeds u8"))?;
        let parameter = HouseParameter {
            life_mana_scalar: read_feature_u16(bytes, offset + 2)?,
            flags: bytes[offset + 4],
            destruction_successor: bytes[offset + 5],
        };
        let raw_width = bytes[offset + 6];
        let raw_height = bytes[offset + 7];
        let data_bytes = usize::try_from(read_feature_u32(bytes, offset + 8)?)
            .map_err(|_| "Level 1 BUILD extent exceeds usize".to_owned())?;
        offset = header_end;
        let data_end = offset
            .checked_add(data_bytes)
            .filter(|end| *end <= bytes.len())
            .ok_or_else(|| format!("Level 1 BUILD {selector} payload is truncated"))?;
        if raw_width == 0
            || raw_height == 0
            || data_bytes != usize::from(raw_width) * usize::from(raw_height) * 2
        {
            return Err(format!(
                "Level 1 BUILD {selector} raw dimensions do not match its payload"
            ));
        }
        let width = raw_width >> 1;
        let height = raw_height >> 1;
        let effective_bytes = usize::from(width) * usize::from(height) * 2;
        let footprint = CastleBuildFootprint::from_owner_cells(
            selector,
            width,
            height,
            &bytes[offset..offset + effective_bytes],
        )?;
        if result
            .insert(
                selector,
                Level1FeatureConstruction {
                    selector,
                    raw_width,
                    raw_height,
                    parameter,
                    footprint,
                },
            )
            .is_some()
        {
            return Err(format!(
                "Level 1 feature construction repeats selector {selector}"
            ));
        }
        offset = data_end;
    }
    if offset != bytes.len() {
        return Err("Level 1 feature construction has trailing bytes".to_owned());
    }
    let expected = [17_u8, 26, 29, 30, 31, 34, 42, 47, 50, 51, 52, 53];
    if result.keys().copied().ne(expected) {
        return Err("Level 1 feature construction selector set changed".to_owned());
    }
    Ok(result)
}

pub(crate) fn generate_level1_load_features(
    inputs: &Level1FeatureInputs,
) -> Result<Level1FeatureGenerated, String> {
    let mut terrain = decode_level1_feature_terrain(&inputs.pre_terrain)?;
    let mut terrain_rng = inputs.start_terrain_rng;
    let plan = plan_level1_load_features_with(
        &inputs.authored,
        inputs.start_global_rng,
        |building_index| {
            inputs
                .construction
                .get(&building_index)
                .map(|construction| construction.parameter)
        },
    )?;
    if plan.final_global_rng != LEVEL1_FEATURE_END_GLOBAL_RNG {
        return Err(format!(
            "Level 1 feature planner ended global RNG at {:#010x}, expected {LEVEL1_FEATURE_END_GLOBAL_RNG:#010x}",
            plan.final_global_rng
        ));
    }

    let mut path_tiles = Vec::with_capacity(61);
    for segment in &plan.path_segments {
        let mut x = segment.start_tile_x;
        let mut y = segment.start_tile_y;
        for _ in 0..segment.length {
            path_tiles.push((x, y));
            apply_level1_load_path_point(&mut terrain, x, y, &mut terrain_rng);
            x = x.wrapping_add_signed(segment.step_x);
            y = y.wrapping_add_signed(segment.step_y);
        }
    }

    let mut houses = BTreeMap::<u16, Level1FeatureHouseRuntime>::new();
    let special = plan
        .houses
        .iter()
        .find(|house| house.parameter.flags & 0x10 != 0)
        .copied()
        .ok_or_else(|| "Level 1 feature plan lacks its special-pass house".to_owned())?;
    allocate_level1_feature_house(&mut terrain, &mut houses, special, inputs)?;
    for remaining in (0..30_u8).rev() {
        step_level1_feature_house(&mut terrain, &mut terrain_rng, &mut houses, 2, remaining)?;
    }

    let mut ordinary = plan
        .houses
        .iter()
        .filter(|house| house.parameter.flags & 0x10 == 0)
        .copied()
        .collect::<Vec<_>>();
    ordinary.sort_unstable_by_key(|house| house.authored_index);
    for house in ordinary {
        allocate_level1_feature_house(&mut terrain, &mut houses, house, inputs)?;
    }
    for remaining in (0..30_u8).rev() {
        for source_slot in 1..=47_u16 {
            if source_slot != 2 {
                step_level1_feature_house(
                    &mut terrain,
                    &mut terrain_rng,
                    &mut houses,
                    source_slot,
                    remaining,
                )?;
            }
        }
    }
    Ok(Level1FeatureGenerated {
        post_terrain: encode_level1_feature_terrain(&terrain),
        end_terrain_rng: terrain_rng,
        end_global_rng: plan.final_global_rng,
        entities: encode_level1_feature_entities(&houses),
        allocator: encode_level1_feature_allocator(&plan)?,
        plan,
        path_tiles,
    })
}

pub(super) fn allocate_level1_feature_house(
    terrain: &mut TerrainPlanes,
    houses: &mut BTreeMap<u16, Level1FeatureHouseRuntime>,
    plan: Level1LoadHouse,
    inputs: &Level1FeatureInputs,
) -> Result<(), String> {
    let construction = inputs
        .construction
        .get(&plan.building_index)
        .ok_or_else(|| format!("missing Level 1 BUILD {}", plan.building_index))?;
    if construction.selector != plan.building_index {
        return Err(format!(
            "Level 1 BUILD key/selector mismatch for {}",
            plan.building_index
        ));
    }
    let (center_x, center_y, initial_z) =
        level1_load_house_base(terrain, plan.tile_x, plan.tile_y, &construction.footprint);
    let position = Position {
        x: u16::from(center_x) << 8,
        y: u16::from(center_y) << 8,
        z: initial_z,
    };
    let record = level1_feature_house_record(plan, position, construction)?;
    let mut runtime = Level1FeatureHouseRuntime {
        plan,
        position,
        footprint: construction.footprint.clone(),
        record,
    };
    insert_level1_feature_map_link(terrain, houses, &mut runtime)?;
    if houses.insert(plan.source_slot, runtime).is_some() {
        return Err(format!(
            "Level 1 feature slot {} allocated twice",
            plan.source_slot
        ));
    }
    Ok(())
}

pub(super) fn insert_level1_feature_map_link(
    terrain: &mut TerrainPlanes,
    houses: &mut BTreeMap<u16, Level1FeatureHouseRuntime>,
    house: &mut Level1FeatureHouseRuntime,
) -> Result<(), String> {
    let map_index = usize::from(house.position.x.to_be_bytes()[0])
        + usize::from(house.position.y.to_be_bytes()[0]) * 256;
    let old = terrain.entity_indices[map_index].cast_unsigned();
    write_feature_u16(&mut house.record, 26, old);
    if old != 0 {
        let older = houses
            .get_mut(&old)
            .ok_or_else(|| format!("Level 1 map head {old} is not an allocated house"))?;
        write_feature_u16(&mut older.record, 28, house.plan.source_slot);
    }
    terrain.entity_indices[map_index] = house.plan.source_slot.cast_signed();
    Ok(())
}

pub(super) fn step_level1_feature_house(
    terrain: &mut TerrainPlanes,
    terrain_rng: &mut u16,
    houses: &mut BTreeMap<u16, Level1FeatureHouseRuntime>,
    source_slot: u16,
    remaining: u8,
) -> Result<(), String> {
    let house = houses
        .get(&source_slot)
        .ok_or_else(|| format!("missing Level 1 feature house slot {source_slot}"))?;
    let position = house.position;
    let footprint = house.footprint.clone();
    apply_level1_load_house_sweep(terrain, terrain_rng, position, &footprint, remaining);
    if remaining == 0 {
        apply_level1_load_house_edge_smoothing(terrain, position, &footprint);
        let final_z = level1_feature_ground_height(terrain, position.x, position.y);
        let house = houses
            .get_mut(&source_slot)
            .ok_or_else(|| format!("missing Level 1 feature house slot {source_slot}"))?;
        house.position.z = final_z;
        write_feature_i16(&mut house.record, 84, final_z);
    }
    Ok(())
}

pub(super) fn level1_feature_house_record(
    plan: Level1LoadHouse,
    position: Position,
    construction: &Level1FeatureConstruction,
) -> Result<[u8; LEVEL1_FEATURE_ENTITY_RECORD_BYTES], String> {
    let mut record = [0_u8; LEVEL1_FEATURE_ENTITY_RECORD_BYTES];
    write_feature_u16(&mut record, 0, plan.source_slot);
    record[2] = 1;
    write_feature_i32(&mut record, 8, 30);
    write_feature_i32(
        &mut record,
        12,
        i32::from(construction.parameter.life_mana_scalar) * 1_000,
    );
    write_feature_u32(&mut record, 16, 0x0000_000d);
    write_feature_i32(&mut record, 20, 2);
    write_feature_u16(&mut record, 24, plan.entity_rng);
    write_feature_u16(&mut record, 30, plan.source_slot);
    write_feature_u16(&mut record, 46, construction.parameter.life_mana_scalar);
    record[60] = 0x21 | (u8::from(construction.parameter.flags & 8 == 0) * 2);
    record[61] = (-6_i8).cast_unsigned();
    record[65] = construction.parameter.destruction_successor;
    record[66] = plan.isolated_phase;
    record[67] = 10;
    record[68] = 45;
    record[69] = 0;
    record[70] = u8::MAX;
    record[71] = 10;
    record[73] = 52;
    record[74] = construction.selector;
    write_feature_i16(&mut record, 80, position.x.cast_signed());
    write_feature_i16(&mut record, 82, position.y.cast_signed());
    write_feature_i16(&mut record, 84, position.z);
    write_feature_i16(
        &mut record,
        88,
        ((i16::from(construction.footprint.width) << 8) + 1_280) >> 1,
    );
    write_feature_i16(
        &mut record,
        90,
        ((i16::from(construction.footprint.height) << 8) + 1_280) >> 1,
    );
    write_feature_i16(&mut record, 92, 256);
    write_feature_i16(&mut record, 94, 177);
    record[97] = 1;
    write_feature_i16(&mut record, 134, 16);
    let raw_area = u16::from(construction.raw_width) * u16::from(construction.raw_height);
    write_feature_i16(
        &mut record,
        136,
        i16::try_from(raw_area >> 4)
            .map_err(|_| "Level 1 BUILD minimum speed exceeds i16".to_owned())?,
    );
    if construction.parameter.flags & 8 == 0 {
        write_feature_i32(
            &mut record,
            148,
            (i32::from(construction.parameter.life_mana_scalar) * 1_000) >> 7,
        );
    }
    write_feature_i16(&mut record, 162, position.z);
    write_feature_u32(&mut record, 164, 60);
    record[168] = 2;
    write_feature_u32(&mut record, 172, 1);
    Ok(record)
}

pub(super) fn decode_level1_feature_terrain(bytes: &[u8]) -> Result<TerrainPlanes, String> {
    if bytes.len() != LEVEL1_FEATURE_TERRAIN_BYTES {
        return Err("Level 1 feature terrain extent changed".to_owned());
    }
    let byte_plane = |offset: usize| bytes[offset..offset + 0x10_000].to_vec().into_boxed_slice();
    let mut entity_indices = Vec::with_capacity(0x10_000);
    for pair in bytes[0x50_000..].chunks_exact(2) {
        entity_indices.push(i16::from_le_bytes([pair[0], pair[1]]));
    }
    Ok(TerrainPlanes {
        terrain_types: byte_plane(0),
        ground_heights: byte_plane(0x10_000),
        shading: byte_plane(0x20_000),
        angles: byte_plane(0x30_000),
        secondary_heights: byte_plane(0x40_000),
        entity_indices: entity_indices.into_boxed_slice(),
    })
}

pub(super) fn encode_level1_feature_terrain(terrain: &TerrainPlanes) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(LEVEL1_FEATURE_TERRAIN_BYTES);
    bytes.extend_from_slice(&terrain.terrain_types);
    bytes.extend_from_slice(&terrain.ground_heights);
    bytes.extend_from_slice(&terrain.shading);
    bytes.extend_from_slice(&terrain.angles);
    bytes.extend_from_slice(&terrain.secondary_heights);
    for index in &terrain.entity_indices {
        bytes.extend_from_slice(&index.to_le_bytes());
    }
    bytes
}

pub(super) fn encode_level1_feature_entities(
    houses: &BTreeMap<u16, Level1FeatureHouseRuntime>,
) -> Vec<u8> {
    let mut bytes =
        Vec::with_capacity(12 + LEVEL1_FEATURE_ENTITY_COUNT * LEVEL1_FEATURE_ENTITY_RECORD_BYTES);
    bytes.extend_from_slice(b"MCE3");
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(
        &u16::try_from(LEVEL1_FEATURE_ENTITY_RECORD_BYTES)
            .expect("Level 1 entity record extent fits u16")
            .to_le_bytes(),
    );
    bytes.extend_from_slice(
        &u32::try_from(LEVEL1_FEATURE_ENTITY_COUNT)
            .expect("Level 1 entity count fits u32")
            .to_le_bytes(),
    );
    for source_slot in
        0..u16::try_from(LEVEL1_FEATURE_ENTITY_COUNT).expect("Level 1 entity count fits u16")
    {
        if let Some(house) = houses.get(&source_slot) {
            bytes.extend_from_slice(&house.record);
        } else {
            let mut record = [0_u8; LEVEL1_FEATURE_ENTITY_RECORD_BYTES];
            write_feature_u16(&mut record, 0, source_slot);
            bytes.extend_from_slice(&record);
        }
    }
    bytes
}

pub(super) fn encode_level1_feature_allocator(
    plan: &Level1LoadFeaturePlan,
) -> Result<Vec<u8>, String> {
    let mut trace = vec![
        (1_u8, 1_u8, 1_u16, 62_u16),
        (1, 1, 2, 63),
        (2, 1, 1, 62),
        (2, 1, 2, 63),
    ];
    let mut special = plan
        .houses
        .iter()
        .filter(|house| house.parameter.flags & 0x10 != 0)
        .copied()
        .collect::<Vec<_>>();
    let mut ordinary = plan
        .houses
        .iter()
        .filter(|house| house.parameter.flags & 0x10 == 0)
        .copied()
        .collect::<Vec<_>>();
    special.sort_unstable_by_key(|house| house.authored_index);
    ordinary.sort_unstable_by_key(|house| house.authored_index);
    trace.extend(
        special
            .into_iter()
            .map(|house| (1, 2, house.source_slot, house.authored_index)),
    );
    trace.extend(
        ordinary
            .into_iter()
            .map(|house| (1, 3, house.source_slot, house.authored_index)),
    );
    if trace.len() != 51 {
        return Err(format!(
            "Level 1 allocator trace has {} rows, expected 51",
            trace.len()
        ));
    }

    let mut bytes = Vec::with_capacity(32 + 4_000 + trace.len() * 8);
    bytes.extend_from_slice(b"MCA3");
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&32_u16.to_le_bytes());
    bytes.extend_from_slice(&951_i32.to_le_bytes());
    bytes.extend_from_slice(&(-1_i32).to_le_bytes());
    bytes.extend_from_slice(&952_u32.to_le_bytes());
    bytes.extend_from_slice(&0_u32.to_le_bytes());
    bytes.extend_from_slice(
        &u32::try_from(trace.len())
            .expect("Level 1 allocator trace extent fits u32")
            .to_le_bytes(),
    );
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&8_u16.to_le_bytes());
    for index in 0..1_000_u16 {
        let relation = if index <= 951 { 999 - index } else { 0 };
        bytes.extend_from_slice(&relation.to_le_bytes());
    }
    bytes.resize(bytes.len() + 2_000, 0);
    for (operation, role, source_slot, authored_index) in trace {
        bytes.push(operation);
        bytes.push(role);
        bytes.extend_from_slice(&source_slot.to_le_bytes());
        bytes.extend_from_slice(&authored_index.to_le_bytes());
        bytes.extend_from_slice(&0_u16.to_le_bytes());
    }
    Ok(bytes)
}

pub(crate) fn compare_level1_feature_generation(
    generated: &Level1FeatureGenerated,
    oracle: &Level1FeatureOracle,
) -> Result<(), String> {
    if generated.end_terrain_rng != oracle.end_terrain_rng {
        return Err(format!(
            "feature-end terrain RNG mismatch: generated {}, oracle {}",
            generated.end_terrain_rng, oracle.end_terrain_rng
        ));
    }
    if generated.end_global_rng != oracle.end_global_rng {
        return Err(format!(
            "feature-end global RNG mismatch: generated {:#010x}, oracle {:#010x}",
            generated.end_global_rng, oracle.end_global_rng
        ));
    }
    compare_level1_feature_bytes(&generated.post_terrain, &oracle.post_terrain, |offset| {
        let (plane, local) = match offset {
            0x00_000..=0x0f_fff => ("terrain-type", offset),
            0x10_000..=0x1f_fff => ("height", offset - 0x10_000),
            0x20_000..=0x2f_fff => ("shade", offset - 0x20_000),
            0x30_000..=0x3f_fff => ("angle", offset - 0x30_000),
            0x40_000..=0x4f_fff => ("secondary", offset - 0x40_000),
            _ => ("map-head", (offset - 0x50_000) / 2),
        };
        format!("{plane} tile ({},{})", local & 0xff, (local >> 8) & 0xff)
    })?;
    compare_level1_feature_bytes(&generated.entities, &oracle.entities, |offset| {
        if offset < 12 {
            format!("entity header byte {offset}")
        } else {
            let local = offset - 12;
            let field = match local % LEVEL1_FEATURE_ENTITY_RECORD_BYTES {
                66 => "phase",
                67 => "class",
                68 => "model",
                69 => "xtype",
                73 => "action",
                74 => "building-selector",
                _ => "byte",
            };
            format!(
                "entity slot {} {field} {}",
                local / LEVEL1_FEATURE_ENTITY_RECORD_BYTES,
                local % LEVEL1_FEATURE_ENTITY_RECORD_BYTES
            )
        }
    })?;
    compare_level1_feature_bytes(&generated.allocator, &oracle.allocator, |offset| {
        format!("allocator byte {offset}")
    })
}

pub(super) fn compare_level1_feature_bytes(
    generated: &[u8],
    oracle: &[u8],
    context: impl Fn(usize) -> String,
) -> Result<(), String> {
    if generated.len() != oracle.len() {
        return Err(format!(
            "{} extent mismatch: generated {}, oracle {}",
            context(generated.len().min(oracle.len())),
            generated.len(),
            oracle.len()
        ));
    }
    if let Some(offset) = generated
        .iter()
        .zip(oracle)
        .position(|(generated, oracle)| generated != oracle)
    {
        return Err(format!(
            "{} mismatch: generated {}, oracle {}",
            context(offset),
            generated[offset],
            oracle[offset]
        ));
    }
    Ok(())
}

pub(super) fn validate_level1_feature_entities_header(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() != 12 + LEVEL1_FEATURE_ENTITY_COUNT * LEVEL1_FEATURE_ENTITY_RECORD_BYTES
        || bytes[..4] != *b"MCE3"
        || read_feature_u16(bytes, 4)? != 1
        || usize::from(read_feature_u16(bytes, 6)?) != LEVEL1_FEATURE_ENTITY_RECORD_BYTES
        || usize::try_from(read_feature_u32(bytes, 8)?).ok() != Some(LEVEL1_FEATURE_ENTITY_COUNT)
    {
        return Err("Level 1 feature entity oracle header is malformed".to_owned());
    }
    Ok(())
}

pub(super) fn validate_level1_feature_allocator_header(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 4_032
        || bytes[..4] != *b"MCA3"
        || read_feature_u16(bytes, 4)? != 1
        || read_feature_u16(bytes, 6)? != 32
    {
        return Err("Level 1 feature allocator oracle header is malformed".to_owned());
    }
    Ok(())
}

pub(super) fn read_feature_u16(bytes: &[u8], offset: usize) -> Result<u16, String> {
    bytes
        .get(offset..offset + 2)
        .and_then(|bytes| bytes.try_into().ok())
        .map(u16::from_le_bytes)
        .ok_or_else(|| format!("Level 1 feature u16 at {offset} is truncated"))
}

pub(super) fn read_feature_u32(bytes: &[u8], offset: usize) -> Result<u32, String> {
    bytes
        .get(offset..offset + 4)
        .and_then(|bytes| bytes.try_into().ok())
        .map(u32::from_le_bytes)
        .ok_or_else(|| format!("Level 1 feature u32 at {offset} is truncated"))
}

pub(super) fn write_feature_u16(bytes: &mut [u8], offset: usize, value: u16) {
    bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

pub(super) fn write_feature_i16(bytes: &mut [u8], offset: usize, value: i16) {
    bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

pub(super) fn write_feature_u32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

pub(super) fn write_feature_i32(bytes: &mut [u8], offset: usize, value: i32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}
