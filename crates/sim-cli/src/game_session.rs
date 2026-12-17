//! One local JSONL transport for the existing campaign runtime authority.
//! No gameplay, content resolution or replay implementation lives here.

use serde::Deserialize;
use serde_json::{Value, json};
use sim_core::authored_world::MAX_AUTHORED_WORLD_SAVE_BYTES;
use sim_core::campaign::backend::{
    CampaignBackendError, MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES, MAX_MC2_WORLD_SAVE_BYTES, Mc2CampaignBackend,
    Mc2CampaignInputs, Mc2CampaignReplaySaveError, Mc2RuntimePackageResolver,
};
use sim_core::game_definition::{SemanticId, default_catalog};
use sim_core::game_runtime::{
    CampaignMenuCommand, GAME_RUNTIME_CONTRACT, GameRuntime, OpenLevelError, PausedFrameError,
    RuntimeGuard, RuntimeMode, RuntimeTransitionError,
};
use sim_core::game_session::{
    ActorPageRequest, CampaignSnapshot, ECONOMY_EVENT_IDS, GAME_SESSION_CONTRACT, GameCommand,
    GameSession, GameSessionAssetError, GameSessionError, MAX_OBJECTIVE_STAGES,
    MAX_TERRAIN_WINDOW_SIDE, SessionGuard, SessionObservation, TERRAIN_GRID_SIDE,
    TerrainWindowRequest,
};
use std::fs::File;
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
#[path = "game_session/authored_stream.rs"]
mod authored_stream;
mod discovery;
#[cfg(test)]
mod discovery_tests;

const CONTRACT: &str = "carpet-flight-command-stream/v1";
const MAX_REQUEST_BYTES: usize = 64 * 1024;
const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const MAX_PAGE: usize = 100;
pub(super) const MAX_PACKAGES: usize = 64;

pub(super) fn publish_replay(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut staging = tempfile::NamedTempFile::with_prefix_in(".campaign-save-", directory)?;
    staging.write_all(bytes)?;
    staging.as_file().sync_all()?;
    staging.persist_noclobber(path)?;
    Ok(())
}

fn read_save(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take((limit + 1) as u64).read_to_end(&mut bytes))
        .map_err(|error| StreamError::new("LOAD_IO_ERROR", error))?;
    if bytes.len() > limit {
        return Err(StreamError::new(
            "REPLAY_TOO_LARGE",
            "save exceeds byte limit",
        ));
    }
    Ok(bytes)
}

pub(crate) fn capabilities() -> Value {
    json!({
        "transport": "stdin_stdout_jsonl", "contract": CONTRACT,
        "instances": "one_process_owned_runtime", "mutation": "guarded_runtime_and_session",
        "entry": "sim-cli game session",
        "first_request": {"contract": CONTRACT, "id": "1", "command": {"operation": "discover"}},
        "limits": {"request_bytes": MAX_REQUEST_BYTES, "response_bytes": MAX_RESPONSE_BYTES,
            "page_size": MAX_PAGE, "packages": MAX_PACKAGES, "queued_commands": 0,
            "replay_bytes": MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES,
            "world_save_bytes": MAX_MC2_WORLD_SAVE_BYTES,
            "authored_save_bytes": MAX_AUTHORED_WORLD_SAVE_BYTES},
    })
}

/// Decimal strings round-trip the authoritative u64 identities without losing
/// precision in JSON clients. Numeric JSON identities are deliberately refused.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(try_from = "String")]
struct Decimal(u64);

