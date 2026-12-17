//! Recover the actual input prefix when a campaign session is interrupted.
use super::Runtime;
use serde_json::{Value, json};
#[cfg(not(target_arch = "wasm32"))]
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug)]
pub(super) struct PlayReport {
    directory: PathBuf,
    journal: File,
    next: u64,
    preserved: bool,
    visibility: Option<sim_core::campaign::backend::Mc2PrimaryVisibilityChange>,
}

fn publish(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let pending = path.with_extension("pending");
    let mut file = File::create_new(&pending)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(pending, path)?;
    File::open(path.parent().expect("report directory"))?.sync_all()
}

#[cfg(target_arch = "wasm32")]
fn player_build_id() -> Option<&'static str> {
    option_env!("MC2_BROWSER_BUILD_ID")
}

#[cfg(not(target_arch = "wasm32"))]
fn player_build_id() -> Option<&'static str> {
    static ID: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        unsafe extern "C" {
            fn mc_player_build_id(output: *mut u8) -> i32;
        }
        let mut bytes = [0_u8; 64];
        // The shim copies at most 64 bytes and only reads the process image.
        let count = unsafe { mc_player_build_id(bytes.as_mut_ptr()) };
        if count > 0 {
            return bytes
                .get(..count as usize)
                .map(|id| id.iter().map(|byte| format!("{byte:02x}")).collect());
        }
        let mut file = File::open(std::env::current_exe().ok()?).ok()?;
        let mut hash = Sha256::new();
        io::copy(&mut file, &mut hash).ok()?;
        Some(format!("sha256:{:x}", hash.finalize()))
    })
    .as_deref()
}

impl PlayReport {
    fn create(profile: &Path) -> Result<Self, String> {
        let parent = profile.join("reports");
        fs::create_dir_all(&parent).map_err(|e| e.to_string())?;
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?;
        let directory = parent.join(format!("play-{}-{}", time.as_nanos(), std::process::id()));
        fs::create_dir(&directory).map_err(|e| e.to_string())?;
        let journal =
            File::create_new(directory.join("journal.jsonl")).map_err(|e| e.to_string())?;
        Ok(Self {
            directory,
            journal,
            next: 0,
            preserved: false,
            visibility: None,
        })
    }

