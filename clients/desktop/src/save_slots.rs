//! Desktop persistence for the eight named campaign saves. The engine owns
//! and validates the opaque campaign/replay payload; this module owns files.
use serde::{Deserialize, Serialize};
use sim_core::game_runtime::preferences::PlayerPreferences;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const SLOT_COUNT: usize = 8;
const MAX_REPLAY_BYTES: u64 =
    sim_core::campaign::backend::MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES as u64;
const MAX_STATE_BYTES: u64 = sim_core::campaign::backend::MAX_MC2_WORLD_SAVE_BYTES as u64;
const MAX_SLOT_BYTES: u64 = 2 * MAX_STATE_BYTES + 64 * 1024;
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub struct SavedSlot {
    pub name: String,
    pub payload: Vec<u8>,
    /// The former single midlevel save did not include a preferences snapshot.
    pub preferences: Option<PlayerPreferences>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "contract", deny_unknown_fields)]
enum SlotFile {
    #[serde(rename = "magiccarpet2-desktop-slot/v1")]
    V1 { name: String, replay: String, preferences: PlayerPreferences },
    #[serde(rename = "magiccarpet2-desktop-slot/v2")]
    V2 { name: String, state: String, preferences: PlayerPreferences },
}

#[derive(Clone)]
pub struct SaveSlots {
    directory: PathBuf,
}

impl Default for SaveSlots {
    fn default() -> Self {
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
            })
            .unwrap_or_else(|| PathBuf::from("."));
        Self::new(base.join("magiccarpet2-desktop"))
    }
}

impl SaveSlots {
    pub fn new(directory: PathBuf) -> Self {
        Self { directory }
    }

    fn path(&self, index: usize) -> Result<PathBuf, String> {
        if index >= SLOT_COUNT {
            return Err("save slot index out of range".into());
        }
        Ok(self.directory.join(format!("slot-{}.json", index + 1)))
    }

    /// Presence is sufficient for enabling Load. Invalid or unreadable
    /// files remain visible so the picker can report their individual error.
    pub fn has_saves(&self) -> bool {
        let present = |path: &Path| match fs::metadata(path) {
            Ok(_) => true,
            Err(error) => error.kind() != std::io::ErrorKind::NotFound,
        };
        (0..SLOT_COUNT).any(|index| present(&self.directory.join(format!("slot-{}.json", index + 1))))
            || present(&self.directory.join("midlevel-save.json"))
    }

    /// A damaged or unreadable slot is reported separately from its peers.
    pub fn list(&self) -> Vec<Result<Option<String>, String>> {
        (0..SLOT_COUNT)
            .map(|index| match self.read(index) {
                Ok(Some(slot)) => Ok(Some(slot.name)),
                Ok(None) => Ok(None),
                Err(err) => Err(err),
            })
            .collect()
    }

    pub fn load(&self, index: usize) -> Result<SavedSlot, String> {
        self.read(index)?.ok_or_else(|| "save slot is empty".into())
    }

    fn read(&self, index: usize) -> Result<Option<SavedSlot>, String> {
        let path = self.path(index)?;
        let bytes = match read_bounded(&path, MAX_SLOT_BYTES) {
            Ok(Some(bytes)) => bytes,
            Ok(None) if index == 0 => {
                let Some(replay) =
                    read_bounded(&self.directory.join("midlevel-save.json"), MAX_REPLAY_BYTES)?
                else {
                    return Ok(None);
                };
                if replay.is_empty() {
                    return Err("legacy save is empty".into());
                }
                return Ok(Some(SavedSlot {
                    name: "Quick Save".into(),
                    payload: replay,
                    preferences: None,
                }));
            }
            Ok(None) => return Ok(None),
            Err(err) => return Err(err),
        };
        let slot: SlotFile = serde_json::from_slice(&bytes)
            .map_err(|err| format!("invalid save slot {}: {err}", index + 1))?;
        let (name, payload, preferences) = match slot {
            SlotFile::V1 { name, replay, preferences } => {
                if replay.is_empty() || replay.len() as u64 > MAX_REPLAY_BYTES {
                    return Err(format!("invalid save slot {}", index + 1));
                }
                validate_named_replay(replay.as_bytes())?;
                (name, replay, preferences)
            }
            SlotFile::V2 { name, state, preferences } => {
                if state.is_empty() || state.len() as u64 > MAX_STATE_BYTES {
                    return Err(format!("invalid save slot {}", index + 1));
                }
                validate_named_save(state.as_bytes())?;
                (name, state, preferences)
            }
        };
        if !valid_name(&name) {
            return Err(format!("invalid save slot {}", index + 1));
        }
        preferences.validate()?;
        Ok(Some(SavedSlot { name, payload: payload.into_bytes(), preferences: Some(preferences) }))
    }

