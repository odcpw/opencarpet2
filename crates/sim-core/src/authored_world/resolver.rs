//! Package-set resolution for authored games. No MC2 selector or catalog is used.
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use sim_definition::{
    WorkspaceStore,
    authored_game::{AuthoredGamePublication, AuthoredGameRevision, AuthoredGameStore},
    authored_world::AuthoredWorldPackage,
    default_catalog, engine_capabilities,
    runtime_flow::{RuntimeFlowDefinition, RuntimeFlowDestination, SemanticLevelId},
};

use crate::{
    authored_world::{AuthoredMission, AuthoredWorldAdapter},
    game_definition::GameDefinition,
    game_runtime::{
        CampaignMenuCommand, GameRuntime, RuntimeGuard, RuntimeIdentity, RuntimeTransitionError,
    },
    game_session::SessionGuard,
};

/// An immutable, preflighted authored campaign set, keyed by semantic level.
#[derive(Debug)]
pub struct AuthoredRuntimePackageResolver {
    flow: RuntimeFlowDefinition,
    installed: InstalledLevels,
    definitions: BTreeMap<SemanticLevelId, Arc<GameDefinition>>,
    game: Option<AuthoredGamePublication>,
}

#[derive(Debug)]
struct InstalledLevels {
    packages: BTreeMap<SemanticLevelId, Arc<AuthoredWorldPackage>>,
    workspaces: BTreeMap<SemanticLevelId, PathBuf>,
}

fn invalid(message: impl Into<String>) -> RuntimeTransitionError {
    RuntimeTransitionError::InvalidRuntimeFlow {
        message: message.into(),
    }
}

impl AuthoredRuntimePackageResolver {
    /// Load every authored package before exposing any runtime transition.
    pub fn load(roots: impl IntoIterator<Item = PathBuf>) -> Result<Self, String> {
        Self::load_with_workspaces(roots.into_iter().map(|root| (root, None)))
    }

    /// Admit an optional immutable definition workspace for each package.
    pub fn load_with_workspaces(
        inputs: impl IntoIterator<Item = (PathBuf, Option<PathBuf>)>,
    ) -> Result<Self, String> {
        Self::load_with_game_workspace(inputs, None)
    }

    /// Preflight the entire active game before allowing a player to enter it.
    pub fn load_with_game_workspace(
        inputs: impl IntoIterator<Item = (PathBuf, Option<PathBuf>)>,
        workspace: Option<PathBuf>,
    ) -> Result<Self, String> {
        let installed = InstalledLevels::load(inputs)?;
        let game = workspace
            .map(|path| {
                AuthoredGameStore::open(&path).load()?.ok_or_else(|| {
                    format!(
                        "authored game workspace {} has no publication",
                        path.display()
                    )
                })
            })
            .transpose()?;
        let (flow, definitions) = if let Some(game) = &game {
            let revision = game.active();
            let definitions = installed.bind_revision(revision)?;
            (revision.flow().clone(), definitions)
        } else {
            installed.admit_legacy_catalog()?
        };
        Ok(Self {
            flow,
            installed,
            definitions,
            game,
        })
    }

    /// Capture the current exact mission definitions and publish their common
    /// graph after validating every bound mission against its actual package.
    pub fn publish_game(
        inputs: impl IntoIterator<Item = (PathBuf, Option<PathBuf>)>,
        workspace: &Path,
        flow: RuntimeFlowDefinition,
        expected_active: Option<&str>,
    ) -> Result<String, String> {
        let installed = InstalledLevels::load(inputs)?;
        let mut hashes = BTreeMap::new();
        for level in installed
            .packages
            .keys()
            .filter(|level| flow.contains_level(level))
        {
            let definition = installed.active_definition(level)?;
            hashes.insert(level.clone(), definition.definition_hash().to_owned());
        }
        let revision = AuthoredGameRevision::new(flow, hashes)?;
        installed.bind_revision(&revision)?;
        let hash = revision.hash().to_owned();
        AuthoredGameStore::open(workspace).publish(expected_active, revision)?;
        Ok(hash)
    }
}

