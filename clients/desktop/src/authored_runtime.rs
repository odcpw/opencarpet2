//! A desktop owner for the neutral authored runtime C ABI.
//! Draft only: endpoint implementation and save/restore are being qualified.
use crate::audio::AudioMixer;
use crate::authored_audio::AuthoredAudio;
use crate::manifest::{PackageInput, ResolvedManifest};
use crate::runtime_kind::{RuntimeKind, authored_indexed_frame};
use crate::smoke_game::LiveSmokeSession;
use serde_json::{Value, json};

unsafe extern "C" {
    fn mc_game_runtime_create_v1(out: *mut u64) -> i32;
    fn mc_game_runtime_destroy_v1(handle: u64) -> i32;
    fn mc_game_runtime_identity_json_v1(
        handle: u64,
        out: *mut u8,
        cap: u32,
        written: *mut u32,
    ) -> i32;
    fn mc_game_runtime_bootstrap_package_set_json_v1(
        handle: u64,
        generation: u64,
        bytes: *const u8,
        len: u32,
    ) -> i32;
    fn mc_game_runtime_cancel_loading_v1(handle: u64, generation: u64) -> i32;
    fn mc_game_runtime_restart_new_game_v1(handle: u64, generation: u64) -> i32;
    fn mc_game_runtime_show_new_game_map_v1(handle: u64, generation: u64) -> i32;
    fn mc_game_runtime_campaign_menu_command_json_v1(
        handle: u64,
        generation: u64,
        bytes: *const u8,
        len: u32,
    ) -> i32;
    fn mc_game_runtime_open_level_v1(handle: u64, generation: u64) -> i32;
    fn mc_game_runtime_authored_hud_json_v1(
        handle: u64,
        outer: u64,
        session: u64,
        tick: u64,
        out: *mut u8,
        cap: u32,
        written: *mut u32,
    ) -> i32;
    fn mc_game_runtime_pause_v1(handle: u64, generation: u64) -> i32;
    fn mc_game_runtime_resume_v1(handle: u64, generation: u64) -> i32;
    fn mc_game_session_step_json_v1(
        handle: u64,
        generation: u64,
        tick: u64,
        bytes: *const u8,
        len: u32,
    ) -> i32;
    fn mc_game_session_snapshot_json_v1(
        handle: u64,
        out: *mut u8,
        cap: u32,
        written: *mut u32,
    ) -> i32;
    fn mc_game_runtime_finish_mission_if_ready_result_v1(
        handle: u64,
        outer: u64,
        session: u64,
        tick: u64,
        changed: *mut u8,
    ) -> i32;
    fn mc_game_runtime_close_v1(handle: u64, outer: u64, session: u64, tick: u64) -> i32;
    fn mc_game_runtime_save_world_json_v1(
        handle: u64,
        outer: u64,
        session: u64,
        tick: u64,
        out: *mut u8,
        cap: u32,
        written: *mut u32,
    ) -> i32;
    fn mc_game_runtime_load_world_json_v1(
        handle: u64,
        outer: u64,
        packages: *const u8,
        packages_len: u32,
        replay: *const u8,
        replay_len: u32,
    ) -> i32;
    fn mc_game_session_objectives_json_v1(
        handle: u64,
        generation: u64,
        tick: u64,
        out: *mut u8,
        cap: u32,
        written: *mut u32,
    ) -> i32;
    fn mc_game_session_events_json_v1(
        handle: u64,
        generation: u64,
        tick: u64,
        cursor: u64,
        limit: u32,
        out: *mut u8,
        cap: u32,
        written: *mut u32,
    ) -> i32;
    fn mc_game_session_audio_json_v1(
        handle: u64,
        generation: u64,
        tick: u64,
        sequence: u64,
        out: *mut u8,
        cap: u32,
        written: *mut u32,
    ) -> i32;
    fn mc_game_runtime_authored_audio_available_v1(
        handle: u64,
        outer: u64,
        session: u64,
        tick: u64,
        sequence: u64,
        available: *mut u8,
    ) -> i32;
    fn mc_native_last_error_length(out: *mut u32) -> i32;
    fn mc_native_last_error_copy(out: *mut u8, cap: u32, written: *mut u32) -> i32;
}

