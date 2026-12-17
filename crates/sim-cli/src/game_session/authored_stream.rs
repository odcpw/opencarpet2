//! Authored branch of the existing guarded JSONL game-session transport.
use super::*;
use sim_core::authored_world::{AuthoredMission, AuthoredRuntimePackageResolver};

pub(super) struct AuthoredStream {
    pub(super) runtime: GameRuntime<AuthoredMission>,
    pub(super) resolver: AuthoredRuntimePackageResolver,
}

pub(super) fn restore<B: sim_core::game_session::GameSessionBackend>(
    title: &GameRuntime<B>,
    resolver: &AuthoredRuntimePackageResolver,
    guard: RuntimeGuardInput,
    bytes: &[u8],
    manifest_game: Option<&str>,
) -> Result<GameRuntime<AuthoredMission>> {
    if title.identity().mode != RuntimeMode::Title {
        return Err(StreamError::new("REPLAY_ERROR", "authored load requires Title"));
    }
    let mut candidate = title.copy_title_for_backend(guard.into())?;
    let identity = resolver
        .load_game_state(&mut candidate, guard.into(), guard.runtime_id.0, bytes)
        .map_err(|error| StreamError::new("REPLAY_ERROR", error))?;
    if let Some(expected) = manifest_game {
        let actual = identity.active_runtime_flow.as_ref().map(|flow| flow.game_id().as_str());
        if actual != Some(expected) {
            return Err(StreamError::new(
                "GAME_ID_MISMATCH",
                format!("manifest selects {expected}, but the save resolves to {}", actual.unwrap_or("an unknown game")),
            ));
        }
    }
    Ok(candidate)
}

fn authored_error(error: GameSessionError<String>) -> StreamError {
    match error {
        GameSessionError::Guard(error) => StreamError::new(error.code.as_str(), error),
        GameSessionError::Backend(error) => StreamError::new("AUTHORED_BACKEND_ERROR", error),
    }
}

impl AuthoredStream {
    fn validate(&self, guard: RuntimeGuardInput) -> Result<()> {
        let identity = self.runtime.identity();
        if guard.runtime_id.0 != identity.runtime_id {
            return Err(StreamError::new("RUNTIME_MISMATCH", "runtime ID is stale"));
        }
        if guard.generation.0 != identity.generation {
            return Err(StreamError::new(
                "GENERATION_MISMATCH",
                "runtime generation is stale",
            ));
        }
        Ok(())
    }

    fn session(&self, guard: SessionGuardInput) -> Result<&GameSession<AuthoredMission>> {
        let session = self.runtime.session().ok_or_else(|| {
            StreamError::new("INVALID_RUNTIME_MODE", "operation requires a live session")
        })?;
        session
            .completion_status(guard.into())
            .map_err(|error| StreamError::new(error.code.as_str(), error))?;
        Ok(session)
    }

    fn snapshot(
        &self,
        guard: SessionGuardInput,
        cursor: Option<String>,
        limit: Option<usize>,
    ) -> Result<Value> {
        let limit = page_limit(limit)?;
        let session = self.session(guard)?;
        let snapshot = session.snapshot();
        let mut value = session.backend().render_observation();
        let prefix = format!(
            "snapshot:{}:{}:{}:{:016x}:",
            snapshot.identity.session_id,
            snapshot.identity.generation,
            snapshot.identity.tick,
            snapshot.value.state_hash
        );
        let offset = page_offset(cursor.as_deref(), &prefix)?;
        let total = value.presentation_entities.len();
        let end = page_end(offset, limit, total)?;
        value.presentation_entities = value.presentation_entities.drain(offset..end).collect();
        Ok(
            json!({"observation": {"identity": snapshot.identity, "value": value},
            "authored_state": snapshot.value, "page": page_metadata(&prefix, end, limit, total)}),
        )
    }

