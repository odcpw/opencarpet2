//! Player saves resume a validated world from its exact retained publication.
use super::{
    AuthoredMission, AuthoredRuntimePackageResolver, AuthoredSaveKind, AuthoredWorldAdapter,
};
use super::{
    replay::{CompactCampaignState, digest, invalid},
    world_state,
};
use crate::{
    game_definition::GameDefinition,
    game_runtime::{
        GameRuntime, RuntimeGuard, RuntimeIdentity, RuntimeMode, RuntimeTransitionError,
        world_save::{SavedCampaignProgress, decode_world},
    },
    game_session::SessionGuard,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use sim_definition::runtime_flow::SemanticLevelId;
use std::sync::Arc;

pub const AUTHORED_WORLD_SAVE_CONTRACT: &str = "authored-runtime-world/v1";
pub const MAX_AUTHORED_WORLD_SAVE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorldEnvelope {
    payload: WorldPayload,
    payload_sha256: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorldPayload {
    save_contract: String,
    paused: bool,
    level_id: SemanticLevelId,
    definition_hash: String,
    package_graph_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    authored_game_revision: Option<String>,
    progress: SavedCampaignProgress,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retained_campaign: Option<CompactCampaignState>,
    world: String,
}

#[derive(Deserialize)]
struct SaveHeader {
    payload: Contract,
}

#[derive(Deserialize)]
struct Contract {
    save_contract: String,
}

impl AuthoredRuntimePackageResolver {
    pub fn save_game_state(
        &self,
        runtime: &GameRuntime<AuthoredMission>,
        guard: RuntimeGuard,
        session_guard: SessionGuard,
    ) -> Result<Vec<u8>, RuntimeTransitionError> {
        runtime
            .validate_guard(guard)
            .map_err(Box::new)
            .map_err(RuntimeTransitionError::Guard)?;
        let identity = runtime.identity();
        if matches!(identity.mode, RuntimeMode::Title | RuntimeMode::Campaign) {
            return self.save_replay(runtime, guard, session_guard);
        }
        let session = runtime
            .session()
            .ok_or_else(|| invalid("world save requires a live mission"))?;
        session
            .completion_status(session_guard)
            .map_err(Box::new)
            .map_err(RuntimeTransitionError::SessionGuard)?;
        let definition = session.definition();
        let flow = definition
            .runtime_flow()
            .ok_or_else(|| invalid("saved mission has no flow"))?;
        let state = world_state::encode(session.backend()).map_err(invalid)?;
        if state.len().div_ceil(3) * 4 > MAX_AUTHORED_WORLD_SAVE_BYTES {
            return Err(invalid("authored world exceeds byte budget"));
        }
        let mut progress = runtime.saved_campaign_progress();
        let retained_campaign = progress
            .retained_campaign
            .take()
            .map(|parent| {
                let selected = parent
                    .selected_level_id
                    .as_ref()
                    .map(|level| self.definition_for_mission(level, &parent.definition))
                    .transpose()?;
                CompactCampaignState::from_campaign(parent, selected.as_deref())
            })
            .transpose()?;
        let payload = WorldPayload {
            save_contract: AUTHORED_WORLD_SAVE_CONTRACT.into(),
            paused: progress.paused,
            level_id: flow.bound_level_id().clone(),
            definition_hash: definition.definition_hash().to_owned(),
            package_graph_hash: definition.package_graph_hash().to_owned(),
            authored_game_revision: definition.authored_game_revision().map(str::to_owned),
            progress,
            retained_campaign,
            world: STANDARD.encode(state),
        };
        let encoded = serde_json::to_vec(&WorldEnvelope {
            payload_sha256: digest(&payload)?,
            payload,
        })
        .map_err(|error| invalid(error.to_string()))?;
        if encoded.len() > MAX_AUTHORED_WORLD_SAVE_BYTES {
            return Err(invalid("authored world exceeds byte budget"));
        }
        Ok(encoded)
    }

    pub fn load_game_state(
        &self,
        runtime: &mut GameRuntime<AuthoredMission>,
        guard: RuntimeGuard,
        session_id: u64,
        bytes: &[u8],
    ) -> Result<RuntimeIdentity, String> {
        runtime
            .preflight_title_transition(guard)
            .map_err(|error| error.to_string())?;
        if bytes.len() > MAX_AUTHORED_WORLD_SAVE_BYTES {
            return Err("authored world exceeds byte budget".into());
        }
        let header: SaveHeader =
            serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        let contract = header.payload.save_contract.as_str();
        if AuthoredSaveKind::from_contract(contract).is_some() {
            return self.load_replay(runtime, guard, session_id, bytes);
        }
        if contract != AUTHORED_WORLD_SAVE_CONTRACT {
            return Err("unsupported authored save contract".into());
        }
        let envelope: WorldEnvelope =
            serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        let mut payload = envelope.payload;
        if payload.paused != payload.progress.paused
            || digest(&payload).map_err(|e| e.to_string())? != envelope.payload_sha256
        {
            return Err("authored world checksum or pause state differs".into());
        }
        let definition = self.resolve_saved_world(
            &payload.level_id,
            &payload.definition_hash,
            &payload.package_graph_hash,
            payload.authored_game_revision.as_deref(),
        )?;
        if let Some(retained) = payload.retained_campaign {
            if payload.progress.retained_campaign.is_some() {
                return Err("authored world contains two retained campaign states".into());
            }
            let (parent, _) = retained.materialize(self)?;
            payload.progress.retained_campaign = Some(parent);
        }
        if let Some(parent) = payload.progress.retained_campaign_definition() {
            let level = parent
                .runtime_flow()
                .ok_or("saved parent has no flow")?
                .bound_level_id();
            self.resolve_saved_world(
                level,
                parent.definition_hash(),
                parent.package_graph_hash(),
                definition.authored_game_revision(),
            )?;
        }
        let package = Arc::clone(
            self.package(&payload.level_id)
                .map_err(|error| error.to_string())?,
        );
        let compressed = STANDARD
            .decode(payload.world)
            .map_err(|error| format!("read authored world: {error}"))?;
        let mission: world_state::StoredMission = decode_world(&compressed)?;
        runtime.restore_campaign_world(
            guard,
            session_id,
            definition,
            &AuthoredWorldAdapter,
            package,
            payload.progress,
            |candidate| mission.install(candidate.backend_mut()),
        )
    }

    fn resolve_saved_world(
        &self,
        level: &SemanticLevelId,
        definition: &str,
        package: &str,
        game_revision: Option<&str>,
    ) -> Result<Arc<GameDefinition>, String> {
        let definition = self
            .definition_by_hash(level, definition, game_revision)
            .map_err(|error| error.to_string())?;
        if definition.package_graph_hash() != package {
            return Err("saved mission package differs from its retained publication".into());
        }
        Ok(definition)
    }
}
