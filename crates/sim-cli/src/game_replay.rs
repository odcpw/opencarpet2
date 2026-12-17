//! Bounded headless replay of an MC2 save or the inputs captured by SDL.

use crate::game_contract::{game_request_error, game_result};
use crate::game_session::{MAX_PACKAGES, PackageInput, publish_replay};
use serde::Deserialize;
use serde_json::{Value, json};
use sim_core::campaign::backend::{
    MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES, MAX_MC2_WORLD_SAVE_BYTES, Mc2CampaignBackend,
    Mc2RuntimePackageResolver,
};
use sim_core::game_definition::game_manifest::GameManifest;
use sim_core::game_runtime::preferences::PlayerPreferences;
use sim_core::game_runtime::{
    GameRuntime, PausedFrameError, RuntimeIdentity, RuntimeMode, RuntimeTransitionError,
    SourceGraphicsAction, SourceViewportAction,
};
use sim_core::game_session::{
    CampaignSnapshot, GameCommand, GameCompletionStatus, GameSessionError,
};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const OPERATION: &str = "replay";
const RESULT_CONTRACT: &str = "mc2-headless-replay/v1";
const REPORT_CONTRACT: &str = "mc2-play-report/v1";
const MAX_MANIFEST_BYTES: usize = 256 * 1024;
const MAX_JOURNAL_BYTES: usize = 64 * 1024 * 1024;
const MAX_LINE_BYTES: usize = 64 * 1024;
const MAX_STEP_BYTES: usize = 4 * 1024;
const MAX_SLOT_BYTES: usize = 2 * MAX_MC2_WORLD_SAVE_BYTES + MAX_LINE_BYTES;

type Runtime = GameRuntime<Mc2CampaignBackend>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Strict,
    Current,
}

impl Mode {
    const fn name(self) -> &'static str {
        match self {
            Self::Strict => "strict",
            Self::Current => "current_code",
        }
    }
}

#[derive(Deserialize)]
struct Manifest {
    contract: Option<String>,
    packages: Vec<PackageInput>,
    preferences: Option<PlayerPreferences>,
    show_foreign_text: Option<bool>,
}

struct Request {
    source: PathBuf,
    package_manifest: Option<PathBuf>,
    output: Option<(PathBuf, bool)>,
    packages: Vec<PackageInput>,
    mode: Mode,
}

pub(super) fn capabilities() -> Value {
    json!({
        "mutation": "none_except_explicit_new_output",
        "entry": "sim-cli game replay <save-or-report-directory>",
        "modes": ["strict", "current_code"],
        "arguments": ["--current-code", "--manifest", "--package", "--owner-cache",
            "--authored-workspace", "--gameplay-cache", "--write-save", "--write-replay"],
        "report_contract": REPORT_CONTRACT,
        "result_contract": RESULT_CONTRACT,
        "limits": {"packages": MAX_PACKAGES, "report_manifest_bytes": MAX_MANIFEST_BYTES,
            "journal_bytes": MAX_JOURNAL_BYTES, "journal_line_bytes": MAX_LINE_BYTES,
            "save_bytes": MAX_MC2_WORLD_SAVE_BYTES, "desktop_slot_bytes": MAX_SLOT_BYTES},
    })
}

impl Request {
    fn parse(arguments: &[String]) -> Result<Self, String> {
        let Some((source, remaining)) = arguments.split_first() else {
            return Err("expected a saved game or report directory".into());
        };
        let mut request = Self {
            source: source.into(),
            package_manifest: None,
            output: None,
            packages: Vec::new(),
            mode: Mode::Strict,
        };
        let mut remaining = remaining.iter();
        while let Some(option) = remaining.next() {
            if option == "--current-code" {
                request.mode = Mode::Current;
                continue;
            }
            let parameter = remaining
                .next()
                .ok_or_else(|| format!("{option} requires a path"))?;
            let path = PathBuf::from(parameter);
            match option.as_str() {
                "--manifest" if request.package_manifest.is_none() => {
                    request.package_manifest = Some(path);
                }
                "--package" => request.packages.push(PackageInput {
                    package: path,
                    owner_cache: None,
                    authored_workspace: None,
                    gameplay_cache_path: None,
                }),
                "--owner-cache" | "--authored-workspace" | "--gameplay-cache" => {
                    let package = request
                        .packages
                        .last_mut()
                        .ok_or_else(|| format!("{option} must follow its --package"))?;
                    let target = match option.as_str() {
                        "--owner-cache" => &mut package.owner_cache,
                        "--authored-workspace" => &mut package.authored_workspace,
                        _ => &mut package.gameplay_cache_path,
                    };
                    if target.replace(path).is_some() {
                        return Err(format!("duplicate {option} for one package"));
                    }
                }
                "--write-save" | "--write-replay" if request.output.is_none() => {
                    request.output = Some((path, option == "--write-replay"));
                }
                _ => return Err(format!("unknown or repeated option {option}")),
            }
        }
        if request.package_manifest.is_some() && !request.packages.is_empty() {
            return Err("specify --manifest or individual --package bindings".into());
        }
        Ok(request)
    }
}