    pub fn save(
        &self,
        index: usize,
        name: &str,
        payload: &[u8],
        preferences: &PlayerPreferences,
    ) -> Result<(), String> {
        let path = self.path(index)?;
        if !valid_name(name) {
            return Err("save name must contain 1–19 bytes and no control characters".into());
        }
        if payload.is_empty() || payload.len() as u64 > MAX_STATE_BYTES {
            return Err("invalid save size".into());
        }
        validate_named_save(payload)?;
        preferences.validate()?;
        let state = std::str::from_utf8(payload).map_err(|err| format!("save is not UTF-8: {err}"))?;
        let bytes = serde_json::to_vec(&SlotFile::V2 {
            name: name.into(),
            state: state.into(),
            preferences: preferences.clone(),
        })
        .map_err(|err| err.to_string())?;
        if bytes.len() as u64 > MAX_SLOT_BYTES {
            return Err("save slot exceeds size limit".into());
        }
        fs::create_dir_all(&self.directory)
            .map_err(|err| format!("create save directory: {err}"))?;
        let mut temp_path;
        let mut file = loop {
            let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            temp_path = self.directory.join(format!(
                ".slot-{}-{}-{id}.tmp",
                index + 1,
                // Each browser worker owns its entire virtual filesystem.
                if cfg!(target_arch = "wasm32") { 0 } else { std::process::id() }
            ));
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp_path)
            {
                Ok(file) => break file,
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(format!("create temporary save: {err}")),
            }
        };
        let result = (|| -> std::io::Result<()> {
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp_path, &path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp_path);
        }
        result.map_err(|err| format!("write save slot {}: {err}", index + 1))?;
        // Persist the directory entry as well as the file contents on Unix.
        #[cfg(unix)]
        fs::File::open(&self.directory)
            .and_then(|dir| dir.sync_all())
            .map_err(|err| format!("sync save directory: {err}"))?;
        Ok(())
    }
}

/// Named dialogs accept direct campaign-map state or a paused direct world.
/// The engine validates the full opaque payload and receipt during restore.
pub(crate) fn validate_named_save(payload: &[u8]) -> Result<(), String> {
    validate_named_payload(payload, true, false)
}

/// The receiver accepts both v1 replays and v2 direct state, while each disk
/// envelope is independently restricted to the format it declares.
pub(crate) fn validate_named_load(payload: &[u8]) -> Result<(), String> {
    validate_named_payload(payload, true, true)
}

fn validate_named_replay(replay: &[u8]) -> Result<(), String> {
    validate_named_payload(replay, false, true)
}

fn validate_named_payload(replay: &[u8], allow_world: bool, allow_replay: bool) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Header<'a> {
        #[serde(borrow)]
        save_contract: std::borrow::Cow<'a, str>,
        #[serde(default)]
        paused: Option<bool>,
    }
    let header: Header<'_> =
        serde_json::from_slice(replay).map_err(|err| format!("invalid named save: {err}"))?;
    match header.save_contract.as_ref() {
        sim_core::campaign::backend::MC2_CAMPAIGN_MAP_SAVE_CONTRACT => Ok(()),
        sim_core::campaign::backend::MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT
            if allow_replay && header.paused == Some(true) => Ok(()),
        sim_core::campaign::backend::MC2_WORLD_SAVE_CONTRACT
            if allow_world && header.paused == Some(true) => Ok(()),
        _ => Err("named saves require a campaign map or paused flight".into()),
    }
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 19 && !name.chars().any(char::is_control)
}

fn read_bounded(path: &Path, limit: u64) -> Result<Option<Vec<u8>>, String> {
    use std::io::Read;
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("open {}: {err}", path.display())),
    };
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("read {}: {err}", path.display()))?;
    if bytes.len() as u64 > limit {
        return Err(format!("{} exceeds size limit", path.display()));
    }
    Ok(Some(bytes))
}

#[cfg(test)]
#[path = "save_slots_tests.rs"]
mod tests;