    pub(super) fn dispatch(&mut self, command: Command, manifest_game: Option<&str>) -> Result<Value> {
        match command {
            Command::Discover => Ok(discovery::describe(
                self.runtime.identity(),
                Some(self.resolver.flow()),
                Some(sim_core::authored_world::PackageSetKind::Authored),
            )),
            Command::Identity => Ok(json!(self.runtime.identity())),
            Command::Open { guard, packages } => {
                self.validate(guard)?;
                if packages.is_some() {
                    return Err(StreamError::new(
                        "PACKAGE_SET_ALREADY_INSTALLED",
                        "omit packages to reuse the authored resolver",
                    ));
                }
                Ok(json!(
                    self.resolver.new_game(&mut self.runtime, guard.into())?
                ))
            }
            Command::OpenPending { guard } => {
                self.validate(guard)?;
                Ok(json!(
                    self.resolver
                        .open_pending(&mut self.runtime, guard.into(), guard.runtime_id.0)
                        .map_err(|error| StreamError::new("OPEN_LEVEL_FAILED", error))?
                ))
            }
            Command::Snapshot {
                session_guard,
                cursor,
                limit,
            } => self.snapshot(session_guard, cursor, limit),
            Command::Actors {
                session_guard,
                offset,
                limit,
            } => {
                let request = lifetime_page_request("actor", offset, limit)?;
                Ok(json!(
                    self.session(session_guard)?
                        .actors(session_guard.into(), request)
                        .map_err(|error| StreamError::new(error.code.as_str(), error))?
                ))
            }
            Command::PresentationAsset {
                session_guard,
                semantic_id,
            } => Ok(json!(
                self.session(session_guard)?
                    .presentation_asset(session_guard.into(), &semantic_id)?
            )),
            Command::Objectives { session_guard } => Ok(json!(
                self.session(session_guard)?
                    .objectives(session_guard.into())
                    .map_err(|error| StreamError::new(error.code.as_str(), error))?
            )),
            Command::Economy {
                session_guard,
                offset,
                limit,
            } => {
                let request = lifetime_page_request("economy", offset, limit)?;
                Ok(json!(
                    self.session(session_guard)?
                        .economy(session_guard.into(), request)
                        .map_err(|error| StreamError::new(error.code.as_str(), error))?
                ))
            }
            Command::TerrainWindow {
                session_guard,
                x,
                y,
                width,
                height,
            } => {
                let request = TerrainWindowRequest::new(x, y, width, height).ok_or_else(|| {
                    StreamError::new("INVALID_TERRAIN_WINDOW", "window must fit the terrain")
                })?;
                Ok(json!(
                    self.session(session_guard)?
                        .terrain_window(session_guard.into(), request)
                        .map_err(|error| StreamError::new(error.code.as_str(), error))?
                ))
            }
            Command::Describe { cursor, limit } => {
                let limit = page_limit(limit)?;
                let catalog = default_catalog()
                    .map_err(|error| StreamError::new(error.code.as_str(), error))?;
                let definition = self.runtime.session().map(GameSession::definition);
                let prefix = format!("describe:{}:", catalog.catalog_hash());
                let offset = page_offset(cursor.as_deref(), &prefix)?;
                let total = catalog.descriptors().len();
                let end = page_end(offset, limit, total)?;
                let descriptors = catalog
                    .descriptors()
                    .skip(offset)
                    .take(end - offset)
                    .map(|row| row.to_json(definition.and_then(|d| d.value(&row.id))))
                    .collect::<Vec<_>>();
                Ok(
                    json!({"catalog_hash":catalog.catalog_hash(),"descriptors":descriptors,"page":page_metadata(&prefix,end,limit,total)}),
                )
            }
            Command::Events {
                session_guard,
                cursor,
                limit,
            } => {
                page_limit(Some(limit))?;
                Ok(json!(
                    self.session(session_guard)?
                        .events_after(session_guard.into(), cursor.0, limit)
                        .map_err(authored_error)?
                ))
            }
            Command::Step {
                guard,
                session_guard,
                input,
            } => {
                self.validate(guard)?;
                self.session(session_guard)?;
                if self.runtime.identity().mode != RuntimeMode::Playing {
                    return Err(StreamError::new(
                        "INVALID_RUNTIME_MODE",
                        "step requires Playing",
                    ));
                }
                let input = self
                    .session(session_guard)?
                    .backend()
                    .player_command(&input)
                    .map_err(|error| StreamError::new("UNSUPPORTED_AUTHORED_ACTION", error))?;
                let identity = self
                    .runtime
                    .session_mut()
                    .expect("guarded session")
                    .step(session_guard.into(), input)
                    .map_err(authored_error)?
                    .identity;
                self.snapshot(
                    SessionGuardInput {
                        session_id: Decimal(identity.session_id),
                        generation: Decimal(identity.generation),
                        expected_tick: Decimal(identity.tick),
                    },
                    None,
                    Some(MAX_PAGE),
                )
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
                        PausedFrameError::Session(error) => authored_error(error),
                    })?;
                self.snapshot(session_guard, None, Some(MAX_PAGE))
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
                if let Some(receipt) = self.resolver.try_secret_transition(&mut self.runtime, guard.into(), session_guard.into())? {
                    Ok(json!(receipt))
                } else {
                    Ok(json!(self.resolver.accept_transition(&mut self.runtime, guard.into(), session_guard.into())?))
                }
            },
            Command::CampaignMenu { guard, input } => Ok(json!(
                self.resolver
                    .campaign_menu_command(&mut self.runtime, guard.into(), input)?
            )),
            Command::Save {
                guard,
                session_guard,
                path,
            } => self.save(guard, session_guard, path, false),
            Command::SaveReplay {
                guard,
                session_guard,
                path,
            } => self.save(guard, session_guard, path, true),
            Command::Load {
                guard,
                packages,
                path,
            } => {
                self.validate(guard)?;
                if packages.is_some() {
                    return Err(StreamError::new(
                        "PACKAGE_SET_ALREADY_INSTALLED",
                        "omit packages to reuse the authored resolver",
                    ));
                }
                let bytes = read_save(&path, MAX_AUTHORED_WORLD_SAVE_BYTES)?;
                self.runtime = restore(&self.runtime, &self.resolver, guard, &bytes, manifest_game)?;
                Ok(json!(self.runtime.identity()))
            }
            Command::Close {
                guard,
                session_guard,
            } => {
                if let Some(receipt) = self.resolver.abandon_secret_if_active(&mut self.runtime, guard.into(), session_guard.into())? {
                    Ok(json!(receipt.after))
                } else {
                    Ok(json!(self.runtime.close(guard.into(), session_guard.into())?))
                }
            },
            Command::Shutdown { guard } => {
                self.validate(guard)?;
                Ok(json!({"shutdown":true}))
            }
        }
    }

    fn save(
        &self,
        guard: RuntimeGuardInput,
        session_guard: Option<SessionGuardInput>,
        path: PathBuf,
        replay: bool,
    ) -> Result<Value> {
        self.validate(guard)?;
        let nested = session_guard
            .map(SessionGuard::from)
            .unwrap_or(SessionGuard {
                session_id: guard.runtime_id.0,
                generation: 0,
                expected_tick: 0,
            });
        let bytes = if replay {
            self.resolver.save_replay(&self.runtime, guard.into(), nested)?
        } else {
            self.resolver.save_game_state(&self.runtime, guard.into(), nested)?
        };
        publish_replay(&path, &bytes)
            .map_err(|error| StreamError::new("SAVE_IO_ERROR", error))?;
        let persistence = if replay {
            "authored_fixed_step_replay"
        } else {
            "authored_game_state"
        };
        Ok(json!({"path": path, "bytes": bytes.len(), "persistence": persistence}))
    }
}