impl TryFrom<String> for Decimal {
    type Error = &'static str;
    fn try_from(value: String) -> std::result::Result<Self, Self::Error> {
        if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err("expected an unsigned decimal string");
        }
        value.parse().map(Self).map_err(|_| "decimal exceeds u64")
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RuntimeGuardInput {
    runtime_id: Decimal,
    generation: Decimal,
}

impl From<RuntimeGuardInput> for RuntimeGuard {
    fn from(value: RuntimeGuardInput) -> Self {
        Self {
            runtime_id: value.runtime_id.0,
            generation: value.generation.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SessionGuardInput {
    session_id: Decimal,
    generation: Decimal,
    expected_tick: Decimal,
}

impl From<SessionGuardInput> for SessionGuard {
    fn from(value: SessionGuardInput) -> Self {
        Self {
            session_id: value.session_id.0,
            generation: value.generation.0,
            expected_tick: value.expected_tick.0,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PackageInput {
    pub(super) package: PathBuf,
    pub(super) owner_cache: Option<PathBuf>,
    pub(super) authored_workspace: Option<PathBuf>,
    pub(super) gameplay_cache_path: Option<PathBuf>,
}

impl From<PackageInput> for Mc2CampaignInputs {
    fn from(input: PackageInput) -> Self {
        Self {
            package_root: input.package,
            owner_cache: input.owner_cache,
            dynamic_lighting_enabled: true,
            authored_workspace: input.authored_workspace,
            castle_gameplay_cache: input.gameplay_cache_path,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    contract: String,
    id: String,
    command: Value,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Discover,
    Identity,
    /// Bind the installed semantic flow and enter Loading. Opening its pending
    /// level is separate, just as it is for the native gameplay consumer.
    Open {
        guard: RuntimeGuardInput,
        packages: Option<Vec<PackageInput>>,
    },
    OpenPending {
        guard: RuntimeGuardInput,
    },
    Snapshot {
        session_guard: SessionGuardInput,
        cursor: Option<String>,
        limit: Option<usize>,
    },
    Actors {
        session_guard: SessionGuardInput,
        offset: Option<u32>,
        limit: Option<usize>,
    },
    Objectives {
        session_guard: SessionGuardInput,
    },
    PresentationAsset {
        session_guard: SessionGuardInput,
        semantic_id: SemanticId,
    },
    Economy {
        session_guard: SessionGuardInput,
        offset: Option<u32>,
        limit: Option<usize>,
    },
    TerrainWindow {
        session_guard: SessionGuardInput,
        x: u16,
        y: u16,
        width: u16,
        height: u16,
    },
    Describe {
        cursor: Option<String>,
        limit: Option<usize>,
    },
    Events {
        session_guard: SessionGuardInput,
        cursor: Decimal,
        limit: usize,
    },
    Step {
        guard: RuntimeGuardInput,
        session_guard: SessionGuardInput,
        input: GameCommand,
    },
    Pause {
        guard: RuntimeGuardInput,
    },
    Resume {
        guard: RuntimeGuardInput,
    },
    PausedFrame {
        guard: RuntimeGuardInput,
        session_guard: SessionGuardInput,
    },
    Completion {
        session_guard: SessionGuardInput,
    },
    AcceptTransition {
        guard: RuntimeGuardInput,
        session_guard: SessionGuardInput,
    },
    CampaignMenu {
        guard: RuntimeGuardInput,
        input: CampaignMenuCommand,
    },
    Save {
        guard: RuntimeGuardInput,
        session_guard: Option<SessionGuardInput>,
        path: PathBuf,
    },
    /// Explicit development export; normal saves retain the live world.
    SaveReplay {
        guard: RuntimeGuardInput,
        session_guard: Option<SessionGuardInput>,
        path: PathBuf,
    },
    Load {
        guard: RuntimeGuardInput,
        packages: Option<Vec<PackageInput>>,
        path: PathBuf,
    },
    Close {
        guard: RuntimeGuardInput,
        session_guard: SessionGuardInput,
    },
    Shutdown {
        guard: RuntimeGuardInput,
    },
}

#[derive(Debug)]
struct StreamError {
    code: &'static str,
    message: String,
    details: Option<Value>,
}
type Result<T> = std::result::Result<T, StreamError>;

impl StreamError {
    fn new(code: &'static str, message: impl ToString) -> Self {
        // Error messages may originate in an input path or a rejected JSON
        // string. Keep the error response bounded as well as successful pages.
        Self {
            code,
            message: message.to_string().chars().take(2048).collect(),
            details: None,
        }
    }
}

impl From<GameSessionAssetError> for StreamError {
    fn from(error: GameSessionAssetError) -> Self {
        match error {
            GameSessionAssetError::Guard(error) => StreamError::new(error.code.as_str(), error),
            GameSessionAssetError::Definition(error) => {
                StreamError::new(error.code.as_str(), error)
            }
        }
    }
}

impl From<RuntimeTransitionError> for StreamError {
    fn from(error: RuntimeTransitionError) -> Self {
        let code = match &error {
            RuntimeTransitionError::Guard(error) => error.code.as_str(),
            RuntimeTransitionError::SessionGuard(error) => error.code.as_str(),
            RuntimeTransitionError::InvalidRuntimeId => "INVALID_RUNTIME_ID",
            RuntimeTransitionError::InvalidMode { .. } => "INVALID_RUNTIME_MODE",
            RuntimeTransitionError::InvalidRuntimeFlow { .. } => "INVALID_RUNTIME_FLOW",
            RuntimeTransitionError::InvalidNextDefinition { .. } => "INVALID_NEXT_DEFINITION",
            RuntimeTransitionError::InvalidReplay { .. } => "INVALID_REPLAY",
            RuntimeTransitionError::CompletionNotReady => "COMPLETION_NOT_READY",
            RuntimeTransitionError::InvalidCompletion { .. } => "INVALID_COMPLETION",
            RuntimeTransitionError::GenerationExhausted => "GENERATION_EXHAUSTED",
        };
        Self::new(code, error)
    }
}

impl From<GameSessionError<CampaignBackendError>> for StreamError {
    fn from(error: GameSessionError<CampaignBackendError>) -> Self {
        let details = match &error {
            GameSessionError::Backend(CampaignBackendError::CursorBeyondHead {
                head,
                requested,
            }) => Some(
                json!({"event_head": head.to_string(), "requested_cursor": requested.to_string()}),
            ),
            GameSessionError::Backend(CampaignBackendError::CursorExpired {
                first_available,
                requested,
            }) => Some(
                json!({"first_available_cursor": first_available.to_string(), "requested_cursor": requested.to_string()}),
            ),
            _ => None,
        };
        let code = match &error {
            GameSessionError::Guard(error) => error.code.as_str(),
            GameSessionError::Backend(error) => match error {
                CampaignBackendError::CursorBeyondHead { .. } => "CURSOR_BEYOND_HEAD",
                CampaignBackendError::CursorExpired { .. } => "CURSOR_EXPIRED",
                CampaignBackendError::StepRejected { .. } => "STEP_REJECTED",
                CampaignBackendError::Definition(error) => error.code.as_str(),
                _ => "CAMPAIGN_BACKEND_ERROR",
            },
        };
        let mut error = Self::new(code, error);
        error.details = details;
        error
    }
}

impl From<Mc2CampaignReplaySaveError> for StreamError {
    fn from(error: Mc2CampaignReplaySaveError) -> Self {
        match error {
            Mc2CampaignReplaySaveError::Runtime(error) => error.into(),
            Mc2CampaignReplaySaveError::Definition(error) => Self::new(error.code.as_str(), error),
            error => Self::new("REPLAY_ERROR", error),
        }
    }
}

struct Stream {
    runtime: GameRuntime<Mc2CampaignBackend>,
    resolver: Option<Mc2RuntimePackageResolver>,
    authored: Option<authored_stream::AuthoredStream>,
    manifest_packages: Option<Vec<PackageInput>>,
    manifest_game_id: Option<String>,
    manifest_authored_game_workspace: Option<PathBuf>,
}

impl Stream {
    fn new() -> Self {
        Self {
            runtime: GameRuntime::title(1).expect("nonzero local runtime identity"),
            resolver: None,
            authored: None,
            manifest_packages: None,
            manifest_game_id: None,
            manifest_authored_game_workspace: None,
        }
    }

    fn resolver(&self) -> Result<&Mc2RuntimePackageResolver> {
        self.resolver.as_ref().ok_or_else(|| {
            StreamError::new(
                "MISSING_PACKAGE_SET",
                "open with packages before using campaign operations",
            )
        })
    }

    fn session(&self, guard: SessionGuardInput) -> Result<&GameSession<Mc2CampaignBackend>> {
        let session = self.runtime.session().ok_or_else(|| {
            StreamError::new(
                "INVALID_RUNTIME_MODE",
                "operation requires Playing or Paused",
            )
        })?;
        session
            .completion_status(guard.into())
            .map_err(|error| StreamError::new(error.code.as_str(), error))?;
        Ok(session)
    }

    fn validate_runtime(&self, guard: RuntimeGuardInput) -> Result<()> {
        let expected = self.runtime.identity();
        if guard.runtime_id.0 != expected.runtime_id {
            return Err(StreamError::new(
                "RUNTIME_MISMATCH",
                "runtime_id does not identify this process-owned instance",
            ));
        }
        if guard.generation.0 != expected.generation {
            return Err(StreamError::new(
                "GENERATION_MISMATCH",
                "runtime generation is stale; read identity",
            ));
        }
        Ok(())
    }

    fn require_title(&self, guard: RuntimeGuardInput) -> Result<()> {
        self.validate_runtime(guard)?;
        if self.runtime.identity().mode != RuntimeMode::Title {
            return Err(StreamError::new(
                "INVALID_RUNTIME_MODE",
                "open/load requires Title; close active gameplay first",
            ));
        }
        Ok(())
    }

    fn load_packages(packages: Vec<PackageInput>) -> Result<Mc2RuntimePackageResolver> {
        if packages.is_empty() || packages.len() > MAX_PACKAGES {
            return Err(StreamError::new(
                "INVALID_PACKAGE_COUNT",
                "packages must contain 1..64 installed package bindings",
            ));
        }
        Mc2RuntimePackageResolver::load(packages.into_iter().map(Mc2CampaignInputs::from))
        .map_err(|error| StreamError::new(error.code.as_str(), error))
    }

    fn dispatch(&mut self, command: Command) -> Result<Value> {
        if let Some(authored) = &mut self.authored {
            return authored.dispatch(command, self.manifest_game_id.as_deref());
        }
        match command {
            Command::Discover => {
                let kind = if self.resolver.is_some() {
                    Some(sim_core::authored_world::PackageSetKind::Mc2)
                } else {
                    self.manifest_packages.as_ref().and_then(|packages| {
                        let roots = packages.iter().map(|p| p.package.clone()).collect::<Vec<_>>();
                        sim_core::authored_world::package_set_kind(&roots).ok()
                    })
                };
                Ok(discovery::describe(
                    self.runtime.identity(),
                    self.resolver.as_ref().map(Mc2RuntimePackageResolver::flow),
                    kind,
                ))
            }
            Command::Identity => Ok(json!(self.runtime.identity())),
            Command::Open { guard, packages } => {
                self.require_title(guard)?;
                let packages = packages.or_else(|| self.resolver.is_none().then(|| self.manifest_packages.clone()).flatten());
                if let Some(inputs) = packages.as_ref() {
                    let roots=inputs.iter().map(|input|input.package.clone()).collect::<Vec<_>>();
                    if sim_core::authored_world::package_set_kind(&roots).map_err(|error|StreamError::new("PACKAGE_SET_ERROR",error))?
                        == sim_core::authored_world::PackageSetKind::Authored {
                        if self.resolver.is_some() || inputs.iter().any(|input|input.owner_cache.is_some() || input.gameplay_cache_path.is_some()) {
                            return Err(StreamError::new("INVALID_PACKAGE_SET","authored set cannot replace a resolver or use MC2 caches"));
                        }
                        let resolver=sim_core::authored_world::AuthoredRuntimePackageResolver::load_with_game_workspace(inputs.iter().map(|input| (input.package.clone(), input.authored_workspace.clone())), self.manifest_authored_game_workspace.clone())
                            .map_err(|error|StreamError::new("PACKAGE_SET_ERROR",error))?;
                        self.validate_manifest_game(resolver.flow().game_id().as_str())?;
                        let mut runtime=self.runtime.copy_title_for_backend(guard.into())?;
                        resolver.new_game(&mut runtime,guard.into())?;
                        let identity=runtime.identity();
                        self.authored=Some(authored_stream::AuthoredStream {runtime,resolver});
                        return Ok(json!(identity));
                    }
                }
                if self.manifest_authored_game_workspace.is_some() {
                    return Err(StreamError::new("INVALID_PACKAGE_SET", "authored game workspace requires authored packages"));
                }
                if let Some(packages) = packages {
                    if self.resolver.is_some() {
                        return Err(StreamError::new(
                            "PACKAGE_SET_ALREADY_INSTALLED",
                            "omit packages to reuse the immutable installed package set",
                        ));
                    }
                    let resolver = Self::load_packages(packages)?;
                    self.validate_manifest_game(resolver.flow().game_id().as_str())?;
                    resolver.new_game(&mut self.runtime, guard.into())?;
                    self.resolver = Some(resolver);
                } else {
                    let resolver = self.resolver.as_ref().ok_or_else(|| {
                        StreamError::new("MISSING_PACKAGE_SET", "initial open requires packages")
                    })?;
                    resolver.new_game(&mut self.runtime, guard.into())?;
                }
                Ok(json!(self.runtime.identity()))
            }
            Command::OpenPending { guard } => {
                self.validate_runtime(guard)?;
                let resolver = self.resolver.as_ref().ok_or_else(|| {
                    StreamError::new(
                        "MISSING_PACKAGE_SET",
                        "open requires an installed package set",
                    )
                })?;
                resolver
                    .open_pending(&mut self.runtime, guard.into(), 1)
                    .map_err(|error| match error {
                        OpenLevelError::Transition(error) => error.into(),
                        error => StreamError::new("OPEN_LEVEL_FAILED", error),
                    })?;
                Ok(json!(self.runtime.identity()))
            }
            Command::Snapshot {
                session_guard,
                cursor,
                limit,
            } => {
                let limit = page_limit(limit)?;
                let observation = self.session(session_guard)?.snapshot();
                snapshot_page(observation, cursor.as_deref(), limit)
            }
            Command::Actors {
                session_guard,
                offset,
                limit,
            } => {
                let request = lifetime_page_request("actor", offset, limit)?;
                let page = self
                    .session(session_guard)?
                    .actors(session_guard.into(), request)
                    .map_err(|error| StreamError::new(error.code.as_str(), error))?;
                Ok(json!(page))
            }
            Command::PresentationAsset {
                session_guard,
                semantic_id,
            } => Ok(json!(
                self.session(session_guard)?
                    .presentation_asset(session_guard.into(), &semantic_id)?
            )),
            Command::Objectives { session_guard } => {
                let observation = self
                    .session(session_guard)?
                    .objectives(session_guard.into())
                    .map_err(|error| StreamError::new(error.code.as_str(), error))?;
                Ok(json!(observation))
            }
            Command::Economy {
                session_guard,
                offset,
                limit,
            } => {
                let request = lifetime_page_request("economy", offset, limit)?;
                let observation = self
                    .session(session_guard)?
                    .economy(session_guard.into(), request)
                    .map_err(|error| StreamError::new(error.code.as_str(), error))?;
                Ok(json!(observation))
            }
            Command::TerrainWindow {
                session_guard,
                x,
                y,
                width,
                height,
            } => {
                let request = TerrainWindowRequest::new(x, y, width, height).ok_or_else(|| {
                    StreamError::new(
                        "INVALID_TERRAIN_WINDOW",
                        format!("use a nonwrapping {TERRAIN_GRID_SIDE}-tile grid and sides of 1..={MAX_TERRAIN_WINDOW_SIDE} tiles"),
                    )
                })?;
                let observation = self
                    .session(session_guard)?
                    .terrain_window(session_guard.into(), request)
                    .map_err(|error| StreamError::new(error.code.as_str(), error))?;
                Ok(json!(observation))
            }
            Command::Describe { cursor, limit } => {
                let limit = page_limit(limit)?;
                let catalog = default_catalog()
                    .map_err(|error| StreamError::new(error.code.as_str(), error))?;
                let definition = self.runtime.session().map(GameSession::definition);
                let binding =
                    definition.map_or("unbound", |definition| definition.definition_hash());
                let prefix = format!("catalog:{}:{binding}:", catalog.catalog_hash());
                let offset = page_offset(cursor.as_deref(), &prefix)?;
                let total = catalog.descriptors().len();
                let end = page_end(offset, limit, total)?;
                let descriptors = catalog
                    .descriptors()
                    .skip(offset)
                    .take(end - offset)
                    .map(|descriptor| {
                        let value =
                            definition.and_then(|definition| definition.value(&descriptor.id));
                        descriptor.to_json(value)
                    })
                    .collect::<Vec<_>>();
                Ok(
                    json!({"catalog_hash": catalog.catalog_hash(), "descriptors": descriptors,
                    "page": page_metadata(&prefix, end, limit, total)}),
                )
            }
            Command::Events {
                session_guard,
                cursor,
                limit,
            } => {
                page_limit(Some(limit))?;
                Ok(json!(self.session(session_guard)?.events_after(
                    session_guard.into(),
                    cursor.0,
                    limit
                )?))
            }
            Command::Step {
                guard,
                session_guard,
                input,
            } => {
                self.validate_runtime(guard)?;
                let session = self.runtime.session_mut().ok_or_else(|| {
                    StreamError::new("INVALID_RUNTIME_MODE", "step requires Playing")
                })?;
                let observation = session.step(session_guard.into(), input)?;
                snapshot_page(observation, None, MAX_PAGE)
            }
            Command::Pause { guard } => Ok(json!(self.runtime.pause(guard.into())?)),
            Command::Resume { guard } => Ok(json!(self.runtime.resume(guard.into())?)),
            Command::PausedFrame {
                guard,
                session_guard,
            } => {
                self.runtime
                    .paused_frame(guard.into(), session_guard.into())
                    .map_err(|error| match error {
                        PausedFrameError::Transition(error) => StreamError::from(error),
                        PausedFrameError::Session(error) => StreamError::from(error),
                    })?;
                let observation = self
                    .runtime
                    .session()
                    .expect("successful paused frame retains session")
                    .snapshot();
                snapshot_page(observation, None, MAX_PAGE)
            }
            Command::Completion { session_guard } => Ok(json!(
                self.session(session_guard)?
                    .completion_status(session_guard.into())
                    .map_err(|error| StreamError::new(error.code.as_str(), error))?
            )),
            Command::AcceptTransition {
                guard,
                session_guard,
            } => {
                self.validate_runtime(guard)?;
                let resolver = self.resolver.as_ref().ok_or_else(|| {
                    StreamError::new("MISSING_PACKAGE_SET", "no installed resolver")
                })?;
                Ok(json!(resolver.accept_transition(
                    &mut self.runtime,
                    guard.into(),
                    session_guard.into()
                )?))
            }
            Command::CampaignMenu { guard, input } => {
                self.validate_runtime(guard)?;
                let resolver = self.resolver.as_ref().ok_or_else(|| {
                    StreamError::new("MISSING_PACKAGE_SET", "no installed resolver")
                })?;
                Ok(json!(resolver.campaign_menu_command(
                    &mut self.runtime,
                    guard.into(),
                    input
                )?))
            }
            Command::Save {
                guard,
                session_guard,
                path,
            } => self.save_mc2(guard, session_guard, &path, false),
            Command::SaveReplay {
                guard,
                session_guard,
                path,
            } => self.save_mc2(guard, session_guard, &path, true),
            Command::Load {
                guard,
                packages,
                path,
            } => {
                self.require_title(guard)?;
                let packages = packages.or_else(|| self.resolver.is_none().then(|| self.manifest_packages.clone()).flatten());
                if packages.is_some() && self.resolver.is_some() {
                    return Err(StreamError::new(
                        "PACKAGE_SET_ALREADY_INSTALLED",
                        "omit packages to reuse the immutable installed package set",
                    ));
                }
                if let Some(inputs) = packages.as_ref() {
                    let roots=inputs.iter().map(|input|input.package.clone()).collect::<Vec<_>>();
                    if sim_core::authored_world::package_set_kind(&roots).map_err(|error|StreamError::new("PACKAGE_SET_ERROR",error))?
                        == sim_core::authored_world::PackageSetKind::Authored {
                        if inputs.iter().any(|input|input.owner_cache.is_some() || input.gameplay_cache_path.is_some()) {
                            return Err(StreamError::new("INVALID_PACKAGE_SET","authored set cannot use MC2 caches"));
                        }
                        let resolver=sim_core::authored_world::AuthoredRuntimePackageResolver::load_with_game_workspace(inputs.iter().map(|input| (input.package.clone(), input.authored_workspace.clone())), self.manifest_authored_game_workspace.clone())
                            .map_err(|error|StreamError::new("PACKAGE_SET_ERROR",error))?;
                        self.validate_manifest_game(resolver.flow().game_id().as_str())?;
                        let bytes = read_save(&path, MAX_AUTHORED_WORLD_SAVE_BYTES)?;
                        let runtime = authored_stream::restore(
                            &self.runtime, &resolver, guard, &bytes, self.manifest_game_id.as_deref(),
                        )?;
                        let identity=runtime.identity();
                        self.authored=Some(authored_stream::AuthoredStream {runtime,resolver});
                        return Ok(json!(identity));
                    }
                }
                if self.manifest_authored_game_workspace.is_some() {
                    return Err(StreamError::new("INVALID_PACKAGE_SET", "authored game workspace requires authored packages"));
                }
                let bytes = read_save(&path, MAX_MC2_WORLD_SAVE_BYTES)?;
                let candidate = packages.map(Self::load_packages).transpose()?;
                if let Some(resolver) = &candidate {
                    self.validate_manifest_game(resolver.flow().game_id().as_str())?;
                }
                let resolver = candidate.as_ref().or(self.resolver.as_ref()).ok_or_else(|| {
                    StreamError::new("MISSING_PACKAGE_SET", "initial load requires packages")
                })?;
                resolver.load_game_state(&mut self.runtime, guard.into(), 1, &bytes, None)?;
                if let Some(resolver) = candidate {
                    self.resolver = Some(resolver);
                }
                Ok(json!(self.runtime.identity()))
            }
            Command::Close {
                guard,
                session_guard,
            } => Ok(json!(
                self.runtime.close(guard.into(), session_guard.into())?
            )),
            Command::Shutdown { guard } => {
                self.validate_runtime(guard)?;
                Ok(json!({"shutdown": true}))
            }
        }
    }

    fn save_mc2(
        &self,
        guard: RuntimeGuardInput,
        session_guard: Option<SessionGuardInput>,
        path: &Path,
        replay: bool,
    ) -> Result<Value> {
        self.validate_runtime(guard)?;
        let mode = self.runtime.presentation_identity().2;
        match mode {
            RuntimeMode::Playing | RuntimeMode::Paused => {
                let session_guard = session_guard.ok_or_else(|| {
                    StreamError::new("MISSING_SESSION_GUARD", "live save requires session_guard")
                })?;
                self.session(session_guard)?;
            }
            RuntimeMode::Campaign | RuntimeMode::Title if session_guard.is_none() => {}
            RuntimeMode::Campaign | RuntimeMode::Title => {
                return Err(StreamError::new(
                    "INVALID_CAMPAIGN_SAVE_GUARD", "campaign save requires no session_guard",
                ));
            }
            _ => {
                return Err(StreamError::new(
                    "INVALID_RUNTIME_MODE", "save requires Playing, Paused, Campaign or retained Title",
                ));
            }
        }
        let resolver = self.resolver()?;
        let (bytes, persistence) = if matches!(mode, RuntimeMode::Campaign | RuntimeMode::Title) {
            (resolver.save_campaign_map(&self.runtime)?, "campaign_map_state")
        } else if replay {
            (resolver.save_replay(&self.runtime)?, "authoritative_operation_replay")
        } else {
            let bytes = resolver.save_game_state(&self.runtime)
                .map_err(|error| StreamError::new("SAVE_ERROR", error))?;
            (bytes, "authoritative_world_snapshot")
        };
        publish_replay(path, &bytes).map_err(|error| StreamError::new("SAVE_IO_ERROR", error))?;
        Ok(json!({"path": path, "bytes": bytes.len(), "persistence": persistence}))
    }

    fn validate_manifest_game(&self, actual: &str) -> Result<()> {
        if self.manifest_game_id.as_deref().is_some_and(|expected| expected != actual) {
            return Err(StreamError::new("GAME_ID_MISMATCH", "manifest game ID does not match the resolved package flow"));
        }
        Ok(())
    }

    fn response(&mut self, bytes: &[u8], sequence: u64) -> (Value, bool) {
        let request = serde_json::from_slice::<Request>(bytes);
        let (id, result, shutdown) = match request {
            Ok(request) if request.id.is_empty() || request.id.len() > 128 => (
                None,
                Err(StreamError::new(
                    "INVALID_REQUEST_ID",
                    "id must contain 1..128 bytes",
                )),
                false,
            ),
            Ok(request) if request.contract != CONTRACT => (
                Some(request.id),
                Err(StreamError::new("UNSUPPORTED_CONTRACT", CONTRACT)),
                false,
            ),
            Ok(request) => {
                let (result, shutdown) = match serde_json::from_value::<Command>(request.command) {
                    Ok(command) => {
                        let shutdown = matches!(command, Command::Shutdown { .. });
                        (self.dispatch(command), shutdown)
                    }
                    Err(error) => (Err(StreamError::new("MALFORMED_REQUEST", error)), false),
                };
                let shutdown = shutdown && result.is_ok();
                (Some(request.id), result, shutdown)
            }
            Err(error) => (
                None,
                Err(StreamError::new("MALFORMED_REQUEST", error)),
                false,
            ),
        };
        (self.envelope(id, sequence, result), shutdown)
    }

    fn envelope(&self, id: Option<String>, sequence: u64, result: Result<Value>) -> Value {
        let identity=self.authored.as_ref().map_or_else(|| self.runtime.identity(), |authored| authored.runtime.identity());
        let mut response = json!({"contract": CONTRACT, "id": id, "sequence": sequence.to_string(), "identity": identity, "ok": result.is_ok()});
        match result {
            Ok(data) => response["data"] = data,
            Err(error) => {
                response["error"] =
                    json!({"code": error.code, "message": error.message, "details": error.details})
            }
        }
        response
    }
}

fn page_limit(limit: Option<usize>) -> Result<usize> {
    let limit = limit.unwrap_or(MAX_PAGE);
    if (1..=MAX_PAGE).contains(&limit) {
        Ok(limit)
    } else {
        Err(StreamError::new(
            "INVALID_PAGE_LIMIT",
            "limit must be 1..100",
        ))
    }
}

fn lifetime_page_request(
    kind: &str,
    offset: Option<u32>,
    limit: Option<usize>,
) -> Result<ActorPageRequest> {
    let limit = page_limit(limit)?;
    ActorPageRequest::new(offset.unwrap_or(0), limit as u32).ok_or_else(|| {
        StreamError::new(
            "INVALID_CURSOR",
            format!("{kind} page offset exceeds the bounded range; start a new page"),
        )
    })
}

fn page_offset(cursor: Option<&str>, prefix: &str) -> Result<usize> {
    cursor.map_or(Ok(0), |cursor| {
        cursor
            .strip_prefix(prefix)
            .and_then(|offset| offset.parse().ok())
            .ok_or_else(|| {
                StreamError::new(
                    "INVALID_CURSOR",
                    "cursor belongs to another binding or observation; start a new page",
                )
            })
    })
}

fn page_end(offset: usize, limit: usize, total: usize) -> Result<usize> {
    if offset > total {
        return Err(StreamError::new(
            "INVALID_CURSOR",
            "cursor offset exceeds result count",
        ));
    }
    Ok(offset.saturating_add(limit).min(total))
}

fn page_metadata(prefix: &str, end: usize, limit: usize, total: usize) -> Value {
    json!({"total": total, "limit": limit, "next_cursor": (end < total).then(|| format!("{prefix}{end}")), "complete": end == total})
}

fn snapshot_page(
    mut observation: SessionObservation<CampaignSnapshot>,
    cursor: Option<&str>,
    limit: usize,
) -> Result<Value> {
    let identity = &observation.identity;
    let prefix = format!(
        "snapshot:{}:{}:{}:{:016x}:",
        identity.session_id, identity.generation, identity.tick, observation.value.state_hash
    );
    let offset = page_offset(cursor, &prefix)?;
    let total = observation.value.presentation_entities.len();
    let end = page_end(offset, limit, total)?;
    observation.value.presentation_entities = observation
        .value
        .presentation_entities
        .drain(offset..end)
        .collect();
    Ok(json!({"observation": observation, "page": page_metadata(&prefix, end, limit, total)}))
}

/// Read through a newline even after exceeding the bound, retaining no more
/// than MAX_REQUEST_BYTES. A bad frame cannot consume the following request.
fn read_frame(reader: &mut impl BufRead) -> io::Result<Option<std::result::Result<Vec<u8>, ()>>> {
    let mut frame = Vec::new();
    let mut oversized = false;
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            return Ok(if oversized {
                Some(Err(()))
            } else if frame.is_empty() {
                None
            } else {
                Some(Ok(frame))
            });
        }
        let newline = chunk.iter().position(|byte| *byte == b'\n');
        let count = newline.map_or(chunk.len(), |index| index + 1);
        if frame.len().saturating_add(count) > MAX_REQUEST_BYTES {
            oversized = true;
        }
        if !oversized {
            frame.extend_from_slice(&chunk[..count]);
        }
        reader.consume(count);
        if newline.is_some() {
            return Ok(Some(if oversized { Err(()) } else { Ok(frame) }));
        }
    }
}

fn serve(reader: &mut impl BufRead, writer: &mut impl Write) -> io::Result<()> {
    serve_with_stream(reader, writer, Stream::new())
}

fn serve_with_stream(reader: &mut impl BufRead, writer: &mut impl Write, mut stream: Stream) -> io::Result<()> {
    let mut sequence = 0_u64;
    while let Some(frame) = read_frame(reader)? {
        sequence = sequence
            .checked_add(1)
            .ok_or_else(|| io::Error::other("response sequence exhausted"))?;
        let (response, shutdown) = match frame {
            Ok(bytes) => stream.response(&bytes, sequence),
            Err(()) => (
                stream.envelope(
                    None,
                    sequence,
                    Err(StreamError::new(
                        "REQUEST_TOO_LARGE",
                        "request exceeds 65536 bytes including newline",
                    )),
                ),
                false,
            ),
        };
        let mut bytes = serde_json::to_vec(&response)?;
        if bytes.len() + 1 > MAX_RESPONSE_BYTES {
            bytes = serde_json::to_vec(
                &json!({"contract": CONTRACT, "id": response["id"], "sequence": sequence.to_string(), "ok": false,
                "error": {"code": "RESPONSE_TOO_LARGE", "message": "response exceeds transport bound; inspect identity and use smaller pages"}}),
            )?;
        }
        writer.write_all(&bytes)?;
        writer.write_all(b"\n")?;
        writer.flush()?;
        if shutdown {
            break;
        }
    }
    // Dropping stream releases the sole runtime and resolver on shutdown,
    // EOF, a broken pipe, or any other transport failure.
    Ok(())
}

pub(crate) fn run() -> ExitCode {
    match serve(&mut io::stdin().lock(), &mut io::stdout().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("command stream I/O failed: {error}");
            ExitCode::from(3)
        }
    }
}

pub(crate) fn run_with_manifest(path: &Path) -> ExitCode {
    let manifest = match sim_core::game_definition::game_manifest::GameManifest::read(path) {
        Ok(value) => value,
        Err(error) => { eprintln!("game manifest: {error}"); return ExitCode::from(2); }
    };
    let mut stream = Stream::new();
    stream.manifest_game_id = Some(manifest.game_id);
    stream.manifest_authored_game_workspace = manifest.authored_game_workspace_path;
    stream.manifest_packages = Some(manifest.packages.into_iter().map(|package| PackageInput {
        package: PathBuf::from(package.package_dir),
        owner_cache: package.owner_cache_path.map(PathBuf::from),
        authored_workspace: package.authored_workspace_path.map(PathBuf::from),
        gameplay_cache_path: package.gameplay_cache_path.map(PathBuf::from),
    }).collect());
    match serve_with_stream(&mut io::stdin().lock(), &mut io::stdout().lock(), stream) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => { eprintln!("command stream I/O failed: {error}"); ExitCode::from(3) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_reader_enforces_its_supplied_transport_limit() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(b"1234").unwrap();
        assert_eq!(read_save(file.path(), 4).unwrap(), b"1234");
        assert_eq!(read_save(file.path(), 3).unwrap_err().code, "REPLAY_TOO_LARGE");
    }

    #[test]
    fn authored_save_keeps_the_manifest_game_and_title_guard() {
        use sim_core::authored_world::{AuthoredMission, AuthoredRuntimePackageResolver};

        let packages = tempfile::tempdir().unwrap();
        let builder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../games/salt-meadow/build_sample.py");
        let built = std::process::Command::new("python3")
            .arg(builder)
            .arg(packages.path())
            .status()
            .unwrap();
        assert!(built.success());
        let resolver = AuthoredRuntimePackageResolver::load(
            ["salt_meadow", "cloudwell"].map(|name| packages.path().join(name)),
        ).unwrap();
        let mut original = GameRuntime::<AuthoredMission>::title(1).unwrap();
        let title = original.identity();
        let loading = resolver.new_game(&mut original, title.guard()).unwrap();
        let playing = resolver.open_pending(&mut original, loading.guard(), 1).unwrap();
        let save = resolver.save_game_state(
            &original, playing.guard(), playing.session.as_ref().unwrap().guard(),
        ).unwrap();
        let legacy = resolver.save_replay(
            &original, playing.guard(), playing.session.as_ref().unwrap().guard(),
        ).unwrap();
        let document: Value = serde_json::from_slice(&save).unwrap();
        assert_eq!(
            document["payload"]["save_contract"],
            "authored-runtime-world/v1"
        );

        let destination = GameRuntime::<AuthoredMission>::title(2).unwrap();
        let before = destination.identity();
        let guard = RuntimeGuardInput {
            runtime_id: Decimal(before.runtime_id),
            generation: Decimal(before.generation),
        };
        let error = authored_stream::restore(&destination, &resolver, guard, &save, Some("game.other"))
            .err().expect("a different manifest game must preserve the active title");
        assert_eq!(error.code, "GAME_ID_MISMATCH");
        assert_eq!(destination.identity(), before);

        let loaded = authored_stream::restore(
            &destination, &resolver, guard, &save, Some("game.sample_authored_demo"),
        ).unwrap();
        assert_eq!(loaded.identity().active_runtime_flow, playing.active_runtime_flow);
        assert_eq!(loaded.identity().mode, RuntimeMode::Playing);
        let old = authored_stream::restore(
            &destination, &resolver, guard, &legacy, Some("game.sample_authored_demo"),
        ).unwrap();
        assert_eq!(old.identity().mode, RuntimeMode::Playing);
    }

    #[test]
    fn bounded_stream_recovers_frames_and_rejects_requests_without_mutation() {
        let mut input = vec![b'x'; MAX_REQUEST_BYTES + 8];
        input.push(b'\n');
        for command in [
            json!({"operation": "identity"}),
            json!({"operation": "pause", "guard": {"runtime_id": "1", "generation": "0"}}),
            json!({"operation": "step", "guard": {"runtime_id": "1", "generation": "1"}, "session_guard": {"session_id": "1", "generation": "1", "expected_tick": "0"}, "input": {"unknown": true}}),
            json!({"operation": "events", "session_guard": {"session_id": "1", "generation": "1", "expected_tick": "0"}, "cursor": "0", "limit": 101}),
            json!({"operation": "shutdown", "guard": {"runtime_id": "1", "generation": "1"}}),
            json!({"operation": "identity"}),
        ] {
            input.extend(
                serde_json::to_vec(
                    &json!({"contract": CONTRACT, "id": "test", "command": command}),
                )
                .unwrap(),
            );
            input.push(b'\n');
        }
        let mut output = Vec::new();
        serve(&mut io::Cursor::new(input), &mut output).unwrap();
        let responses = output
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice::<Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            responses.len(),
            6,
            "shutdown stops before the next queued frame"
        );
        for (index, response) in responses.iter().enumerate() {
            assert_eq!(response["sequence"], (index + 1).to_string());
            assert_eq!(response["identity"], responses[1]["identity"]);
        }
        assert_eq!(responses[0]["error"]["code"], "REQUEST_TOO_LARGE");
        assert_eq!(responses[2]["error"]["code"], "GENERATION_MISMATCH");
        assert_eq!(responses[3]["error"]["code"], "MALFORMED_REQUEST");
        assert_eq!(
            responses[3]["id"], "test",
            "valid envelope IDs survive command rejection"
        );
        assert_eq!(responses[4]["error"]["code"], "INVALID_PAGE_LIMIT");
        assert_eq!(responses[5]["data"]["shutdown"], true);
    }
}