impl InstalledLevels {
    fn load(inputs: impl IntoIterator<Item = (PathBuf, Option<PathBuf>)>) -> Result<Self, String> {
        let capabilities = engine_capabilities().map_err(|error| error.to_string())?;
        let catalog = default_catalog().map_err(|error| error.to_string())?;
        let mut packages = BTreeMap::new();
        let mut workspaces = BTreeMap::new();
        for (root, workspace) in inputs {
            if packages.len() == 64 {
                return Err("authored package set exceeds 64 levels".to_owned());
            }
            let package = Arc::new(
                AuthoredWorldPackage::load(&root, &capabilities, &catalog)
                    .map_err(|error| format!("{}: {error}", root.display()))?,
            );
            let level = package
                .definition
                .runtime_flow()
                .ok_or_else(|| format!("{}: authored package has no runtime flow", root.display()))?
                .bound_level_id()
                .clone();
            if let Some(path) = workspace {
                workspaces.insert(level.clone(), path);
            }
            if packages.insert(level.clone(), package).is_some() {
                return Err(format!("duplicate authored level {}", level.as_str()));
            }
        }
        if packages.is_empty() {
            return Err("authored package set is empty".to_owned());
        }
        Ok(Self {
            packages,
            workspaces,
        })
    }

    fn admit_legacy_catalog(
        &self,
    ) -> Result<
        (
            RuntimeFlowDefinition,
            BTreeMap<SemanticLevelId, Arc<GameDefinition>>,
        ),
        String,
    > {
        let mut flow: Option<RuntimeFlowDefinition> = None;
        let mut definitions = BTreeMap::new();
        for level in self.packages.keys() {
            let definition = self.active_definition(level)?;
            let candidate = definition
                .runtime_flow()
                .ok_or("authored package has no runtime flow")?;
            if let Some(reference) = &flow {
                if !candidate.same_catalog(reference) {
                    return Err("authored packages disagree on the semantic game flow".to_owned());
                }
            } else {
                flow = Some(candidate.clone());
            }
            definitions.insert(level.clone(), Arc::new(definition));
        }
        let flow = flow.ok_or_else(|| "authored package set is empty".to_owned())?;
        let expected = flow.entries().iter().map(|entry| entry.level_id()).chain(
            flow.secret_entries()
                .iter()
                .map(|entry| entry.secret_level_id()),
        );
        for level in expected {
            if !self.packages.contains_key(level) {
                return Err(format!(
                    "authored flow is missing package {}",
                    level.as_str()
                ));
            }
        }
        if self
            .packages
            .keys()
            .any(|level| !flow.contains_level(level))
        {
            return Err("authored package set contains a level outside its flow".to_owned());
        }
        Ok((flow, definitions))
    }

    fn active_definition(&self, level: &SemanticLevelId) -> Result<GameDefinition, String> {
        let package = self.package(level).map_err(|error| error.to_string())?;
        let Some(path) = self.workspaces.get(level) else {
            return Ok(package.definition.clone());
        };
        let definition = WorkspaceStore::open(path)
            .active_definition()
            .map_err(|error| format!("{}: {error}", path.display()))?;
        package
            .effective_presentation(&definition)
            .map_err(|error| error.to_string())?;
        Ok(definition)
    }

    fn bind_revision(
        &self,
        revision: &AuthoredGameRevision,
    ) -> Result<BTreeMap<SemanticLevelId, Arc<GameDefinition>>, String> {
        revision
            .definitions()
            .keys()
            .map(|level| {
                let definition = self
                    .revision_definition(level, revision)
                    .map_err(|error| error.to_string())?;
                Ok((level.clone(), definition))
            })
            .collect()
    }

