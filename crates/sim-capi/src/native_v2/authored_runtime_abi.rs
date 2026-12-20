//! Draft tagged authored runtime. It shares GameRuntime and neutral session
//! guards; MC2-specific source presentation/audio endpoints remain separate.
use super::*;
use sim_core::{
    authored_world::{AuthoredMission, AuthoredRuntimePackageResolver},
    game_runtime::{GameRuntime, RuntimeGuard, RuntimeIdentity, RuntimeMode},
};
use sim_session::{GameCommand, GameSession, GameSessionError, SessionGuard};

pub(in crate::native_v2) struct AuthoredRuntimeRecord {
    pub(in crate::native_v2) runtime: GameRuntime<AuthoredMission>,
    pub(in crate::native_v2) resolver: AuthoredRuntimePackageResolver,
    pub(in crate::native_v2) closed: bool,
    pub(super) completion_transition_receipt: Option<super::secret_transition_abi::BoundaryTransitionReceipt>,
}

impl AuthoredRuntimeRecord {
    /// Candidate construction completes before the shared registry variant is
    /// replaced. Invalid package sets leave the original title record intact.
    pub(in crate::native_v2) fn bootstrap<B: sim_session::GameSessionBackend>(
        source: &GameRuntime<B>,
        handle: u64,
        generation: u64,
        roots: Vec<(std::path::PathBuf, Option<std::path::PathBuf>)>,
        game_workspace: Option<std::path::PathBuf>,
    ) -> AbiResult<Self> {
        let guard = RuntimeGuard {
            runtime_id: handle,
            generation,
        };
        let mut runtime = source
            .copy_title_for_backend(guard)
            .map_err(super::map_transition_error)?;
        let resolver = AuthoredRuntimePackageResolver::load_with_game_workspace(roots, game_workspace)
            .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error))?;
        resolver
            .new_game(&mut runtime, guard)
            .map_err(super::map_transition_error)?;
        Ok(Self {
            runtime,
            resolver,
            closed: false,
            completion_transition_receipt: None,
        })
    }

    pub(in crate::native_v2) fn cold_load<B: sim_session::GameSessionBackend>(
        source: &GameRuntime<B>,
        handle: u64,
        generation: u64,
        roots: Vec<(std::path::PathBuf, Option<std::path::PathBuf>)>,
        game_workspace: Option<std::path::PathBuf>,
        save: &[u8],
        world: bool,
    ) -> AbiResult<Self> {
        let guard = RuntimeGuard {
            runtime_id: handle,
            generation,
        };
        let mut runtime = source
            .copy_title_for_backend(guard)
            .map_err(super::map_transition_error)?;
        let resolver = AuthoredRuntimePackageResolver::load_with_game_workspace(roots, game_workspace)
            .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error))?;
        if world {
            resolver.load_game_state(&mut runtime, guard, handle, save)
        } else {
            resolver.load_replay(&mut runtime, guard, handle, save)
        }
            .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error))?;
        Ok(Self {
            runtime,
            resolver,
            closed: false,
            completion_transition_receipt: None,
        })
    }

    pub(in crate::native_v2) fn save(
        &self,
        handle: u64,
        generation: u64,
        session_generation: u64,
        tick: u64,
    ) -> AbiResult<Vec<u8>> {
        self.resolver
            .save_replay(
                &self.runtime,
                RuntimeGuard {
                    runtime_id: handle,
                    generation,
                },
                SessionGuard {
                    session_id: handle,
                    generation: session_generation,
                    expected_tick: tick,
                },
            )
            .map_err(super::map_transition_error)
    }

    pub(in crate::native_v2) fn save_world(
        &self,
        handle: u64,
        generation: u64,
        session_generation: u64,
        tick: u64,
    ) -> AbiResult<Vec<u8>> {
        self.resolver
            .save_game_state(
                &self.runtime,
                RuntimeGuard { runtime_id: handle, generation },
                SessionGuard { session_id: handle, generation: session_generation, expected_tick: tick },
            )
            .map_err(super::map_transition_error)
    }

    pub(in crate::native_v2) fn identity(&self) -> RuntimeIdentity {
        self.runtime.identity()
    }

    pub(super) fn validate(
        &self,
        handle: u64,
        generation: u64,
        mode: RuntimeMode,
    ) -> AbiResult<()> {
        let expected = self.runtime.identity();
        let actual = RuntimeGuard {
            runtime_id: handle,
            generation,
        };
        let code = if handle != expected.runtime_id {
            Some(sim_core::game_runtime::RuntimeGuardErrorCode::RuntimeMismatch)
        } else if generation != expected.generation {
            Some(sim_core::game_runtime::RuntimeGuardErrorCode::GenerationMismatch)
        } else {
            None
        };
        if let Some(code) = code {
            return Err(super::map_transition_error(
                sim_core::game_runtime::RuntimeTransitionError::Guard(Box::new(
                    sim_core::game_runtime::RuntimeGuardError {
                        code,
                        expected,
                        actual,
                    },
                )),
            ));
        }
        if expected.mode != mode {
            return Err(super::map_transition_error(
                sim_core::game_runtime::RuntimeTransitionError::InvalidMode {
                    expected: mode,
                    actual: expected.mode,
                },
            ));
        }
        Ok(())
    }

    pub(in crate::native_v2) fn session(&self) -> AbiResult<&GameSession<AuthoredMission>> {
        self.runtime.session().ok_or_else(|| {
            AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                "authored runtime has no active session",
            )
        })
    }

    pub(in crate::native_v2) fn session_mut(
        &mut self,
    ) -> AbiResult<&mut GameSession<AuthoredMission>> {
        self.runtime.session_mut().ok_or_else(|| {
            AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                "authored runtime has no active session",
            )
        })
    }

    pub(in crate::native_v2) fn open_level(
        &mut self,
        handle: u64,
        generation: u64,
    ) -> AbiResult<()> {
        self.resolver
            .open_pending(
                &mut self.runtime,
                RuntimeGuard {
                    runtime_id: handle,
                    generation,
                },
                handle,
            )
            .map(|_| ())
            .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error))
    }

    pub(in crate::native_v2) fn cancel_loading(
        &mut self,
        handle: u64,
        generation: u64,
    ) -> AbiResult<()> {
        self.runtime
            .cancel_loading(RuntimeGuard {
                runtime_id: handle,
                generation,
            })
            .map_err(super::map_transition_error)?;
        self.completion_transition_receipt = None;
        Ok(())
    }

    pub(in crate::native_v2) fn restart(&mut self, handle: u64, generation: u64) -> AbiResult<()> {
        self.resolver
            .new_game(
                &mut self.runtime,
                RuntimeGuard {
                    runtime_id: handle,
                    generation,
                },
            )
            .map(|_| ())
            .map_err(super::map_transition_error)
    }

    pub(in crate::native_v2) fn show_map(&mut self, handle: u64, generation: u64) -> AbiResult<()> {
        self.resolver
            .show_new_game_map(
                &mut self.runtime,
                RuntimeGuard {
                    runtime_id: handle,
                    generation,
                },
            )
            .map(|_| ())
            .map_err(super::map_transition_error)
    }

    pub(in crate::native_v2) fn menu_command(
        &mut self,
        handle: u64,
        generation: u64,
        request: &str,
    ) -> AbiResult<()> {
        self.validate(handle, generation, RuntimeMode::Campaign)?;
        let command = serde_json::from_str(request).map_err(|error| {
            AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                format!("INVALID_CAMPAIGN_ACTION: {error}"),
            )
        })?;
        self.resolver
            .campaign_menu_command(
                &mut self.runtime,
                RuntimeGuard {
                    runtime_id: handle,
                    generation,
                },
                command,
            )
            .map_err(super::map_transition_error)?;
        self.completion_transition_receipt = None;
        Ok(())
    }

    pub(super) fn accept_transition(
        &mut self, handle: u64, generation: u64, session_generation: u64, tick: u64,
    ) -> AbiResult<()> {
        let runtime_guard = RuntimeGuard { runtime_id: handle, generation };
        let session_guard = SessionGuard { session_id: handle, generation: session_generation, expected_tick: tick };
        if let Some(receipt) = self.resolver.try_secret_transition(&mut self.runtime, runtime_guard, session_guard)
            .map_err(super::map_transition_error)? {
            self.completion_transition_receipt = Some(
                super::secret_transition_abi::BoundaryTransitionReceipt::SecretTransition { secret_transition: receipt },
            );
            return Ok(());
        }
        let receipt = self.resolver.accept_transition(
            &mut self.runtime,
            runtime_guard,
            session_guard,
        ).map_err(super::map_transition_error)?;
        self.completion_transition_receipt = Some(
            super::secret_transition_abi::BoundaryTransitionReceipt::OrdinaryCompletion {
                ordinary_completion: receipt,
            },
        );
        Ok(())
    }

    pub(in crate::native_v2) fn finish_if_ready(
        &mut self,
        handle: u64,
        generation: u64,
        session_generation: u64,
        tick: u64,
    ) -> AbiResult<bool> {
        self.validate(handle, generation, RuntimeMode::Playing)?;
        let guard = SessionGuard {
            session_id: handle,
            generation: session_generation,
            expected_tick: tick,
        };
        match self
            .session()?
            .completion_status(guard)
            .map_err(super::super::game_session_abi::map_guard_error)?
            .value
        {
            sim_session::GameCompletionStatus::InProgress => Ok(false),
            sim_session::GameCompletionStatus::Completed { .. } => {
                self.accept_transition(handle, generation, session_generation, tick)?;
                Ok(true)
            }
            sim_session::GameCompletionStatus::Unsupported => Err(AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                "authored completion is unsupported",
            )),
            sim_session::GameCompletionStatus::Invalid { message } => {
                Err(AbiError::new(MC_STATUS_VALIDATION_FAILED, message))
            }
        }
    }

    pub(in crate::native_v2) fn pause(&mut self, handle: u64, generation: u64) -> AbiResult<()> {
        self.runtime
            .pause(RuntimeGuard {
                runtime_id: handle,
                generation,
            })
            .map(|_| ())
            .map_err(super::map_transition_error)
    }

    pub(in crate::native_v2) fn resume(&mut self, handle: u64, generation: u64) -> AbiResult<()> {
        self.runtime
            .resume(RuntimeGuard {
                runtime_id: handle,
                generation,
            })
            .map(|_| ())
            .map_err(super::map_transition_error)
    }

    pub(in crate::native_v2) fn close(
        &mut self,
        handle: u64,
        generation: u64,
        session_generation: u64,
        tick: u64,
    ) -> AbiResult<()> {
        let runtime_guard = RuntimeGuard { runtime_id: handle, generation };
        let session_guard = SessionGuard { session_id: handle, generation: session_generation, expected_tick: tick };
        if let Some(receipt) = self.resolver.abandon_secret_if_active(&mut self.runtime, runtime_guard, session_guard)
            .map_err(super::map_transition_error)? {
            self.completion_transition_receipt = Some(
                super::secret_transition_abi::BoundaryTransitionReceipt::SecretTransition { secret_transition: receipt },
            );
            return Ok(());
        }
        self.runtime
            .close(runtime_guard, session_guard)
            .map_err(super::map_transition_error)?;
        self.completion_transition_receipt = None;
        Ok(())
    }

    pub(in crate::native_v2) fn paused_frame(
        &mut self,
        handle: u64,
        generation: u64,
        session_generation: u64,
        tick: u64,
        elapsed: u32,
        show_objective: bool,
    ) -> AbiResult<()> {
        self.runtime
            .paused_frame_timed(
                RuntimeGuard {
                    runtime_id: handle,
                    generation,
                },
                SessionGuard {
                    session_id: handle,
                    generation: session_generation,
                    expected_tick: tick,
                },
                elapsed,
                show_objective,
            )
            .map(|_| ())
            .map_err(|error| match error {
                sim_core::game_runtime::PausedFrameError::Transition(error) => {
                    super::map_transition_error(error)
                }
                sim_core::game_runtime::PausedFrameError::Session(GameSessionError::Guard(
                    error,
                )) => super::super::game_session_abi::map_guard_error(error),
                sim_core::game_runtime::PausedFrameError::Session(GameSessionError::Backend(
                    error,
                )) => AbiError::new(MC_STATUS_VALIDATION_FAILED, error),
            })
    }

    pub(in crate::native_v2) fn step(
        &mut self,
        guard: SessionGuard,
        command: GameCommand,
    ) -> AbiResult<()> {
        if self.runtime.identity().mode != RuntimeMode::Playing {
            return Err(AbiError::new(
                MC_STATUS_INVALID_ARGUMENT,
                "authored step requires Playing",
            ));
        }
        self.session()?
            .completion_status(guard)
            .map_err(super::super::game_session_abi::map_guard_error)?;
        let input = self
            .session()?
            .backend()
            .player_command(&command)
            .map_err(|message| AbiError::new(MC_STATUS_INVALID_ARGUMENT, message))?;
        self.session_mut()?
            .step(guard, input)
            .map(|_| ())
            .map_err(|error| match error {
                GameSessionError::Guard(error) => {
                    super::super::game_session_abi::map_guard_error(error)
                }
                GameSessionError::Backend(error) => {
                    AbiError::new(MC_STATUS_VALIDATION_FAILED, error)
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        mc_game_runtime_bootstrap_package_set_json_v1, mc_game_runtime_create_v1,
        mc_game_runtime_destroy_v1, mc_game_runtime_identity_json_v1,
        mc_game_runtime_load_replay_json_v1, mc_game_runtime_load_world_json_v1,
        mc_game_runtime_open_level_v1, mc_game_runtime_pause_v1, mc_game_runtime_resume_v1,
        mc_game_runtime_save_replay_json_v1, mc_game_runtime_save_world_json_v1,
    };
    use super::*;
    use crate::native_v2::game_session_abi::{
        mc_game_session_snapshot_json_v1, mc_game_session_step_json_v1,
    };

    fn identity(handle: u64) -> serde_json::Value {
        let mut bytes = vec![0; 1024 * 1024];
        let mut n = 0;
        assert_eq!(
            mc_game_runtime_identity_json_v1(
                handle,
                bytes.as_mut_ptr(),
                bytes.len() as u32,
                &mut n
            ),
            MC_STATUS_OK
        );
        serde_json::from_slice(&bytes[..n as usize]).unwrap()
    }
    fn snapshot(handle: u64) -> serde_json::Value {
        let mut bytes = vec![0; 1024 * 1024];
        let mut n = 0;
        assert_eq!(
            mc_game_session_snapshot_json_v1(
                handle,
                bytes.as_mut_ptr(),
                bytes.len() as u32,
                &mut n
            ),
            MC_STATUS_OK
        );
        serde_json::from_slice(&bytes[..n as usize]).unwrap()
    }
    fn counter(value: &serde_json::Value, key: &str) -> u64 {
        value[key].as_str().unwrap().parse().unwrap()
    }

    #[test]
    #[ignore = "requires generated Salt Meadow authored sample"]
    fn authored_world_save_cold_load_and_replay_compatibility() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../games/salt-meadow/.generated");
        let request = serde_json::to_vec(&serde_json::json!({
            "request_contract":"carpet-flight-installed-package-set-bootstrap/v1",
            "packages":[{"package_dir":root.join("salt_meadow")},{"package_dir":root.join("cloudwell")}]
        })).unwrap();
        let mut source = 0;
        assert_eq!(mc_game_runtime_create_v1(&mut source), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_bootstrap_package_set_json_v1(source, 1, request.as_ptr(), request.len() as u32), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_open_level_v1(source, counter(&identity(source), "generation")), MC_STATUS_OK);
        let live = identity(source);
        let sg = counter(&live["session"], "generation");
        let command = br#"{"longitudinal":"accelerate"}"#;
        assert_eq!(mc_game_session_step_json_v1(source, sg, 0, command.as_ptr(), command.len() as u32), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_pause_v1(source, counter(&identity(source), "generation")), MC_STATUS_OK);
        let paused = identity(source);
        let rg = counter(&paused, "generation");
        let sg = counter(&paused["session"], "generation");
        let tick = counter(&paused["session"], "tick");
        let save = |world: bool| {
            let call = if world { mc_game_runtime_save_world_json_v1 } else { mc_game_runtime_save_replay_json_v1 };
            let mut n = 0;
            assert_eq!(call(source, rg, sg, tick, std::ptr::null_mut(), 0, &mut n), MC_STATUS_BOUNDS);
            let mut bytes = vec![0; n as usize];
            assert_eq!(call(source, rg, sg, tick, bytes.as_mut_ptr(), n, &mut n), MC_STATUS_OK);
            bytes
        };
        let world = save(true);
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&world).unwrap()["payload"]["save_contract"], "authored-runtime-world/v1");
        let replay = save(false);
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&replay).unwrap()["payload"]["save_contract"], "authored-runtime-replay/v6");
        let mut ignored_length = 0;
        assert_ne!(mc_game_runtime_save_world_json_v1(source, rg, sg, tick + 1, std::ptr::null_mut(), 0, &mut ignored_length), MC_STATUS_BOUNDS);
        for bytes in [&world, &replay] {
            let mut cold = 0;
            assert_eq!(mc_game_runtime_create_v1(&mut cold), MC_STATUS_OK);
            let before = identity(cold);
            let mut bad: serde_json::Value = serde_json::from_slice(bytes).unwrap();
            bad["payload_sha256"] = serde_json::json!("0".repeat(64));
            let bad = serde_json::to_vec(&bad).unwrap();
            assert_ne!(mc_game_runtime_load_world_json_v1(cold, 1, request.as_ptr(), request.len() as u32, bad.as_ptr(), bad.len() as u32), MC_STATUS_OK);
            assert_eq!(identity(cold), before, "failed load must not publish a candidate");
            assert_eq!(mc_game_runtime_load_world_json_v1(cold, 1, request.as_ptr(), request.len() as u32, bytes.as_ptr(), bytes.len() as u32), MC_STATUS_OK);
            assert_eq!(identity(cold)["mode"], "paused");
            assert_eq!(snapshot(cold)["value"], snapshot(source)["value"]);
            assert_eq!(mc_game_runtime_destroy_v1(cold), MC_STATUS_OK);
        }
        assert_eq!(mc_game_runtime_destroy_v1(source), MC_STATUS_OK);
    }

    #[test]
    #[ignore = "requires generated Salt Meadow authored sample"]
    fn authored_abi_cold_replay_preserves_state_audio_and_guarded_buffers() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../games/salt-meadow/.generated");
        let request=serde_json::to_vec(&serde_json::json!({"request_contract":"carpet-flight-installed-package-set-bootstrap/v1",
            "packages":[{"package_dir":root.join("salt_meadow")},{"package_dir":root.join("cloudwell")}]})).unwrap();
        let mut original = 0;
        assert_eq!(mc_game_runtime_create_v1(&mut original), MC_STATUS_OK);
        assert_eq!(
            mc_game_runtime_bootstrap_package_set_json_v1(
                original,
                1,
                request.as_ptr(),
                request.len() as u32
            ),
            MC_STATUS_OK
        );
        let loading = identity(original);
        assert_eq!(loading["package_kind"], "authored");
        assert_eq!(
            mc_game_runtime_open_level_v1(original, counter(&loading, "generation")),
            MC_STATUS_OK
        );
        let playing = identity(original);
        let sg = counter(&playing["session"], "generation");
        let load_sprite = |id: &[u8]| {
            let mut bytes = vec![0; 64 * 1024];
            let mut length = 0;
            assert_eq!(
                crate::native_v2::game_session_abi::mc_game_session_presentation_asset_json_v1(
                    original, sg, 0, id.as_ptr(), id.len() as u32,
                    bytes.as_mut_ptr(), bytes.len() as u32, &mut length,
                ),
                MC_STATUS_OK
            );
            serde_json::from_slice::<serde_json::Value>(&bytes[..length as usize]).unwrap()
        };
        let goat = load_sprite(b"asset.goat.meadow");
        assert_eq!(goat, load_sprite(b"presentation.creature.goat.sprite"));
        assert_eq!(goat["value"]["slot_id"], "presentation.creature.goat.sprite");
        assert!(!goat["value"]["indices"].as_array().unwrap().is_empty());
        let command = br#"{"cast_left":true}"#;
        assert_eq!(
            mc_game_session_step_json_v1(original, sg, 0, command.as_ptr(), command.len() as u32),
            MC_STATUS_OK
        );
        let playing = identity(original);
        let tick = counter(&playing["session"], "tick");
        assert_eq!(tick, 1);
        let before = snapshot(original);
        assert_eq!(
            mc_game_runtime_pause_v1(original, counter(&playing, "generation")),
            MC_STATUS_OK
        );
        let paused = identity(original);
        let pg = counter(&paused, "generation");
        let psg = counter(&paused["session"], "generation");
        let mut n = 0;
        assert_eq!(
            mc_game_runtime_save_replay_json_v1(
                original,
                pg,
                psg,
                tick,
                std::ptr::null_mut(),
                0,
                &mut n
            ),
            MC_STATUS_BOUNDS
        );
        assert!(n > 0);
        let mut saved = vec![0; n as usize];
        assert_eq!(
            mc_game_runtime_save_replay_json_v1(
                original,
                pg,
                psg,
                tick,
                saved.as_mut_ptr(),
                n,
                &mut n
            ),
            MC_STATUS_OK
        );
        let mut cold = 0;
        assert_eq!(mc_game_runtime_create_v1(&mut cold), MC_STATUS_OK);
        let before_bad = identity(cold);
        let mut bad: serde_json::Value = serde_json::from_slice(&saved).unwrap();
        bad["payload"]["commands"][0][0] = serde_json::json!(99);
        let bad = serde_json::to_vec(&bad).unwrap();
        assert_ne!(
            mc_game_runtime_load_replay_json_v1(
                cold,
                1,
                request.as_ptr(),
                request.len() as u32,
                bad.as_ptr(),
                bad.len() as u32
            ),
            MC_STATUS_OK
        );
        assert_eq!(
            identity(cold),
            before_bad,
            "failed replay must not publish a candidate"
        );
        assert_eq!(
            mc_game_runtime_load_replay_json_v1(
                cold,
                1,
                request.as_ptr(),
                request.len() as u32,
                saved.as_ptr(),
                saved.len() as u32
            ),
            MC_STATUS_OK
        );
        let restored = identity(cold);
        assert_eq!(restored["mode"], "paused");
        assert_eq!(snapshot(cold)["value"], before["value"]);
        assert_eq!(mc_game_runtime_resume_v1(original, pg), MC_STATUS_OK);
        assert_eq!(
            mc_game_runtime_resume_v1(cold, counter(&restored, "generation")),
            MC_STATUS_OK
        );
        for handle in [original, cold] {
            let live = identity(handle);
            let sg = counter(&live["session"], "generation");
            let tick = counter(&live["session"], "tick");
            let input = b"{}";
            assert_eq!(
                mc_game_session_step_json_v1(handle, sg, tick, input.as_ptr(), input.len() as u32),
                MC_STATUS_OK
            );
        }
        assert_eq!(
            snapshot(original)["value"],
            snapshot(cold)["value"],
            "cold continuation differs"
        );
        assert_eq!(mc_game_runtime_destroy_v1(original), MC_STATUS_OK);
        assert_eq!(mc_game_runtime_destroy_v1(cold), MC_STATUS_OK);
    }

    #[test]
    #[ignore = "requires generated Salt Meadow authored sample"]
    fn authored_completion_uses_shared_boundary_and_receipts() {
        use super::super::{
            mc_game_runtime_accept_transition_v1, mc_game_runtime_boundary_transition_receipt_json_v1,
            mc_game_runtime_campaign_menu_command_json_v1, mc_game_runtime_completion_transition_receipt_json_v1,
            mc_game_runtime_finish_mission_if_ready_result_v1, mc_game_runtime_finish_mission_if_ready_v1,
        };
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../games/salt-meadow/.generated");
        let request = serde_json::to_vec(&serde_json::json!({
            "request_contract":"carpet-flight-installed-package-set-bootstrap/v1",
            "packages":[{"package_dir":root.join("salt_meadow")},{"package_dir":root.join("cloudwell")}]
        })).unwrap();
        for direct in [true, false] {
            let mut handle = 0;
            assert_eq!(mc_game_runtime_create_v1(&mut handle), MC_STATUS_OK);
            assert_eq!(mc_game_runtime_bootstrap_package_set_json_v1(handle, 1, request.as_ptr(), request.len() as u32), MC_STATUS_OK);
            assert_eq!(mc_game_runtime_open_level_v1(handle, counter(&identity(handle), "generation")), MC_STATUS_OK);
            let live = identity(handle);
            let rg = counter(&live, "generation");
            let sg = counter(&live["session"], "generation");
            let mut changed = 99;
            assert_eq!(mc_game_runtime_finish_mission_if_ready_result_v1(handle, rg, sg, 0, &mut changed), MC_STATUS_OK);
            assert_eq!(changed, 0);
            assert_eq!(mc_game_runtime_finish_mission_if_ready_v1(handle, rg, sg, 0), MC_STATUS_OK);
            assert_ne!(mc_game_runtime_accept_transition_v1(handle, rg, sg, 0), MC_STATUS_OK);
            assert_eq!(identity(handle), live);
            changed = 99;
            assert_ne!(mc_game_runtime_finish_mission_if_ready_result_v1(handle, rg, sg, 1, &mut changed), MC_STATUS_OK);
            assert_eq!(changed, 0);
            assert_eq!(identity(handle), live);
            for command in [br#"{"longitudinal":"accelerate"}"#.as_slice(), br#"{"cast_left":true}"#, br#"{"cast_left":true}"#, br#"{"cast_left":true}"#] {
                let tick = counter(&identity(handle)["session"], "tick");
                assert_eq!(mc_game_session_step_json_v1(handle, sg, tick, command.as_ptr(), command.len() as u32), MC_STATUS_OK);
            }
            let complete = identity(handle);
            let tick = counter(&complete["session"], "tick");
            assert_eq!(tick, 4);
            assert_ne!(mc_game_runtime_accept_transition_v1(handle, rg, sg, tick - 1), MC_STATUS_OK);
            assert_eq!(identity(handle), complete);
            if direct {
                assert_eq!(mc_game_runtime_accept_transition_v1(handle, rg, sg, tick), MC_STATUS_OK);
            } else {
                assert_eq!(mc_game_runtime_finish_mission_if_ready_result_v1(handle, rg, sg, tick, &mut changed), MC_STATUS_OK);
                assert_eq!(changed, 1);
            }
            let mut bytes = vec![0; 1024 * 1024];
            let mut n = 0;
            assert_eq!(mc_game_runtime_completion_transition_receipt_json_v1(handle, bytes.as_mut_ptr(), bytes.len() as u32, &mut n), MC_STATUS_OK);
            let receipt: serde_json::Value = serde_json::from_slice(&bytes[..n as usize]).unwrap();
            assert_eq!(receipt["completed_level_id"], "level.salt_meadow");
            assert_eq!(mc_game_runtime_boundary_transition_receipt_json_v1(handle, bytes.as_mut_ptr(), bytes.len() as u32, &mut n), MC_STATUS_OK);
            let boundary: serde_json::Value = serde_json::from_slice(&bytes[..n as usize]).unwrap();
            assert_eq!(boundary["kind"], "ordinary_completion");
            assert_eq!(boundary["ordinary_completion"], receipt);
            assert_ne!(mc_game_runtime_accept_transition_v1(handle, rg, sg, tick), MC_STATUS_OK);
            assert_eq!(mc_game_runtime_completion_transition_receipt_json_v1(handle, bytes.as_mut_ptr(), bytes.len() as u32, &mut n), MC_STATUS_OK);
            assert_eq!(serde_json::from_slice::<serde_json::Value>(&bytes[..n as usize]).unwrap(), receipt);
            let results = identity(handle);
            let command = br#"{"action":"dismiss_results"}"#;
            assert_eq!(mc_game_runtime_campaign_menu_command_json_v1(handle, counter(&results, "generation"), command.as_ptr(), command.len() as u32), MC_STATUS_OK);
            assert_ne!(mc_game_runtime_completion_transition_receipt_json_v1(handle, bytes.as_mut_ptr(), bytes.len() as u32, &mut n), MC_STATUS_OK);
            assert_ne!(mc_game_runtime_boundary_transition_receipt_json_v1(handle, bytes.as_mut_ptr(), bytes.len() as u32, &mut n), MC_STATUS_OK);
            assert_eq!(mc_game_runtime_destroy_v1(handle), MC_STATUS_OK);
        }
    }
}
