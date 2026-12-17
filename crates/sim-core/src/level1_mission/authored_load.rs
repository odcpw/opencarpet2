//! Level 1 load-time path and house construction.

use super::low_u16;
use crate::house::HouseParameter;
use crate::mission_content::authored_feature::{AuthoredFeature, parse_authored_features};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Level1LoadPathSegment {
    pub source_slot: u16,
    pub start_tile_x: u8,
    pub start_tile_y: u8,
    pub length: u16,
    pub step_x: i8,
    pub step_y: i8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Level1LoadHouse {
    pub authored_index: u16,
    pub source_slot: u16,
    pub building_index: u8,
    pub parameter_2: u16,
    pub tile_x: u8,
    pub tile_y: u8,
    pub isolated_phase: u8,
    pub frame_zero_phase: u8,
    pub entity_rng: u16,
    pub parameter: HouseParameter,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Level1LoadFeaturePlan {
    pub path_segments: [Level1LoadPathSegment; 2],
    pub houses: Vec<Level1LoadHouse>,
    pub final_global_rng: u32,
}

pub(crate) fn plan_level1_load_features(
    authored_bytes: &[u8],
    global_rng: u32,
) -> Result<Level1LoadFeaturePlan, String> {
    plan_level1_load_features_with(authored_bytes, global_rng, |building_index| {
        HouseParameter::level_one(building_index)
    })
}

pub(super) fn plan_level1_load_features_with(
    authored_bytes: &[u8],
    mut global_rng: u32,
    parameter_for: impl Fn(u8) -> Option<HouseParameter>,
) -> Result<Level1LoadFeaturePlan, String> {
    let features = parse_authored_features(authored_bytes)?;
    let mut stage_tags = features
        .iter()
        .map(|feature| {
            feature.activation_group == -1
                && feature.kind == 10
                && matches!(feature.subtype, 28 | 29 | 31 | 50 | 80)
        })
        .collect::<Vec<_>>();

    // Barrier one follows the subtype-82 scan.
    global_rng = next_load_global_rng(global_rng);

    let path_segments = plan_level1_load_path(&features, &mut stage_tags)?;

    // Barriers two through five execute/reclaim the temporary path rows and
    // advance to the RNG state used by the bit-0x10 house scan.
    for _ in 0..4 {
        global_rng = next_load_global_rng(global_rng);
    }

    let authored_houses = features
        .iter()
        .filter(|feature| {
            feature.activation_group == -1 && feature.kind == 10 && feature.subtype == 45
        })
        .copied()
        .collect::<Vec<_>>();
    if authored_houses.len() != 47 {
        return Err(format!(
            "Level 1 load-time house census changed: {}",
            authored_houses.len()
        ));
    }
    let mut free_slots = (1_u16..1_000).rev().collect::<Vec<_>>();
    assert_eq!(free_slots.pop(), Some(1));
    assert_eq!(free_slots.pop(), Some(2));
    free_slots.push(1);
    free_slots.push(2);
    let mut houses = Vec::with_capacity(47);
    append_load_houses(
        &authored_houses,
        true,
        global_rng,
        &mut free_slots,
        &mut houses,
        &parameter_for,
    )?;

    // Barrier six completes the special house and advances the RNG before
    // ordinary houses allocate from the reclaimed temporary slots.
    global_rng = next_load_global_rng(global_rng);
    append_load_houses(
        &authored_houses,
        false,
        global_rng,
        &mut free_slots,
        &mut houses,
        &parameter_for,
    )?;
    global_rng = next_load_global_rng(global_rng);
    houses.sort_unstable_by_key(|house| house.source_slot);
    if houses.iter().map(|house| house.source_slot).ne(1..=47) {
        return Err("Level 1 load-time house slots are not exactly 1..=47".to_owned());
    }
    Ok(Level1LoadFeaturePlan {
        path_segments,
        houses,
        final_global_rng: global_rng,
    })
}

fn plan_level1_load_path(
    features: &[AuthoredFeature],
    stage_tags: &mut [bool],
) -> Result<[Level1LoadPathSegment; 2], String> {
    let head = features
        .iter()
        .find(|feature| {
            feature.activation_group == -1
                && feature.kind == 10
                && feature.subtype == 29
                && stage_tags[usize::from(feature.index)]
        })
        .copied()
        .ok_or_else(|| "Level 1 load-time subtype-29 path head is absent".to_owned())?;
    let mut head_index = head.index;
    while features[usize::from(head_index)].parameter_1 != 0 {
        head_index = features[usize::from(head_index)].parameter_1;
        if usize::from(head_index) >= features.len() {
            return Err("Level 1 subtype-29 predecessor escapes authored rows".to_owned());
        }
    }
    let first = features[usize::from(head_index)];
    let second_index = first.parameter_2;
    if second_index == 0 || usize::from(second_index) >= features.len() {
        return Err("Level 1 subtype-29 path has no linked endpoint".to_owned());
    }
    let second = features[usize::from(second_index)];
    if second.parameter_1 != first.index
        || second.parameter_2 != 0
        || first.index != 62
        || second.index != 63
    {
        return Err(format!(
            "Level 1 subtype-29 linkage changed: {} -> {} -> {}",
            first.index, second.index, second.parameter_2
        ));
    }
    stage_tags[usize::from(first.index)] = false;
    stage_tags[usize::from(second.index)] = false;
    let first_x = u8::try_from(first.tile_x)
        .map_err(|_| "Level 1 subtype-29 head X exceeds one map byte".to_owned())?;
    let first_y = u8::try_from(first.tile_y)
        .map_err(|_| "Level 1 subtype-29 head Y exceeds one map byte".to_owned())?;
    let second_x = u8::try_from(second.tile_x)
        .map_err(|_| "Level 1 subtype-29 tail X exceeds one map byte".to_owned())?;
    let second_y = u8::try_from(second.tile_y)
        .map_err(|_| "Level 1 subtype-29 tail Y exceeds one map byte".to_owned())?;
    let (delta_x, step_x) = shortest_load_axis(first_x, second_x);
    let (delta_y, step_y) = shortest_load_axis(first_y, second_y);
    let diagonal = delta_x.min(delta_y);
    let tail = delta_x.abs_diff(delta_y);
    let elbow_x = advance_load_axis(first_x, step_x, diagonal);
    let elbow_y = advance_load_axis(first_y, step_y, diagonal);
    Ok([
        Level1LoadPathSegment {
            source_slot: 1,
            start_tile_x: first_x,
            start_tile_y: first_y,
            length: diagonal,
            step_x,
            step_y,
        },
        Level1LoadPathSegment {
            source_slot: 2,
            start_tile_x: elbow_x,
            start_tile_y: elbow_y,
            length: tail,
            step_x: if delta_x > delta_y { step_x } else { 0 },
            step_y: if delta_y > delta_x { step_y } else { 0 },
        },
    ])
}

fn append_load_houses(
    authored_houses: &[AuthoredFeature],
    special_pass: bool,
    global_rng: u32,
    free_slots: &mut Vec<u16>,
    houses: &mut Vec<Level1LoadHouse>,
    parameter_for: &impl Fn(u8) -> Option<HouseParameter>,
) -> Result<(), String> {
    for feature in authored_houses {
        let building_index = u8::try_from(feature.parameter_1)
            .map_err(|_| format!("house {} BLDGPRM index exceeds u8", feature.index))?;
        let parameter = parameter_for(building_index).ok_or_else(|| {
            format!(
                "house {} uses unqualified BLDGPRM row {building_index}",
                feature.index
            )
        })?;
        if (parameter.flags & 0x10 != 0) != special_pass {
            continue;
        }
        let source_slot = free_slots
            .pop()
            .ok_or_else(|| "Level 1 load-time house allocation exhausted".to_owned())?;
        let isolated_phase = if source_slot == 2 {
            64
        } else {
            u8::try_from(source_slot + 31)
                .map_err(|_| "Level 1 load-time house phase exceeds u8".to_owned())?
        };
        let frame_zero_phase = isolated_phase
            .checked_add(1)
            .ok_or_else(|| "Level 1 frame-zero house phase exceeds u8".to_owned())?;
        let tile_x = u8::try_from(feature.tile_x)
            .map_err(|_| format!("house {} X exceeds one map byte", feature.index))?;
        let tile_y = u8::try_from(feature.tile_y)
            .map_err(|_| format!("house {} Y exceeds one map byte", feature.index))?;
        houses.push(Level1LoadHouse {
            authored_index: feature.index,
            source_slot,
            building_index,
            parameter_2: feature.parameter_2,
            tile_x,
            tile_y,
            isolated_phase,
            frame_zero_phase,
            entity_rng: low_u16(global_rng).wrapping_add(source_slot),
            parameter,
        });
    }
    Ok(())
}

pub(super) use crate::campaign::source_rng::next_rng32 as next_load_global_rng;

fn shortest_load_axis(start: u8, end: u8) -> (u16, i8) {
    let forward = end.wrapping_sub(start);
    let backward = start.wrapping_sub(end);
    if forward <= backward {
        (u16::from(forward), 1)
    } else {
        (u16::from(backward), -1)
    }
}

const fn advance_load_axis(start: u8, step: i8, distance: u16) -> u8 {
    let distance_low = distance.to_le_bytes()[0];
    if step < 0 {
        start.wrapping_sub(distance_low)
    } else {
        start.wrapping_add(distance_low)
    }
}
