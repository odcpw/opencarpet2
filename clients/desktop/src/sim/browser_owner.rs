//! Attach the desktop presenters to the runtime already owned by the browser bridge.
use super::*;

impl Runtime {
    pub(crate) fn browser_view(
        handle: u64,
        profile_dir: PathBuf,
        packages: Vec<PackageInput>,
        menu_cache_dir: PathBuf,
        hud_cache_dir: PathBuf,
        media_cache_dir: PathBuf,
    ) -> Self {
        Self {
            handle,
            packages,
            profile_dir,
            menu_cache_dir,
            hud_cache_dir,
            media_cache_dir,
            audio_available: true,
            game_id: "game.magic_carpet_2".to_owned(),
            identity: Value::Null,
            cached_prefs: PlayerPreferences::default(),
            report: None,
            report_unavailable: false,
            pending_finish: false,
            last_failure_report: None,
            play_notice: None,
            hd_art: None,
            native_1080: false,
            warm_restore_context: false,
            obs_buf: Vec::new(),
            scratch_64k: Vec::new(),
            effect_rows: Vec::new(),
            events_json_buf: Vec::new(),
            pending_audio_seqs: Vec::new(),
        }
    }
}
