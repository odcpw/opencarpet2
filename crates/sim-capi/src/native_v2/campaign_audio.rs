//! Selection-bound music assets for qualified campaign caches.

use super::campaign_abi::CampaignDayMusicLifecycle;
use super::validation::read_qualified_cache_file;
use super::{AbiError, AbiResult, MC_STATUS_IO_ERROR, MC_STATUS_VALIDATION_FAILED};
use serde::Deserialize;
use serde_json::Value;
use sim_core::campaign::spec::CampaignSelection;
use sim_core::presentation::environment_materials::EnvironmentResources;
use std::fs;
use std::path::{Path, PathBuf};

struct MusicBinding {
    descriptor: &'static str,
    bytes: usize,
    sha256: &'static str,
    track: u8,
    xmi_path: &'static str,
    xmi_bytes: usize,
    xmi_sha256: &'static str,
}

fn binding(selection: CampaignSelection, campaign_package_sha256: &str) -> AbiResult<MusicBinding> {
    let (descriptor, bytes, sha256, track) = match (
        selection.external_level,
        selection.internal_level,
        selection.map_type_id,
    ) {
        (1, 0, 1) => (
            "audio/music-channel-0-f.json",
            4_957,
            "bbf5670314f89876b3ae2bdd42cfae717b5a36c36fc0cb1e498ce5778744b965",
            1,
        ),
        (2, 1, 0)
            if campaign_package_sha256
                == "2f1a83646e27dfcdf80c15f679e09923538d847a31ba340eb4c491f52d29df61" =>
        {
            (
                "audio/descriptor.json",
                106_324,
                "0b75a6d95efcb7e61ec14142c4e4929812e2139a21205c3ed3909aeebb710bfc",
                2,
            )
        }
        (2, 1, 0) => (
            "audio/descriptor.json",
            106_324,
            "73e7d78ea28996c8515dbbc791fce86e90ddcc7a01000bbd4bab82c7036e437e",
            2,
        ),
        (3, 2, 0) => (
            "audio/descriptor.json",
            106_324,
            "5854171168c8a474483b9fab430821031a4380c22e68c851b3f1baa124d89ee3",
            2,
        ),
        (4, 3, 2) => (
            "audio/descriptor.json",
            41_480,
            "a3c7e8467c9ba0d5973310745ec938d64436069d0b9b67622256268776599336",
            3,
        ),
        _ => {
            return Err(invalid(
                "no qualified music binding for this campaign selection",
            ));
        }
    };
    // Sound.cpp passes logical track - 1 to SOUND_init_MIDI_sequence.
    // Each map type therefore consumes its own owner MUSIC.DAT record.
    let (xmi_path, xmi_bytes, xmi_sha256) = source_xmi(track)?;
    Ok(MusicBinding {
        descriptor,
        bytes,
        sha256,
        track,
        xmi_path,
        xmi_bytes,
        xmi_sha256,
    })
}

fn source_xmi(track: u8) -> AbiResult<(&'static str, usize, &'static str)> {
    Ok(match track {
        1 => (
            "audio/music/C2GAME1.xmi",
            10_352,
            "0f8081d8ef6ad609f406638862a573b9d1d014f940f0f3194e4d5687f724bd8d",
        ),
        2 => (
            "audio/music/C2GAME2.xmi",
            43_616,
            "8c98b86e74a6187a3a08ac34ef81aa3bd97cf493c34bee88b6d6969e79a6c856",
        ),
        3 => (
            "audio/music/C2GAME3.xmi",
            14_928,
            "566769008b9598bd03ad657575daa089f217385d7e7671dd948e6b2fea1e3251",
        ),
        _ => return Err(invalid("campaign music track is not source-bound")),
    })
}

fn invalid(message: impl Into<String>) -> AbiError {
    AbiError::new(MC_STATUS_VALIDATION_FAILED, message)
}

/// Day's native material component and client aggregate share one audio sibling.
/// Night and Cave retain their audio alongside the other owner-cache outputs.
fn audio_root(root: &Path) -> Option<PathBuf> {
    if root.join("audio/music-channel-0-f.json").is_file()
        || root.join("audio/descriptor.json").is_file()
    {
        return Some(root.to_path_buf());
    }
    let component = root.join("components/audio");
    if component.join("audio/descriptor.json").is_file() {
        return Some(component);
    }
    if root.file_name().is_some_and(|name| name == "material")
        && let Some(parent) = root.parent()
        && parent.file_name().is_some_and(|name| name == "components")
    {
        let sibling = parent.join("audio");
        if sibling.join("audio/descriptor.json").is_file() {
            return Some(sibling);
        }
    }
    None
}

