//! Definition-bound authored replay draft. Each accepted ten-byte input is one
//! fixed simulation turn; v1 paused frames have no gameplay/presentation
//! effect. Any future retained presentation operation requires a new version.
use crate::{
    PlayerCommand,
    authored_world::{AuthoredMission, AuthoredRuntimePackageResolver, session::ReplayAdapter},
    game_runtime::{
        CampaignMenuPhase, CampaignSaveState, CompletedLevelStatistics, DisplaySettings,
        GameRuntime, ReplayOperation, RuntimeGuard, RuntimeIdentity, RuntimeMode,
        RuntimeTransitionError,
    },
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sim_definition::runtime_flow::SemanticLevelId;
use std::sync::Arc;

const LEGACY_SAVE_CONTRACT: &str = "authored-runtime-replay/v1";
const DEFERRED_SAVE_CONTRACT: &str = "authored-runtime-replay/v2";
const PRE_BURST_SAVE_CONTRACT: &str = "authored-runtime-replay/v3";
const PRE_FIREBALL_IMPACT_CONTRACT: &str = "authored-runtime-replay/v4";
const PRE_GROUP_CENSUS_CONTRACT: &str = "authored-runtime-replay/v5";
const SAVE_CONTRACT: &str = "authored-runtime-replay/v6";
const LEGACY_MAP_CONTRACT: &str = "authored-runtime-map/v1";
const MAP_CONTRACT: &str = "authored-runtime-map/v2";
const PROGRAM_CONTRACT: &str = "authored-mission-fixed-step/v1";
const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_COMMANDS: usize = 1_000_000;

/// Distinguishes authored save envelopes before full runtime validation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthoredSaveKind {
    Map,
    Flight,
}