    fn revision_definition(
        &self,
        level: &SemanticLevelId,
        revision: &AuthoredGameRevision,
    ) -> Result<Arc<GameDefinition>, RuntimeTransitionError> {
        let hash = revision.definitions().get(level).ok_or_else(|| {
            invalid(format!(
                "authored game publication has no mission {}",
                level.as_str()
            ))
        })?;
        let definition = self.retained_definition(level, hash)?;
        let bound = definition
            .bind_authored_game(revision)
            .map_err(|error| invalid(error.to_string()))?;
        self.package(level)?
            .effective_presentation(&bound)
            .map_err(|error| invalid(error.to_string()))?;
        Ok(Arc::new(bound))
    }

    fn package(
        &self,
        level: &SemanticLevelId,
    ) -> Result<&Arc<AuthoredWorldPackage>, RuntimeTransitionError> {
        self.packages.get(level).ok_or_else(|| {
            invalid(format!(
                "authored level {} is not installed",
                level.as_str()
            ))
        })
    }

    fn retained_definition(
        &self,
        level: &SemanticLevelId,
        hash: &str,
    ) -> Result<GameDefinition, RuntimeTransitionError> {
        let package = self.package(level)?;
        if package.definition.definition_hash() == hash {
            return Ok(package.definition.clone());
        }
        let path = self
            .workspaces
            .get(level)
            .ok_or_else(|| invalid("saved authored definition is not installed"))?;
        WorkspaceStore::open(path)
            .retained_definition(hash)
            .map_err(|error| invalid(format!("{}: {error}", path.display())))?
            .ok_or_else(|| invalid("saved authored definition is no longer retained"))
    }
}

impl AuthoredRuntimePackageResolver {
    pub fn flow(&self) -> &RuntimeFlowDefinition {
        &self.flow
    }

    pub(super) fn package(
        &self,
        level: &SemanticLevelId,
    ) -> Result<&Arc<AuthoredWorldPackage>, RuntimeTransitionError> {
        self.installed.package(level)
    }

    pub(super) fn definition(
        &self,
        level: &SemanticLevelId,
    ) -> Result<Arc<GameDefinition>, RuntimeTransitionError> {
        self.definitions
            .get(level)
            .cloned()
            .ok_or_else(|| invalid(format!("authored game has no mission {}", level.as_str())))
    }

    pub(super) fn definition_for_mission(
        &self,
        level: &SemanticLevelId,
        current: &GameDefinition,
    ) -> Result<Arc<GameDefinition>, RuntimeTransitionError> {
        if let Some(revision) = current.authored_game_revision() {
            return self.definition_in_revision(level, revision);
        }
        let catalog = current
            .runtime_flow()
            .ok_or_else(|| invalid("authored definition lacks a catalog"))?;
        let package = self.package(level)?;
        let definition = if let Some(path) = self.installed.workspaces.get(level) {
            WorkspaceStore::open(path)
                .definition_for_catalog(catalog)
                .map_err(|error| invalid(format!("{}: {error}", path.display())))?
        } else {
            None
        };
        let definition = definition
            .or_else(|| {
                package
                    .definition
                    .runtime_flow()
                    .is_some_and(|flow| flow.same_catalog(catalog))
                    .then(|| package.definition.clone())
            })
            .ok_or_else(|| {
                invalid(format!(
                    "no retained mission {} in the requested catalog",
                    level.as_str()
                ))
            })?;
        package
            .effective_presentation(&definition)
            .map_err(|error| invalid(error.to_string()))?;
        Ok(Arc::new(definition))
    }

    fn definition_in_revision(
        &self,
        level: &SemanticLevelId,
        hash: &str,
    ) -> Result<Arc<GameDefinition>, RuntimeTransitionError> {
        let game = self
            .game
            .as_ref()
            .ok_or_else(|| invalid("authored game workspace is not installed"))?;
        if game.active().hash() == hash {
            return self.definition(level);
        }
        let revision = game
            .revision(hash)
            .ok_or_else(|| invalid("authored game publication is no longer retained"))?;
        self.installed.revision_definition(level, revision)
    }

