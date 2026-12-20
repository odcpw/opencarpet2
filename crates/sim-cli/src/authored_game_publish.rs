//! Publish one authored game graph with the current mission revisions.
use std::{io::Read, path::PathBuf, process::ExitCode};

use sim_core::{
    authored_world::AuthoredRuntimePackageResolver,
    game_packages::{PackageSetKind, package_set_kind},
    game_definition::{RuntimeFlowDefinition, WorkspaceStore, game_manifest::GameManifest},
};

pub(crate) fn run() -> ExitCode {
    match publish(std::env::args().skip(2)) {
        Ok(hash) => {
            println!("{}", serde_json::json!({"publication_hash": hash}));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("authored-game-publish: {error}");
            ExitCode::from(2)
        }
    }
}

fn publish(args: impl IntoIterator<Item = String>) -> Result<String, String> {
    const USAGE: &str = "usage: sim-cli authored-game-publish --game <manifest> (--flow <flow.json> | --flow-from-workspace <path>) [--expect <current hash>]";
    let mut game = None;
    let mut flow_path = None;
    let mut flow_workspace = None;
    let mut expected = None;
    let mut args = args.into_iter();
    while let Some(flag) = args.next() {
        let target = match flag.as_str() {
            "--game" => &mut game,
            "--flow" => &mut flow_path,
            "--flow-from-workspace" => &mut flow_workspace,
            "--expect" => &mut expected,
            _ => return Err(USAGE.into()),
        };
        if target.is_some() {
            return Err(format!("duplicate {flag}; {USAGE}"));
        }
        let value = args
            .next()
            .filter(|value| !value.is_empty() && !value.starts_with("--"))
            .ok_or_else(|| USAGE.to_owned())?;
        *target = Some(value);
    }
    let game = game.ok_or_else(|| USAGE.to_owned())?;
    if flow_path.is_some() == flow_workspace.is_some() {
        return Err(format!("choose exactly one flow source; {USAGE}"));
    }
    let manifest = GameManifest::read(PathBuf::from(game).as_path())?;
    let workspace = manifest
        .authored_game_workspace_path
        .ok_or("manifest must declare authored_game_workspace_path for publication")?;
    let flow: RuntimeFlowDefinition = if let Some(flow_path) = flow_path {
        let mut bytes = Vec::new();
        std::fs::File::open(&flow_path)
            .and_then(|file| file.take(1024 * 1024 + 1).read_to_end(&mut bytes))
            .map_err(|error| format!("read game flow {flow_path}: {error}"))?;
        if bytes.len() > 1024 * 1024 {
            return Err("game flow exceeds 1 MiB".into());
        }
        serde_json::from_slice(&bytes)
            .map_err(|error| format!("parse game flow {flow_path}: {error}"))?
    } else {
        let path = PathBuf::from(flow_workspace.expect("flow source checked"));
        let canonical = std::fs::canonicalize(&path)
            .map_err(|error| format!("resolve flow workspace {}: {error}", path.display()))?;
        let declared = manifest
            .packages
            .iter()
            .filter_map(|package| package.authored_workspace_path.as_ref())
            .any(|workspace| {
                std::fs::canonicalize(workspace).is_ok_and(|candidate| candidate == canonical)
            });
        if !declared {
            return Err("flow workspace must be declared by a package in the game manifest".into());
        }
        WorkspaceStore::open(&canonical)
            .active_definition()
            .map_err(|error| format!("read flow workspace {}: {error}", path.display()))?
            .runtime_flow()
            .cloned()
            .ok_or("flow workspace's active definition has no runtime flow")?
    };
    if flow.game_id().as_str() != manifest.game_id {
        return Err("game manifest ID does not match the publication flow".into());
    }
    if flow.bound_level_id() != flow.entry_level_id() {
        return Err("publication flow must be bound to its entry mission".into());
    }
    if manifest.packages.iter().any(|package| {
        package.owner_cache_path.is_some()
            || package.presentation_cache_path.is_some()
            || package.gameplay_cache_path.is_some()
    }) {
        return Err("authored publication cannot use MC2 package caches".into());
    }
    let inputs = manifest
        .packages
        .into_iter()
        .map(|package| {
            (
                PathBuf::from(package.package_dir),
                package.authored_workspace_path.map(PathBuf::from),
            )
        })
        .collect::<Vec<_>>();
    let roots = inputs
        .iter()
        .map(|(path, _)| path.clone())
        .collect::<Vec<_>>();
    if package_set_kind(&roots)? != PackageSetKind::Authored {
        return Err("publication requires authored packages".into());
    }
    AuthoredRuntimePackageResolver::publish_game(inputs, &workspace, flow, expected.as_deref())
}
