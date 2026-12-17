//! Source mission identities and composition of a closed installed catalog.
//!
//! The first four immutable semantic IDs remain unchanged. Further IDs name
//! the pinned LevelsNames_D9204 missions. The same table binds the map cache.

use std::collections::{BTreeMap, BTreeSet};
use crate::campaign::{mc2_secret_flow, spec::CampaignSelection};
use crate::game_definition::{DefinitionError, DefinitionErrorCode};
use sim_definition::adapter::definition_error;
use sim_definition::runtime_flow::{
    RuntimeFlowDefinition, RuntimeFlowDestination, RuntimeFlowEntry, RuntimeFlowNodeId,
    RuntimeFlowPresentationDefinition, RuntimeFlowPresentationEntry, RuntimeFlowSecretEntry,
    SemanticGameId, SemanticLevelId, SemanticPresentationCueId, TITLE_PRESENTATION_CUE_ID,
};

fn invalid(message: impl Into<String>) -> DefinitionError {
    definition_error(
        DefinitionErrorCode::InvalidSchema,
        "mc2_campaign.runtime_catalog",
        message,
    )
}

struct SourceMission {
    level_id: SemanticLevelId,
    map_type_id: u8,
}

fn catalog() -> crate::game_definition::Result<BTreeMap<u16, SourceMission>> {
    let mut result = BTreeMap::new();
    for (index, entry) in super::super::mission_catalog::ENTRIES.iter().enumerate() {
        let Some((name, map_type_id)) = entry else { continue };
        result.insert(index as u16, SourceMission {
            level_id: SemanticLevelId::parse(name)?,
            map_type_id: *map_type_id,
        });
    }
    Ok(result)
}

pub(super) fn compose_mc2_source_catalog(
    selection: CampaignSelection,
    ordinary_count: u16,
    secret_indices: &[u16],
) -> crate::game_definition::Result<RuntimeFlowDefinition> {
    let network = CampaignSelection::multiplayer(selection.internal_level) == Some(selection);
    if network && (ordinary_count != 1 || !secret_indices.is_empty()) {
        return Err(invalid("a network match requires one isolated map"));
    }
    if !network && !(3..=25).contains(&ordinary_count) {
        return Err(invalid(
            "installed campaign requires a closed ordinary prefix of 3 through 25 missions",
        ));
    }
    let source_catalog = catalog()?;
    if source_catalog
        .get(&selection.internal_level)
        .map(|entry| entry.map_type_id)
        != Some(selection.map_type_id)
    {
        return Err(invalid(
            "package environment does not match the canonical source mission",
        ));
    }
    let catalog = source_catalog
        .into_iter()
        .map(|(index, mission)| (index, mission.level_id))
        .collect::<BTreeMap<_, _>>();
    let ordinary = CampaignSelection::ordinary(selection.external_level) == Some(selection);
    if !network
        && !ordinary
        && CampaignSelection::secret_destination(selection.internal_level) != Some(selection)
    {
        return Err(invalid(
            "bound package is not a validated source campaign selection",
        ));
    }
    let bound = catalog
        .get(&selection.internal_level)
        .ok_or_else(|| invalid("unknown bound source mission"))?;
    let mut secrets = Vec::new();
    let mut seen = BTreeSet::new();
    let mut ordered = secret_indices.to_vec();
    ordered.sort_unstable();
    for index in ordered {
        if !seen.insert(index) {
            return Err(invalid("duplicate installed secret source mission"));
        }
        let association = (1..=ordinary_count)
            .filter_map(CampaignSelection::ordinary)
            .find_map(|origin| mc2_secret_flow::association_for(origin, index).map(|_| origin))
            .ok_or_else(|| invalid("installed secret has no source-associated ordinary origin in the closed prefix"))?;
        let destination = catalog
            .get(&index)
            .ok_or_else(|| invalid("unknown source secret mission"))?;
        secrets.push(RuntimeFlowSecretEntry::new(
            catalog[&association.internal_level].clone(),
            destination.clone(),
        ));
    }
    if !network
        && ((ordinary && selection.external_level > ordinary_count)
            || (!ordinary && !secret_indices.contains(&selection.internal_level)))
    {
        return Err(invalid("bound package lies outside the installed catalog"));
    }
    let title = RuntimeFlowDestination::Title {
        node_id: RuntimeFlowNodeId::parse("flow.magic_carpet_2.return_to_title")?,
    };
    let start = if network { selection.internal_level } else { 0 };
    let levels = start..start + ordinary_count;
    let entries = levels
        .clone()
        .map(|index| {
            RuntimeFlowEntry::new(
                catalog[&index].clone(),
                if index + 1 < levels.end {
                    RuntimeFlowDestination::Level {
                        level_id: catalog[&(index + 1)].clone(),
                    }
                } else {
                    title.clone()
                },
            )
        })
        .collect();
    let presentation_indices = levels.chain(seen);
    let presentation = RuntimeFlowPresentationDefinition::new(
        SemanticPresentationCueId::parse(TITLE_PRESENTATION_CUE_ID)?,
        presentation_indices
            .map(|index| {
                let level = &catalog[&index];
                let name = level
                    .as_str()
                    .strip_prefix("level.")
                    .ok_or_else(|| invalid("invalid semantic level prefix"))?;
                Ok(RuntimeFlowPresentationEntry::new(
                    level.clone(),
                    SemanticPresentationCueId::parse(&format!("presentation.{name}.loading"))?,
                    SemanticPresentationCueId::parse(&format!("presentation.{name}.entry"))?,
                    SemanticPresentationCueId::parse(&format!("presentation.{name}.completion"))?,
                ))
            })
            .collect::<crate::game_definition::Result<Vec<_>>>()?,
    );
    RuntimeFlowDefinition::new_with_secret_entries(
        SemanticGameId::parse("game.magic_carpet_2")?,
        bound.clone(),
        catalog[&start].clone(),
        entries,
        secrets,
        presentation,
    )
}