fn read_bound(path: &Path, bound: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take((bound + 1) as u64).read_to_end(&mut bytes))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if bytes.len() > bound {
        return Err(format!("{} exceeds {bound} bytes", path.display()));
    }
    Ok(bytes)
}

fn read_saved_game(path: &Path) -> Result<(Vec<u8>, Option<PlayerPreferences>), String> {
    #[derive(Deserialize)]
    struct Header<'a> {
        contract: Option<&'a str>,
    }
    #[derive(Deserialize)]
    #[serde(tag = "contract", deny_unknown_fields)]
    enum NamedSlot {
        #[serde(rename = "magiccarpet2-desktop-slot/v1")]
        Replay {
            name: String,
            replay: String,
            preferences: PlayerPreferences,
        },
        #[serde(rename = "magiccarpet2-desktop-slot/v2")]
        World {
            name: String,
            state: String,
            preferences: PlayerPreferences,
        },
    }
    let bytes = read_bound(path, MAX_SLOT_BYTES)?;
    let header: Header<'_> =
        serde_json::from_slice(&bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    if header.contract.is_none() {
        return Ok((bytes, None));
    }
    let slot =
        serde_json::from_slice(&bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    let (name, payload, preferences, max_bytes) = match slot {
        NamedSlot::Replay {
            name,
            replay,
            preferences,
        } => (
            name,
            replay,
            preferences,
            MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES,
        ),
        NamedSlot::World {
            name,
            state,
            preferences,
        } => (name, state, preferences, MAX_MC2_WORLD_SAVE_BYTES),
    };
    if name.trim().is_empty()
        || name.len() > 19
        || name.chars().any(char::is_control)
        || payload.is_empty()
        || payload.len() > max_bytes
    {
        return Err("invalid named desktop save".into());
    }
    Ok((payload.into_bytes(), Some(preferences)))
}

fn read_manifest(path: &Path) -> Result<Manifest, String> {
    let bytes = read_bound(path, MAX_MANIFEST_BYTES)?;
    let mut manifest: Manifest =
        serde_json::from_slice(&bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    for package in &mut manifest.packages {
        package.package = parent.join(&package.package);
        for cache in [
            &mut package.owner_cache,
            &mut package.authored_workspace,
            &mut package.gameplay_cache_path,
        ] {
            if let Some(path) = cache {
                *path = parent.join(&*path);
            }
        }
    }
    Ok(manifest)
}

#[derive(Debug, Deserialize)]
struct ObservedSession {
    package_graph_hash: String,
    definition_hash: String,
    definition_revision: String,
    tick: String,
}

#[derive(Debug, Deserialize)]
struct Observation {
    mode: String,
    session: Option<ObservedSession>,
}

impl Observation {
    fn matches(&self, identity: &RuntimeIdentity) -> bool {
        let mode = match identity.mode {
            RuntimeMode::Title => "title",
            RuntimeMode::Campaign => "campaign",
            RuntimeMode::Loading => "loading",
            RuntimeMode::Playing => "playing",
            RuntimeMode::Paused => "paused",
        };
        if self.mode != mode {
            return false;
        }
        match (&self.session, &identity.session) {
            (None, None) => true,
            (Some(saved), Some(actual)) => {
                saved.package_graph_hash == actual.package_graph_hash
                    && saved.definition_hash == actual.definition_hash
                    && saved.definition_revision.parse::<u64>() == Ok(actual.definition_revision)
                    && saved.tick.parse::<u64>() == Ok(actual.tick)
            }
            _ => false,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Operation {
    Step {
        input: Value,
    },
    Pause,
    Resume,
    PausedFrame {
        elapsed_centiseconds: u32,
        #[serde(default)]
        show_objective: bool,
    },
    ShowObjective,
    PresentationFrame {
        notifications_visible: bool,
    },
    ToggleIconsMap,
    TogglePanelTransparency,
    ToggleFlatShading,
    TogglePlayerNames,
    SourceSpeed {
        secondary: bool,
    },
    SourceResolution,
    SourceViewport {
        increase: bool,
    },
    SourceGraphics {
        setting: SourceGraphicsAction,
    },
    FinishMission,
}

impl Operation {
    const fn name(&self) -> &'static str {
        match self {
            Self::Step { .. } => "step",
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::PausedFrame { .. } => "paused_frame",
            Self::ShowObjective => "show_objective",
            Self::PresentationFrame { .. } => "presentation_frame",
            Self::ToggleIconsMap => "toggle_icons_map",
            Self::TogglePanelTransparency => "toggle_panel_transparency",
            Self::ToggleFlatShading => "toggle_flat_shading",
            Self::TogglePlayerNames => "toggle_player_names",
            Self::SourceSpeed { .. } => "source_speed",
            Self::SourceResolution => "source_resolution",
            Self::SourceViewport { .. } => "source_viewport",
            Self::SourceGraphics { .. } => "source_graphics",
            Self::FinishMission => "finish_mission",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Row {
    Visibility {
        tick: u64,
        identities: Vec<(u16, u32)>,
        animation_demands: Vec<u16>,
    },
    Attempt {
        index: u64,
        before: Observation,
        operation: Operation,
    },
    Outcome {
        index: u64,
        after: Observation,
        error: Option<String>,
    },
    Failure {
        phase: String,
        error: String,
    },
    Marked,
}

fn execute(
    operation: Operation,
    runtime: &mut Runtime,
    resolver: &Mc2RuntimePackageResolver,
) -> Result<(), String> {
    let identity = runtime.identity();
    let guard = identity.guard();
    let session_guard = || {
        identity
            .session
            .as_ref()
            .map(|session| session.guard())
            .ok_or_else(|| "no active session".to_owned())
    };
    match operation {
        Operation::Step { input } => {
            let bytes = serde_json::to_vec(&input).map_err(|error| error.to_string())?;
            if bytes.len() > MAX_STEP_BYTES {
                return Err(format!(
                    "neutral command JSON is {} bytes, maximum is {MAX_STEP_BYTES}",
                    bytes.len(),
                ));
            }
            let command: GameCommand = serde_json::from_slice(&bytes)
                .map_err(|error| format!("invalid neutral command JSON: {error}"))?;
            runtime
                .advance_campaign_player(session_guard()?, command)
                .map_err(|error| {
                    use sim_core::game_runtime::preferences::PreferenceStepError;
                    match error {
                        PreferenceStepError::Unavailable => {
                            "INVALID_RUNTIME_MODE: preferences step requires playing".into()
                        }
                        PreferenceStepError::Session(GameSessionError::Backend(error)) => {
                            error.to_string()
                        }
                        PreferenceStepError::Session(GameSessionError::Guard(error)) => {
                            error.to_string()
                        }
                    }
                })
        }
        Operation::Pause => runtime.pause(guard).map(|_| ()).map_err(|e| e.to_string()),
        Operation::Resume => runtime.resume(guard).map(|_| ()).map_err(|e| e.to_string()),
        Operation::PausedFrame {
            elapsed_centiseconds,
            show_objective,
        } => runtime
            .paused_campaign_frame_timed(
                guard,
                session_guard()?,
                elapsed_centiseconds,
                show_objective,
            )
            .map(|_| ())
            .map_err(|error| match error {
                PausedFrameError::Transition(error) => error.to_string(),
                PausedFrameError::Session(GameSessionError::Backend(error)) => error.to_string(),
                PausedFrameError::Session(GameSessionError::Guard(error)) => error.to_string(),
            }),
        Operation::ShowObjective => {
            if identity.mode == RuntimeMode::Paused {
                return execute(
                    Operation::PausedFrame {
                        elapsed_centiseconds: 0,
                        show_objective: true,
                    },
                    runtime,
                    resolver,
                );
            }
            execute(
                Operation::Step {
                    input: json!({"show_objective": true}),
                },
                runtime,
                resolver,
            )
        }
        Operation::PresentationFrame {
            notifications_visible,
        } => runtime
            .presentation_frame(guard, session_guard()?, notifications_visible)
            .map(|_| ())
            .map_err(|e| e.to_string()),
        Operation::ToggleIconsMap => runtime
            .toggle_icons_and_map(guard, session_guard()?)
            .map(|_| ())
            .map_err(|error| error.to_string()),
        Operation::TogglePanelTransparency => runtime
            .toggle_panel_transparency(guard, session_guard()?)
            .map(|_| ())
            .map_err(|error| error.to_string()),
        Operation::ToggleFlatShading => runtime
            .toggle_flat_shading(guard, session_guard()?)
            .map(|_| ())
            .map_err(|error| error.to_string()),
        Operation::TogglePlayerNames => runtime
            .toggle_player_names(guard, session_guard()?)
            .map(|_| ())
            .map_err(|error| error.to_string()),
        Operation::SourceSpeed { secondary } => {
            if runtime
                .source_speed(guard, session_guard()?, secondary)
                .map_err(|error| error.to_string())?
            {
                Ok(())
            } else {
                Err("source speed is blocked by game state".into())
            }
        }
        Operation::SourceResolution => runtime
            .source_resolution_toggle(guard, session_guard()?)
            .map(|_| ())
            .map_err(|error| error.to_string()),
        Operation::SourceViewport { increase } => {
            let action = if increase {
                SourceViewportAction::MenuIncrease
            } else {
                SourceViewportAction::MenuDecrease
            };
            runtime
                .source_viewport(guard, session_guard()?, action)
                .map(|_| ())
                .map_err(|error| error.to_string())
        }
        Operation::SourceGraphics { setting } => runtime
            .source_graphics(guard, session_guard()?, setting)
            .map(|_| ())
            .map_err(|error| error.to_string()),
        Operation::FinishMission => {
            let session_guard = session_guard()?;
            if runtime
                .retry_mission_if_ready(guard, session_guard)
                .map_err(|e| e.to_string())?
                || resolver
                    .advance_secret_if_ready(runtime, guard, session_guard)
                    .map_err(|e| e.to_string())?
                    .is_some()
            {
                return Ok(());
            }
            let completion = runtime
                .session()
                .ok_or("no active session")?
                .completion_status(session_guard)
                .map_err(|e| e.to_string())?
                .value;
            match completion {
                GameCompletionStatus::InProgress => Ok(()),
                GameCompletionStatus::Completed { .. } => resolver
                    .accept_transition(runtime, guard, session_guard)
                    .map(|_| ())
                    .map_err(|e| e.to_string()),
                GameCompletionStatus::Unsupported => {
                    Err(RuntimeTransitionError::InvalidCompletion {
                        message: "gameplay backend does not expose semantic completion".into(),
                    }
                    .to_string())
                }
                GameCompletionStatus::Invalid { message } => {
                    Err(RuntimeTransitionError::InvalidCompletion { message }.to_string())
                }
            }
        }
    }
}

fn native_error(message: &str) -> &str {
    message
        .split_once(": status ")
        .and_then(|(_, status)| status.split_once(": "))
        .map_or(message, |(_, error)| error)
}

fn receipt(runtime: &Runtime) -> Value {
    let identity = runtime.identity();
    let snapshot = runtime.session().map(|session| {
        let CampaignSnapshot {
            tick,
            state_hash,
            terrain_hash,
            effect_head,
            effect_journal_sha256,
            ..
        } = session.snapshot().value;
        json!({
            "tick": tick.to_string(),
            "state_hash": format!("{state_hash:016x}"),
            "terrain_hash": format!("{terrain_hash:016x}"),
            "effect_head": effect_head.to_string(),
            "effect_journal_sha256": effect_journal_sha256,
        })
    });
    json!({
        "mode": identity.mode,
        "display_settings": identity.display_settings,
        "level": identity.active_runtime_flow.map(|flow| flow.bound_level_id().clone()),
        "session": identity.session.map(|session| json!({
            "package_graph_hash": session.package_graph_hash,
            "definition_hash": session.definition_hash,
            "definition_revision": session.definition_revision.to_string(),
            "tick": session.tick.to_string(),
        })),
        "snapshot": snapshot,
        "campaign_menu": identity.campaign_menu,
        "secret_campaign": identity.secret_campaign,
    })
}

struct ReplayOutcome {
    status: &'static str,
    details: Value,
    exit: u8,
}

impl ReplayOutcome {
    fn new(status: &'static str, details: Value, exit: u8) -> Self {
        Self {
            status,
            details,
            exit,
        }
    }
}

fn replay_journal(
    bytes: &[u8],
    runtime: &mut Runtime,
    resolver: &Mc2RuntimePackageResolver,
    mode: Mode,
) -> Result<ReplayOutcome, String> {
    let mut expected_index = 0;
    let mut pending = None;
    let mut last_rejection = None;
    let mut matched_rejections = 0;
    let mut terminal: Option<ReplayOutcome> = None;
    let mut first_divergence = None;
    let mut torn_line = None;
    for (line_index, line) in bytes.split_inclusive(|byte| *byte == b'\n').enumerate() {
        let line_number = line_index + 1;
        if line.len() > MAX_LINE_BYTES {
            return Err(format!(
                "journal line {line_number} exceeds {MAX_LINE_BYTES} bytes"
            ));
        }
        if !line.ends_with(b"\n") {
            torn_line = Some(line_number);
            break;
        }
        let row: Row = serde_json::from_slice(line)
            .map_err(|error| format!("journal line {line_number}: {error}"))?;
        if let Some(result) = terminal.as_mut() {
            if let Row::Failure { phase, error } = row
                && phase == "save"
                && result.details.get("final_save_error").is_none()
            {
                result.details["final_save_error"] = json!(error);
                result.exit = 3;
                if result.status == "replayed" {
                    result.status = "unreplayed_save";
                }
                continue;
            }
            return Err(format!(
                "journal line {line_number} follows its terminal record"
            ));
        }
        match row {
            Row::Visibility {
                tick,
                identities,
                animation_demands,
            } if pending.is_none() => {
                if identities.len() > 1000 || animation_demands.len() > 504 {
                    return Err(format!(
                        "journal line {line_number} has oversized visibility feedback"
                    ));
                }
                if let Err(error) =
                    runtime.apply_recorded_primary_visibility(tick, &identities, &animation_demands)
                {
                    let details =
                        json!({"index": expected_index, "phase": "visibility", "error": error});
                    if mode == Mode::Strict {
                        return Ok(ReplayOutcome::new("diverged", details, 3));
                    }
                    first_divergence.get_or_insert(details);
                }
            }
            Row::Attempt {
                index,
                before,
                operation,
            } if pending.is_none() && index == expected_index => {
                pending = Some((before, operation));
            }
            Row::Outcome {
                index,
                after,
                error,
            } if index == expected_index => {
                let (before, operation) = pending
                    .take()
                    .ok_or_else(|| format!("journal line {line_number} has no matching attempt"))?;
                let action = operation.name();
                let mut difference = None;
                if !before.matches(&runtime.identity()) {
                    difference = Some(json!({
                        "index": index, "action": action, "phase": "before", "expected_mode": before.mode,
                    }));
                    if mode == Mode::Strict {
                        return Ok(ReplayOutcome::new("diverged", difference.unwrap(), 3));
                    }
                }
                let actual_error = execute(operation, runtime, resolver).err();
                let matched = error.as_deref().map(native_error) == actual_error.as_deref();
                if !matched || !after.matches(&runtime.identity()) {
                    difference = Some(json!({
                        "index": index, "action": action, "phase": "outcome", "expected_mode": after.mode,
                        "expected_tick": after.session.map(|session| session.tick),
                        "expected_error": error, "actual_error": actual_error,
                    }));
                    if mode == Mode::Strict || actual_error.is_some() && !matched {
                        return Ok(ReplayOutcome::new("diverged", difference.unwrap(), 3));
                    }
                }
                if first_divergence.is_none() {
                    first_divergence = difference;
                }
                if actual_error.is_some() && matched {
                    matched_rejections += 1;
                }
                last_rejection = actual_error.map(|message| (index, action, message));
                expected_index += 1;
            }
            Row::Failure { phase, error } if pending.is_none() => {
                let reproduced = last_rejection
                    .as_ref()
                    .is_some_and(|(_, _, message)| message == native_error(&error));
                let (status, exit) = match phase.as_str() {
                    "presentation" | "audio" | "event_drain" | "ui" => {
                        ("unreplayed_presentation", 3)
                    }
                    "save" => ("unreplayed_save", 3),
                    _ if reproduced => ("reproduced_failure", 3),
                    _ => ("unreplayed_failure", 3),
                };
                terminal = Some(ReplayOutcome::new(
                    status,
                    json!({
                        "phase": phase, "error": error,
                        "operation_index": last_rejection.as_ref().map(|(index, _, _)| index),
                        "action": last_rejection.as_ref().map(|(_, action, _)| action),
                    }),
                    exit,
                ));
            }
            Row::Marked if pending.is_none() => {
                terminal = Some(ReplayOutcome::new("replayed", json!({}), 0));
            }
            _ => {
                return Err(format!(
                    "journal line {line_number} is out of sequence at attempt {expected_index}"
                ));
            }
        }
    }
    let completed_terminal = terminal.as_ref().map(|result| result.status);
    let mut result = terminal.unwrap_or_else(|| {
        ReplayOutcome::new(
            "interrupted",
            json!({"pending_attempt": pending.map(|_| expected_index)}),
            3,
        )
    });
    if mode == Mode::Current && result.status == "replayed" {
        result.status = if first_divergence.is_some() {
            "diverged"
        } else {
            "rerun"
        };
        result.exit = if first_divergence.is_some() { 3 } else { 0 };
    }
    if let Some(line) = torn_line {
        result.status = "interrupted";
        result.exit = 3;
        result.details["torn_line"] = json!(line);
        result.details["completed_terminal"] = json!(completed_terminal);
    }
    result.details["operations"] = json!(expected_index);
    result.details["matched_rejections"] = json!(matched_rejections);
    result.details["first_divergence"] = json!(first_divergence);
    Ok(result)
}

pub(super) fn run(arguments: &[String]) -> ExitCode {
    match Request::parse(arguments).and_then(run_request) {
        Ok(exit) => exit,
        Err(message) => game_request_error(OPERATION, "INVALID_REPLAY_INPUT", &message),
    }
}

fn run_request(mut request: Request) -> Result<ExitCode, String> {
    let report = request.source.is_dir();
    let mut report_preferences = None;
    let journal = if report {
        let manifest = read_manifest(&request.source.join("manifest.json"))?;
        if manifest.contract.as_deref() != Some(REPORT_CONTRACT) {
            return Err("unsupported play report manifest contract".into());
        }
        if request.package_manifest.is_none() && request.packages.is_empty() {
            request.packages = manifest.packages;
        }
        report_preferences = manifest
            .preferences
            .map(|prefs| (prefs, manifest.show_foreign_text));
        Some(read_bound(
            &request.source.join("journal.jsonl"),
            MAX_JOURNAL_BYTES,
        )?)
    } else {
        None
    };
    if let Some(path) = request.package_manifest {
        request.packages = GameManifest::read(&path)?
            .packages
            .into_iter()
            .map(|input| PackageInput {
                package: input.package_dir.into(),
                owner_cache: input.owner_cache_path.map(Into::into),
                authored_workspace: input.authored_workspace_path.map(Into::into),
                gameplay_cache_path: input.gameplay_cache_path.map(Into::into),
            })
            .collect();
    }
    let source = if report {
        request.source.join("initial.mcs")
    } else {
        request.source.clone()
    };
    if report && !source.try_exists().map_err(|e| e.to_string())? {
        if let Some(journal) = journal.as_deref()
            && journal.len() <= MAX_LINE_BYTES
            && let Ok(Row::Failure { phase, error }) = serde_json::from_slice(journal)
            && phase == "startup"
        {
            return Ok(game_result(
                OPERATION,
                RESULT_CONTRACT,
                json!({
                    "contract": RESULT_CONTRACT, "mode": request.mode.name(),
                    "status": "unreplayed_startup", "details": {"phase": phase, "error": error},
                }),
                None,
                ExitCode::from(3),
            ));
        }
        return Err("report has no initial world snapshot".into());
    }
    let (bytes, slot_preferences) = if report {
        (read_bound(&source, MAX_MC2_WORLD_SAVE_BYTES)?, None)
    } else {
        read_saved_game(&source)?
    };
    if request.packages.is_empty() || request.packages.len() > MAX_PACKAGES {
        return Err(format!(
            "specify 1..{MAX_PACKAGES} installed package bindings"
        ));
    }
    let mut runtime = Runtime::title(1).map_err(|error| error.to_string())?;
    if let Some((preferences, show_foreign_text)) =
        report_preferences.or_else(|| slot_preferences.map(|prefs| (prefs, None)))
    {
        runtime.configure_headless_replay_preferences(preferences, show_foreign_text)?;
    }
    let result = Mc2RuntimePackageResolver::load(request.packages.into_iter().map(Into::into));
    let resolver = match result {
        Ok(resolver) => resolver,
        Err(error) => {
            return Ok(finish(
                &runtime,
                request.mode,
                ReplayOutcome::new("rejected", json!({"error": error.to_string()}), 3),
            ));
        }
    };
    let guard = runtime.identity().guard();
    let mut result = if report || request.mode == Mode::Strict {
        match resolver.load_game_state(&mut runtime, guard, 1, &bytes, None) {
            Ok(_) => ReplayOutcome::new("verified", json!({}), 0),
            Err(error) => ReplayOutcome::new("rejected", json!({"error": error.to_string()}), 3),
        }
    } else {
        match resolver.rerun_replay_current(&mut runtime, guard, 1, &bytes) {
            Ok((_, true)) => {
                ReplayOutcome::new("rerun", json!({"recorded_receipts_match": true}), 0)
            }
            Ok((_, false)) => {
                ReplayOutcome::new("diverged", json!({"recorded_receipts_match": false}), 3)
            }
            Err(error) => ReplayOutcome::new("rejected", json!({"error": error.to_string()}), 3),
        }
    };
    if result.exit != 0 && result.status == "rejected" {
        return Ok(finish(&runtime, request.mode, result));
    }
    if let Some(journal) = journal {
        result = replay_journal(&journal, &mut runtime, &resolver, request.mode)?;
        let final_path = request.source.join("final.mcs");
        if final_path.try_exists().map_err(|error| error.to_string())? {
            let saved = read_bound(&final_path, MAX_MC2_WORLD_SAVE_BYTES)?;
            let mut expected = Runtime::title(2).map_err(|error| error.to_string())?;
            let guard = expected.identity().guard();
            match resolver.load_game_state(&mut expected, guard, 2, &saved, None) {
                Ok(_) => {
                    let expected_receipt = receipt(&expected);
                    let matches = expected_receipt == receipt(&runtime);
                    result.details["final_receipts_match"] = json!(matches);
                    if !matches {
                        if matches!(result.status, "replayed" | "rerun") {
                            result.status = "diverged";
                        }
                        result.exit = 3;
                        result.details["expected_final"] = expected_receipt;
                    }
                }
                Err(error) => {
                    result.exit = 3;
                    result.status = "rejected";
                    result.details["final_save_error"] = json!(error.to_string());
                }
            }
        } else if matches!(result.status, "replayed" | "rerun")
            || result.details["completed_terminal"] == "replayed"
        {
            result.status = "interrupted";
            result.exit = 3;
            result.details["final_receipt_missing"] = json!(true);
        }
    }
    if let Some((path, replay)) = request.output {
        let saved = if replay {
            resolver
                .save_replay(&runtime)
                .map_err(|error| error.to_string())
        } else {
            resolver.save_game_state(&runtime)
        };
        match saved
            .and_then(|bytes| publish_replay(&path, &bytes).map_err(|error| error.to_string()))
        {
            Ok(()) => result.details["written"] = json!(path),
            Err(error) => {
                result.exit = 3;
                result.details["write_error"] = json!(error);
            }
        }
    }
    Ok(finish(&runtime, request.mode, result))
}

fn finish(runtime: &Runtime, mode: Mode, result: ReplayOutcome) -> ExitCode {
    game_result(
        OPERATION,
        RESULT_CONTRACT,
        json!({
            "contract": RESULT_CONTRACT,
            "mode": mode.name(),
            "status": result.status,
            "details": result.details,
            "observed": receipt(runtime),
        }),
        runtime
            .session()
            .map(|session| session.definition().as_ref()),
        ExitCode::from(result.exit),
    )
}
