//! Source-qualified Castle BUILD layouts for campaign construction.

use std::{collections::BTreeMap, path::Path};

use super::{
    CastleBuildFootprint, NativeWorldError, Result,
    LEVEL2_QUALIFIED_BUILD_DAT_BYTES, LEVEL2_QUALIFIED_BUILD_DAT_SHA256,
    LEVEL2_QUALIFIED_BUILD_TAB_BYTES, LEVEL2_QUALIFIED_BUILD_TAB_SHA256,
    read_owner_cache_output, read_u8, read_u32, sha256_hex,
    world_types::castle_removal_dimensions,
};

/// Load the globally source-qualified Castle BUILD bank from a local owner
/// gameplay cache. Only the two exact source files are accepted; no owner
/// bytes are embedded in the executable.
pub(crate) fn load_qualified_castle_stage_footprints(
    root: &Path,
) -> Result<BTreeMap<u8, CastleBuildFootprint>> {
    let tab = read_owner_cache_output(root, "gameplay/DATA_BUILD0-0.TAB.bin")?;
    let dat = read_owner_cache_output(root, "gameplay/DATA_BUILD0-0.DAT.bin")?;
    if tab.len() as u64 != LEVEL2_QUALIFIED_BUILD_TAB_BYTES
        || sha256_hex(&tab) != LEVEL2_QUALIFIED_BUILD_TAB_SHA256
        || dat.len() as u64 != LEVEL2_QUALIFIED_BUILD_DAT_BYTES
        || sha256_hex(&dat) != LEVEL2_QUALIFIED_BUILD_DAT_SHA256
    {
        return Err(NativeWorldError::new("Castle BUILD owner content identity mismatch"));
    }
    parse_castle_stage_footprints(&tab, &dat)
}

pub(super) fn parse_castle_stage_footprints(tab: &[u8], dat: &[u8])
    -> Result<BTreeMap<u8, CastleBuildFootprint>>
{
    let mut footprints = BTreeMap::new();
    let mut previous_end = None;
    for stage in 1_u8..=7 {
        let record_offset = usize::from(stage) * 6;
        let data_offset = usize::try_from(read_u32(
            tab,
            record_offset,
            "Level 2 Castle BUILD TAB offset",
        )?)
        .map_err(|_| NativeWorldError::new("Level 2 Castle BUILD TAB offset exceeds usize"))?;
        let width = read_u8(tab, record_offset + 4, "Level 2 Castle BUILD TAB width")?;
        let height = read_u8(tab, record_offset + 5, "Level 2 Castle BUILD TAB height")?;
        let expected_dimensions = castle_removal_dimensions(stage);
        if (width, height) != expected_dimensions {
            return Err(NativeWorldError::new(format!(
                "Level 2 Castle BUILD stage {stage} dimensions changed: {width}x{height}"
            )));
        }
        if previous_end.is_some_and(|end| data_offset != end) {
            return Err(NativeWorldError::new(format!(
                "Level 2 Castle BUILD stage {stage} is not contiguous in DATA_BUILD0-0.DAT"
            )));
        }
        let payload_bytes = usize::from(width)
            .checked_mul(usize::from(height))
            .and_then(|cells| cells.checked_mul(2))
            .ok_or_else(|| NativeWorldError::new("Level 2 Castle BUILD payload size overflow"))?;
        let data_end = data_offset
            .checked_add(payload_bytes)
            .filter(|end| *end <= dat.len())
            .ok_or_else(|| {
                NativeWorldError::new(format!(
                    "Level 2 Castle BUILD stage {stage} escapes DATA_BUILD0-0.DAT"
                ))
            })?;
        let footprint = CastleBuildFootprint::from_owner_cells(
            stage,
            width,
            height,
            &dat[data_offset..data_end],
        )
        .map_err(NativeWorldError::new)?;
        footprints.insert(stage, footprint);
        previous_end = Some(data_end);
    }
    Ok(footprints)
}