fn check(status: i32, context: &str) -> Result<(), String> {
    if status == 0 {
        return Ok(());
    }
    let mut len = 0_u32;
    // SAFETY: the ABI receives valid output pointers and bounded buffers.
    unsafe {
        mc_native_last_error_length(&mut len);
    }
    let mut bytes = vec![0_u8; len as usize + 1];
    unsafe {
        mc_native_last_error_copy(bytes.as_mut_ptr(), bytes.len() as u32, &mut len);
    }
    Err(format!(
        "{context}: status {status}: {}",
        String::from_utf8_lossy(&bytes[..len as usize])
    ))
}
fn read_bytes(
    context: &str,
    call: impl FnMut(*mut u8, u32, &mut u32) -> i32,
) -> Result<Vec<u8>, String> {
    read_bytes_bounded(context, 16 * 1024 * 1024, call)
}
fn read_bytes_bounded(
    context: &str,
    maximum: usize,
    mut call: impl FnMut(*mut u8, u32, &mut u32) -> i32,
) -> Result<Vec<u8>, String> {
    let mut len = 0;
    let rc = call(std::ptr::null_mut(), 0, &mut len);
    if rc != 10 || len == 0 || len as usize > maximum {
        return Err(format!("{context}: invalid size query {rc}/{len}"));
    }
    let mut bytes = vec![0; len as usize];
    check(call(bytes.as_mut_ptr(), len, &mut len), context)?;
    bytes.truncate(len as usize);
    Ok(bytes)
}

