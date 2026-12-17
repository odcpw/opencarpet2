//! The MC2 session's qualified environment supplies the entire gameplay sound bank.
use super::{PcmClip, campaign_music::CampaignMusicTrack};
use crate::sim::PackageInput;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    path::{Component, Path},
    sync::Arc,
};

#[derive(Deserialize)]
struct Package {
    package_sha256: String,
    level: Level,
}

#[derive(Deserialize)]
struct Level {
    internal: usize,
    map_type: MapType,
}

#[derive(Deserialize)]
struct MapType {
    id: u8,
}

#[derive(Deserialize)]
struct Profile {
    internal_level: usize,
    map_type: MapType,
    campaign_package_sha256: String,
}

#[derive(Deserialize)]
struct Descriptor {
    profile: Profile,
    sound: Sounds,
    music: Music,
}

#[derive(Deserialize)]
struct Sounds {
    bank: u8,
    records: Vec<Sample>,
}

#[derive(Deserialize)]
struct Sample {
    sound_id: u16,
    bank: u8,
    filename: String,
    asset_path: Option<String>,
    asset_sha256: Option<String>,
}

#[derive(Deserialize)]
struct Music {
    maptype_music: u8,
    unity_wave_path: String,
    unity_wave_sha256: String,
}

pub struct CampaignBank {
    pub sounds: HashMap<u16, Arc<PcmClip>>,
    pub music: CampaignMusicTrack,
}

fn clip(root: &Path, relative: &str, digest: &str) -> Result<Arc<PcmClip>, String> {
    let path = Path::new(relative);
    if !path.starts_with("audio") || !path.components().all(|p| matches!(p, Component::Normal(_))) {
        return Err(format!("invalid sample path {relative}"));
    }
    let file = root.join(path);
    let bytes = fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    if format!("{:x}", Sha256::digest(&bytes)) != digest {
        return Err(format!(
            "sound content differs from the installed bank: {relative}"
        ));
    }
    Ok(Arc::new(PcmClip::from_wav_bytes(&bytes)?))
}

impl CampaignBank {
    pub fn for_level(
        packages: &[PackageInput],
        internal: usize,
    ) -> Result<(PackageInput, Self), String> {
        for input in packages {
            let raw = fs::read(Path::new(&input.package_dir).join("manifest.json"))
                .map_err(|e| e.to_string())?;
            let package: Package = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
            if package.level.internal != internal {
                continue;
            }

            let root = Path::new(&input.owner_cache_path);
            let raw = fs::read(root.join("audio/descriptor.json")).map_err(|e| e.to_string())?;
            let d: Descriptor = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
            let environment = package.level.map_type.id;
            if d.profile.internal_level != internal
                || d.profile.map_type.id != environment
                || d.sound.bank != environment
                || d.profile.campaign_package_sha256 != package.package_sha256
            {
                return Err(format!("audio bank does not belong to mission {internal}"));
            }
            let mut sounds = HashMap::new();
            let mut seen = std::collections::HashSet::new();
            for row in d.sound.records {
                if row.bank != environment || !seen.insert(row.sound_id) {
                    return Err(format!(
                        "invalid sound {} in mission {internal}",
                        row.sound_id
                    ));
                }
                if row.filename == "NULL.WAV" {
                    continue;
                }
                let path = row.asset_path.as_deref().ok_or("missing sample path")?;
                let hash = row.asset_sha256.as_deref().ok_or("missing sample digest")?;
                sounds.insert(row.sound_id, clip(root, path, hash)?);
            }
            if sounds.is_empty() {
                return Err(format!("empty sound bank for mission {internal}"));
            }
            let music = CampaignMusicTrack {
                id: d.music.maptype_music,
                clip: clip(root, &d.music.unity_wave_path, &d.music.unity_wave_sha256)?,
            };
            return Ok((input.clone(), Self { sounds, music }));
        }
        Err(format!("no installed package for mission {internal}"))
    }
}
