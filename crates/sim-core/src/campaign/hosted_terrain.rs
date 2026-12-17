//! Adapter between qualified Day reset terrain and bounded authored content.

use std::sync::Arc;

use sim_definition::{
    DefinitionError, DefinitionErrorCode, GameDefinition,
    authored_world::{AuthoredTerrain, PlayerStart},
    hosted_terrain::HostedTerrainContext,
};

use super::{CampaignSession, spec::CampaignDefinition};
use crate::native_world::{MapType, NativeWorldError};

#[derive(Clone, Debug)]
pub(super) struct HostedTerrain {
    source: Arc<HostedTerrainContext>,
    terrain: AuthoredTerrain,
    start: Option<PlayerStart>,
}

impl HostedTerrain {
    pub(super) fn prepare(
        campaign: &CampaignSession,
        definition: &GameDefinition,
    ) -> Result<Option<Self>, NativeWorldError> {
        if !definition.has_mc2_hosted_terrain() {
            return Ok(None);
        }
        // Mission retry may promote an already authored reset into the entry
        // carrier. Reuse its qualified source instead of validating against the
        // painted terrain, which now contains the authored material selectors.
        let source = if let Some(existing) = &campaign.published_terrain {
            Arc::clone(&existing.source)
        } else {
            Arc::new(context(campaign)?)
        };
        let terrain = source
            .materialize(definition)
            .map_err(|error| NativeWorldError::new(error.to_string()))?;
        let start = definition
            .level_definition()
            .and_then(|level| level.hosted_terrain_edits())
            .and_then(|edits| edits.player_start());
        Ok(Some(Self {
            source,
            terrain,
            start,
        }))
    }

    pub(super) fn install(&self, campaign: &mut CampaignSession) -> Result<(), NativeWorldError> {
        let simulation = campaign.simulation_mut();
        let planes = simulation.canonical_terrain_mut().disaster_parts().0;
        planes.ground_heights.copy_from_slice(&self.terrain.ground);
        planes.terrain_types.copy_from_slice(&self.terrain.material);
        planes.shading.copy_from_slice(
            self.terrain
                .shade
                .as_deref()
                .expect("qualified Day shading"),
        );
        if let Some(start) = self.start {
            simulation.apply_hosted_start(start)?;
        }
        Ok(())
    }
}

/// Preflight a Day host using the same package and environment as the game.
pub fn hosted_terrain_context(
    package: &std::path::Path,
    owner_cache: Option<&std::path::Path>,
    definition: &GameDefinition,
) -> sim_definition::Result<Option<HostedTerrainContext>> {
    let Some(owner_cache) = owner_cache else {
        return Ok(None);
    };
    if definition.authored_world_edits().is_some()
        || !owner_cache.join("materials/descriptor.json").is_file()
    {
        return Ok(None);
    }
    let invalid = |message: String| DefinitionError {
        code: DefinitionErrorCode::DependencyFailed,
        path_or_id: "world.terrain".into(),
        message,
    };
    let selection = CampaignDefinition::declared_selection(package)
        .map_err(|error| invalid(error.to_string()))?;
    if selection.map_type_id != MapType::Day.id() {
        return Ok(None);
    }
    let campaign = CampaignSession::open_with_owner_cache(package, owner_cache, selection)
        .map_err(|error| invalid(error.to_string()))?;
    if !definition.artifacts().iter().any(|artifact| {
        artifact.id == "campaign.package" && artifact.sha256 == campaign.definition().package_sha256
    }) {
        return Err(invalid(
            "host terrain does not match the loaded definition".into(),
        ));
    }
    context(&campaign)
        .map(Some)
        .map_err(|error| invalid(error.to_string()))
}

fn context(campaign: &CampaignSession) -> Result<HostedTerrainContext, NativeWorldError> {
    let simulation = campaign.simulation();
    let live = simulation.canonical_terrain();
    if live.map_type() != MapType::Day || live.voxel_world().is_some() {
        return Err(NativeWorldError::new(
            "authored campaign terrain requires the Day planar world",
        ));
    }
    let source = live.planes();
    let mut protected: Box<[_]> = source
        .angles
        .iter()
        .map(|flags| flags & 0x80 != 0)
        .collect();
    let mut protect = |x: u16, y: u16| {
        // Protect the source placement's neighborhood, including vertices
        // interpolated by nearby actors and terrain subtractions.
        for dy in -2_i16..=2 {
            for dx in -2_i16..=2 {
                let x = x.wrapping_add_signed(dx) as u8;
                let y = y.wrapping_add_signed(dy) as u8;
                protected[usize::from(y) * 256 + usize::from(x)] = true;
            }
        }
    };
    let player = &simulation.state;
    for row in simulation
        .entities()
        .iter()
        .filter(|row| row.active && row.index != player.entity_index)
    {
        protect(row.position.x >> 8, row.position.y >> 8);
    }
    for row in campaign.definition().level_definition().entities() {
        protect(row.position().x, row.position().y);
    }
    let terrain = AuthoredTerrain {
        ground: source.ground_heights.clone(),
        material: source.terrain_types.clone(),
        shade: Some(source.shading.clone()),
        angles: Some(source.angles.clone()),
        water: None,
        ceiling: None,
    };
    Ok(HostedTerrainContext {
        package_sha256: campaign.definition().package_sha256.clone(),
        terrain,
        protected,
        default_start: PlayerStart {
            x: player.position.x,
            y: player.position.y,
            z: player.position.z,
            yaw: player.yaw.rem_euclid(2048),
            pitch: (player.display_pitch.wrapping_add(1024) & 2047) - 1024,
        },
    })
}