pub struct AuthoredRuntime {
    handle: u64,
    packages: Vec<PackageInput>,
    game_workspace: Option<std::path::PathBuf>,
    identity: Value,
    indices: Vec<u8>,
    palette: Vec<u8>,
    audio: AuthoredAudio,
    audio_session: u64,
    audio_cursor: u64,
}
impl AuthoredRuntime {
    fn fresh(manifest: &ResolvedManifest) -> Result<Self, String> {
        let mut handle = 0;
        check(
            unsafe { mc_game_runtime_create_v1(&mut handle) },
            "create authored runtime",
        )?;
        let runtime = Self {
            handle,
            packages: manifest.packages.clone(),
            game_workspace: manifest.authored_game_workspace_path.clone(),
            identity: Value::Null,
            indices: vec![0; 64_000],
            palette: vec![0; 768],
            audio: AuthoredAudio::default(),
            audio_session: 0,
            audio_cursor: 0,
        };
        Ok(runtime)
    }
    pub fn open(manifest: &ResolvedManifest) -> Result<Self, String> {
        let mut runtime = Self::fresh(manifest)?;
        let handle = runtime.handle;
        let request = runtime.package_request()?;
        check(
            unsafe {
                mc_game_runtime_bootstrap_package_set_json_v1(
                    handle,
                    1,
                    request.as_ptr(),
                    request.len() as u32,
                )
            },
            "bootstrap authored packages",
        )?;
        runtime.refresh()?;
        if RuntimeKind::from_identity(&runtime.identity)? != RuntimeKind::Authored {
            return Err("manifest did not open an authored package set".into());
        }
        crate::manifest::check_game_identity(&manifest.game_id, &runtime.identity)?;
        check(
            unsafe { mc_game_runtime_cancel_loading_v1(handle, runtime.generation()?) },
            "enter authored title",
        )?;
        runtime.refresh()?;
        Ok(runtime)
    }
    fn package_request(&self) -> Result<Vec<u8>, String> {
        serde_json::to_vec(&json!({"request_contract":"carpet-flight-installed-package-set-bootstrap/v1","packages":self.packages,"authored_game_workspace_path":self.game_workspace})).map_err(|e|e.to_string())
    }
    fn refresh(&mut self) -> Result<(), String> {
        let bytes = read_bytes("authored runtime identity", |out, cap, len| unsafe {
            mc_game_runtime_identity_json_v1(self.handle, out, cap, len)
        })?;
        self.identity = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        Ok(())
    }
    fn counter(value: &Value, key: &str) -> Result<u64, String> {
        value
            .get(key)
            .and_then(Value::as_str)
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| format!("runtime identity lacks {key}"))
    }
    fn generation(&self) -> Result<u64, String> {
        Self::counter(&self.identity, "generation")
    }
    fn session(&self) -> Result<(u64, u64), String> {
        let session = self
            .identity
            .get("session")
            .ok_or("authored runtime has no active session")?;
        Ok((
            Self::counter(session, "generation")?,
            Self::counter(session, "tick")?,
        ))
    }
    pub fn debug_command(&mut self, line: &str) -> Result<String, String> {
        let reply = crate::console::runtime_command(self.handle, self.generation()?, line)?;
        self.refresh()?;
        if matches!(line.trim().to_ascii_lowercase().as_str(), "win" | "complete") {
            if self.mode() == "paused" { self.toggle_pause()?; }
            self.accept_completion()?;
        }
        Ok(reply)
    }

    pub fn available_levels(&self) -> Vec<String> {
        self.identity.pointer("/campaign_menu/available_levels").and_then(Value::as_array)
            .into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
    }

    pub fn debug_warp(&mut self, query: &str) -> Result<String, String> {
        if matches!(self.mode(), "playing" | "paused") { self.abandon_secret()?; }
        self.enter_map()?;
        self.debug_command("unlock_all")?;
        let levels = self.available_levels();
        let missions: Vec<_> = levels.iter().map(|id| (id.rsplit('.').next().unwrap_or(id), id.as_str())).collect();
        let id = crate::console::mission_id(&missions, query).ok_or("Unknown mission")?;
        self.menu(json!({"action":"select_mission", "level_id":id}))?;
        self.start_selected()?;
        Ok(format!("Opened {id}"))
    }

    pub fn mode(&self) -> &str {
        self.identity
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
    }
    pub fn selected_mission(&self) -> Option<(String, usize, usize)> {
        let menu = self.identity.get("campaign_menu")?;
        if menu.get("phase")?.as_str()? != "mission_select" { return None; }
        let levels = menu.get("available_levels")?.as_array()?;
        let selected = menu.get("selected_level_id")?.as_str()?;
        let index = levels.iter().position(|level| level.as_str() == Some(selected))?;
        Some((selected.to_owned(), index + 1, levels.len()))
    }
    pub fn select_adjacent_mission(&mut self, forward: bool) -> Result<(), String> {
        let Some((_, index, count)) = self.selected_mission() else { return Ok(()); };
        if count < 2 { return Ok(()); }
        let next = if forward { index % count } else { (index + count - 2) % count };
        let level = self.identity["campaign_menu"]["available_levels"][next]
            .as_str().ok_or("invalid authored mission selection")?.to_owned();
        self.menu(json!({"action":"select_mission", "level_id":level}))
    }
    pub fn secret_active(&self) -> bool {
        self.identity.pointer("/secret_campaign/return_origin").and_then(Value::as_str).is_some()
    }
    pub fn abandon_secret(&mut self) -> Result<(), String> {
        let (session, tick) = self.session()?;
        check(unsafe { mc_game_runtime_close_v1(self.handle, self.generation()?, session, tick) }, "abandon secret mission")?;
        self.refresh()
    }
    pub fn enter_map(&mut self) -> Result<(), String> {
        if self.mode() == "title" {
            check(
                unsafe { mc_game_runtime_restart_new_game_v1(self.handle, self.generation()?) },
                "new authored game",
            )?;
            self.refresh()?;
            check(
                unsafe { mc_game_runtime_show_new_game_map_v1(self.handle, self.generation()?) },
                "show authored map",
            )?;
            self.refresh()?;
        }
        Ok(())
    }
    fn menu(&mut self, command: Value) -> Result<(), String> {
        let bytes = serde_json::to_vec(&command).map_err(|e| e.to_string())?;
        check(
            unsafe {
                mc_game_runtime_campaign_menu_command_json_v1(
                    self.handle,
                    self.generation()?,
                    bytes.as_ptr(),
                    bytes.len() as u32,
                )
            },
            "authored campaign menu",
        )?;
        self.refresh()
    }
    pub fn start_selected(&mut self) -> Result<(), String> {
        if self.mode() == "title" {
            self.enter_map()?;
        }
        if self
            .identity
            .pointer("/campaign_menu/phase")
            .and_then(Value::as_str)
            == Some("results")
        {
            if self
                .identity
                .pointer("/presentation/completion_destination/kind")
                .and_then(Value::as_str)
                == Some("title")
            {
                return self.menu(json!({"action":"return_title"}));
            }
            self.menu(json!({"action":"dismiss_results"}))?;
        }
        self.menu(json!({"action":"start_mission"}))?;
        if self.mode() == "loading" {
            check(
                unsafe { mc_game_runtime_open_level_v1(self.handle, self.generation()?) },
                "open authored mission",
            )?;
            self.refresh()?;
        }
        Ok(())
    }
    pub fn toggle_pause(&mut self) -> Result<(), String> {
        let generation = self.generation()?;
        let (previous_session, _) = self.session()?;
        let rc = match self.mode() {
            "playing" => unsafe { mc_game_runtime_pause_v1(self.handle, generation) },
            "paused" => unsafe { mc_game_runtime_resume_v1(self.handle, generation) },
            _ => return Err("authored pause requires a live mission".into()),
        };
        check(rc, "authored pause/resume")?;
        self.refresh()?;
        if self.audio_session == previous_session {
            self.audio_session = self.session()?.0;
        }
        Ok(())
    }
    pub fn hud(&self) -> Result<Value, String> {
        let (sg, tick) = self.session()?;
        let generation = self.generation()?;
        let bytes = read_bytes("authored HUD", |out, cap, len| unsafe {
            mc_game_runtime_authored_hud_json_v1(self.handle, generation, sg, tick, out, cap, len)
        })?;
        serde_json::from_slice(&bytes).map_err(|e| e.to_string())
    }
    pub fn objectives(&self) -> Result<Value, String> {
        let (sg, tick) = self.session()?;
        let bytes = read_bytes("authored objectives", |out, cap, len| unsafe {
            mc_game_session_objectives_json_v1(self.handle, sg, tick, out, cap, len)
        })?;
        serde_json::from_slice(&bytes).map_err(|e| e.to_string())
    }
    pub fn frame(&self) -> (&[u8], &[u8]) {
        (&self.indices, &self.palette)
    }
    pub fn save(&self) -> Result<Vec<u8>, String> {
        let (sg, tick) = if matches!(self.mode(), "title" | "campaign") {
            (0, 0)
        } else {
            self.session()?
        };
        let outer = self.generation()?;
        read_bytes_bounded("authored save", sim_core::authored_world::MAX_AUTHORED_WORLD_SAVE_BYTES, |out, cap, len| unsafe {
            mc_game_runtime_save_world_json_v1(self.handle, outer, sg, tick, out, cap, len)
        })
    }
    /// Build a candidate before swapping so a rejected restore leaves this
    /// runtime and its currently displayed game untouched.
    pub fn load(&mut self, manifest: &ResolvedManifest, save: &[u8]) -> Result<(), String> {
        let mut candidate = Self::fresh(manifest)?;
        candidate.refresh()?;
        let request = candidate.package_request()?;
        check(
            unsafe {
                mc_game_runtime_load_world_json_v1(
                    candidate.handle,
                    candidate.generation()?,
                    request.as_ptr(),
                    request.len() as u32,
                    save.as_ptr(),
                    save.len() as u32,
                )
            },
            "load authored save",
        )?;
        candidate.refresh()?;
        crate::manifest::check_game_identity(&manifest.game_id, &candidate.identity)?;
        if matches!(candidate.mode(), "paused" | "playing") {
            let (session, tick) = candidate.session()?;
            let bytes = read_bytes("authored event head", |out, cap, len| unsafe {
                mc_game_session_events_json_v1(candidate.handle, session, tick, 0, 1, out, cap, len)
            })?;
            let page: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            let value = page.get("value").ok_or("missing authored event page")?;
            candidate.audio_session = session;
            candidate.audio_cursor = Self::counter(value, "event_head")?;
        }
        std::mem::swap(self, &mut candidate);
        Ok(())
    }
}
impl Drop for AuthoredRuntime {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe {
                mc_game_runtime_destroy_v1(self.handle);
            }
        }
    }
}
impl LiveSmokeSession for AuthoredRuntime {
    fn start_mission(&mut self, level_id: &str) -> Result<(), String> {
        if self.mode() == "title" {
            self.enter_map()?;
        }
        if self
            .identity
            .pointer("/campaign_menu/phase")
            .and_then(Value::as_str)
            == Some("results")
        {
            self.menu(json!({"action":"dismiss_results"}))?;
        }
        self.menu(json!({"action":"select_mission","level_id":level_id}))?;
        self.start_selected()
    }
    fn snapshot(&mut self) -> Result<Value, String> {
        let bytes = read_bytes("authored snapshot", |out, cap, len| unsafe {
            mc_game_session_snapshot_json_v1(self.handle, out, cap, len)
        })?;
        serde_json::from_slice(&bytes).map_err(|e| e.to_string())
    }
    fn step(&mut self, command: &Value) -> Result<(), String> {
        let (sg, tick) = self.session()?;
        let bytes = serde_json::to_vec(command).map_err(|e| e.to_string())?;
        check(
            unsafe {
                mc_game_session_step_json_v1(
                    self.handle,
                    sg,
                    tick,
                    bytes.as_ptr(),
                    bytes.len() as u32,
                )
            },
            "authored step",
        )?;
        self.refresh()
    }
    fn render(&mut self) -> Result<(), String> {
        let (sg, tick) = self.session()?;
        authored_indexed_frame(
            self.handle,
            self.generation()?,
            sg,
            tick,
            &mut self.indices,
            &mut self.palette,
        )
    }
    fn service_audio(&mut self, mixer: &AudioMixer) -> Result<u32, String> {
        let (sg, tick) = self.session()?;
        let outer = self.generation()?;
        if self.audio_session != sg {
            self.audio_session = sg;
            self.audio_cursor = 0;
        }
        let mut count = 0;
        loop {
            let bytes = read_bytes("authored event page", |out, cap, len| unsafe {
                mc_game_session_events_json_v1(
                    self.handle,
                    sg,
                    tick,
                    self.audio_cursor,
                    256,
                    out,
                    cap,
                    len,
                )
            })?;
            let page: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            let events = page
                .pointer("/value/events")
                .and_then(Value::as_array)
                .ok_or("missing authored event page")?;
            for event in events {
                let sequence = event
                    .get("sequence")
                    .and_then(|v| {
                        v.as_u64()
                            .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                    })
                    .ok_or("invalid authored event sequence")?;
                let mut available = 0;
                check(
                    unsafe {
                        mc_game_runtime_authored_audio_available_v1(
                            self.handle,
                            outer,
                            sg,
                            tick,
                            sequence,
                            &mut available,
                        )
                    },
                    "authored audio availability",
                )?;
                if available != 0 {
                    let bytes = read_bytes("authored audio command", |out, cap, len| unsafe {
                        mc_game_session_audio_json_v1(
                            self.handle,
                            sg,
                            tick,
                            sequence,
                            out,
                            cap,
                            len,
                        )
                    })?;
                    let command: Value =
                        serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                    self.audio.play_event(
                        mixer,
                        self.handle,
                        outer,
                        sg,
                        tick,
                        sequence,
                        &command,
                    )?;
                    count += 1;
                }
            }
            let next = page
                .pointer("/value/next_cursor")
                .and_then(|v| {
                    v.as_u64()
                        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                })
                .ok_or("invalid authored event cursor")?;
            if next <= self.audio_cursor {
                break;
            }
            self.audio_cursor = next;
            if events.len() < 256 {
                break;
            }
        }
        Ok(count)
    }

    fn accept_completion(&mut self) -> Result<bool, String> {
        let (sg, tick) = self.session()?;
        let mut changed = 0;
        check(
            unsafe {
                mc_game_runtime_finish_mission_if_ready_result_v1(
                    self.handle,
                    self.generation()?,
                    sg,
                    tick,
                    &mut changed,
                )
            },
            "authored completion",
        )?;
        self.refresh()?;
        Ok(changed != 0)
    }
}
