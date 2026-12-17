//! Atomic, immutable publications of an authored game's flow and mission inputs.
//!
//! A revision contains identities, not package bytes. The caller validates the
//! packages, definitions and their assets before publishing and when reopening.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    WorkspaceStore,
    runtime_flow::{RuntimeFlowDefinition, SemanticLevelId},
};

const REVISION_SCHEMA: &str = "authored-game-revision/v1";
const STORE_SCHEMA: &str = "authored-game-publication/v1";
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

/// A closed game catalog and the exact input definition for each mission.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoredGameRevision {
    schema: String,
    hash: String,
    flow: RuntimeFlowDefinition,
    definitions: BTreeMap<SemanticLevelId, String>,
}

impl AuthoredGameRevision {
    pub fn new(
        flow: RuntimeFlowDefinition,
        definitions: BTreeMap<SemanticLevelId, String>,
    ) -> Result<Self, String> {
        let mut revision = Self {
            schema: REVISION_SCHEMA.into(),
            hash: String::new(),
            flow,
            definitions,
        };
        revision.hash = revision.content_hash();
        revision.verify()?;
        Ok(revision)
    }

    #[must_use]
    pub fn hash(&self) -> &str {
        &self.hash
    }

    #[must_use]
    pub fn flow(&self) -> &RuntimeFlowDefinition {
        &self.flow
    }

    #[must_use]
    pub fn definitions(&self) -> &BTreeMap<SemanticLevelId, String> {
        &self.definitions
    }

    pub fn verify(&self) -> Result<(), String> {
        if self.schema != REVISION_SCHEMA || self.hash != self.content_hash() {
            return Err("authored game revision schema or content hash is invalid".into());
        }
        self.flow.verify().map_err(|error| error.to_string())?;
        if self.flow.bound_level_id() != self.flow.entry_level_id() {
            return Err("authored game flow must bind its entry level".into());
        }
        let expected: BTreeSet<_> = self
            .flow
            .entries()
            .iter()
            .map(|entry| entry.level_id())
            .chain(
                self.flow
                    .secret_entries()
                    .iter()
                    .map(|entry| entry.secret_level_id()),
            )
            .collect();
        if expected.len() > 64
            || expected.len() != self.definitions.len()
            || self
                .definitions
                .keys()
                .any(|level| !expected.contains(level))
        {
            return Err("authored game definitions do not match the flow's mission set".into());
        }
        for hash in self.definitions.values() {
            crate::lower_content_hash(hash, "authored_game.definition_hash")
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    fn content_hash(&self) -> String {
        let payload = (&self.schema, &self.flow, &self.definitions);
        format!(
            "sha256:{:x}",
            Sha256::digest(serde_json::to_vec(&payload).expect("game revision serializes"))
        )
    }
}

/// The single commit point and its immutable revision history.
#[derive(Clone, Debug, Serialize)]
pub struct AuthoredGamePublication {
    schema: String,
    active: String,
    revisions: BTreeMap<String, AuthoredGameRevision>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublicationWire {
    schema: String,
    active: String,
    revisions: BTreeMap<String, AuthoredGameRevision>,
}

impl<'de> Deserialize<'de> for AuthoredGamePublication {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = PublicationWire::deserialize(deserializer)?;
        let publication = Self {
            schema: wire.schema,
            active: wire.active,
            revisions: wire.revisions,
        };
        publication.verify().map_err(serde::de::Error::custom)?;
        Ok(publication)
    }
}

impl AuthoredGamePublication {
    #[must_use]
    pub fn active(&self) -> &AuthoredGameRevision {
        self.revisions
            .get(&self.active)
            .expect("validated active revision")
    }

    #[must_use]
    pub fn revision(&self, hash: &str) -> Option<&AuthoredGameRevision> {
        self.revisions.get(hash)
    }

    fn verify(&self) -> Result<(), String> {
        if self.schema != STORE_SCHEMA || !self.revisions.contains_key(&self.active) {
            return Err("authored game publication schema or active revision is invalid".into());
        }
        let game_id = self.active().flow().game_id();
        for (hash, revision) in &self.revisions {
            revision.verify()?;
            if hash != revision.hash() {
                return Err("authored game revision key does not match its content".into());
            }
            if revision.flow().game_id() != game_id {
                return Err("authored game publications must retain the same game ID".into());
            }
        }
        Ok(())
    }
}

/// One file is the commit point; all publishers in its directory share the
/// existing definition-workspace lock, including stale-writer recovery.
#[derive(Clone, Debug)]
pub struct AuthoredGameStore {
    path: PathBuf,
}

impl AuthoredGameStore {
    #[must_use]
    pub fn open(path: impl AsRef<Path>) -> Self {
        Self {
            path: path.as_ref().to_owned(),
        }
    }

    pub fn load(&self) -> Result<Option<AuthoredGamePublication>, String> {
        // An atomic rename publishes a complete file. Reading does not need
        // the writer lock or write access to the installed content.
        self.read()
    }

    /// Publish only if the active revision still equals the caller's expected
    /// hash. `None` creates a store and never replaces an existing publication.
    pub fn publish(
        &self,
        expected_active: Option<&str>,
        revision: AuthoredGameRevision,
    ) -> Result<(), String> {
        revision.verify()?;
        let lock = WorkspaceStore::open(self.parent());
        let _guard = lock.lock().map_err(|error| error.to_string())?;
        let current = self.read()?;
        if current
            .as_ref()
            .map(|publication| publication.active.as_str())
            != expected_active
        {
            return Err("authored game active revision changed; reopen before publishing".into());
        }
        let mut publication = current.unwrap_or_else(|| AuthoredGamePublication {
            schema: STORE_SCHEMA.into(),
            active: revision.hash().to_owned(),
            revisions: BTreeMap::new(),
        });
        publication.active = revision.hash().to_owned();
        publication
            .revisions
            .insert(revision.hash().to_owned(), revision);
        publication.verify()?;
        self.write(&publication)
    }

    fn parent(&self) -> &Path {
        self.path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
    }

    fn read(&self) -> Result<Option<AuthoredGamePublication>, String> {
        match fs::symlink_metadata(&self.path) {
            Ok(meta) if !meta.file_type().is_file() => {
                return Err("authored game publication is not a regular file".into());
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("read authored game publication: {error}")),
        }
        let bytes = fs::read(&self.path)
            .map_err(|error| format!("read authored game publication: {error}"))?;
        let publication: AuthoredGamePublication = serde_json::from_slice(&bytes)
            .map_err(|error| format!("parse authored game publication: {error}"))?;
        Ok(Some(publication))
    }

    fn write(&self, publication: &AuthoredGamePublication) -> Result<(), String> {
        let name = self
            .path
            .file_name()
            .ok_or("authored game publication has no file name")?
            .to_string_lossy();
        let temp = self.parent().join(format!(
            ".{name}.{}.{}.next",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp)
            .map_err(|error| format!("stage authored game publication: {error}"))?;
        let result = (|| {
            let bytes = serde_json::to_vec(publication).map_err(|error| error.to_string())?;
            file.write_all(&bytes)
                .and_then(|()| file.sync_all())
                .map_err(|error| format!("write authored game publication: {error}"))?;
            fs::rename(&temp, &self.path)
                .map_err(|error| format!("commit authored game publication: {error}"))?;
            File::open(self.parent())
                .and_then(|directory| directory.sync_all())
                .map_err(|error| {
                    format!(
                        "authored game publication committed but directory sync failed: {error}"
                    )
                })?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }
}

#[cfg(test)]
mod tests;