    fn begin(runtime: &Runtime) -> Result<Self, String> {
        let mut report = Self::create(&runtime.profile_dir)?;
        if runtime.session_counters().is_some() {
            report.visibility = sim_capi::report_primary_visibility(runtime.handle)?;
        }
        let packages: Vec<_> = runtime.packages.iter().map(|p| json!({
            "package": p.package_dir, "owner_cache": p.owner_cache_path,
            "authored_workspace": p.authored_workspace_path, "gameplay_cache_path": p.gameplay_cache_path,
        })).collect();
        publish(
            &report.directory.join("initial.mcs"),
            &runtime.save_game_state()?,
        )
        .map_err(|e| e.to_string())?;
        publish(
            &report.directory.join("manifest.json"),
            &serde_json::to_vec(&json!({
                "contract": "mc2-play-report/v1", "player_build_id":player_build_id(), "game": runtime.game_id, "packages": packages,
                "preferences": runtime.cached_prefs,
                "show_foreign_text":sim_capi::report_foreign_objective_text(runtime.handle)?,
            }))
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        Ok(report)
    }

    fn capture_visibility(&mut self, handle: u64) -> Result<(), String> {
        let current = sim_capi::report_primary_visibility(handle)?;
        if let Some(change) = current
            .as_ref()
            .filter(|new| self.visibility.as_ref() != Some(new))
        {
            let previous = self.visibility.as_ref().filter(|old| {
                old.before_operation == change.before_operation && old.tick == change.tick
            });
            let ids = change
                .identities
                .iter()
                .filter(|id| previous.is_none_or(|old| !old.identities.contains(id)))
                .collect::<Vec<_>>();
            let prior_demands = previous.map_or(0, |old| old.animation_demands.len());
            let demands = change
                .animation_demands
                .get(prior_demands..)
                .ok_or("frame feedback went backwards")?;
            if !ids.is_empty() || !demands.is_empty() {
                self.append(json!({"kind":"visibility","tick":change.tick,"identities":ids,"animation_demands":demands})).map_err(|e|e.to_string())?;
            }
        }
        self.visibility = current;
        Ok(())
    }

    fn append(&mut self, value: Value) -> io::Result<()> {
        // One kernel write normally publishes both the record and newline.
        // Replay treats a missing newline as a torn write.
        let mut bytes = serde_json::to_vec(&value)?;
        bytes.push(b'\n');
        self.journal.write_all(&bytes)
    }
}

impl Drop for PlayReport {
    fn drop(&mut self) {
        if !self.preserved && !std::thread::panicking() {
            // These three files belong exclusively to this live recorder.
            for name in [
                "initial.mcs",
                "initial.pending",
                "manifest.json",
                "manifest.pending",
                "journal.jsonl",
            ] {
                let _ = fs::remove_file(self.directory.join(name));
            }
            let _ = fs::remove_dir(&self.directory);
        }
    }
}

impl Runtime {
    pub(crate) fn startup_failure(
        profile: &Path,
        game: &str,
        error: &str,
    ) -> Result<PathBuf, String> {
        let mut report = PlayReport::create(profile)?;
        publish(
            &report.directory.join("manifest.json"),
            &serde_json::to_vec(&json!({
                "contract":"mc2-play-report/v1", "player_build_id":player_build_id(), "game":game, "packages":[],
            }))
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        report
            .append(json!({"kind":"failure","phase":"startup","error":error}))
            .and_then(|()| report.journal.sync_all())
            .map_err(|e| e.to_string())?;
        report.preserved = true;
        Ok(report.directory.clone())
    }

    fn report_identity(&self) -> Value {
        json!({"mode":self.mode(),"session":self.identity.get("session")})
    }

    fn ensure_report(&mut self) -> Result<(), String> {
        if self.report.is_none() || self.report.as_ref().is_some_and(|r| r.next >= 8192) {
            // Publish the replacement checkpoint before retiring its predecessor.
            self.report = Some(PlayReport::begin(self)?);
        }
        Ok(())
    }

    pub(super) fn checkpoint_preferences(&mut self) {
        match PlayReport::begin(self) {
            Ok(report) => self.report = Some(report),
            Err(error) => self.report_io_error(&error),
        }
    }

    pub(super) fn report_attempt(&mut self, operation: Value) -> Option<u64> {
        // The page owns the recording session. Its in-memory WASI volume has
        // neither a process ID nor a persistent desktop report directory.
        if cfg!(target_arch = "wasm32") || self.report_unavailable {
            return None;
        }
        let before = self.report_identity();
        let result = self.ensure_report().and_then(|()| {
            let r = self.report.as_mut().unwrap();
            r.capture_visibility(self.handle)?;
            let index = r.next;
            r.append(json!({"kind":"attempt","index":index,"before":before,"operation":operation}))
                .map_err(|e| e.to_string())?;
            r.next += 1;
            Ok(index)
        });
        match result {
            Ok(index) => Some(index),
            Err(error) => {
                self.report_io_error(&error);
                None
            }
        }
    }

    pub(super) fn report_outcome(&mut self, index: Option<u64>, error: Option<&String>) {
        let after = self.report_identity();
        if let (Some(r), Some(index)) = (&mut self.report, index)
            && let Err(e) =
                r.append(json!({"kind":"outcome","index":index,"after":after,"error":error}))
        {
            self.report_io_error(&e.to_string());
        }
    }

    pub(crate) fn enter_report_session(&mut self) {
        self.report = None;
        self.report_unavailable = false;
        self.pending_finish = false;
        self.last_failure_report = None;
        self.play_notice = None;
    }

    fn report_io_error(&mut self, error: &str) {
        self.report_unavailable = true;
        self.play_notice = Some(format!("Cannot write play report: {error}"));
        if let Some(mut r) = self.report.take() {
            r.preserved = true;
            self.last_failure_report = Some(r.directory.clone());
            eprintln!("Interrupted play report {}: {error}", r.directory.display());
        } else {
            eprintln!("Cannot record play report: {error}");
        }
    }

    fn seal_report(&mut self, terminal: Value) -> Result<PathBuf, String> {
        if self.report.is_none() {
            self.ensure_report()?;
        }
        let mut r = self.report.take().unwrap();
        r.preserved = true;
        if self.session_counters().is_some() {
            r.capture_visibility(self.handle)?;
        }
        r.append(terminal)
            .and_then(|()| r.journal.sync_all())
            .map_err(|e| e.to_string())?;
        let final_save = self.save_game_state().and_then(|bytes| {
            publish(&r.directory.join("final.mcs"), &bytes).map_err(|error| error.to_string())
        });
        if let Err(error) = final_save {
            r.append(json!({"kind":"failure","phase":"save","error":error}))
                .and_then(|()| r.journal.sync_all())
                .map_err(|io| io.to_string())?;
            return Err(format!(
                "report {} has no final save: {error}",
                r.directory.display()
            ));
        }
        eprintln!("Play report: {}", r.directory.display());
        Ok(r.directory.clone())
    }

    pub fn mark_play_report(&mut self) -> Result<PathBuf, String> {
        if self.report.is_none()
            && let Some(path) = &self.last_failure_report
        {
            return Ok(path.clone());
        }
        self.report_unavailable = false;
        self.seal_report(json!({"kind":"marked"}))
    }

    pub(crate) fn report_failure(&mut self, phase: &str, error: &str) {
        let notice = format!("{phase}: {error}");
        if self.report_unavailable
            || self.last_failure_report.is_some() && self.play_notice.as_deref() == Some(&notice)
        {
            return;
        }
        let sealed = if self.session_counters().is_none()
            && self.report.is_none()
            && self.mode() != "campaign"
        {
            Self::startup_failure(&self.profile_dir, &self.game_id, error)
        } else {
            self.seal_report(json!({"kind":"failure","phase":phase,"error":error}))
        };
        match sealed {
            Ok(path) => {
                eprintln!("{phase}: {error} (report {})", path.display());
                self.play_notice = Some(notice);
                self.last_failure_report = Some(path);
            }
            Err(e) => self.report_io_error(&e),
        }
    }
}
