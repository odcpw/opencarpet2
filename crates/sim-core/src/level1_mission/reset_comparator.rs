//! Reconstruct the opening reset and compare it against the owner fixtures.

use super::authored_load::plan_level1_load_features;
#[cfg(test)]
use super::feature_oracle::Level1FeatureGenerated;
use super::feature_oracle::{
    compare_level1_feature_bytes, compare_level1_feature_generation, decode_level1_feature_inputs,
    decode_level1_feature_oracle, generate_level1_load_features,
};
use crate::campaign::source_record::SourceSlot;
use crate::mission_content::authored_feature::parse_authored_features;
use std::collections::{BTreeMap, BTreeSet};

pub const LEVEL1_FRAME_ZERO_ACTIVE_ENTITY_COUNT: usize = 177;

/// remc2 frame-zero `rand_0x14` values for the complete active Level 1 arena,
/// indexed by source slot 1..=177. These are pinned independently of the
/// exported record parser so offset regressions cannot make the reset
/// comparator agree with itself.
pub(super) const LEVEL1_FRAME_ZERO_ENTITY_RNG: [u16; LEVEL1_FRAME_ZERO_ACTIVE_ENTITY_COUNT] = [
    39205, 35111, 39207, 39208, 39209, 39210, 39211, 39212, 39213, 39214, 39215, 39216, 39217,
    39218, 39219, 39220, 39221, 39222, 39223, 39224, 39225, 39226, 39227, 39228, 39229, 39230,
    39231, 39232, 39233, 39234, 39235, 39236, 39237, 39238, 39239, 39240, 39241, 39242, 39243,
    39244, 39245, 39246, 39247, 39248, 39249, 39250, 39251, 33971, 33972, 4306, 10931, 3733, 48086,
    26903, 5720, 50073, 28890, 7707, 52060, 30877, 9694, 54047, 32864, 11681, 56034, 34851, 51395,
    58021, 36838, 15655, 60008, 38825, 17642, 61995, 40812, 19629, 63982, 42799, 13553, 34003,
    32307, 41684, 51061, 60438, 4279, 13656, 23033, 32410, 41787, 51164, 60541, 4382, 13759, 23136,
    10368, 41890, 51267, 60644, 4485, 13862, 23239, 32616, 41993, 51370, 60747, 4588, 13965, 23342,
    32719, 42096, 64656, 34035, 2447, 43184, 18385, 59122, 34323, 9524, 50261, 25462, 663, 6358,
    63253, 57338, 32539, 7740, 48477, 46906, 1917, 34053, 34054, 34055, 34056, 34057, 34058, 34059,
    34060, 34061, 34062, 34063, 34064, 34065, 34066, 34067, 34068, 34069, 34070, 34071, 34072,
    34073, 34074, 34075, 34076, 34077, 12379, 50651, 17083, 49915, 58011, 48539, 61435, 38331,
    19163, 28540, 24348, 47294, 56671, 26335, 5152, 19266, 28643, 7139, 51492, 56774, 615, 53479,
    19369,
];

