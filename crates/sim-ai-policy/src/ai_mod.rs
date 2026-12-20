//! Discover an `ai-mod.json` manifest and verify every named checkpoint.
use crate::{AiPersonality, QuantizedMlpPolicy, from_carpetai_bytes};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Component, Path};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiModManifest {
    pub schema: String,
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub policies: Vec<AiModPolicyEntry>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiModRole {
    RivalWizard,
    CoopWingman,
    #[default]
    Both,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiModPolicyEntry {
    pub personality: AiPersonality,
    #[serde(default)]
    pub role: AiModRole,
    pub path: String,
    pub sha256: String,
}
#[derive(Clone, Debug)]
pub struct LoadedAiMod {
    pub manifest: AiModManifest,
    pub policies: Vec<QuantizedMlpPolicy>,
}

/// Load a manifest and its verified policy files.
///
/// # Errors
/// Returns an error for invalid manifests, paths, checksums, checkpoints or I/O failures.
pub fn load_ai_mod_dir(dir: &Path) -> Result<LoadedAiMod, String> {
    let manifest: AiModManifest =
        serde_json::from_slice(&std::fs::read(dir.join("ai-mod.json")).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    if manifest.schema != "carpet-ai-mod/v1"
        || manifest.id.is_empty()
        || manifest.name.is_empty()
        || manifest.version.is_empty()
        || manifest.author.is_empty()
        || manifest.policies.is_empty()
    {
        return Err("invalid AI mod manifest".into());
    }
    let root = dir.canonicalize().map_err(|e| e.to_string())?;
    let mut policies = Vec::with_capacity(manifest.policies.len());
    for entry in &manifest.policies {
        let path = Path::new(&entry.path);
        if path.as_os_str().is_empty()
            || path
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err("invalid policy path".into());
        }
        let resolved = root.join(path).canonicalize().map_err(|e| e.to_string())?;
        if !resolved.starts_with(&root) {
            return Err("policy path escapes mod directory".into());
        }
        let bytes = std::fs::read(resolved).map_err(|e| e.to_string())?;
        let digest = Sha256::digest(&bytes)
            .iter()
            .fold(String::new(), |mut output, b| {
                use std::fmt::Write;
                write!(output, "{b:02x}").expect("writing to String cannot fail");
                output
            });
        if !entry.sha256.eq_ignore_ascii_case(&digest) {
            return Err(format!("policy checksum mismatch: {}", entry.path));
        }
        policies.push(from_carpetai_bytes(&bytes)?.1);
    }
    Ok(LoadedAiMod { manifest, policies })
}