#[derive(Deserialize)]
struct CacheManifest {
    schema: String,
    outputs: Vec<CacheOutput>,
    profile: Option<Value>,
}

#[derive(Deserialize)]
struct CacheOutput {
    path: String,
    bytes: usize,
    sha256: String,
}

fn read_manifest(root: &Path) -> AbiResult<CacheManifest> {
    let path = root.join("manifest.json");
    let metadata = fs::symlink_metadata(&path).map_err(|error| {
        AbiError::new(
            MC_STATUS_IO_ERROR,
            format!("cannot inspect campaign audio manifest: {error}"),
        )
    })?;
    if metadata.file_type().is_symlink() || metadata.len() > 8 * 1024 * 1024 {
        return Err(invalid(
            "campaign audio manifest is a symlink or exceeds its bound",
        ));
    }
    let bytes = fs::read(path).map_err(|error| {
        AbiError::new(
            MC_STATUS_IO_ERROR,
            format!("cannot read campaign audio manifest: {error}"),
        )
    })?;
    let manifest: CacheManifest = serde_json::from_slice(&bytes)
        .map_err(|error| invalid(format!("invalid campaign audio manifest: {error}")))?;
    Ok(manifest)
}

fn verify_manifest(manifest: CacheManifest, spec: &MusicBinding) -> AbiResult<CacheManifest> {
    let expected_schema = match spec.track {
        1 => "mc2-owner-unity-asset-cache/v2",
        3 => "mc2-environment-material-cache/v1",
        _ => "mc2-day-audio-cache/v1",
    };
    if manifest.schema != expected_schema {
        return Err(invalid(
            "campaign audio cache schema does not match its selection",
        ));
    }
    for (path, len, sha) in [
        (spec.descriptor, spec.bytes, spec.sha256),
        (spec.xmi_path, spec.xmi_bytes, spec.xmi_sha256),
    ] {
        let mut rows = manifest.outputs.iter().filter(|row| row.path == path);
        let row = rows
            .next()
            .ok_or_else(|| invalid(format!("campaign audio manifest lacks {path}")))?;
        if rows.next().is_some() || row.bytes != len || row.sha256 != sha {
            return Err(invalid(format!(
                "campaign audio manifest binding mismatch for {path}"
            )));
        }
    }
    Ok(manifest)
}

fn output<'a>(manifest: &'a CacheManifest, path: &str) -> AbiResult<&'a CacheOutput> {
    let mut rows = manifest.outputs.iter().filter(|row| row.path == path);
    let row = rows
        .next()
        .ok_or_else(|| invalid(format!("campaign music lacks {path}")))?;
    if rows.next().is_some() {
        return Err(invalid(format!("campaign music duplicates {path}")));
    }
    Ok(row)
}