    /// Resolve the exact retained immutable revision named by a replay.
    pub(super) fn definition_by_hash(
        &self,
        level: &SemanticLevelId,
        hash: &str,
        game_revision: Option<&str>,
    ) -> Result<Arc<GameDefinition>, RuntimeTransitionError> {
        if let Some(revision) = game_revision {
            let definition = self.definition_in_revision(level, revision)?;
            if definition.definition_hash() != hash {
                return Err(invalid(
                    "saved mission does not match the retained game publication",
                ));
            }
            return Ok(definition);
        }
        let package = self.package(level)?;
        let definition = self.installed.retained_definition(level, hash)?;
        package
            .effective_presentation(&definition)
            .map_err(|error| invalid(error.to_string()))?;
        Ok(Arc::new(definition))
    }

    pub fn new_game(
        &self,
        runtime: &mut GameRuntime<AuthoredMission>,
        guard: RuntimeGuard,
    ) -> Result<RuntimeIdentity, RuntimeTransitionError> {
        runtime
            .validate_guard(guard)
            .map_err(Box::new)
            .map_err(RuntimeTransitionError::Guard)?;
        runtime.new_game(guard, self.definition(self.flow.entry_level_id())?)
    }

    pub fn show_new_game_map(
        &self,
        runtime: &mut GameRuntime<AuthoredMission>,
        guard: RuntimeGuard,
    ) -> Result<RuntimeIdentity, RuntimeTransitionError> {
        let current = runtime.menu_transition_definition();
        runtime.show_new_game_map_resolved(guard, |level| match &current {
            Some(definition) => self.definition_for_mission(level, definition),
            None => self.definition(level),
        })
    }

    pub fn open_pending(
        &self,
        runtime: &mut GameRuntime<AuthoredMission>,
        guard: RuntimeGuard,
        session_id: u64,
    ) -> Result<RuntimeIdentity, String> {
        runtime
            .validate_guard(guard)
            .map_err(|error| error.to_string())?;
        let identity = runtime.identity();
        let level = identity
            .pending_definition
            .as_ref()
            .and_then(|definition| definition.runtime_flow.as_ref())
            .map(|flow| flow.bound_level_id())
            .ok_or_else(|| "loading has no bound authored level".to_owned())?;
        let input = Arc::clone(self.package(level).map_err(|error| error.to_string())?);
        runtime
            .open_level(guard, &AuthoredWorldAdapter, input, session_id)
            .map_err(|error| error.to_string())
    }

    pub fn campaign_menu_command(
        &self,
        runtime: &mut GameRuntime<AuthoredMission>,
        guard: RuntimeGuard,
        command: CampaignMenuCommand,
    ) -> Result<RuntimeIdentity, RuntimeTransitionError> {
        let current = runtime.menu_transition_definition();
        runtime.campaign_menu_command_resolved(guard, command, |level| match &current {
            Some(definition) => self.definition_for_mission(level, definition),
            None => self.definition(level),
        })
    }

    pub fn accept_transition(
        &self,
        runtime: &mut GameRuntime<AuthoredMission>,
        guard: RuntimeGuard,
        session_guard: SessionGuard,
    ) -> Result<crate::game_runtime::CompletionTransitionReceipt, RuntimeTransitionError> {
        runtime
            .validate_guard(guard)
            .map_err(Box::new)
            .map_err(RuntimeTransitionError::Guard)?;
        let session = runtime
            .session()
            .ok_or_else(|| invalid("completion requires a live authored session"))?;
        session
            .completion_status(session_guard)
            .map_err(Box::new)
            .map_err(RuntimeTransitionError::SessionGuard)?;
        let flow = session
            .definition()
            .runtime_flow()
            .ok_or_else(|| invalid("authored session lost its flow"))?;
        let current = flow
            .entries()
            .iter()
            .find(|entry| entry.level_id() == flow.bound_level_id())
            .ok_or_else(|| invalid("authored session has no ordinary completion edge"))?;
        let next = match current.completion_destination() {
            RuntimeFlowDestination::Level { level_id } => {
                self.definition_for_mission(level_id, session.definition())?
            }
            RuntimeFlowDestination::Title { .. } => Arc::clone(session.definition()),
        };
        runtime.accept_transition(guard, session_guard, next)
    }