pub const LEVEL1_RESET_COMPARATOR_SCHEMA: &str = "mc2-level1-reset-from-authored/v1";
pub const LEVEL1_FEATURE_COMPARATOR_SCHEMA: &str = "mc2-level1-load-features/v1";
pub const LEVEL1_RESET_COMPARATOR_FIELD_COVERAGE: [&str; 8] = [
    "index",
    "active",
    "class",
    "model",
    "action",
    "phase",
    "entity_rng",
    "control_flags",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Level1ResetFieldLayout {
    pub name: &'static str,
    pub byte_offset: u8,
    pub byte_width: u8,
    pub encoding: &'static str,
}

pub const LEVEL1_RESET_COMPARATOR_FIELD_LAYOUT: [Level1ResetFieldLayout; 8] = [
    Level1ResetFieldLayout {
        name: "index",
        byte_offset: 0,
        byte_width: 2,
        encoding: "u16_le",
    },
    Level1ResetFieldLayout {
        name: "active",
        byte_offset: 2,
        byte_width: 1,
        encoding: "bool_u8",
    },
    Level1ResetFieldLayout {
        name: "class",
        byte_offset: 3,
        byte_width: 1,
        encoding: "u8",
    },
    Level1ResetFieldLayout {
        name: "model",
        byte_offset: 4,
        byte_width: 1,
        encoding: "u8",
    },
    Level1ResetFieldLayout {
        name: "action",
        byte_offset: 5,
        byte_width: 1,
        encoding: "u8",
    },
    Level1ResetFieldLayout {
        name: "phase",
        byte_offset: 6,
        byte_width: 1,
        encoding: "u8",
    },
    Level1ResetFieldLayout {
        name: "entity_rng",
        byte_offset: 7,
        byte_width: 2,
        encoding: "u16_le",
    },
    Level1ResetFieldLayout {
        name: "control_flags",
        byte_offset: 9,
        byte_width: 4,
        encoding: "u32_le",
    },
];

pub(super) const LEVEL1_RESET_FAMILY_CENSUS: [((u8, u8, u8), usize); 14] = [
    ((2, 2, 6), 3),
    ((3, 0, 0), 1),
    ((5, 1, 15), 33),
    ((5, 13, 111), 28),
    ((10, 0, 0), 14),
    ((10, 1, 1), 8),
    ((10, 14, 14), 9),
    ((10, 45, 52), 47),
    ((10, 60, 65), 9),
    ((11, 0, 0), 21),
    ((11, 1, 1), 1),
    ((11, 4, 4), 1),
    ((15, 0, 0), 1),
    ((15, 1, 3), 1),
];

/// The eight constructor draws made by the group-zero fire rows during the
/// reset turn. These counts are pinned preserved-checkpoint constants; they
/// are deliberately not inferred from `entities.bin` by the comparator.
pub(super) const LEVEL1_RESET_FIRE_CHILD_COUNTS: [(u16, u8); 8] = [
    (121, 2),
    (122, 3),
    (123, 1),
    (124, 1),
    (125, 1),
    (126, 1),
    (127, 3),
    (128, 2),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Level1ResetDivergenceKind {
    MissingEntity,
    ExtraEntity,
    DuplicateEntity,
    ReorderedEntity,
    InactiveEntity,
    FamilyCensusMismatch,
    FieldMismatch,
    KnownResetImplementationGap,
    KnownMatrixImplementationGap,
}

impl Level1ResetDivergenceKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MissingEntity => "missing_entity",
            Self::ExtraEntity => "extra_entity",
            Self::DuplicateEntity => "duplicate_entity",
            Self::ReorderedEntity => "reordered_entity",
            Self::InactiveEntity => "inactive_entity",
            Self::FamilyCensusMismatch => "family_census_mismatch",
            Self::FieldMismatch => "field_mismatch",
            Self::KnownResetImplementationGap => "known_reset_implementation_gap",
            Self::KnownMatrixImplementationGap => "known_matrix_implementation_gap",
        }
    }

    const fn is_known_gap(self) -> bool {
        matches!(
            self,
            Self::KnownResetImplementationGap | Self::KnownMatrixImplementationGap
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Level1ResetDivergence {
    pub kind: Level1ResetDivergenceKind,
    pub matrix_rows: Vec<String>,
    pub authored_row: Option<u16>,
    pub entity_index: Option<u16>,
    pub field: String,
    pub expected: String,
    pub actual: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Level1ResetFromAuthoredReport {
    pub schema: &'static str,
    pub structural_ok: bool,
    pub implemented_families_equal: bool,
    pub complete: bool,
    pub expected_active_entities: usize,
    pub observed_active_entities: usize,
    pub implemented_entities: usize,
    pub implemented_field_comparisons: usize,
    pub implemented_source_byte_comparisons: usize,
    pub reset_gap_entities: usize,
    pub canonical_matrix_gaps: usize,
    pub expected_family_census: BTreeMap<String, usize>,
    pub observed_family_census: BTreeMap<String, usize>,
    pub field_coverage: Vec<&'static str>,
    pub divergences: Vec<Level1ResetDivergence>,
}

#[derive(Clone, Copy, Debug)]
pub struct Level1FeatureOracleBytes<'a> {
    pub authored: &'a [u8],
    pub pre_terrain: &'a [u8],
    pub feature_start: &'a [u8],
    pub construction: &'a [u8],
    pub post_terrain: &'a [u8],
    pub feature_end: &'a [u8],
    pub entities: &'a [u8],
    pub allocator: &'a [u8],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Level1FeatureGenerationReport {
    pub schema: &'static str,
    pub exact: bool,
    pub path_tiles: usize,
    pub house_entities: usize,
    pub terrain_bytes: usize,
    pub entity_bytes: usize,
    pub allocator_bytes: usize,
    pub start_terrain_rng: u16,
    pub end_terrain_rng: u16,
    pub start_global_rng: u32,
    pub end_global_rng: u32,
    #[cfg(test)]
    pub(super) generated: Level1FeatureGenerated,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Level1ResetFromAuthoredProductionReport {
    pub reset: Level1ResetFromAuthoredReport,
    pub feature_generation: Level1FeatureGenerationReport,
}

impl Level1ResetFromAuthoredProductionReport {
    #[must_use]
    pub const fn usable(&self) -> bool {
        self.reset.usable() && self.feature_generation.exact
    }
}

impl Level1ResetFromAuthoredReport {
    #[must_use]
    pub fn first_mismatch(&self) -> Option<&Level1ResetDivergence> {
        self.divergences
            .iter()
            .find(|divergence| !divergence.kind.is_known_gap())
    }

    #[must_use]
    pub const fn usable(&self) -> bool {
        self.structural_ok && self.implemented_families_equal
    }
}

#[derive(Clone, Copy)]
pub(super) struct ExpectedLevel1ResetEntity {
    authored_row: u16,
    family: &'static str,
    matrix_rows: &'static [&'static str],
    implemented: bool,
    slot: SourceSlot,
}

#[derive(Clone, Debug)]
pub(super) struct Level1MatrixRow {
    id: String,
    classification: String,
    plan_item: Option<String>,
}

/// Reconstruct the frame-zero source-arena census from the independent
/// authored table and pinned constructor constants, then compare it with a
/// typed import of the owner package's entity arena.
///
/// The comparison covers every field in `SourceSlot`; this is the
/// production reset-arena representation consumed by the allocator and source
/// dispatcher. Families whose constructors are not implemented remain
/// explicit per-entity gaps, and every non-Exact canonical matrix row remains
/// an explicit matrix gap. Neither kind is treated as a harness failure.
///
/// # Errors
///
/// Returns an error when the authored table, matrix schema/linkage, or pinned
/// 177-entry reconstruction contract is malformed.
pub fn compare_level1_reset_from_authored(
    authored_bytes: &[u8],
    observed_active_entities: &[SourceSlot],
    matrix_bytes: &[u8],
) -> Result<Level1ResetFromAuthoredReport, String> {
    let expected = reconstruct_level1_frame_zero(authored_bytes)?;
    let matrix_rows = parse_level1_matrix_rows(matrix_bytes)?;
    validate_level1_reset_matrix_links(&expected, &matrix_rows)?;

    let expected_family_census = family_census(expected.iter().map(|entity| entity.slot));
    let observed_family_census = family_census(observed_active_entities.iter().copied());
    validate_pinned_reset_family_census(&expected_family_census)?;

    let expected_indices = expected
        .iter()
        .map(|entity| entity.slot.index)
        .collect::<Vec<_>>();
    let expected_index_set = expected_indices.iter().copied().collect::<BTreeSet<_>>();
    let mut observed_index_counts = BTreeMap::<u16, usize>::new();
    for entity in observed_active_entities {
        *observed_index_counts.entry(entity.index).or_default() += 1;
    }
    let observed_index_set = observed_index_counts
        .keys()
        .copied()
        .collect::<BTreeSet<_>>();

    let mut divergences = Vec::new();
    for (&entity_index, &count) in &observed_index_counts {
        if count > 1 {
            let source = expected
                .iter()
                .find(|entity| entity.slot.index == entity_index);
            divergences.push(Level1ResetDivergence {
                kind: Level1ResetDivergenceKind::DuplicateEntity,
                matrix_rows: source.map_or_else(Vec::new, expected_matrix_rows),
                authored_row: source.map(|entity| entity.authored_row),
                entity_index: Some(entity_index),
                field: "source_order".to_owned(),
                expected: "one entity".to_owned(),
                actual: format!("{count} entities"),
            });
        }
    }
    for entity_index in expected_index_set.difference(&observed_index_set) {
        let source = expected
            .iter()
            .find(|entity| entity.slot.index == *entity_index)
            .expect("expected index came from reconstruction");
        divergences.push(Level1ResetDivergence {
            kind: Level1ResetDivergenceKind::MissingEntity,
            matrix_rows: expected_matrix_rows(source),
            authored_row: Some(source.authored_row),
            entity_index: Some(*entity_index),
            field: "source_order".to_owned(),
            expected: format!("entity {}", source.slot.index),
            actual: "missing".to_owned(),
        });
    }
    for entity_index in observed_index_set.difference(&expected_index_set) {
        divergences.push(Level1ResetDivergence {
            kind: Level1ResetDivergenceKind::ExtraEntity,
            matrix_rows: Vec::new(),
            authored_row: None,
            entity_index: Some(*entity_index),
            field: "source_order".to_owned(),
            expected: "no entity".to_owned(),
            actual: format!("entity {entity_index}"),
        });
    }
    if observed_index_counts.values().all(|count| *count == 1)
        && observed_index_set == expected_index_set
        && let Some((ordinal, (expected_index, observed_index))) = expected_indices
            .iter()
            .zip(observed_active_entities.iter().map(|entity| entity.index))
            .enumerate()
            .find(|(_, (expected_index, observed_index))| **expected_index != *observed_index)
    {
        let source = &expected[ordinal];
        divergences.push(Level1ResetDivergence {
            kind: Level1ResetDivergenceKind::ReorderedEntity,
            matrix_rows: expected_matrix_rows(source),
            authored_row: Some(source.authored_row),
            entity_index: Some(observed_index),
            field: "source_order".to_owned(),
            expected: format!("entity {expected_index} at ordinal {ordinal}"),
            actual: format!("entity {observed_index} at ordinal {ordinal}"),
        });
    }
    for entity in observed_active_entities
        .iter()
        .filter(|entity| !entity.active)
    {
        let source = expected
            .iter()
            .find(|expected| expected.slot.index == entity.index);
        divergences.push(Level1ResetDivergence {
            kind: Level1ResetDivergenceKind::InactiveEntity,
            matrix_rows: source.map_or_else(Vec::new, expected_matrix_rows),
            authored_row: source.map(|expected| expected.authored_row),
            entity_index: Some(entity.index),
            field: "active".to_owned(),
            expected: "true".to_owned(),
            actual: "false".to_owned(),
        });
    }

    let observed_by_index = observed_active_entities
        .iter()
        .filter(|entity| observed_index_counts[&entity.index] == 1)
        .map(|entity| (entity.index, entity))
        .collect::<BTreeMap<_, _>>();
    let mut implemented_field_comparisons = 0;
    for expected_entity in expected.iter().filter(|entity| entity.implemented) {
        let Some(observed) = observed_by_index.get(&expected_entity.slot.index) else {
            continue;
        };
        implemented_field_comparisons += LEVEL1_RESET_COMPARATOR_FIELD_COVERAGE.len();
        compare_reset_slot_fields(expected_entity, observed, &mut divergences);
    }

    for family in expected_family_census
        .keys()
        .chain(observed_family_census.keys())
        .collect::<BTreeSet<_>>()
    {
        let expected_count = expected_family_census.get(family).copied().unwrap_or(0);
        let observed_count = observed_family_census.get(family).copied().unwrap_or(0);
        if expected_count != observed_count {
            divergences.push(Level1ResetDivergence {
                kind: Level1ResetDivergenceKind::FamilyCensusMismatch,
                matrix_rows: vec!["RST-003".to_owned()],
                authored_row: None,
                entity_index: None,
                field: format!("family[{family}]"),
                expected: expected_count.to_string(),
                actual: observed_count.to_string(),
            });
        }
    }

    for expected_entity in expected.iter().filter(|entity| !entity.implemented) {
        let actual = expected_entity
            .matrix_rows
            .iter()
            .map(|row_id| {
                let row = matrix_rows
                    .iter()
                    .find(|row| row.id == *row_id)
                    .expect("matrix links validated");
                format!("{row_id}={}", row.classification)
            })
            .collect::<Vec<_>>()
            .join(",");
        divergences.push(Level1ResetDivergence {
            kind: Level1ResetDivergenceKind::KnownResetImplementationGap,
            matrix_rows: expected_matrix_rows(expected_entity),
            authored_row: Some(expected_entity.authored_row),
            entity_index: Some(expected_entity.slot.index),
            field: expected_entity.family.to_owned(),
            expected: "implemented lossless reset constructor".to_owned(),
            actual,
        });
    }

    let canonical_matrix_gaps = matrix_rows
        .iter()
        .filter(|row| row.classification != "Exact")
        .count();
    for row in matrix_rows
        .iter()
        .filter(|row| row.classification != "Exact")
    {
        divergences.push(Level1ResetDivergence {
            kind: Level1ResetDivergenceKind::KnownMatrixImplementationGap,
            matrix_rows: vec![row.id.clone()],
            authored_row: None,
            entity_index: None,
            field: "classification".to_owned(),
            expected: "Exact".to_owned(),
            actual: row.plan_item.as_ref().map_or_else(
                || row.classification.clone(),
                |plan_item| format!("{} ({plan_item})", row.classification),
            ),
        });
    }

    let structural_ok = observed_active_entities.len() == expected.len()
        && !divergences.iter().any(|divergence| {
            matches!(
                divergence.kind,
                Level1ResetDivergenceKind::MissingEntity
                    | Level1ResetDivergenceKind::ExtraEntity
                    | Level1ResetDivergenceKind::DuplicateEntity
                    | Level1ResetDivergenceKind::ReorderedEntity
                    | Level1ResetDivergenceKind::InactiveEntity
                    | Level1ResetDivergenceKind::FamilyCensusMismatch
            )
        });
    let implemented_families_equal = !divergences
        .iter()
        .any(|divergence| divergence.kind == Level1ResetDivergenceKind::FieldMismatch);
    let implemented_entities = expected.iter().filter(|entity| entity.implemented).count();
    let reset_gap_entities = expected.len() - implemented_entities;
    let complete = structural_ok
        && implemented_families_equal
        && reset_gap_entities == 0
        && canonical_matrix_gaps == 0;

    Ok(Level1ResetFromAuthoredReport {
        schema: LEVEL1_RESET_COMPARATOR_SCHEMA,
        structural_ok,
        implemented_families_equal,
        complete,
        expected_active_entities: expected.len(),
        observed_active_entities: observed_active_entities.len(),
        implemented_entities,
        implemented_field_comparisons,
        implemented_source_byte_comparisons: implemented_entities
            * SourceSlot::RECORD_BYTES,
        reset_gap_entities,
        canonical_matrix_gaps,
        expected_family_census,
        observed_family_census,
        field_coverage: LEVEL1_RESET_COMPARATOR_FIELD_COVERAGE.to_vec(),
        divergences,
    })
}

/// Execute the complete Level 1 load-time feature phase from authored data,
/// compare its terrain, house entities, allocator expectation, and RNG
/// boundaries byte-for-byte with an isolated remc2 source capture, then run
/// the established frame-zero source-arena comparator against package M.
///
/// Package M remains the active v2 owner package. The v3 bytes supplied here
/// are comparison evidence for this reset harness only and never replace or
/// widen the runtime package schema.
///
/// # Errors
///
/// Returns the first malformed input or byte-exact semantic mismatch, with a
/// terrain tile, entity slot/field, allocator offset, or RNG boundary.
pub fn compare_level1_reset_from_authored_with_feature_oracle(
    authored_bytes: &[u8],
    observed_active_entities: &[SourceSlot],
    matrix_bytes: &[u8],
    oracle_bytes: Level1FeatureOracleBytes<'_>,
) -> Result<Level1ResetFromAuthoredProductionReport, String> {
    compare_level1_feature_bytes(authored_bytes, oracle_bytes.authored, |offset| {
        format!("feature authored byte {offset}")
    })?;
    let inputs = decode_level1_feature_inputs(
        authored_bytes.to_vec(),
        oracle_bytes.pre_terrain.to_vec(),
        oracle_bytes.feature_start,
        oracle_bytes.construction,
    )?;
    let oracle = decode_level1_feature_oracle(
        oracle_bytes.post_terrain.to_vec(),
        oracle_bytes.feature_end,
        oracle_bytes.entities.to_vec(),
        oracle_bytes.allocator.to_vec(),
    )?;
    let generated = generate_level1_load_features(&inputs)?;
    compare_level1_feature_generation(&generated, &oracle)?;
    let reset =
        compare_level1_reset_from_authored(authored_bytes, observed_active_entities, matrix_bytes)?;
    let feature_generation = Level1FeatureGenerationReport {
        schema: LEVEL1_FEATURE_COMPARATOR_SCHEMA,
        exact: true,
        path_tiles: generated.path_tiles.len(),
        house_entities: generated.plan.houses.len(),
        terrain_bytes: generated.post_terrain.len(),
        entity_bytes: generated.entities.len(),
        allocator_bytes: generated.allocator.len(),
        start_terrain_rng: inputs.start_terrain_rng,
        end_terrain_rng: generated.end_terrain_rng,
        start_global_rng: inputs.start_global_rng,
        end_global_rng: generated.end_global_rng,
        #[cfg(test)]
        generated,
    };
    Ok(Level1ResetFromAuthoredProductionReport {
        reset,
        feature_generation,
    })
}

#[must_use]
pub fn level1_reset_report_json(report: &Level1ResetFromAuthoredReport) -> String {
    let first_mismatch = report
        .first_mismatch()
        .map(level1_reset_divergence_json)
        .unwrap_or(serde_json::Value::Null);
    let status = if report.complete {
        "complete"
    } else if report.usable() {
        "known-divergences"
    } else {
        "failure"
    };
    serde_json::json!({
        "schema": report.schema,
        "summary": {
            "ok": report.usable(),
            "status": status,
            "structural_ok": report.structural_ok,
            "implemented_families_equal": report.implemented_families_equal,
            "complete": report.complete,
            "expected_active_entities": report.expected_active_entities,
            "observed_active_entities": report.observed_active_entities,
            "implemented_entities": report.implemented_entities,
            "implemented_field_comparisons": report.implemented_field_comparisons,
            "implemented_source_byte_comparisons": report.implemented_source_byte_comparisons,
            "reset_gap_entities": report.reset_gap_entities,
            "canonical_matrix_gaps": report.canonical_matrix_gaps,
            "divergence_count": report.divergences.len(),
            "first_mismatch": first_mismatch,
        },
        "field_coverage": &report.field_coverage,
        "field_layout": LEVEL1_RESET_COMPARATOR_FIELD_LAYOUT
            .iter()
            .map(|field| serde_json::json!({
                "name": field.name,
                "byte_offset": field.byte_offset,
                "byte_width": field.byte_width,
                "encoding": field.encoding,
            }))
            .collect::<Vec<_>>(),
        "source_record_bytes": SourceSlot::RECORD_BYTES,
        "expected_family_census": &report.expected_family_census,
        "observed_family_census": &report.observed_family_census,
        "divergences": report
            .divergences
            .iter()
            .map(level1_reset_divergence_json)
            .collect::<Vec<_>>(),
    })
    .to_string()
}

/// Serialize the combined source-arena and load-feature verification report.
///
/// # Panics
///
/// Panics only if the JSON produced internally by
/// [`level1_reset_report_json`] cannot be parsed back into a JSON value.
#[must_use]
pub fn level1_reset_production_report_json(
    report: &Level1ResetFromAuthoredProductionReport,
) -> String {
    let mut value =
        serde_json::from_str::<serde_json::Value>(&level1_reset_report_json(&report.reset))
            .expect("reset report JSON is internally valid");
    value["summary"]["feature_generation_equal"] =
        serde_json::Value::Bool(report.feature_generation.exact);
    value["feature_generation"] = serde_json::json!({
        "schema": report.feature_generation.schema,
        "exact": report.feature_generation.exact,
        "path_tiles": report.feature_generation.path_tiles,
        "house_entities": report.feature_generation.house_entities,
        "terrain_bytes": report.feature_generation.terrain_bytes,
        "entity_bytes": report.feature_generation.entity_bytes,
        "allocator_bytes": report.feature_generation.allocator_bytes,
        "start_terrain_rng": report.feature_generation.start_terrain_rng,
        "end_terrain_rng": report.feature_generation.end_terrain_rng,
        "start_global_rng": report.feature_generation.start_global_rng,
        "end_global_rng": report.feature_generation.end_global_rng,
        "allocator_trace_provenance": "source-derived expected operations",
    });
    value.to_string()
}

#[must_use]
pub fn level1_reset_harness_error_json(stage: &str, error: &str) -> String {
    serde_json::json!({
        "schema": LEVEL1_RESET_COMPARATOR_SCHEMA,
        "summary": {
            "ok": false,
            "status": "harness-failure",
            "stage": stage,
            "error": error,
        },
        "divergences": [],
    })
    .to_string()
}

pub(super) fn level1_reset_divergence_json(
    divergence: &Level1ResetDivergence,
) -> serde_json::Value {
    serde_json::json!({
        "kind": divergence.kind.as_str(),
        "matrix_rows": &divergence.matrix_rows,
        "authored_row": divergence.authored_row,
        "entity_index": divergence.entity_index,
        "field": &divergence.field,
        "expected": &divergence.expected,
        "actual": &divergence.actual,
    })
}

pub(super) fn reconstruct_level1_frame_zero(
    authored_bytes: &[u8],
) -> Result<Vec<ExpectedLevel1ResetEntity>, String> {
    let features = parse_authored_features(authored_bytes)?;
    let initial_global_rng = u32::from(u16::from_le_bytes([
        *authored_bytes
            .get(23)
            .ok_or_else(|| "Level 1 authored seed is absent".to_owned())?,
        *authored_bytes
            .get(24)
            .ok_or_else(|| "Level 1 authored seed is truncated".to_owned())?,
    ]));
    let load_features = plan_level1_load_features(authored_bytes, initial_global_rng)?;

    let mut expected = Vec::with_capacity(LEVEL1_FRAME_ZERO_ACTIVE_ENTITY_COUNT);
    for house in &load_features.houses {
        expected.push(expected_reset_entity(
            house.authored_index,
            "load-house",
            &["AUT-G-1-HOUSES", "DSP-10-52"],
            true,
            house.source_slot,
            10,
            45,
            52,
            house.frame_zero_phase,
            house.entity_rng,
            0x0000_000d,
        ));
    }
    let mut source_slot = 48_u16;

    let group_zero = features
        .iter()
        .filter(|feature| feature.kind != 0 && feature.activation_group == 0)
        .copied()
        .collect::<Vec<_>>();
    let marker = group_zero
        .iter()
        .find(|feature| feature.kind == 3 && feature.subtype == 4)
        .copied()
        .ok_or_else(|| "Level 1 group zero player marker is absent".to_owned())?;
    if marker.index != 1 || group_zero.len() != 105 {
        return Err(format!(
            "Level 1 authored group zero mismatch: marker {}, {} total rows",
            marker.index,
            group_zero.len()
        ));
    }

    let mut goat_ordinal = 0_u8;
    let mut villager_ordinal = 0_u8;
    let mut dolmen_ordinal = 0_usize;
    let mut smoke_emitters = Vec::new();
    let mut fires = Vec::new();
    for feature in group_zero {
        if feature.index == marker.index {
            continue;
        }
        let phase = u8::try_from(source_slot + 1)
            .map_err(|_| "Level 1 authored phase exceeds u8".to_owned())?;
        let entity = match (feature.kind, feature.subtype) {
            (11, 0 | 1 | 4) => expected_reset_entity(
                feature.index,
                "group-zero-switch",
                &["AUT-G0-SWITCHES"],
                true,
                source_slot,
                11,
                feature.subtype as u8,
                feature.subtype as u8,
                phase,
                0,
                0x0000_0001,
            ),
            (5, 1) => {
                goat_ordinal += 1;
                expected_reset_entity(
                    feature.index,
                    "group-zero-goat",
                    &["AUT-G0-GOATS"],
                    true,
                    source_slot,
                    5,
                    1,
                    15,
                    goat_ordinal,
                    source_slot % 100,
                    0x0000_000c,
                )
            }
            (5, 13) => {
                villager_ordinal += 1;
                expected_reset_entity(
                    feature.index,
                    "group-zero-villager",
                    &["AUT-G0-VILLAGERS"],
                    true,
                    source_slot,
                    5,
                    13,
                    111,
                    villager_ordinal,
                    2,
                    0x0000_000c,
                )
            }
            (10, 60) => {
                smoke_emitters.push(feature.index);
                expected_reset_entity(
                    feature.index,
                    "group-zero-smoke-emitter",
                    &["AUT-G0-EMITTERS", "DSP-10-65"],
                    true,
                    source_slot,
                    10,
                    60,
                    65,
                    phase,
                    0,
                    0x0000_0001,
                )
            }
            (10, 1) => {
                fires.push(feature.index);
                expected_reset_entity(
                    feature.index,
                    "group-zero-fire",
                    &["AUT-G0-FIRES", "DSP-10-01"],
                    true,
                    source_slot,
                    10,
                    1,
                    1,
                    phase,
                    0,
                    0x000a_0006,
                )
            }
            (2, 2) => {
                let entity_rng = [9, 10, 0]
                    .get(dolmen_ordinal)
                    .copied()
                    .ok_or_else(|| "Level 1 contains more than three dolmens".to_owned())?;
                dolmen_ordinal += 1;
                expected_reset_entity(
                    feature.index,
                    "group-zero-dolmen",
                    &["AUT-G0-DOLMENS"],
                    true,
                    source_slot,
                    2,
                    2,
                    6,
                    phase,
                    entity_rng,
                    0x0000_0004,
                )
            }
            _ => {
                return Err(format!(
                    "unsupported Level 1 group-zero authored row {}: {}/{}",
                    feature.index, feature.kind, feature.subtype
                ));
            }
        };
        expected.push(entity);
        source_slot += 1;
    }
    if source_slot != 152
        || goat_ordinal != 33
        || villager_ordinal != 28
        || dolmen_ordinal != 3
        || smoke_emitters.len() != 9
        || fires.len() != 8
    {
        return Err(format!(
            "Level 1 group-zero constructor mismatch: next slot {source_slot}, goats {goat_ordinal}, villagers {villager_ordinal}, dolmens {dolmen_ordinal}, emitters {}, fires {}",
            smoke_emitters.len(),
            fires.len()
        ));
    }

    for (family, class, model, action, flags) in [
        ("player", 3, 0, 0, 0x0000_000d),
        ("fireball-holder", 15, 0, 0, 0x0000_0005),
        ("possession-holder", 15, 1, 3, 0x0000_0005),
    ] {
        let phase = u8::try_from(source_slot + 1)
            .map_err(|_| "Level 1 player constructor phase exceeds u8".to_owned())?;
        expected.push(expected_reset_entity(
            marker.index,
            family,
            &["AUT-G0-MARKER", "RST-004"],
            true,
            source_slot,
            class,
            model,
            action,
            phase,
            0,
            flags,
        ));
        source_slot += 1;
    }

    for authored_row in smoke_emitters {
        let phase = u8::try_from(source_slot + 1)
            .map_err(|_| "Level 1 smoke child phase exceeds u8".to_owned())?;
        expected.push(expected_reset_entity(
            authored_row,
            "group-zero-smoke-child",
            &["AUT-G0-EMITTERS", "DSP-10-14"],
            true,
            source_slot,
            10,
            14,
            14,
            phase,
            1,
            0x0002_0004,
        ));
        source_slot += 1;
    }

    let fire_rows = fires.iter().copied().collect::<BTreeSet<_>>();
    let pinned_fire_rows = LEVEL1_RESET_FIRE_CHILD_COUNTS
        .iter()
        .map(|(row, _)| *row)
        .collect::<BTreeSet<_>>();
    if fire_rows != pinned_fire_rows {
        return Err(format!(
            "Level 1 fire-row identity mismatch: got {fire_rows:?}, expected {pinned_fire_rows:?}"
        ));
    }
    for (authored_row, child_count) in LEVEL1_RESET_FIRE_CHILD_COUNTS {
        for _ in 0..child_count {
            let phase = u8::try_from(source_slot + 1)
                .map_err(|_| "Level 1 fire child phase exceeds u8".to_owned())?;
            expected.push(expected_reset_entity(
                authored_row,
                "group-zero-fire-child",
                &["AUT-G0-FIRES", "DSP-10-01"],
                true,
                source_slot,
                10,
                0,
                0,
                phase,
                0,
                0x000a_0086,
            ));
            source_slot += 1;
        }
    }

    if source_slot != 178 || expected.len() != LEVEL1_FRAME_ZERO_ACTIVE_ENTITY_COUNT {
        return Err(format!(
            "Level 1 frame-zero reconstruction produced {} entities and next slot {source_slot}",
            expected.len()
        ));
    }
    for (offset, entity) in expected.iter_mut().enumerate() {
        let slot = u16::try_from(offset + 1).expect("Level 1 active slot fits u16");
        if entity.slot.index != slot {
            return Err(format!(
                "Level 1 frame-zero RNG census expected slot {slot}, found {}",
                entity.slot.index
            ));
        }
        entity.slot.entity_rng = LEVEL1_FRAME_ZERO_ENTITY_RNG[offset];
    }
    Ok(expected)
}

#[allow(clippy::too_many_arguments)]
pub(super) const fn expected_reset_entity(
    authored_row: u16,
    family: &'static str,
    matrix_rows: &'static [&'static str],
    implemented: bool,
    index: u16,
    class: u8,
    model: u8,
    action: u8,
    phase: u8,
    entity_rng: u16,
    control_flags: u32,
) -> ExpectedLevel1ResetEntity {
    ExpectedLevel1ResetEntity {
        authored_row,
        family,
        matrix_rows,
        implemented,
        slot: SourceSlot {
            index,
            active: true,
            class,
            model,
            action,
            phase,
            entity_rng,
            control_flags,
        },
    }
}

pub(super) fn compare_reset_slot_fields(
    expected_entity: &ExpectedLevel1ResetEntity,
    observed: &SourceSlot,
    divergences: &mut Vec<Level1ResetDivergence>,
) {
    let expected = expected_entity.slot;
    for (field, expected_value, actual_value) in [
        (
            "index",
            expected.index.to_string(),
            observed.index.to_string(),
        ),
        (
            "active",
            expected.active.to_string(),
            observed.active.to_string(),
        ),
        (
            "class",
            expected.class.to_string(),
            observed.class.to_string(),
        ),
        (
            "model",
            expected.model.to_string(),
            observed.model.to_string(),
        ),
        (
            "action",
            expected.action.to_string(),
            observed.action.to_string(),
        ),
        (
            "phase",
            expected.phase.to_string(),
            observed.phase.to_string(),
        ),
        (
            "entity_rng",
            expected.entity_rng.to_string(),
            observed.entity_rng.to_string(),
        ),
        (
            "control_flags",
            format!("0x{:08x}", expected.control_flags),
            format!("0x{:08x}", observed.control_flags),
        ),
    ] {
        if expected_value != actual_value {
            divergences.push(Level1ResetDivergence {
                kind: Level1ResetDivergenceKind::FieldMismatch,
                matrix_rows: expected_matrix_rows(expected_entity),
                authored_row: Some(expected_entity.authored_row),
                entity_index: Some(expected.index),
                field: field.to_owned(),
                expected: expected_value,
                actual: actual_value,
            });
        }
    }
}

pub(super) fn expected_matrix_rows(entity: &ExpectedLevel1ResetEntity) -> Vec<String> {
    entity
        .matrix_rows
        .iter()
        .map(|row| (*row).to_owned())
        .collect()
}

pub(super) fn family_key(slot: SourceSlot) -> String {
    format!("{:02}/{:02}/{:03}", slot.class, slot.model, slot.action)
}

pub(super) fn family_census(
    slots: impl IntoIterator<Item = SourceSlot>,
) -> BTreeMap<String, usize> {
    let mut census = BTreeMap::new();
    for slot in slots {
        *census.entry(family_key(slot)).or_default() += 1;
    }
    census
}

pub(super) fn validate_pinned_reset_family_census(
    reconstructed: &BTreeMap<String, usize>,
) -> Result<(), String> {
    let pinned = LEVEL1_RESET_FAMILY_CENSUS
        .iter()
        .map(|((class, model, action), count)| {
            (format!("{class:02}/{model:02}/{action:03}"), *count)
        })
        .collect::<BTreeMap<_, _>>();
    if reconstructed != &pinned {
        return Err(format!(
            "Level 1 reconstructed family census mismatch: got {reconstructed:?}, expected {pinned:?}"
        ));
    }
    Ok(())
}

pub(super) fn parse_level1_matrix_rows(
    matrix_bytes: &[u8],
) -> Result<Vec<Level1MatrixRow>, String> {
    let matrix: serde_json::Value = serde_json::from_slice(matrix_bytes)
        .map_err(|error| format!("invalid Level 1 conformance matrix JSON: {error}"))?;
    let object = matrix
        .as_object()
        .ok_or_else(|| "Level 1 conformance matrix root must be an object".to_owned())?;
    let schema = object
        .get("schema")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| "Level 1 conformance matrix schema must be an object".to_owned())?;
    if schema.get("id").and_then(serde_json::Value::as_str) != Some("mc2-level1-conformance-matrix")
        || schema.get("version").and_then(serde_json::Value::as_u64) != Some(2)
    {
        return Err(
            "Level 1 conformance matrix must use mc2-level1-conformance-matrix/v2".to_owned(),
        );
    }
    let rows = object
        .get("rows")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "Level 1 conformance matrix rows must be an array".to_owned())?;
    let mut parsed = Vec::with_capacity(rows.len());
    let mut seen = BTreeSet::new();
    for (index, row) in rows.iter().enumerate() {
        let row = row
            .as_object()
            .ok_or_else(|| format!("Level 1 conformance matrix row {index} must be an object"))?;
        let id = row
            .get("id")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| format!("Level 1 conformance matrix row {index} lacks id"))?
            .to_owned();
        if !seen.insert(id.clone()) {
            return Err(format!("duplicate Level 1 conformance matrix row {id}"));
        }
        let classification = row
            .get("classification")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| format!("Level 1 conformance matrix row {id} lacks classification"))?;
        if !matches!(
            classification,
            "Exact" | "Partial" | "Missing" | "Wrong" | "Unproved"
        ) {
            return Err(format!(
                "Level 1 conformance matrix row {id} has unknown classification {classification}"
            ));
        }
        let plan_item = row
            .get("plan_item")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        parsed.push(Level1MatrixRow {
            id,
            classification: classification.to_owned(),
            plan_item,
        });
    }
    Ok(parsed)
}

pub(super) fn validate_level1_reset_matrix_links(
    expected: &[ExpectedLevel1ResetEntity],
    matrix_rows: &[Level1MatrixRow],
) -> Result<(), String> {
    let rows = matrix_rows
        .iter()
        .map(|row| (row.id.as_str(), row))
        .collect::<BTreeMap<_, _>>();
    for entity in expected {
        for row_id in entity.matrix_rows {
            if !rows.contains_key(row_id) {
                return Err(format!(
                    "Level 1 reset entity {} authored row {} links absent matrix row {row_id}",
                    entity.slot.index, entity.authored_row
                ));
            }
        }
        if !entity.implemented
            && entity
                .matrix_rows
                .iter()
                .all(|row_id| rows[row_id].classification == "Exact")
        {
            return Err(format!(
                "Level 1 reset entity {} authored row {} is an implementation gap but all linked matrix rows are Exact",
                entity.slot.index, entity.authored_row
            ));
        }
    }
    Ok(())
}