fn load_environment_music(
    root: &Path,
    manifest: CacheManifest,
    resources: &EnvironmentResources,
    selection: CampaignSelection,
    owner_package_sha256: &str,
    campaign_package_sha256: &str,
) -> AbiResult<CampaignDayMusicLifecycle> {
    if CampaignSelection::ordinary(selection.external_level) != Some(selection)
        && CampaignSelection::secret_destination(selection.internal_level) != Some(selection)
        && CampaignSelection::multiplayer(selection.internal_level) != Some(selection)
    {
        return Err(invalid(
            "Environment music selection is not a source campaign identity",
        ));
    }
    let profile = resources
        .profile
        .as_ref()
        .ok_or_else(|| invalid("music Environment profile missing"))?;
    if profile.external_level != selection.external_level
        || profile.internal_level != selection.internal_level
        || profile.map_type.id != selection.map_type_id
        || profile.owner_export_package_sha256 != owner_package_sha256
        || profile.campaign_package_sha256 != campaign_package_sha256
    {
        return Err(invalid(
            "Environment music profile does not match the active package",
        ));
    }
    let (track, map_name) = match selection.map_type_id {
        0 => (2, "Day"),
        1 => (1, "Night"),
        2 => (3, "Cave"),
        _ => return Err(invalid("Environment music has an unknown source map type")),
    };
    let row = output(&manifest, "audio/descriptor.json")?;
    if row.bytes == 0 || row.bytes > 512 * 1024 {
        return Err(invalid("Environment music descriptor exceeds its bound"));
    }
    let bytes = read_qualified_cache_file(root, &row.path, row.bytes, &row.sha256)?;
    let descriptor: Value = serde_json::from_slice(&bytes)
        .map_err(|error| invalid(format!("invalid Environment music descriptor: {error}")))?;
    let portable = cfg!(target_arch = "wasm32") && root.join("audio/selected.bank").is_file();
    let container_sha = if portable {
        "3549b18c75b1812618b775e8b76f1ead312acfe4d6f5c8029d8cb696a70dbeb5"
    } else {
        &output(&manifest, "audio/MUSIC.DAT")?.sha256
    };
    let schema_matches = matches!(
        (selection.map_type_id, descriptor["schema"].as_str()),
        (0, Some("mc2-day-audio/v1" | "mc2-day-audio/v2"))
            | (1, Some("mc2-night-audio/v1" | "mc2-night-audio/v2"))
            | (2, Some("mc2-cave-audio/v1"))
    );
    if !schema_matches
        || manifest.profile.as_ref() != Some(&descriptor["profile"])
        || descriptor["sound"]["bank"] != selection.map_type_id
        || descriptor["music"]["maptype_music"] != track
        || descriptor["music"]["map_type"] != map_name
        || descriptor["music"]["bank"] != 1
        || descriptor["music"]["channel"] != 0
        || descriptor["music"]["driver"] != "f"
        || descriptor["music"]["container_path"] != "audio/MUSIC.DAT"
        || descriptor["music"]["container_sha256"] != container_sha
    {
        return Err(invalid(
            "Environment music descriptor has a different source profile or track",
        ));
    }
    // Static players receive the pinned per-track XMI below. There is no
    // need to publish the other sequences in the owner's complete music bank.
    if !portable {
        let container = output(&manifest, "audio/MUSIC.DAT")?;
        let _ =
            read_qualified_cache_file(root, &container.path, container.bytes, &container.sha256)?;
    }
    let (xmi_path, xmi_bytes, xmi_sha256) = source_xmi(track)?;
    let xmi = output(&manifest, xmi_path)?;
    if xmi.bytes != xmi_bytes || xmi.sha256 != xmi_sha256 {
        return Err(invalid(
            "Environment selected XMI is not the pinned source track",
        ));
    }
    let _ = read_qualified_cache_file(root, xmi_path, xmi_bytes, xmi_sha256)?;
    let mut music = CampaignDayMusicLifecycle::start_day();
    music.track = track;
    Ok(music)
}

/// Existing sealed Night assets retain their exact content pins. Day and Cave
/// envelopes also carry the owner and campaign package identities.
pub(super) fn load_campaign_music(
    owner_cache: Option<&Path>,
    selection: CampaignSelection,
    owner_package_sha256: &str,
    campaign_package_sha256: &str,
) -> AbiResult<Option<CampaignDayMusicLifecycle>> {
    load_bound_music(
        owner_cache,
        selection,
        owner_package_sha256,
        campaign_package_sha256,
        None,
    )
}

