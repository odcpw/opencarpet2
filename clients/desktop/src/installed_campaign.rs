//! Headless install check. Exercise the runtime reset and first four turns of each
//! installed package without changing unlocks or creating a player profile.
use crate::manifest::ResolvedManifest;
use sim_core::{
    PlayerCommand,
    campaign::{
        CampaignSession,
        spec::{CampaignDefinition, CampaignSelection},
    },
    native_world::Mc2DispatchEvent,
};
use std::collections::BTreeSet;

pub(crate) fn check(manifest: &ResolvedManifest) -> Result<(), String> {
    let mut visited = BTreeSet::new();
    for package in &manifest.packages {
        let selection = CampaignDefinition::declared_selection(&package.package_dir)
            .map_err(|error| error.to_string())?;
        let internal = selection.internal_level;
        if CampaignSelection::ordinary(selection.external_level)
            .or_else(|| CampaignSelection::secret_destination(internal))
            != Some(selection)
            || !visited.insert(internal)
        {
            return Err(format!("Unexpected or duplicate mission {internal}"));
        }
        let cache = package
            .owner_cache_path
            .as_ref()
            .ok_or_else(|| format!("Missing environment for mission {internal}"))?;
        let mut session =
            CampaignSession::open_with_owner_cache(&package.package_dir, cache, selection)
                .map_err(|error| format!("Mission {internal} failed to open ({error})"))?;
        let tick = session.tick();
        for turn in 1..=4 {
            session.step(PlayerCommand::default(), 0);
            if let Some(error) = session
                .simulation()
                .dispatch_events()
                .iter()
                .find(|event| matches!(event, Mc2DispatchEvent::Error { .. }))
            {
                return Err(format!(
                    "Mission {internal} failed on turn {turn} ({error:?})"
                ));
            }
        }
        if session.tick() <= tick {
            return Err(format!("Mission {internal} stalled during startup"));
        }
    }
    if visited.len() != 30 {
        return Err("Expected 25 campaign missions and five secret missions".into());
    }
    println!("All 30 campaign missions opened and advanced");
    Ok(())
}