impl AuthoredSaveKind {
    /// Identify all current and supported historical authored save contracts.
    pub fn from_contract(contract: &str) -> Option<Self> {
        match contract {
            MAP_CONTRACT | LEGACY_MAP_CONTRACT => Some(Self::Map),
            SAVE_CONTRACT
            | PRE_GROUP_CENSUS_CONTRACT
            | PRE_FIREBALL_IMPACT_CONTRACT
            | PRE_BURST_SAVE_CONTRACT
            | DEFERRED_SAVE_CONTRACT
            | LEGACY_SAVE_CONTRACT => Some(Self::Flight),
            _ => None,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavePayload {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    cheats_used: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    debug_operations: Vec<(usize, sim_session::console::DebugCommand)>,
    save_contract: String,
    program_contract: String,
    level_id: SemanticLevelId,
    definition_hash: String,
    package_graph_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    authored_game_revision: Option<String>,
    completed_levels: Vec<SemanticLevelId>,
    level_statistics: Vec<CompletedLevelStatistics>,
    secret_flow: crate::game_runtime::secret_flow::SecretFlowState,
    retained_campaign: Option<CampaignSaveState>,
    free_play_all_missions: bool,
    display_settings: DisplaySettings,
    paused: bool,
    expected_tick: u64,
    commands: Vec<[u8; 10]>,
    state_receipt: [u8; 32],
    journal_receipt: [u8; 32],
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveEnvelope {
    payload: SavePayload,
    payload_sha256: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyMapPayload {
    save_contract: String,
    program_contract: String,
    state: CampaignSaveState,
    secret_flow: crate::game_runtime::secret_flow::SecretFlowState,
    display_settings: DisplaySettings,
    free_play_all_missions: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyMapEnvelope {
    payload: LegacyMapPayload,
    payload_sha256: String,
}

/// Map state retains only semantic campaign data and an exact immutable
/// definition identity. The package/workspace owner supplies its asset bytes.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CompactCampaignState {
    level_id: SemanticLevelId,
    definition_hash: String,
    package_graph_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    authored_game_revision: Option<String>,
    phase: CampaignMenuPhase,
    completed_level_id: Option<SemanticLevelId>,
    selected_level_id: Option<SemanticLevelId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    selected_definition: Option<CompactDefinitionIdentity>,
    completed_levels: Vec<SemanticLevelId>,
    level_statistics: Vec<CompletedLevelStatistics>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CompactDefinitionIdentity {
    definition_hash: String,
    package_graph_hash: String,
}

impl CompactCampaignState {
    pub(super) fn from_campaign(
        state: CampaignSaveState,
        selected: Option<&crate::game_definition::GameDefinition>,
    ) -> Result<Self, RuntimeTransitionError> {
        let selected_definition = match (&state.selected_level_id, selected) {
            (None, None) => None,
            (Some(level), Some(definition))
                if definition
                    .runtime_flow()
                    .is_some_and(|flow| flow.bound_level_id() == level)
                    && definition.authored_game_revision() == state.definition.authored_game_revision() =>
            {
                Some(CompactDefinitionIdentity {
                    definition_hash: definition.definition_hash().to_owned(),
                    package_graph_hash: definition.package_graph_hash().to_owned(),
                })
            }
            _ => {
                return Err(invalid(
                    "authored map selected definition differs from selected level",
                ));
            }
        };
        let flow = state
            .definition
            .runtime_flow()
            .ok_or_else(|| invalid("authored map has no flow"))?;
        Ok(Self {
            level_id: flow.bound_level_id().clone(),
            definition_hash: state.definition.definition_hash().to_owned(),
            package_graph_hash: state.definition.package_graph_hash().to_owned(),
            authored_game_revision: state.definition.authored_game_revision().map(str::to_owned),
            phase: state.phase,
            completed_level_id: state.completed_level_id,
            selected_level_id: state.selected_level_id,
            selected_definition,
            completed_levels: state.completed_levels,
            level_statistics: state.level_statistics,
        })
    }

    pub(super) fn materialize(
        self,
        resolver: &AuthoredRuntimePackageResolver,
    ) -> Result<
        (
            CampaignSaveState,
            Option<Arc<crate::game_definition::GameDefinition>>,
        ),
        String,
    > {
        let definition = resolver
            .definition_by_hash(&self.level_id, &self.definition_hash, self.authored_game_revision.as_deref())
            .map_err(|error| error.to_string())?;
        if definition.package_graph_hash() != self.package_graph_hash {
            return Err("authored map package content differs".into());
        }
        let selected = match (&self.selected_level_id, self.selected_definition) {
            (None, None) => None,
            (Some(level), Some(identity)) => {
                let selected = resolver
                    .definition_by_hash(level, &identity.definition_hash, self.authored_game_revision.as_deref())
                    .map_err(|error| error.to_string())?;
                if selected.package_graph_hash() != identity.package_graph_hash {
                    return Err("authored map selected package content differs".into());
                }
                Some(selected)
            }
            // Earlier v2 files had no separate selection identity.
            (Some(level), None) if level == &self.level_id => Some(Arc::clone(&definition)),
            (Some(level), None) => Some(
                resolver.definition_for_mission(level, &definition)
                    .map_err(|error| error.to_string())?,
            ),
            (None, Some(_)) => {
                return Err("authored map has selected identity without a selected level".into());
            }
        };
        Ok((
            CampaignSaveState {
                definition: definition.as_ref().clone(),
                phase: self.phase,
                completed_level_id: self.completed_level_id,
                selected_level_id: self.selected_level_id,
                completed_levels: self.completed_levels,
                level_statistics: self.level_statistics,
            },
            selected,
        ))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MapPayload {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    cheats_used: bool,

    save_contract: String,
    program_contract: String,
    state: CompactCampaignState,
    secret_flow: crate::game_runtime::secret_flow::SecretFlowState,
    display_settings: DisplaySettings,
    free_play_all_missions: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MapEnvelope {
    payload: MapPayload,
    payload_sha256: String,
}

pub(super) fn invalid(message: impl Into<String>) -> RuntimeTransitionError {
    RuntimeTransitionError::InvalidReplay {
        message: message.into(),
    }
}

pub(super) fn digest(payload: &impl Serialize) -> Result<String, RuntimeTransitionError> {
    let encoded = serde_json::to_vec(payload).map_err(|error| invalid(error.to_string()))?;
    Ok(format!("{:x}", Sha256::digest(encoded)))
}

impl AuthoredRuntimePackageResolver {
    pub fn save_replay(
        &self,
        runtime: &GameRuntime<AuthoredMission>,
        guard: RuntimeGuard,
        session_guard: crate::game_session::SessionGuard,
    ) -> Result<Vec<u8>, RuntimeTransitionError> {
        runtime
            .validate_guard(guard)
            .map_err(Box::new)
            .map_err(RuntimeTransitionError::Guard)?;
        let identity = runtime.identity();
        if matches!(identity.mode, RuntimeMode::Title | RuntimeMode::Campaign) {
            if session_guard.generation != 0 || session_guard.expected_tick != 0 {
                return Err(invalid("map save cannot carry an active session guard"));
            }
            let state = if identity.mode == RuntimeMode::Campaign {
                runtime
                    .campaign_save_state()
                    .ok_or_else(|| invalid("campaign map is absent"))?
            } else {
                let definition = match runtime.menu_transition_definition() {
                    Some(definition) => definition,
                    None => self.definition(self.flow().entry_level_id())?,
                };
                let flow = definition.runtime_flow().ok_or_else(|| invalid("authored title has no flow"))?;
                CampaignSaveState {
                    selected_level_id: flow
                        .entries()
                        .iter()
                        .find(|entry| !runtime.completed_levels().contains(entry.level_id()))
                        .map(|entry| entry.level_id().clone()),
                    definition: definition.as_ref().clone(),
                    phase: CampaignMenuPhase::MissionSelect,
                    completed_level_id: None,
                    completed_levels: runtime.completed_levels().to_vec(),
                    level_statistics: runtime.completed_level_statistics().to_vec(),
                }
            };
            let selected = if identity.mode == RuntimeMode::Campaign {
                runtime.campaign_selected_definition()
            } else {
                state
                    .selected_level_id
                    .as_ref()
                    .map(|level| self.definition_for_mission(level, &state.definition))
                    .transpose()?
            };
            let payload = MapPayload {
                cheats_used: runtime.cheats_used(),
                save_contract: MAP_CONTRACT.into(),
                program_contract: PROGRAM_CONTRACT.into(),
                state: CompactCampaignState::from_campaign(state, selected.as_deref())?,
                secret_flow: runtime.secret_flow_state().clone(),
                display_settings: identity.display_settings,
                free_play_all_missions: runtime.authored_map_free_play(),
            };
            let encoded = serde_json::to_vec(&MapEnvelope {
                payload_sha256: digest(&payload)?,
                payload,
            })
            .map_err(|error| invalid(error.to_string()))?;
            if encoded.len() > MAX_BYTES {
                return Err(invalid("authored map exceeds byte budget"));
            }
            return Ok(encoded);
        }
        if !matches!(identity.mode, RuntimeMode::Playing | RuntimeMode::Paused) {
            return Err(invalid("authored save requires Playing or Paused"));
        }
        let session = runtime
            .session()
            .ok_or_else(|| invalid("authored session is absent"))?;
        session
            .completion_status(session_guard)
            .map_err(Box::new)
            .map_err(RuntimeTransitionError::SessionGuard)?;
        let flow = session
            .definition()
            .runtime_flow()
            .ok_or_else(|| invalid("authored definition lost its flow"))?;
        let backend = session.backend();
        if backend.input_history().len() > MAX_COMMANDS {
            return Err(invalid("authored replay is too long"));
        }
        let payload = SavePayload {
            cheats_used: runtime.cheats_used(),
            debug_operations: backend.debug_history.clone(),
            save_contract: if backend.legacy_initial_pickup_phase {
                LEGACY_SAVE_CONTRACT
            } else if backend.legacy_deferred_reclaim {
                DEFERRED_SAVE_CONTRACT
            } else if backend.legacy_missing_death_burst {
                PRE_BURST_SAVE_CONTRACT
            } else if backend.legacy_missing_fireball_impact {
                PRE_FIREBALL_IMPACT_CONTRACT
            } else if backend.legacy_grouped_flying_census {
                PRE_GROUP_CENSUS_CONTRACT
            } else {
                SAVE_CONTRACT
            }
            .into(),
            program_contract: PROGRAM_CONTRACT.into(),
            level_id: flow.bound_level_id().clone(),
            definition_hash: session.definition().definition_hash().to_owned(),
            package_graph_hash: session.definition().package_graph_hash().to_owned(),
            authored_game_revision: session.definition().authored_game_revision().map(str::to_owned),
            completed_levels: runtime.completed_levels().to_vec(),
            level_statistics: runtime.completed_level_statistics().to_vec(),
            secret_flow: runtime.secret_flow_state().clone(),
            retained_campaign: runtime.retained_campaign().cloned(),
            free_play_all_missions: runtime.authored_map_free_play(),
            display_settings: identity.display_settings,
            paused: identity.mode == RuntimeMode::Paused,
            expected_tick: session.identity().tick,
            commands: backend.input_history().to_vec(),
            state_receipt: *backend.receipt(),
            journal_receipt: backend.journal_receipt(),
        };
        if payload.expected_tick != payload.commands.len() as u64 {
            return Err(invalid("a full-mission replay requires input history from mission entry"));
        }
        let encoded = serde_json::to_vec(&SaveEnvelope {
            payload_sha256: digest(&payload)?,
            payload,
        })
        .map_err(|error| invalid(error.to_string()))?;
        if encoded.len() > MAX_BYTES {
            return Err(invalid("authored replay exceeds byte budget"));
        }
        Ok(encoded)
    }

    pub fn load_replay(
        &self,
        runtime: &mut GameRuntime<AuthoredMission>,
        guard: RuntimeGuard,
        session_id: u64,
        bytes: &[u8],
    ) -> Result<RuntimeIdentity, String> {
        runtime
            .validate_guard(guard)
            .map_err(|error| error.to_string())?;
        if runtime.identity().mode != RuntimeMode::Title {
            return Err("authored replay requires Title".into());
        }
        if bytes.len() > MAX_BYTES {
            return Err("authored replay exceeds byte budget".into());
        }
        let value: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        let contract = value
            .get("payload")
            .and_then(|p| p.get("save_contract"))
            .and_then(serde_json::Value::as_str);
        if contract.and_then(AuthoredSaveKind::from_contract) == Some(AuthoredSaveKind::Map) {
            let (state, selected, secret_flow, display, free_play, cheats_used) = if contract
                == Some(MAP_CONTRACT)
            {
                let save: MapEnvelope =
                    serde_json::from_value(value).map_err(|error| error.to_string())?;
                let payload = save.payload;
                if payload.program_contract != PROGRAM_CONTRACT
                    || digest(&payload).map_err(|error| error.to_string())? != save.payload_sha256
                    || !(16..=40).contains(&payload.display_settings.viewport_size)
                    || payload.display_settings.resolution_mode > 2
                {
                    return Err("authored map contract, digest or limits are invalid".into());
                }
                let (state, selected) = payload.state.materialize(self)?;
                (
                    state,
                    selected,
                    payload.secret_flow,
                    payload.display_settings,
                    payload.free_play_all_missions,
                    payload.cheats_used,
                )
            } else {
                let save: LegacyMapEnvelope =
                    serde_json::from_value(value).map_err(|error| error.to_string())?;
                let mut payload = save.payload;
                if payload.program_contract != PROGRAM_CONTRACT
                    || digest(&payload).map_err(|error| error.to_string())? != save.payload_sha256
                    || !(16..=40).contains(&payload.display_settings.viewport_size)
                    || payload.display_settings.resolution_mode > 2
                {
                    return Err("authored map contract, digest or limits are invalid".into());
                }
                let level = payload
                    .state
                    .definition
                    .runtime_flow()
                    .ok_or("authored map has no flow")?
                    .bound_level_id()
                    .clone();
                let installed = self
                    .definition_by_hash(&level, payload.state.definition.definition_hash(), None)
                    .map_err(|error| error.to_string())?;
                if installed.package_graph_hash() != payload.state.definition.package_graph_hash() {
                    return Err("authored map package content differs".into());
                }
                let selected = match payload.state.selected_level_id.as_ref() {
                    Some(selected) if selected == &level => Some(Arc::clone(&installed)),
                    Some(selected) => Some(
                        self.definition_for_mission(selected, &installed)
                            .map_err(|error| error.to_string())?,
                    ),
                    None => None,
                };
                payload.state.definition = installed.as_ref().clone();
                (
                    payload.state,
                    selected,
                    payload.secret_flow,
                    payload.display_settings,
                    payload.free_play_all_missions,
                    false,
                )
            };
            // All envelope, digest and package resolution checks precede the
            // runtime's own atomic campaign validation and replacement.
            runtime
                .restore_campaign_resolved(guard, state, secret_flow, free_play, |_, level| {
                    let selected = selected
                        .as_ref()
                        .ok_or_else(|| invalid("saved map selection is absent"))?;
                    if selected
                        .runtime_flow()
                        .is_none_or(|flow| flow.bound_level_id() != level)
                    {
                        return Err(invalid("saved map selection identity differs"));
                    }
                    Ok(Arc::clone(selected))
                })
                .map_err(|error| error.to_string())?;
            runtime.restore_authored_map_options(display, free_play);
            runtime.restore_cheats_used(cheats_used);
            return Ok(runtime.identity());
        }
        let save: SaveEnvelope =
            serde_json::from_value(value).map_err(|error| error.to_string())?;
        let payload = save.payload;
        if AuthoredSaveKind::from_contract(&payload.save_contract) != Some(AuthoredSaveKind::Flight)
            || payload.program_contract != PROGRAM_CONTRACT
            || digest(&payload).map_err(|error| error.to_string())? != save.payload_sha256
            || payload.commands.len() > MAX_COMMANDS
            || payload.expected_tick != payload.commands.len() as u64
            || !(16..=40).contains(&payload.display_settings.viewport_size)
            || payload.display_settings.resolution_mode > 2
        {
            return Err("authored replay contract, digest or limits are invalid".into());
        }
        let package = Arc::clone(
            self.package(&payload.level_id)
                .map_err(|error| error.to_string())?,
        );
        let definition = self
            .definition_by_hash(&payload.level_id, &payload.definition_hash, payload.authored_game_revision.as_deref())
            .map_err(|error| error.to_string())?;
        if definition.definition_hash() != payload.definition_hash
            || definition.package_graph_hash() != payload.package_graph_hash
        {
            return Err("authored replay definition or package content differs".into());
        }
        GameRuntime::<AuthoredMission>::validate_secret_restore_fields(
            &definition,
            &payload.secret_flow,
            payload.retained_campaign.as_ref(),
            &payload.completed_levels,
            &payload.level_statistics,
            payload.free_play_all_missions,
        )
        .map_err(|error| error.to_string())?;
        let legacy_save = payload.save_contract == LEGACY_SAVE_CONTRACT;
        let legacy_deferred_reclaim = matches!(
            payload.save_contract.as_str(),
            LEGACY_SAVE_CONTRACT | DEFERRED_SAVE_CONTRACT
        );
        let legacy_missing_death_burst = !matches!(payload.save_contract.as_str(), SAVE_CONTRACT | PRE_GROUP_CENSUS_CONTRACT | PRE_FIREBALL_IMPACT_CONTRACT);
        let legacy_missing_fireball_impact = !matches!(payload.save_contract.as_str(), SAVE_CONTRACT | PRE_GROUP_CENSUS_CONTRACT);
        let legacy_grouped_flying_census = payload.save_contract != SAVE_CONTRACT;
        if payload.debug_operations.iter().any(|(index, _)| *index > payload.commands.len())
            || payload.debug_operations.windows(2).any(|pair| pair[0].0 > pair[1].0)
        {
            return Err("Invalid authored debug operation order".into());
        }
        let expected_tick = payload.expected_tick;
        let expected_state = payload.state_receipt;
        let expected_journal = payload.journal_receipt;
        let secret_flow = payload.secret_flow;
        let retained_campaign = payload.retained_campaign;
        let free_play = payload.free_play_all_missions;
        let display = payload.display_settings;
        // A short-lived pre-v2 build wrote source-cadence sessions with the
        // v1 tag. Reconstruct each interpretation on an isolated candidate;
        // neither may replace the runtime unless both recorded receipts match.
        let rules: &[bool] = if legacy_save {
            &[true, false]
        } else {
            &[false]
        };
        let mut last_error = None;
        let mut restored = false;
        for &legacy_initial_pickup_phase in rules {
            let mut debug = payload.debug_operations.iter().peekable();
            let mut operations = Vec::with_capacity(payload.commands.len() + payload.debug_operations.len());
            for index in 0..=payload.commands.len() {
                while let Some((_, cheat)) = debug.next_if(|(boundary, _)| *boundary == index) {
                    operations.push(ReplayOperation::DebugCheat { cheat: *cheat });
                }
                if let Some(bytes) = payload.commands.get(index) {
                    operations.push(ReplayOperation::Step { command: PlayerCommand::from_bytes(*bytes) });
                }
            }
            let result = runtime.restore_playing_resolved(
                guard,
                Arc::clone(&definition),
                &ReplayAdapter {
                    legacy_initial_pickup_phase,
                    legacy_deferred_reclaim,
                    legacy_missing_death_burst,
                    legacy_missing_fireball_impact,
                    legacy_grouped_flying_census,
                },
                session_id,
                operations,
                payload.paused,
                display,
                payload.completed_levels.clone(),
                payload.level_statistics.clone(),
                |_| Ok(Arc::clone(&package)),
                |_| Ok(()),
                |_, _| Ok(()),
                |session| {
                    if session.identity().tick != expected_tick
                        || *session.backend().receipt() != expected_state
                        || session.backend().journal_receipt() != expected_journal
                    {
                        return Err(invalid(
                            "authored replay state or event/audio receipt differs",
                        ));
                    }
                    Ok(())
                },
                |_, _, _| {},
                |_, _| Ok(()),
                |_| {},
            );
            match result {
                Ok(_) => {
                    restored = true;
                    break;
                }
                Err(error) => last_error = Some(error.to_string()),
            }
        }
        if !restored {
            return Err(
                last_error.unwrap_or_else(|| "authored replay has no compatible rules".into())
            );
        }
        runtime
            .restore_secret_flow_state(secret_flow, retained_campaign, free_play)
            .map_err(|error| error.to_string())?;
        runtime.restore_authored_map_options(display, free_play);
        runtime.restore_cheats_used(payload.cheats_used);
        Ok(runtime.identity())
    }
}

#[cfg(test)]
#[path = "replay_tests.rs"]
mod tests;