pub(super) fn load_bound_music(
    owner_cache: Option<&Path>,
    selection: CampaignSelection,
    owner_package_sha256: &str,
    campaign_package_sha256: &str,
    prepared: Option<&EnvironmentResources>,
) -> AbiResult<Option<CampaignDayMusicLifecycle>> {
    let Some(root) = owner_cache.and_then(audio_root) else {
        return Ok(None);
    };
    let manifest = read_manifest(&root)?;
    // The historical Cave descriptor keeps its sealed content pin. New
    // Environment descriptors explicitly bind the selected source containers.
    let historical_cave = selection == CampaignSelection::ordinary(4).unwrap()
        && manifest.outputs.iter().any(|row| {
            row.path == "audio/descriptor.json"
                && row.sha256 == "a3c7e8467c9ba0d5973310745ec938d64436069d0b9b67622256268776599336"
        });
    if manifest.schema == "mc2-environment-material-cache/v1" && !historical_cave {
        let loaded;
        let resources = match prepared {
            Some(resources) if owner_cache == Some(root.as_path()) => resources,
            _ => {
                loaded = EnvironmentResources::load(&root).map_err(|error| {
                    invalid(format!("invalid music Environment cache: {error}"))
                })?;
                &loaded
            }
        };
        return load_environment_music(
            &root,
            manifest,
            resources,
            selection,
            owner_package_sha256,
            campaign_package_sha256,
        )
        .map(Some);
    }
    let spec = binding(selection, campaign_package_sha256)?;
    let descriptor = read_qualified_cache_file(&root, spec.descriptor, spec.bytes, spec.sha256)?;
    let manifest = verify_manifest(manifest, &spec)?;
    let descriptor: Value = serde_json::from_slice(&descriptor)
        .map_err(|error| invalid(format!("invalid campaign music descriptor: {error}")))?;
    if spec.track == 1 {
        if descriptor["schema"] != "mc2-level1-music-channel/v1" || descriptor["logical_track"] != 1
        {
            return Err(invalid("Night music descriptor has the wrong source track"));
        }
    } else {
        let profile = &descriptor["profile"];
        let (schema, owner_key) = if spec.track == 3 {
            ("mc2-cave-audio/v1", "owner_export_package_sha256")
        } else {
            ("mc2-day-audio/v1", "package_sha256")
        };
        if descriptor["schema"] != schema
            || manifest.profile.as_ref() != Some(profile)
            || profile["external_level"].as_u64() != Some(u64::from(selection.external_level))
            || profile["internal_level"].as_u64() != Some(u64::from(selection.internal_level))
            || profile["map_type"]["id"].as_u64() != Some(u64::from(selection.map_type_id))
            || profile[owner_key].as_str() != Some(owner_package_sha256)
            || profile["campaign_package_sha256"].as_str() != Some(campaign_package_sha256)
            || descriptor["music"]["maptype_music"] != spec.track
        {
            return Err(invalid(
                "music descriptor does not match the active campaign package",
            ));
        }
    }
    let _ = read_qualified_cache_file(&root, spec.xmi_path, spec.xmi_bytes, spec.xmi_sha256)?;
    let mut music = CampaignDayMusicLifecycle::start_day();
    music.track = spec.track;
    Ok(Some(music))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn generated() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated")
    }

    #[test]
    fn selected_environment_caches_bind_all_source_music_tracks_and_packages() {
        for (source, expected_track) in [(4, 2), (30, 3), (31, 1), (32, 3), (33, 3), (34, 2)] {
            let root =
                generated().join(format!("mc-paj2-environment-source{source}-audio-20261026"));
            let manifest: Value =
                serde_json::from_slice(&fs::read(root.join("manifest.json")).unwrap()).unwrap();
            let profile = &manifest["profile"];
            let selection = if source == 4 {
                CampaignSelection::ordinary(5).unwrap()
            } else {
                CampaignSelection::secret_destination(source).unwrap()
            };
            let owner = profile["owner_export_package_sha256"].as_str().unwrap();
            let campaign = profile["campaign_package_sha256"].as_str().unwrap();
            let music = load_campaign_music(Some(&root), selection, owner, campaign)
                .unwrap()
                .unwrap();
            assert_eq!(music.track, expected_track, "source {source}");
            assert!(music.loaded && music.playing);
            assert!(load_campaign_music(Some(&root), selection, "wrong-owner", campaign).is_err());
            assert!(load_campaign_music(Some(&root), selection, owner, "wrong-campaign").is_err());
            let wrong_map = CampaignSelection {
                map_type_id: (selection.map_type_id + 1) % 3,
                ..selection
            };
            assert!(load_campaign_music(Some(&root), wrong_map, owner, campaign).is_err());
        }
    }

    #[test]
    fn full_bank_secret_environments_bind_music_and_reject_package_substitution() {
        for (source, track) in [(31, 1), (34, 2)] {
            let root = generated().join(format!("mc-oi68-source{source}-fullbank-v2-20261029"));
            let manifest: Value =
                serde_json::from_slice(&fs::read(root.join("manifest.json")).unwrap()).unwrap();
            let profile = &manifest["profile"];
            let selection = CampaignSelection::secret_destination(source).unwrap();
            let owner = profile["owner_export_package_sha256"].as_str().unwrap();
            let campaign = profile["campaign_package_sha256"].as_str().unwrap();
            let music = load_campaign_music(Some(&root), selection, owner, campaign)
                .unwrap()
                .unwrap();
            assert_eq!(music.track, track);
            assert!(music.loaded && music.playing);
            assert!(load_campaign_music(Some(&root), selection, owner, "wrong-package").is_err());
            let wrong_selection = CampaignSelection {
                map_type_id: (selection.map_type_id + 1) % 3,
                ..selection
            };
            assert!(load_campaign_music(Some(&root), wrong_selection, owner, campaign).is_err());
        }
    }

    #[test]
    fn installed_opening_caches_resolve_their_bound_music() {
        let root = generated();
        let night = load_campaign_music(
            Some(&root.join("mc2-level1-night-cache-v2")),
            CampaignSelection::ordinary(1).unwrap(),
            "",
            "",
        )
        .unwrap()
        .unwrap();
        assert_eq!(night.track, 1);
        for level in [2, 3] {
            let aggregate = root.join(format!("level{level}-day-spell-owner-cache-audio-v4"));
            let descriptor: Value = serde_json::from_slice(
                &fs::read(aggregate.join("components/audio/audio/descriptor.json")).unwrap(),
            )
            .unwrap();
            let profile = &descriptor["profile"];
            for cache in [aggregate.clone(), aggregate.join("components/material")] {
                let music = load_campaign_music(
                    Some(&cache),
                    CampaignSelection::ordinary(level).unwrap(),
                    profile["package_sha256"].as_str().unwrap(),
                    profile["campaign_package_sha256"].as_str().unwrap(),
                )
                .unwrap()
                .unwrap();
                assert_eq!(music.track, 2);
                assert!(music.loaded && music.playing);
            }
        }
    }

    #[test]
    fn source_closed_level2_cache_keeps_music_and_rejects_old_package_binding() {
        let root =
            generated().join("level2-vault-successor-owner-cache-20261025/components/material");
        let campaign = "2f1a83646e27dfcdf80c15f679e09923538d847a31ba340eb4c491f52d29df61";
        let owner = "98c6445536b419d4627ec72ddbd8d839eff1b88ff8b533cf9557cf850037b819";
        let selection = CampaignSelection::ordinary(2).unwrap();
        let music = load_campaign_music(Some(&root), selection, owner, campaign)
            .unwrap()
            .unwrap();
        assert_eq!(music.track, 2);
        assert!(music.loaded && music.playing);
        assert!(load_campaign_music(Some(&root), selection, owner, "old-campaign").is_err());
        assert!(load_campaign_music(Some(&root), selection, "old-owner", campaign).is_err());
    }

    #[test]
    fn wrong_campaign_or_cross_level_audio_is_rejected() {
        let root = generated().join("level2-day-spell-owner-cache-audio-v4/components/material");
        assert!(
            load_campaign_music(
                Some(&root),
                CampaignSelection::ordinary(2).unwrap(),
                "wrong-owner",
                "wrong-campaign"
            )
            .is_err()
        );
        assert!(
            load_campaign_music(
                Some(&root),
                CampaignSelection::ordinary(3).unwrap(),
                "wrong-owner",
                "wrong-campaign"
            )
            .is_err()
        );
        assert!(
            load_campaign_music(None, CampaignSelection::ordinary(2).unwrap(), "", "")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn installed_cave_cache_resolves_source_track_three_and_rejects_wrong_package() {
        use super::super::campaign_abi::{
            CampaignSessionKind, mc_native_campaign_day_hud_state,
            mc_native_campaign_minimap_state, mc_native_campaign_session_destroy,
            mc_native_campaign_session_reset, open_campaign_session, with_campaign_session,
        };
        use super::super::{
            MC_NATIVE_ABI_VERSION, MC_STATUS_OK, McCampaignDayHudSnapshotV2,
            McCampaignMinimapStateV2, McCampaignSelectionV2,
        };
        let root = generated().join("mc-oi62-environment-level4-audio-v3");
        let descriptor: Value =
            serde_json::from_slice(&fs::read(root.join("audio/descriptor.json")).unwrap()).unwrap();
        let profile = &descriptor["profile"];
        let owner = profile["owner_export_package_sha256"].as_str().unwrap();
        let campaign = profile["campaign_package_sha256"].as_str().unwrap();
        let selection = CampaignSelection::ordinary(4).unwrap();
        let music = load_campaign_music(Some(&root), selection, owner, campaign)
            .unwrap()
            .unwrap();
        assert_eq!(music.track, 3);
        assert!(music.loaded && music.playing);
        assert!(load_campaign_music(Some(&root), selection, "wrong-owner", campaign).is_err());
        assert!(load_campaign_music(Some(&root), selection, owner, "wrong-campaign").is_err());
        assert!(
            load_campaign_music(
                Some(&root),
                CampaignSelection::ordinary(3).unwrap(),
                owner,
                campaign
            )
            .is_err()
        );
        // Exercise the same direct descriptor entry used by Unity, including
        // its reset lifecycle; the standalone loader alone missed this seam.
        let package = generated().join("mc-bhq6-ordinary-20261025-zclu5fjj/level4");
        let package = package.to_str().unwrap();
        let native_selection = McCampaignSelectionV2 {
            abi_version: MC_NATIVE_ABI_VERSION,
            struct_size: std::mem::size_of::<McCampaignSelectionV2>() as u32,
            external_level: 4,
            internal_level: 3,
            map_type: 2,
            ..Default::default()
        };
        let mut handle = 0;
        open_campaign_session(
            package.as_ptr(),
            package.len() as u32,
            std::ptr::null(),
            0,
            Some(root.to_str().unwrap().to_owned()),
            &native_selection,
            &mut handle,
        )
        .unwrap();
        let music_state = || {
            with_campaign_session(handle, |record| {
                let music = record.day_music.expect("bound Cave music");
                Ok((
                    record.generation,
                    music.track,
                    music.start_count,
                    music.playing,
                ))
            })
            .unwrap()
        };
        let presentation = |generation| {
            let mut minimap = McCampaignMinimapStateV2::default();
            assert_eq!(
                mc_native_campaign_minimap_state(
                    handle,
                    generation,
                    0,
                    &mut minimap,
                    std::mem::size_of_val(&minimap) as u32
                ),
                MC_STATUS_OK,
                "Cave direct-entry minimap consumer"
            );
            assert!(minimap.entity_count > 0);
            let mut hud = McCampaignDayHudSnapshotV2::default();
            assert_eq!(
                mc_native_campaign_day_hud_state(
                    handle,
                    generation,
                    0,
                    &mut hud,
                    std::mem::size_of_val(&hud) as u32
                ),
                MC_STATUS_OK,
                "Cave direct-entry HUD consumer"
            );
            assert_eq!(hud.local_player_color_index, 0);
            assert_eq!(
                (
                    hud.mana_palette_index,
                    hud.mana_max_palette_index,
                    hud.life_palette_index
                ),
                (0xE0, 0x58, 0x7B)
            );
            with_campaign_session(handle, |record| {
                let CampaignSessionKind::Campaign { reset, .. } = &record.kind else {
                    panic!("Cave must retain descriptor-backed authority");
                };
                for wrong in [
                    CampaignSelection::LEVEL1,
                    CampaignSelection::LEVEL2,
                    CampaignSelection::LEVEL3,
                    CampaignSelection {
                        internal_level: 2,
                        ..selection
                    },
                ] {
                    assert!(reset.campaign_presentation_opponent(wrong).is_err());
                    assert!(reset.day_hud_for(wrong).is_err());
                }
                let plan =
                    crate::presentation_bridge::campaign_minimap_plan(reset, selection).unwrap();
                let colors = fs::read(root.join("palette/colors.u8")).unwrap();
                let mut creatures = 0;
                for row in &plan.entities {
                    let entity = &reset.entities()[usize::from(row.subject_entity_index)];
                    if entity.class == 5
                        && entity.source_id == entity.index
                        && !(12..=14).contains(&entity.model)
                    {
                        assert_eq!(row.palette_index, colors[4095]);
                        creatures += 1;
                    }
                }
                assert!(creatures > 0, "real Cave creatures must reach the minimap");
                Ok(())
            })
            .unwrap();
        };
        assert_eq!(music_state(), (0, 3, 1, true));
        presentation(0);
        assert_eq!(mc_native_campaign_session_reset(handle), MC_STATUS_OK);
        assert_eq!(music_state(), (1, 3, 1, true));
        presentation(1);
        assert_eq!(mc_native_campaign_session_destroy(handle), MC_STATUS_OK);
    }
}
