//! Shared manifest resolution for native presentation hosts.
use super::*;

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_manifest_resolve_json_v1(
    path: *const u8,
    path_length: u32,
    buffer: *mut u8,
    capacity: u32,
    out_length: *mut u32,
) -> i32 {
    boundary(|| {
        let path = utf8_input(path, path_length, "game manifest path")?;
        if path.is_empty() || path.len() > 16_384 {
            return Err(AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                "game manifest path is empty or too long",
            ));
        }
        let manifest =
            sim_core::game_definition::game_manifest::GameManifest::read(Path::new(&path))
                .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error))?;
        super::super::game_session_abi::write_json(&manifest, buffer, capacity, out_length)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_game_catalog_discover_json_v1(
    request: *const u8,
    length: u32,
    buffer: *mut u8,
    capacity: u32,
    out_length: *mut u32,
) -> i32 {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct CatalogRoots {
        repo: PathBuf,
        local: PathBuf,
    }
    boundary(|| {
        if length > 32_768 {
            return Err(AbiError::new(MC_STATUS_BOUNDS, "Catalog roots exceed 32 KiB"));
        }
        let roots: CatalogRoots = serde_json::from_str(&utf8_input(request, length, "catalog roots")?)
            .map_err(|error| AbiError::new(MC_STATUS_INVALID_ARGUMENT, error.to_string()))?;
        use sim_core::game_definition::game_discovery::{discover, launcher_directory};
        let catalog = discover(&roots.repo, &roots.local, &launcher_directory());
        super::super::game_session_abi::write_json(&catalog, buffer, capacity, out_length)
    })
}

/// Inspect an authored network record or preflight its installed runtime package.
#[unsafe(no_mangle)]
pub extern "C" fn mc_game_multiplayer_level_info_json_v1(
    path: *const u8,
    length: u32,
    buffer: *mut u8,
    capacity: u32,
    out_length: *mut u32,
) -> i32 {
    boundary(|| {
        if !(1..=16_384).contains(&length) {
            return Err(AbiError::new(MC_STATUS_BOUNDS, "invalid multiplayer record path length"));
        }
        let path = utf8_input(path, length, "multiplayer record path")?;
        let level = sim_core::campaign::spec::MultiplayerLevel::open(Path::new(&path))
            .map_err(|err| AbiError::new(MC_STATUS_VALIDATION_FAILED, err.to_string()))?;
        let root = Path::new(&path);
        let runtime_package = root.join("campaign-definition.json").is_file();
        if runtime_package {
            use sim_core::campaign::{
                dispatch::CAMPAIGN_BEHAVIOR_REGISTRY, spec::CampaignDefinition,
            };
            CampaignDefinition::preflight(root, level.selection, &CAMPAIGN_BEHAVIOR_REGISTRY)
                .map_err(|err| AbiError::new(MC_STATUS_VALIDATION_FAILED, err.to_string()))?;
        }
        let mut creatures = std::collections::BTreeMap::<i16, usize>::new();
        let mut mana = 0;
        for row in &level.placements {
            if row.kind == 5 {
                *creatures.entry(row.subtype).or_default() += 1;
            } else if (row.kind, row.subtype) == (10, 39) {
                mana += 1;
            }
        }
        let starts = level.starts.iter().enumerate().map(|(slot, p)| {
            serde_json::json!({"slot": slot, "tile_x": p.x >> 8, "tile_y": p.y >> 8})
        }).collect::<Vec<_>>();
        let selection = level.selection;
        let map_name = ["Day", "Night", "Cave"][usize::from(selection.map_type_id)];
        let info = serde_json::json!({
            "runtime_preflight": runtime_package,
            "source_index": selection.internal_level,
            "internal": selection.internal_level,
            "external": selection.external_level,
            "level_id": level.level_id,
            "map_type": {"id": selection.map_type_id, "name": map_name},
            "player_starts": starts,
            "initial_castle_stages": level.initial_castle_stages,
            "starting_spell_families": level.starting_spell_families,
            "creature_placements_by_model": creatures,
            "mana_sphere_placements": mana,
            "fire_palette": level.fire_palette,
        });
        super::super::game_session_abi::write_json(&info, buffer, capacity, out_length)
    })
}