/// Derive installed catalog dimensions exclusively from validated package inputs.
pub(super) fn installed(
    selections: &[CampaignSelection],
) -> crate::game_definition::Result<(u16, Vec<u16>)> {
    if let [selection] = selections
        && CampaignSelection::multiplayer(selection.internal_level) == Some(*selection)
    {
        return Ok((1, Vec::new()));
    }
    let mut ordinary = BTreeSet::new();
    let mut secrets = BTreeSet::new();
    for &selection in selections {
        let inserted = if CampaignSelection::ordinary(selection.external_level) == Some(selection) {
            ordinary.insert(selection.external_level)
        } else if CampaignSelection::secret_destination(selection.internal_level) == Some(selection)
        {
            secrets.insert(selection.internal_level)
        } else {
            return Err(invalid("installed package has an invalid source selection"));
        };
        if !inserted {
            return Err(definition_error(
                DefinitionErrorCode::DuplicateBinding,
                "mc2_campaign.runtime_catalog",
                format!("two installed packages bind source mission {}", selection.internal_level),
            ));
        }
    }
    let count = ordinary
        .last()
        .copied()
        .ok_or_else(|| invalid("installed campaign has no ordinary origin"))?;
    if !ordinary.contains(&1) {
        return Err(invalid("installed campaign has no entry mission"));
    }
    if let Some(missing) = (2..=count).find(|level| !ordinary.contains(level)) {
        return Err(definition_error(
            DefinitionErrorCode::DependencyFailed,
            "mc2_campaign.runtime_catalog",
            format!("ordinary mission {missing} is missing from the installed campaign"),
        ));
    }
    let secrets = secrets.into_iter().collect::<Vec<_>>();
    compose_mc2_source_catalog(CampaignSelection::LEVEL1, count, &secrets)?;
    Ok((count, secrets))
}

