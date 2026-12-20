//! The ten retail network records and their player-specific starting locations.
use super::{CampaignPackageError, CampaignSelection, Result, ValidationStage, fail, sha256_hex};
use crate::mission_content::authored_feature::{AuthoredFeature, parse_authored_features};
use std::{fs, path::Path};

#[derive(Debug)]
pub struct MultiplayerLevel {
    pub selection: CampaignSelection,
    pub fire_palette: bool,
    pub level_id: &'static str,
    pub starts: [crate::Position; 8],
    pub initial_castle_stages: [u8; 8],
    pub starting_spell_families: Vec<u8>,
    pub placements: Vec<AuthoredFeature>,
}

impl MultiplayerLevel {
    /// Load a decoded owner record and bind it to the selected retail archive entry.
    pub fn open(root: &Path) -> Result<Self> {
        let selection = super::CampaignDefinition::declared_selection(root)?;
        let bytes =
            fs::read(root.join("authored-level.bin")).map_err(|err| CampaignPackageError {
                stage: ValidationStage::TypedMembers,
                message: err.to_string(),
            })?;
        Self::decode(selection, &bytes)
    }

    pub(super) fn decode(selection: CampaignSelection, record: &[u8]) -> Result<Self> {
        let stage = ValidationStage::TypedMembers;
        if CampaignSelection::multiplayer(selection.internal_level) != Some(selection)
            || record.len() != 0x6604
            || record[6] != selection.map_type_id
            || record[4] & 1 == 0
        {
            return fail(stage, "invalid network map selection, flags or record size");
        }
        let digest = sha256_hex(record);
        let pinned = include_str!("../mc2_multiplayer_source_records.tsv")
            .lines()
            .any(|line| {
                let mut fields = line.split('\t');
                fields.next().and_then(|s| s.parse().ok()) == Some(selection.external_level)
                    && fields.nth(3) == Some(digest.as_str())
            });
        if !pinned {
            return fail(
                stage,
                "network record does not match its selected retail map",
            );
        }
        let placements = parse_authored_features(record)
            .map_err(|message| CampaignPackageError { stage, message })?;
        let starts = Self::wizard_starts(&placements)
            .map_err(|message| CampaignPackageError { stage, message })?;
        let profile = super::AUTHORED_STAGE_OFFSET - 8 * 110;
        let (level_id, _) = super::super::mission_catalog::ENTRIES
            [usize::from(selection.internal_level)]
        .expect("validated network selection");
        Ok(Self {
            selection,
            fire_palette: record[4] & 2 != 0,
            level_id,
            starts,
            initial_castle_stages: record[11..19]
                .try_into()
                .expect("checked network record extent"),
            starting_spell_families: (0..26)
                .filter(|&i| record[profile + 15 + i] != 0 && record[profile + 67 + i] == 0)
                .map(|i| i as u8)
                .collect(),
            placements,
        })
    }

    pub(crate) fn wizard_starts(
        placements: &[AuthoredFeature],
    ) -> std::result::Result<[crate::Position; 8], String> {
        let mut starts = [None; 8];
        for row in placements {
            if row.kind == 3 && row.activation_group == 0 && (4..12).contains(&row.subtype) {
                let slot = (row.subtype - 4) as usize;
                if starts[slot].replace(row.world_position(0)).is_some() {
                    return Err(format!("ambiguous start for wizard {slot}"));
                }
            }
        }
        if starts.contains(&None) {
            return Err("network map is missing a wizard start".into());
        }
        let starts = starts.map(Option::unwrap);
        let mut positions = std::collections::BTreeSet::new();
        if starts.iter().any(|p| !positions.insert((p.x, p.y))) {
            return Err("network map has overlapping wizard starts".into());
        }
        Ok(starts)
    }
}