    /// Resolve only a portal-produced entry or an active secret's completion.
    /// Both destinations come from the currently retained publication.
    pub fn try_secret_transition(
        &self,
        runtime: &mut GameRuntime<AuthoredMission>,
        guard: RuntimeGuard,
        session_guard: SessionGuard,
    ) -> Result<Option<crate::game_runtime::SecretTransitionReceipt>, RuntimeTransitionError> {
        runtime.validate_guard(guard).map_err(Box::new).map_err(RuntimeTransitionError::Guard)?;
        let session = runtime.session().ok_or_else(|| invalid("secret transition requires a live authored session"))?;
        let status = session.completion_status(session_guard).map_err(Box::new).map_err(RuntimeTransitionError::SessionGuard)?.value;
        if let Some(destination) = session.backend().secret_destination().cloned() {
            let definition = self.definition_for_mission(&destination, session.definition())?;
            let package = Arc::clone(self.package(&destination)?);
            let receipt = runtime.enter_secret_resolved(guard, session_guard, |source| {
                let generation = source.identity().generation.checked_add(1)
                    .and_then(std::num::NonZeroU64::new)
                    .ok_or(RuntimeTransitionError::GenerationExhausted)?;
                let candidate = crate::game_session::GameSession::open_with_generation(
                    &AuthoredWorldAdapter, definition, source.identity().session_id, generation, package,
                ).map_err(|error| RuntimeTransitionError::InvalidNextDefinition { message: error.to_string() })?;
                Ok((destination, candidate, false))
            })?;
            return Ok(Some(receipt));
        }
        if runtime.secret_flow_state().return_frame().is_some()
            && matches!(status, sim_session::GameCompletionStatus::Completed { .. }) {
            let receipt = runtime.return_from_secret_resolved(
                guard, session_guard, crate::game_runtime::secret_flow::SecretMissionOutcome::Completed,
                None, |parent| {
                    let level = parent.selected_level_id.as_ref().ok_or_else(|| invalid("secret return has no originating mission"))?;
                    self.definition_for_mission(level, &parent.definition)
                },
            )?;
            return Ok(Some(receipt));
        }
        Ok(None)
    }

    /// Abandonment preserves discovery and restores the exact parent map.
    pub fn abandon_secret_if_active(
        &self,
        runtime: &mut GameRuntime<AuthoredMission>,
        guard: RuntimeGuard,
        session_guard: SessionGuard,
    ) -> Result<Option<crate::game_runtime::SecretTransitionReceipt>, RuntimeTransitionError> {
        runtime.validate_guard(guard).map_err(Box::new).map_err(RuntimeTransitionError::Guard)?;
        let session = runtime.session().ok_or_else(|| invalid("secret return requires a live authored session"))?;
        session.completion_status(session_guard).map_err(Box::new).map_err(RuntimeTransitionError::SessionGuard)?;
        if runtime.secret_flow_state().return_frame().is_none() {
            return Ok(None);
        }
        runtime.return_from_secret_resolved(
            guard, session_guard, crate::game_runtime::secret_flow::SecretMissionOutcome::Abandoned,
            None, |parent| {
                let level = parent.selected_level_id.as_ref().ok_or_else(|| invalid("secret return has no originating mission"))?;
                self.definition_for_mission(level, &parent.definition)
            },
        ).map(Some)
    }
}