/// Recover canonical dimensions from an observed flow without trusting its IDs.
pub(super) fn dimensions(
    flow: &RuntimeFlowDefinition,
) -> crate::game_definition::Result<(u16, Vec<u16>)> {
    let catalog = catalog()?;
    let count =
        u16::try_from(flow.entries().len()).map_err(|_| invalid("oversized ordinary catalog"))?;
    let secrets = flow
        .secret_entries()
        .iter()
        .map(|entry| {
            catalog
                .iter()
                .find_map(|(index, id)| {
                    (&id.level_id == entry.secret_level_id() && *index >= 30).then_some(*index)
                })
                .ok_or_else(|| invalid("noncanonical secret mission identity"))
        })
        .collect::<crate::game_definition::Result<Vec<_>>>()?;
    Ok((count, secrets))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_catalog_preserves_opening_prefixes_and_exact_environments() {
        let first = compose_mc2_source_catalog(CampaignSelection::LEVEL1, 3, &[]).unwrap();
        let cave = compose_mc2_source_catalog(CampaignSelection::LEVEL1, 4, &[]).unwrap();
        assert!(cave.continues_catalog(&first));
        assert!(!first.continues_catalog(&cave));
        let mut wrong_environment = CampaignSelection::LEVEL1;
        wrong_environment.map_type_id = 0;
        assert!(compose_mc2_source_catalog(wrong_environment, 3, &[]).is_err());
        let inputs = (1..=5)
            .map(|index| CampaignSelection::ordinary(index).unwrap())
            .chain([CampaignSelection::secret_destination(30).unwrap()])
            .collect::<Vec<_>>();
        assert_eq!(installed(&inputs).unwrap(), (5, vec![30]));
        let parent = compose_mc2_source_catalog(CampaignSelection::LEVEL1, 5, &[30]).unwrap();
        assert!(parent.continues_catalog(&cave));
        assert!(
            installed(
                &inputs[..5]
                    .iter()
                    .copied()
                    .chain([inputs[0]])
                    .collect::<Vec<_>>()
            )
            .is_err()
        );
    }

    #[test]
    fn all_five_secret_catalog_bindings_match_source_origins_and_environments() {
        let parent = compose_mc2_source_catalog(CampaignSelection::LEVEL1, 25, &[30, 31, 32, 33, 34]).unwrap();
        assert_eq!(parent.entries().len(), 25);
        assert_eq!(parent.secret_entries().len(), 5);
        for (internal, origin, map_type) in [
            (30, 5, 2),
            (31, 8, 1),
            (32, 12, 2),
            (33, 18, 2),
            (34, 20, 0),
        ] {
            let selection = CampaignSelection::secret_destination(internal).unwrap();
            assert_eq!(selection.map_type_id, map_type);
            let destination = compose_mc2_source_catalog(selection, 25, &[30, 31, 32, 33, 34]).unwrap();
            let origin = CampaignSelection::ordinary(origin).unwrap();
            let source = compose_mc2_source_catalog(origin, 25, &[30, 31, 32, 33, 34]).unwrap();
            assert!(
                mc2_secret_flow::entry_for(
                    origin,
                    internal,
                    &source,
                    &destination
                )
                .is_some()
            );
        }
    }

    #[test]
    fn source_origin_five_and_secret_thirty_share_one_closed_catalog() {
        let origin = CampaignSelection::ordinary(5).unwrap();
        let secret = CampaignSelection::secret_destination(30).unwrap();
        let parent = compose_mc2_source_catalog(origin, 5, &[30]).unwrap();
        let destination = compose_mc2_source_catalog(secret, 5, &[30]).unwrap();
        assert_eq!(
            parent.bound_level_id().as_str(),
            "level.magic_carpet_2.t_klom"
        );
        assert_eq!(
            destination.bound_level_id().as_str(),
            "level.magic_carpet_2.karakir"
        );
        assert!(
            mc2_secret_flow::entry_for(origin, 30, &parent, &destination)
                .is_some()
        );
        assert!(compose_mc2_source_catalog(origin, 5, &[31]).is_err());
        assert!(compose_mc2_source_catalog(secret, 5, &[]).is_err());
        assert!(installed(&[origin, secret]).is_err());
    }
}
