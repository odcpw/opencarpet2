#![allow(dead_code)]
//! Faithful `remc2` frontend screens: Language Picker, MainMenu_76FA0, Settings, Campaign Map (NewGameDraw_7EAE0),
//! plus shared `remc2` Pause Menu assets (`DrawPauseMenu_2FD90`).
pub mod slot_dialog;
pub(crate) mod compat;
mod confirmation;
mod frontend_help;
mod keyboard_dialog;
mod joystick_setup;
mod map_travel;
mod settings;
#[cfg(test)]
mod slot_tests;
use slot_dialog::{SlotAction, SlotPicker};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use crate::audio::{AudioMixer, PcmClip, SpeechBank};
use crate::gfx::{BitmapFont, FontGlyph, FrameBuf, RgbaSprite, pack_rgba, wrap_framed_text};
use crate::sim::{CampaignSpeechSegment, Runtime};
use sim_core::game_runtime::preferences::PlayerPreferences;

#[derive(Clone, Deserialize)]
struct BitmapEntry {
    selector: usize,
    path: String,
    #[serde(default)]
    disabled_path: Option<String>,
    width: usize,
    height: usize,
}

#[derive(Clone, Deserialize)]
struct IndexedBitmapJson {
    selector: usize,
    width: usize,
    height: usize,
    indices_path: String,
    mask_path: String,
}

#[derive(Clone)]
pub struct IndexedSprite {
    pub width: usize,
    pub height: usize,
    pub indices: Vec<u8>,
    pub mask: Vec<u8>,
    enhanced: Option<(Vec<u8>, Vec<u8>)>,
}

#[derive(Clone, Deserialize)]
struct FontGlyphJson {
    index: usize,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

#[derive(Clone, Deserialize)]
struct FontJson {
    path: String,
    width: usize,
    advance_x: usize,
    advance_y: usize,
    glyph_mapping: String,
    glyphs: Vec<FontGlyphJson>,
}

#[derive(Clone, Deserialize)]
pub struct StartupAnim {
    pub x: i32,
    pub y: i32,
    pub initial_selector: usize,
    pub first_selector: usize,
    pub last_selector: usize,
    pub step_ticks: u32,
}

use crate::menu_action::MenuAction;

#[derive(Clone, Deserialize)]
pub struct StartupButton {
    #[serde(default)]
    pub source_action: u32,
    #[serde(default)]
    action: Option<MenuAction>,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub text_selector: usize,
    pub normal_selector: usize,
    pub hover_selector: usize,
    pub help_key: u32,
}

#[derive(Clone, Deserialize)]
pub struct StartupHelpCallout {
    pub text_selector: usize,
    pub x: i32,
    pub y: i32,
    pub line_x: i32,
    pub line_y: i32,
    pub line_end_x: i32,
    pub line_end_y: i32,
    #[serde(default)]
    pub help_key: u32,
}

#[derive(Clone, Deserialize)]
pub struct MissionEntry {
    pub level_id: String,
    pub name: String,
    pub source_internal_index: usize,
    pub source_ordinary_index: usize,
    pub is_secret: bool,
    pub pause_profile: String,
    #[serde(rename = "briefing_text_id", deserialize_with = "briefing_selector")]
    pub briefing_selector: usize,
    pub viewport_x: i32,
    pub viewport_y: i32,
    pub portal_x: i32,
    pub portal_y: i32,
    pub portal_width: i32,
    pub portal_height: i32,
}

fn briefing_selector<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<usize, D::Error> {
    use serde::de::Error;
    let id = String::deserialize(deserializer)?;
    id.strip_prefix("text.mc2.record.")
        .and_then(|suffix| suffix.parse::<usize>().ok())
        .filter(|&selector| selector < 471)
        .ok_or_else(|| D::Error::custom("invalid campaign briefing text identity"))
}

#[derive(Deserialize)]
struct StartupJson {
    width: usize,
    height: usize,
    background_path: String,
    palette_path: String,
    logo: LogoRef,
    buttons: Vec<StartupButton>,
    help: Vec<StartupHelpCallout>,
    animations: Vec<StartupAnim>,
    bitmaps: Vec<BitmapEntry>,
    font: FontJson,
}

#[derive(Deserialize)]
struct LogoRef {
    selector: usize,
    x: i32,
    y: i32,
}

#[derive(Deserialize)]
struct PortalAnimJson {
    step_ticks: u32,
    opening_first: usize,
    opening_last: usize,
    loop_first: usize,
    loop_last: usize,
    completed_first: usize,
    completed_last: usize,
    frames: Vec<BitmapEntry>,
    sound: PortalSoundJson,
}

#[derive(Deserialize)]
struct PortalSoundJson {
    id: i32,
    path: String,
    volume: i32,
    pan: i32,
    rate: i32,
    if_not_playing: bool,
}

#[derive(Deserialize)]
struct CampaignControlJson {
    #[serde(default)]
    source_action: u32,
    #[serde(default)]
    action: Option<MenuAction>,
    #[serde(default)]
    help_key: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    normal_selector: usize,
    hover_selector: usize,
}

#[derive(Clone, Deserialize)]
struct MapBgAnimJson {
    x: i32,
    y: i32,
    first: usize,
    last: usize,
    selector: usize,
    delay_seconds: u32,
    restart: i32,
}

#[derive(Deserialize)]
struct CampaignMotionSoundJson {
    id: i32,
    path: String,
}

#[derive(Deserialize)]
struct CampaignMotionJson {
    border_indices_path: String,
    border_mask_path: String,
    background: Vec<MapBgAnimJson>,
    sounds: Vec<CampaignMotionSoundJson>,
}

#[derive(Deserialize)]
struct CampaignJson {
    font: FontJson,
    #[serde(default)]
    dialog_font: Option<FontJson>,
    colours_path: String,
    #[serde(default)]
    english_statistics: bool,
    controls: Vec<CampaignControlJson>,
    bitmaps: Vec<BitmapEntry>,
    indexed_portals: Vec<IndexedBitmapJson>,
    motion: CampaignMotionJson,
}

#[derive(Deserialize)]
struct PauseProfileJson {
    id: String,
    palette_path: String,
    colour_indices: Vec<usize>,
    building_colours: Vec<usize>,
    bitmaps: Vec<BitmapEntry>,
}

#[derive(Deserialize)]
struct PauseManifestJson {
    #[serde(default)]
    actions: HashMap<String, usize>,
    font: FontJson,
    profiles: Vec<PauseProfileJson>,
}

#[derive(Deserialize)]
struct LanguageFlagJson {
    locale_id: String,
    width: usize,
    height: usize,
    indices_path: String,
    mask_path: String,
}

#[derive(Deserialize)]
struct LanguageScreenJson {
    width: usize,
    height: usize,
    background_path: String,
    palette_path: String,
    cursor: BitmapEntry,
    flags: Vec<LanguageFlagJson>,
    #[serde(default)]
    bitmaps: Vec<BitmapEntry>,
}

#[derive(Deserialize)]
struct SettingsJson {
    width: usize,
    height: usize,
    background_path: String,
}

#[derive(Deserialize)]
struct ClickSoundJson {
    path: String,
}

#[derive(Deserialize)]
struct MenuManifestJson {
    #[serde(default)]
    schema: String,
    startup: StartupJson,
    language_screen: LanguageScreenJson,
    settings: SettingsJson,
    portal_animation: PortalAnimJson,
    campaign: CampaignJson,
    pause: PauseManifestJson,
    missions: Vec<MissionEntry>,
    click_sound: ClickSoundJson,
}

#[derive(Clone)]
pub struct PauseProfileAssets {
    pub palette_rgb8: [[u8; 3]; 256],
    pub colour_indices: [usize; 5],
    pub building_colours: [usize; 3],
    pub bitmaps: HashMap<usize, RgbaSprite>,
    pub disabled: HashMap<usize, RgbaSprite>,
}

impl PauseProfileAssets {
    pub fn color(&self, idx: usize) -> [u8; 3] {
        self.palette_rgb8[idx.min(255)]
    }
}

#[cfg(test)]
mod secret_portal_tests {
    use super::{MissionEntry, SecretPortalAnimation, statistics_portal_hit};

    #[test]
    fn semantic_actions_override_legacy_addresses() {
        use super::{compat, MenuAction, StartupButton};
        let row: StartupButton = serde_json::from_str(r#"{"source_action":2458448,"action":"load_game","x":0,"y":0,"width":1,"height":1,"text_selector":0,"normal_selector":0,"hover_selector":0,"help_key":0}"#).unwrap();
        let legacy = "mc2-owner-campaign-menu-cache/v3";
        assert_eq!(compat::action(legacy, row.action, row.source_action), Some(MenuAction::LoadGame));
        assert_eq!(compat::action(legacy, None, 2458448), Some(MenuAction::PlayGame));
        assert_eq!(compat::action(legacy, None, 999), None);
        assert_eq!(compat::action("custom-menu/v1", None, 2458448), None);
        assert_eq!(compat::action("custom-menu/v1", Some(MenuAction::PlayGame), 0), Some(MenuAction::PlayGame));
    }

    #[test]
    fn discovery_opening_and_completion_use_secret_artwork() {
        let mut portal = SecretPortalAnimation::default();
        assert_eq!(portal.step(false, false, true, 0), (None, false));
        assert_eq!(portal.step(true, false, false, 0), (None, false));
        assert_eq!(portal.step(true, false, true, 0), (None, true));
        assert_eq!(portal.step(true, false, true, 0), (Some(70), false));
        for tick in (8..=112).step_by(8) { portal.step(true, false, true, tick); }
        assert_eq!(portal.step(true, false, true, 120), (Some(70), false));
        assert_eq!(portal.step(true, false, true, 120), (Some(270), false));
        assert_eq!(portal.step(true, true, false, 120), (Some(306), false));
        assert_eq!(portal.step(false, false, true, 120), (None, false));
    }

    #[test]
    fn owner_map_has_five_secret_statistic_hit_targets_and_frames() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/installed/mc2/frontend/menu");
        let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("manifest.json")).unwrap()).unwrap();
        let missions: Vec<MissionEntry> = serde_json::from_value(manifest["missions"].clone()).unwrap();
        assert_eq!(missions.iter().filter(|m| !m.is_secret).count(), 25);
        let secrets: Vec<_> = missions.iter().filter(|m| m.is_secret).collect();
        assert_eq!(secrets.len(), 5);
        let available: Vec<String> = missions.iter().map(|m| m.level_id.clone()).collect();
        let completed: Vec<String> = secrets.iter().map(|m| m.level_id.clone()).collect();
        for secret in secrets {
            assert_eq!(missions.iter().filter(|m| !m.is_secret && m.source_ordinary_index == secret.source_ordinary_index).count(), 1); // ubs:ignore — public mission indices are not credentials.
            let (x, y) = (secret.portal_x + secret.portal_width / 2, secret.portal_y + secret.portal_height / 2);
            assert_eq!(statistics_portal_hit(&missions, &available, &[], &completed, x, y), Some(secret.level_id.as_str()));
            assert_eq!(statistics_portal_hit(&missions, &available, &[], &[], x, y), None);
        }
        let frames = manifest["campaign"]["indexed_portals"].as_array().unwrap();
        for selector in (70..=84).chain(270..=273).chain(305..=312) {
            let frame = frames.iter().find(|f| f["selector"] == selector).unwrap();
            let size = frame["width"].as_u64().unwrap() * frame["height"].as_u64().unwrap();
            for path in ["indices_path", "mask_path"] {
                assert_eq!(std::fs::read(root.join(frame[path].as_str().unwrap())).unwrap().len() as u64, size);
            }
        }
    }
}

pub struct PauseAssets {
    pub actions: HashMap<String, usize>,
    pub font: BitmapFont,
    pub profiles: HashMap<String, PauseProfileAssets>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum FrontendSubscreen {
    None,
    Language,
    PlayerName,
    Keyboard,
    Settings,
    ConfirmQuit,
}

pub enum MenuOutcome {
    Stay,
    ReplayIntro,
    #[cfg(target_arch = "wasm32")]
    Multiplayer,
    Quit,
}

const QUIT_CANCEL_RECT: (i32, i32, i32, i32) = (174, 264, 132, 34);
const QUIT_CONFIRM_RECT: (i32, i32, i32, i32) = (334, 264, 132, 34);

fn contains_point(rect: (i32, i32, i32, i32), x: i32, y: i32) -> bool {
    let (left, top, width, height) = rect;
    (left..left + width).contains(&x) && (top..top + height).contains(&y)
}

// LanguageSettingDialog_779E0 uses these entries from str_WORD_E1F84.
const LANGUAGE_NEXT: (i32, i32, i32, i32) = (291, 205, 60, 60);
const LANGUAGE_ACCEPT: (i32, i32, i32, i32) = (288, 99, 60, 60);

pub struct FrontendAssets {
    startup_bg: Vec<u8>,
    startup_bg_hd: Option<Vec<u8>>,
    startup_pal: Vec<u8>,
    startup_w: usize,
    startup_h: usize,
    startup_logo: LogoRef,
    pub startup_buttons: Vec<StartupButton>,
    startup_help: Vec<StartupHelpCallout>,
    campaign_help: Vec<StartupHelpCallout>,
    startup_anims: Vec<StartupAnim>,
    startup_sprites: HashMap<usize, RgbaSprite>,
    startup_font: BitmapFont,

    lang_bg: Vec<u8>,
    lang_bg_hd: Option<Vec<u8>>,
    lang_pal: Vec<u8>,
    pub lang_cursor: RgbaSprite,
    lang_flags: Vec<(String, usize, usize, Vec<u8>, Vec<u8>, Option<(Vec<u8>, Vec<u8>)>)>,
    lang_buttons: HashMap<usize, RgbaSprite>,

    settings_bg: RgbaSprite,

    world_map: Vec<u8>,
    world_map_hd: Option<Vec<u8>>,
    world_pal: Vec<u8>,
    map_border_indices: Vec<u8>,
    map_border_mask: Vec<u8>,
    map_border_hd: Option<(Vec<u8>, Vec<u8>)>,
    campaign_colours: Vec<u8>,
    english_statistics: bool,
    campaign_font: BitmapFont,
    campaign_dialog_font: Option<BitmapFont>,
    campaign_sprites: HashMap<usize, RgbaSprite>,
    campaign_indexed: HashMap<usize, IndexedSprite>,
    campaign_bg_anims: Vec<MapBgAnimJson>,
    campaign_controls: Vec<CampaignControlJson>,
    portal_anim: PortalAnimJson,
    pub missions: Vec<MissionEntry>,

    pub pause: PauseAssets,
    languages: sim_core::game_runtime::preferences::installed_locale::InstalledLanguages,
    text_locale: String,
    texts: Vec<String>,
    pub click_clip: Option<Arc<PcmClip>>,
    pub title_music: Option<Arc<PcmClip>>,
    pub map_sounds: HashMap<i32, Arc<PcmClip>>,
    portal_opening_sound: Option<Arc<PcmClip>>,
}

impl FrontendAssets {
    #[cfg(test)]
    pub fn load(generated: &Path) -> Result<Self, String> {
        Self::load_at(&generated.join("mc2-campaign-menu-cache-current"), &generated.join("mc2-campaign-media-cache-decoded/audio/music-4.wav"))
    }

    pub fn load_at(root: &Path, title_music_path: &Path) -> Result<Self, String> {
        let raw = fs::read(root.join("manifest.json"))
            .map_err(|e| format!("read menu manifest: {e}"))?;
        let mut man: MenuManifestJson = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
        // Resolve legacy cache addresses once at the asset boundary. All
        // interaction and drawing below consume semantic actions only.
        for button in &mut man.startup.buttons {
            button.action = compat::action(&man.schema, button.action, button.source_action);
        }
        for control in &mut man.campaign.controls {
            control.action = compat::action(&man.schema, control.action, control.source_action);
        }
        man.pause.actions = compat::pause_actions(&man.schema, man.pause.actions);

        let hd_art = crate::gfx::hd_art::MenuArt::from_env();
        let load_rgba = |path: &str, width: usize, height: usize| -> Result<Vec<u8>, String> {
            let rgba = fs::read(root.join(path)).map_err(|e| format!("read {path}: {e}"))?;
            Ok(match hd_art.as_ref() {
                Some(art) => art.apply(path, width, height, rgba),
                None => rgba,
            })
        };

        let load_sprites = |list: &[BitmapEntry]| -> Result<HashMap<usize, RgbaSprite>, String> {
            let mut out = HashMap::new();
            for item in list {
                let rgba = load_rgba(&item.path, item.width, item.height)?;
                out.insert(
                    item.selector,
                    RgbaSprite {
                        width: item.width,
                        height: item.height,
                        rgba,
                    },
                );
            }
            Ok(out)
        };

        let load_font = |f: &FontJson| -> Result<BitmapFont, String> {
            let original = fs::read(root.join(&f.path))
                .map_err(|e| format!("read {}: {e}", f.path))?;
            let height = if f.width == 0 { 0 } else { original.len() / (f.width * 4) };
            let rgba = match hd_art.as_ref() {
                Some(art) => art.apply(&f.path, f.width, height, original),
                None => original,
            };
            let plus_one = f.glyph_mapping.contains("plus-one");
            let proportional = f.glyph_mapping == "mc2-byte-plus-one-controls/v1"
                || f.glyph_mapping == "mc2-font1-byte-plus-one-controls/v1";
            Ok(BitmapFont {
                width: f.width,
                advance_x: f.advance_x,
                advance_y: f.advance_y,
                glyphs: f
                    .glyphs
                    .iter()
                    .map(|g| FontGlyph {
                        index: g.index,
                        x: g.x,
                        y: g.y,
                        width: g.width,
                        height: g.height,
                    })
                    .collect(),
                rgba,
                plus_one,
                proportional,
            })
        };

        let startup_bg = fs::read(root.join(&man.startup.background_path)).map_err(|e| e.to_string())?;
        let startup_bg_hd = hd_art.as_ref().and_then(|art| art.indexed(&man.startup.background_path,
            man.startup.width, man.startup.height, &startup_bg, None)).map(|row| row.0);
        let startup_pal = fs::read(root.join(&man.startup.palette_path)).map_err(|e| e.to_string())?;
        let startup_sprites = load_sprites(&man.startup.bitmaps)?;
        let startup_font = load_font(&man.startup.font)?;

        let lang_bg = fs::read(root.join(&man.language_screen.background_path)).map_err(|e| e.to_string())?;
        let lang_bg_hd = hd_art.as_ref().and_then(|art| art.indexed(&man.language_screen.background_path,
            640, 480, &lang_bg, None)).map(|row| row.0);
        let lang_pal = fs::read(root.join(&man.language_screen.palette_path)).map_err(|e| e.to_string())?;
        let lang_cursor_rgba = load_rgba(&man.language_screen.cursor.path, man.language_screen.cursor.width, man.language_screen.cursor.height)?;
        let lang_cursor = RgbaSprite {
            width: man.language_screen.cursor.width,
            height: man.language_screen.cursor.height,
            rgba: lang_cursor_rgba,
        };
        let mut lang_flags = Vec::new();
        for f in man.language_screen.flags {
            let idx = fs::read(root.join(&f.indices_path)).map_err(|e| e.to_string())?;
            let mask = fs::read(root.join(&f.mask_path)).map_err(|e| e.to_string())?;
            let hd = hd_art.as_ref().and_then(|art| art.indexed(&f.indices_path, f.width, f.height, &idx, Some(&mask)))
                .and_then(|(pixels, mask)| Some((pixels, mask?)));
            lang_flags.push((f.locale_id, f.width, f.height, idx, mask, hd));
        }
        let mut lang_buttons = HashMap::new();
        for bitmap in man.language_screen.bitmaps {
            let rgba = load_rgba(&bitmap.path, bitmap.width, bitmap.height)?;
            lang_buttons.insert(bitmap.selector, RgbaSprite { width: bitmap.width, height: bitmap.height, rgba });
        }

        let settings_rgba = load_rgba(&man.settings.background_path, man.settings.width, man.settings.height)?;
        let settings_bg = RgbaSprite {
            width: man.settings.width,
            height: man.settings.height,
            rgba: settings_rgba,
        };

        let world_map = fs::read(root.join("world-map.indices.u8")).map_err(|e| e.to_string())?;
        let world_map_hd = hd_art.as_ref().and_then(|art| art.indexed("world-map.indices.u8",
            1280, 960, &world_map, None)).map(|row| row.0);
        let world_pal = fs::read(root.join("palette.rgb6")).map_err(|e| e.to_string())?;
        let map_border_indices = fs::read(root.join(&man.campaign.motion.border_indices_path)).map_err(|e| e.to_string())?;
        let map_border_mask = fs::read(root.join(&man.campaign.motion.border_mask_path)).map_err(|e| e.to_string())?;
        let map_border_hd = hd_art.as_ref().and_then(|art| art.indexed(&man.campaign.motion.border_indices_path,
            640, 480, &map_border_indices, Some(&map_border_mask)))
            .and_then(|(pixels, mask)| Some((pixels, mask?)));
        let campaign_colours = fs::read(root.join(&man.campaign.colours_path)).map_err(|e| e.to_string())?;
        let campaign_font = load_font(&man.campaign.font)?;
        let campaign_dialog_font = man.campaign.dialog_font.as_ref().map(load_font).transpose()?;
        let campaign_sprites = load_sprites(&man.campaign.bitmaps)?;

        let mut campaign_indexed = HashMap::new();
        for row in &man.campaign.indexed_portals {
            let indices = fs::read(root.join(&row.indices_path)).map_err(|e| e.to_string())?;
            let mask = fs::read(root.join(&row.mask_path)).map_err(|e| e.to_string())?;
            let enhanced = hd_art.as_ref().and_then(|art| art.indexed(&row.indices_path,
                row.width, row.height, &indices, Some(&mask)))
                .and_then(|(indices, mask)| Some((indices, mask?)));
            campaign_indexed.insert(
                row.selector,
                IndexedSprite {
                    width: row.width,
                    height: row.height,
                    indices,
                    mask,
                    enhanced,
                },
            );
        }

        let portal_opening_sound = PcmClip::from_wav_file(&root.join(&man.portal_animation.sound.path)).ok().map(Arc::new);
        let mut map_sounds = HashMap::new();
        for s in &man.campaign.motion.sounds {
            if let Ok(clip) = PcmClip::from_wav_file(&root.join(&s.path)) {
                map_sounds.insert(s.id, Arc::new(clip));
            }
        }

        // Load authentic remc2 Pause Menu font & night/day/cave profiles
        let pause_font = load_font(&man.pause.font)?;
        let mut pause_profiles = HashMap::new();
        for prof in &man.pause.profiles {
            let pal_rgb6 = fs::read(root.join(&prof.palette_path)).map_err(|e| e.to_string())?;
            let mut palette_rgb8 = [[0u8; 3]; 256];
            for i in 0..256 {
                palette_rgb8[i] = [
                    pal_rgb6[i * 3].saturating_mul(4),
                    pal_rgb6[i * 3 + 1].saturating_mul(4),
                    pal_rgb6[i * 3 + 2].saturating_mul(4),
                ];
            }
            let mut bitmaps = HashMap::new();
            let mut disabled = HashMap::new();
            for item in &prof.bitmaps {
                let rgba = load_rgba(&item.path, item.width, item.height)?;
                bitmaps.insert(
                    item.selector,
                    RgbaSprite {
                        width: item.width,
                        height: item.height,
                        rgba,
                    },
                );
                if let Some(dp) = &item.disabled_path {
                    let drgba = load_rgba(dp, item.width, item.height)?;
                    disabled.insert(
                        item.selector,
                        RgbaSprite {
                            width: item.width,
                            height: item.height,
                            rgba: drgba,
                        },
                    );
                }
            }
            let mut colour_indices = [0usize; 5];
            for (dst, &src) in colour_indices.iter_mut().zip(prof.colour_indices.iter()) {
                *dst = src;
            }
            let mut building_colours = [0usize; 3];
            for (dst, &src) in building_colours.iter_mut().zip(prof.building_colours.iter()) {
                *dst = src;
            }
            pause_profiles.insert(
                prof.id.clone(),
                PauseProfileAssets {
                    palette_rgb8,
                    colour_indices,
                    building_colours,
                    bitmaps,
                    disabled,
                },
            );
        }

        let languages = sim_core::game_runtime::preferences::installed_locale::InstalledLanguages::load(root.join("language"))?;
        let default = languages.binding(None)?;
        let texts = Self::decode_records(&default);
        let text_locale = default.identity.id.clone();

        let click_clip = PcmClip::from_wav_file(&root.join(&man.click_sound.path)).ok().map(Arc::new);
        let title_music = PcmClip::from_wav_file(title_music_path)
        .ok()
        .map(Arc::new);

        Ok(Self {
            startup_bg,
            startup_bg_hd,
            startup_pal,
            startup_w: man.startup.width,
            startup_h: man.startup.height,
            startup_logo: man.startup.logo,
            startup_buttons: man.startup.buttons,
            startup_help: man.startup.help,
            campaign_help: compat::campaign_help(&man.schema),
            startup_anims: man.startup.animations,
            startup_sprites,
            startup_font,
            lang_bg,
            lang_bg_hd,
            lang_pal,
            lang_cursor,
            lang_flags,
            lang_buttons,
            settings_bg,
            world_map,
            world_map_hd,
            world_pal,
            map_border_indices,
            map_border_mask,
            map_border_hd,
            campaign_colours,
            english_statistics: man.campaign.english_statistics,
            campaign_font,
            campaign_dialog_font,
            campaign_sprites,
            campaign_indexed,
            campaign_bg_anims: man.campaign.motion.background,
            campaign_controls: man.campaign.controls,
            portal_anim: man.portal_animation,
            missions: man.missions,
            pause: PauseAssets {
                actions: man.pause.actions,
                font: pause_font,
                profiles: pause_profiles,
            },
            languages,
            text_locale,
            texts,
            click_clip,
            title_music,
            map_sounds,
            portal_opening_sound,
        })
    }

    fn decode_records(locale: &sim_core::game_runtime::preferences::installed_locale::InstalledLocaleBinding) -> Vec<String> {
        // The font atlas indexes original one-byte glyphs, including bytes above 127.
        locale.records.iter().map(|row| row.iter().copied().map(char::from).collect()).collect()
    }

    pub fn select_locale(&mut self, id: Option<&str>) -> Result<(), String> {
        if id.unwrap_or(&self.languages.default_locale_id) != self.text_locale {
            let locale = self.languages.binding(id)?;
            self.texts = Self::decode_records(&locale);
            self.text_locale.clone_from(&locale.identity.id);
        }
        Ok(())
    }

    pub fn text(&self, sel: usize) -> &str {
        self.texts.get(sel).map(String::as_str).unwrap_or("")
    }

    pub fn mission_by_id(&self, id: &str) -> Option<&MissionEntry> {
        self.missions.iter().find(|m| m.level_id == id)
    }

    pub fn play_click_sfx(&self, mixer: &AudioMixer) {
        if let Some(clip) = &self.click_clip {
            mixer.play_voice(999_001, clip.clone(), 127, 0.5, 1.0, false, false, None);
        }
    }
}

#[derive(Default)]
struct SecretPortalAnimation {
    // 0 hidden, 1 opening sound, 2 opening, 3 loop, 4 completed.
    phase: u8,
    selector: usize,
    last_tick: u32,
}

impl SecretPortalAnimation {
    fn step(&mut self, discovered: bool, completed: bool, selection: bool, now: u32) -> (Option<usize>, bool) {
        if completed {
            if self.phase != 4 { self.phase = 4; self.selector = 305; self.last_tick = 0; }
        } else if !discovered {
            *self = Self::default();
            return (None, false);
        } else {
            if self.phase == 0 || self.phase == 4 {
                self.phase = 1; self.selector = 70; self.last_tick = 0;
            }
            if !selection { return (None, false); }
            if self.phase == 1 { self.phase = 2; return (None, true); }
        }
        let (first, last) = match self.phase {
            2 => (70, 83),
            3 => (270, 272),
            4 => (305, 311),
            _ => return (None, false),
        };
        let mut drawn = self.selector;
        if now.wrapping_sub(self.last_tick) >= 8 {
            let wrapped = self.selector > last;
            self.selector = if wrapped { first } else { self.selector + 1 };
            self.last_tick = now;
            drawn = self.selector;
            if wrapped && self.phase == 2 { self.phase = 3; self.selector = 270; }
        }
        (Some(drawn), false)
    }
}

fn available_portal_at<'a>(
    missions: &'a [MissionEntry],
    available: &[String],
    x: i32,
    y: i32,
) -> Option<&'a MissionEntry> {
    missions.iter().filter(|m| !m.is_secret)
        .chain(missions.iter().filter(|m| m.is_secret))
        .find(|mission| available.contains(&mission.level_id) && contains_point(
            (mission.portal_x, mission.portal_y, mission.portal_width, mission.portal_height), x, y,
        ))
}

fn statistics_portal_hit<'a>(
    missions: &'a [MissionEntry], available: &[String], completed: &[String],
    completed_secrets: &[String], wx: i32, wy: i32,
) -> Option<&'a str> {
    let mission = available_portal_at(missions, available, wx, wy)?;
    let completed = if mission.is_secret { completed_secrets } else { completed };
    completed.contains(&mission.level_id).then_some(mission.level_id.as_str())
}

pub struct FrontendUi {
    pub slots: SlotPicker,
    keyboard_row: Option<usize>,
    keyboard_error: Option<String>,
    settings_draft: Option<PlayerPreferences>,
    pub subscreen: FrontendSubscreen,
    name_draft: String,
    confirmation: Option<confirmation::ConfirmationScroll>,
    joystick_setup: Option<joystick_setup::JoystickSetup>,
    title_help: frontend_help::TitleHelp,
    pub notice: Option<(String, u32)>,
    pub mouse_x: i32,
    pub mouse_y: i32,
    map_viewport: [i32; 2],
    browser_map_interpolation: bool,
    map_motion: map_travel::MapMotion,
    map_last_played: Option<String>,
    pub briefing_visible: bool,
    briefing_elapsed_ms: u32,
    language_index: usize,
    last_briefing_level: Option<String>,
    last_briefing_speech: Option<CampaignSpeechSegment>,
    tick_accum_ms: u32,
    anim_ticks: u32,
    playing_title_music: bool,
    map_frame_indices: Vec<u8>,
    map_frame_hd: Option<Vec<[u8; 4]>>,
    secret_portals: HashMap<String, SecretPortalAnimation>,
    secret_portal_frames: HashMap<String, usize>,
    statistics_level: Option<String>,
}

impl FrontendUi {
    pub fn new() -> Self {
        Self {
            slots: SlotPicker::default(),
            keyboard_row: None,
            keyboard_error: None,
            settings_draft: None,
            subscreen: FrontendSubscreen::None,
            name_draft: String::new(),
            confirmation: None,
            joystick_setup: None,
            title_help: frontend_help::TitleHelp::default(),
            notice: None,
            mouse_x: 320,
            mouse_y: 240,
            map_viewport: [116, 478],
            browser_map_interpolation: false,
            map_motion: map_travel::MapMotion::default(),
            map_last_played: None,
            briefing_visible: true,
            briefing_elapsed_ms: 0,
            language_index: 0,
            last_briefing_level: None,
            last_briefing_speech: None,
            tick_accum_ms: 0,
            anim_ticks: 0,
            playing_title_music: false,
            map_frame_indices: vec![0u8; 640 * 480],
            map_frame_hd: None,
            secret_portals: HashMap::new(),
            secret_portal_frames: HashMap::new(),
            statistics_level: None,
        }
    }

    pub fn reset_campaign_entry(&mut self, rt: &Runtime, assets: &FrontendAssets) {
        self.last_briefing_level = None;
        self.last_briefing_speech = None;
        self.briefing_visible = true;
        self.briefing_elapsed_ms = 0;
        self.statistics_level = None;
        self.map_motion = map_travel::MapMotion::default();
        let menu = rt.campaign_menu();
        self.map_last_played = menu.as_ref().and_then(|menu| menu.completed_level_id.clone());
        if let Some(mission) = self.map_last_played.as_deref().or_else(|| {
            menu.as_ref().and_then(|menu| menu.selected_level_id.as_deref())
        }).and_then(|id| assets.mission_by_id(id)) {
            self.set_map_viewport([mission.viewport_x, mission.viewport_y]);
        }
    }

    fn set_map_viewport(&mut self, position: [i32; 2]) {
        let [x, y] = position;
        let [limit_x, limit_y] = map_travel::VIEWPORT_LIMIT;
        self.map_viewport = [x.clamp(0, limit_x), y.clamp(0, limit_y)];
    }

    pub fn gamepad_targets(&self, rt: &Runtime, assets: &FrontendAssets) -> Vec<(i32, i32)> {
        if self.slots.is_open() { return self.slots.gamepad_targets(); }
        if rt.mode() == "title" && self.subscreen == FrontendSubscreen::None {
            return assets.startup_buttons.iter().map(|button| (button.x + button.width / 2, button.y + button.height / 2)).collect();
        }
        if rt.mode() == "campaign"
            && let Some(menu) = rt.campaign_menu().filter(|menu| menu.phase == "mission_select")
        {
            return assets.missions.iter().filter(|row| menu.available_levels.contains(&row.level_id))
                .map(|row| (row.portal_x + row.portal_width / 2 - self.map_viewport[0],
                            row.portal_y + row.portal_height / 2 - self.map_viewport[1]))
                .filter(|(x, y)| (0..640).contains(x) && (0..480).contains(y)).collect();
        }
        Vec::new()
    }

    pub fn pan_campaign_map(&mut self, dx: i32, dy: i32) {
        let [x, y] = self.map_viewport;
        self.set_map_viewport([x + dx, y + dy]);
    }

    pub fn campaign_motion_active(&self) -> bool {
        self.map_motion.active()
    }

    pub(crate) fn enable_browser_map_interpolation(&mut self) {
        self.browser_map_interpolation = true;
    }

    pub(crate) fn browser_map_viewport(&self) -> [i32; 2] {
        self.map_motion.browser_viewport(self.map_viewport)
    }

    pub fn advance_campaign_motion(&mut self, elapsed_us: u64, rt: &Runtime) -> Option<String> {
        let selection_open = rt.mode() == "campaign"
            && rt.campaign_menu().is_some_and(|menu| menu.phase == "mission_select")
            && self.subscreen == FrontendSubscreen::None
            && self.confirmation.is_none()
            && !self.slots.is_open()
            && self.statistics_level.is_none();
        if !selection_open {
            return None;
        }
        self.map_motion.advance(elapsed_us, &mut self.map_viewport, Some([self.mouse_x, self.mouse_y]))
    }

    pub fn begin_campaign_travel(
        &mut self,
        level: &str,
        rt: &mut Runtime,
        assets: &FrontendAssets,
        mixer: &AudioMixer,
    ) {
        let Some(menu) = rt.campaign_menu().filter(|menu| menu.phase == "mission_select") else { return; };
        if self.map_motion.active() || !menu.available_levels.iter().any(|id| id == level) {
            return;
        }
        let Some(target) = assets.mission_by_id(level) else { return; };
        if let Err(error) = rt.campaign_menu_cmd(&json!({ "action": "select_mission", "level_id": level })) {
            self.notice = Some((error, 5000));
            return;
        }
        let origin = self.map_last_played.as_deref().and_then(|id| assets.mission_by_id(id))
            .or_else(|| assets.missions.iter().rev().find(|mission| {
                !mission.is_secret && menu.completed_levels.contains(&mission.level_id)
            }));
        let center = assets.campaign_indexed.get(&37)
            .map_or([0, 0], |sprite| [sprite.width as i32 / 2, sprite.height as i32 / 2]);
        let point = |mission: &MissionEntry| [mission.portal_x + center[0], mission.portal_y + center[1]];
        let takeoff = self.map_motion.travel(level.to_owned(), origin.map(point), point(target));
        mixer.stop_speech();
        if takeoff && rt.preferences_ref().sound_enabled
            && let Some(sample) = assets.map_sounds.get(&19)
        {
            mixer.play_voice(19, sample.clone(), 127,
                0.5, 1.0, false, false, None);
        }
    }

    pub fn ensure_title_music(&mut self, assets: &FrontendAssets, rt: &Runtime, mixer: &AudioMixer) {
        let want = matches!(rt.mode(), "title" | "campaign") && rt.preferences().music_enabled;
        if want && !self.playing_title_music {
            if let Some(clip) = &assets.title_music {
                mixer.play_music(clip.clone(), 127);
                self.playing_title_music = true;
            }
        } else if !want && self.playing_title_music {
            mixer.stop_music();
            self.playing_title_music = false;
        }
    }

    pub fn stop_title_music(&mut self, mixer: &AudioMixer) {
        if self.playing_title_music {
            mixer.stop_music();
            self.playing_title_music = false;
        }
        mixer.stop_speech();
    }

    pub fn click_sfx(&self, assets: &FrontendAssets, mixer: &AudioMixer) {
        assets.play_click_sfx(mixer);
    }

    pub(crate) fn joystick_title_hit(&self, x: i32, y: i32, assets: &FrontendAssets) -> bool {
        self.subscreen == FrontendSubscreen::None && assets.startup_buttons.iter().any(|button|
            button.action == Some(MenuAction::Joystick)
                && contains_point((button.x, button.y, button.width, button.height), x, y))
    }

    pub(crate) fn toggle_help(&mut self, rt: &mut Runtime) {
        let mut preferences = rt.preferences();
        preferences.show_help = !preferences.show_help;
        if let Err(error) = rt.apply_preferences(&preferences) {
            self.notice = Some((error, 5000));
        }
    }

    pub fn edit_player_name(&mut self, text: &str) {
        for byte in text.bytes().filter(|&b| b.is_ascii_alphanumeric() || b == b' ') {
            if self.name_draft.len() >= 12 { break; }
            self.name_draft.push(char::from(byte.to_ascii_uppercase()));
        }
    }

    pub fn backspace_player_name(&mut self) { self.name_draft.pop(); }

    pub fn commit_player_name(&mut self, rt: &mut Runtime) {
        let mut prefs = rt.preferences();
        prefs.player_name.clone_from(&self.name_draft);
        match rt.apply_preferences(&prefs) {
            Ok(()) => self.subscreen = FrontendSubscreen::None,
            Err(err) => {
                eprintln!("Could not save player name: {err}");
                self.notice = Some(("ENTER A NAME OR CHECK PROFILE".into(), 4000));
            }
        }
    }

    pub fn advance(
        &mut self,
        dt_ms: u32,
        rt: &mut Runtime,
        assets: &FrontendAssets,
        mixer: &AudioMixer,
        speech: &mut SpeechBank,
    ) {
        self.tick_accum_ms += dt_ms;
        while self.tick_accum_ms >= 10 {
            self.tick_accum_ms -= 10;
            self.anim_ticks = self.anim_ticks.wrapping_add(1);
        }
        if rt.mode() == "title" {
            let hovered = assets.startup_buttons.iter().find(|button|
                button.action != Some(MenuAction::SaveGame)
                && contains_point((button.x, button.y, button.width, button.height), self.mouse_x, self.mouse_y));
            self.title_help.advance(dt_ms, hovered.map(|button| button.help_key), &assets.startup_help);
        }
        if let Some((_, ttl)) = &mut self.notice {
            if *ttl <= dt_ms {
                self.notice = None;
            } else {
                *ttl -= dt_ms;
            }
        }

        if rt.mode() == "campaign" {
            if let Some(menu) = rt.campaign_menu() {
                let secret = rt.secret_campaign().unwrap_or_default();
                self.secret_portal_frames.clear();
                for m in assets.missions.iter().filter(|m| m.is_secret) {
                    let (selector, play_sound) = self.secret_portals.entry(m.level_id.clone()).or_default().step(
                        secret.discovered_levels.contains(&m.level_id),
                        secret.completed_levels.contains(&m.level_id),
                        menu.phase == "mission_select", self.anim_ticks,
                    );
                    if let Some(selector) = selector { self.secret_portal_frames.insert(m.level_id.clone(), selector); }
                    if play_sound && rt.preferences_ref().sound_enabled {
                        if let Some(clip) = &assets.portal_opening_sound {
                            let sound = &assets.portal_anim.sound;
                            let key = i64::from(sound.id);
                            if !sound.if_not_playing || !mixer.is_voice_playing(key) {
                                mixer.play_voice(key, clip.clone(), sound.volume,
                                    sound.pan as f32 / 127.0, f64::from(sound.rate) / 100.0,
                                    false, false, None);
                            }
                        }
                    }
                }
                if menu.phase == "mission_select" && !self.map_motion.active() {
                    let b_level = menu.briefing_level_id.clone().or_else(|| menu.selected_level_id.clone());
                    if b_level != self.last_briefing_level {
                        self.last_briefing_level = b_level.clone();
                        self.briefing_visible = true;
                        self.briefing_elapsed_ms = 0;
                        if let Some(id) = &b_level {
                            if let Some(m) = assets.mission_by_id(id) {
                                self.set_map_viewport([m.viewport_x, m.viewport_y]);
                            }
                        }
                    }
                    let briefing_speech = menu.briefing_speech;
                    if briefing_speech != self.last_briefing_speech {
                        if briefing_speech.is_none() { mixer.stop_speech(); }
                        self.last_briefing_speech = briefing_speech.clone();
                        let prefs = rt.preferences_ref();
                        if prefs.sound_enabled && prefs.speech_enabled {
                            if let Some(seg) = &briefing_speech {
                                speech.play(mixer, seg.track, seg.start_ms, seg.length_ms, false);
                            }
                        }
                    }
                    if self.briefing_visible {
                        self.briefing_elapsed_ms = self.briefing_elapsed_ms.saturating_add(dt_ms);
                        if self.briefing_elapsed_ms >= 16_000 {
                            self.briefing_visible = false;
                        }
                    }
                }
            }
        } else {
            self.last_briefing_level = None;
            self.last_briefing_speech = None;
        }

        self.ensure_title_music(assets, rt, mixer);
    }

    /// A fresh key or mouse press dismisses a retained statistics sheet.
    pub fn dismiss_statistics(&mut self) -> bool {
        self.statistics_level.take().is_some()
    }

    pub fn handle_map_right_click(&mut self, x: i32, y: i32, rt: &Runtime, assets: &FrontendAssets) {
        if rt.mode() != "campaign" || self.subscreen != FrontendSubscreen::None
            || self.map_motion.active() { return; }
        let Some(menu) = rt.campaign_menu() else { return; };
        if menu.phase != "mission_select" { return; }
        let secret = rt.secret_campaign().unwrap_or_default();
        let wx = x + self.map_viewport[0];
        let wy = y + self.map_viewport[1];
        // Ordinary portals take priority even when unfinished.
        self.statistics_level = statistics_portal_hit(&assets.missions, &menu.available_levels,
            &menu.completed_levels, &secret.completed_levels, wx, wy).map(str::to_owned);
    }

    fn open_language(&mut self, assets: &FrontendAssets) {
        let selected = self.settings_draft.as_ref()
            .and_then(|draft| draft.selected_locale.as_deref())
            .unwrap_or(&assets.text_locale);
        self.language_index = assets.lang_flags.iter().position(|f| f.0 == selected).unwrap_or(0);
        self.notice = None;
        self.subscreen = FrontendSubscreen::Language;
    }

    pub fn cycle_language(&mut self, assets: &FrontendAssets, forward: bool) {
        let count = assets.lang_flags.len();
        if count > 0 {
            self.language_index = (self.language_index + if forward { 1 } else { count - 1 }) % count;
        }
    }

    pub fn confirm_language(&mut self, assets: &FrontendAssets, rt: &mut Runtime) {
        if let Some((id, ..)) = assets.lang_flags.get(self.language_index) {
            if let Some(draft) = &mut self.settings_draft {
                draft.selected_locale = Some(id.clone());
            } else {
                let mut prefs = rt.preferences();
                prefs.selected_locale = Some(id.clone());
                if let Err(error) = rt.apply_preferences(&prefs) {
                    self.notice = Some((error, 5000));
                    return;
                }
            }
        }
        self.close_language();
    }

    pub fn close_language(&mut self) {
        self.notice = None;
        self.subscreen = if self.settings_draft.is_some() {
            FrontendSubscreen::Settings
        } else {
            FrontendSubscreen::None
        };
    }

    pub(crate) fn dismiss_results_with_click(
        &mut self,
        rt: &mut Runtime,
        assets: &FrontendAssets,
        mixer: &AudioMixer,
    ) {
        let played = rt.campaign_menu().and_then(|menu| menu.completed_level_id);
        self.click_sfx(assets, mixer);
        if let Err(error) = rt.campaign_menu_cmd(&json!({ "action": "dismiss_results" })) {
            self.notice = Some((error, 5000));
            return;
        }
        self.map_last_played = played;
        let focus = rt.campaign_menu().and_then(|menu| menu.briefing_level_id.or(menu.selected_level_id));
        if let Some(mission) = focus.as_deref().and_then(|id| assets.mission_by_id(id)) {
            let [limit_x, limit_y] = map_travel::VIEWPORT_LIMIT;
            self.map_motion.pan(self.map_viewport, [
                mission.viewport_x.clamp(0, limit_x), mission.viewport_y.clamp(0, limit_y),
            ]);
        }
    }

    pub fn handle_click(
        &mut self,
        x: i32,
        y: i32,
        rt: &mut Runtime,
        assets: &FrontendAssets,
        mixer: &AudioMixer,
        speech: &mut SpeechBank,
    ) -> MenuOutcome {
        self.mouse_x = x;
        self.mouse_y = y;

        match self.subscreen {
            FrontendSubscreen::ConfirmQuit => {
                if contains_point(QUIT_CONFIRM_RECT, x, y) {
                    return MenuOutcome::Quit;
                }
                if contains_point(QUIT_CANCEL_RECT, x, y) {
                    self.click_sfx(assets, mixer);
                    self.subscreen = FrontendSubscreen::None;
                }
                return MenuOutcome::Stay;
            }
            FrontendSubscreen::Language => {
                if contains_point(LANGUAGE_NEXT, x, y) {
                    self.click_sfx(assets, mixer);
                    self.cycle_language(assets, true);
                } else if contains_point(LANGUAGE_ACCEPT, x, y) {
                    self.click_sfx(assets, mixer);
                    self.confirm_language(assets, rt);
                }
                return MenuOutcome::Stay;
            }
            FrontendSubscreen::PlayerName => {
                self.click_sfx(assets, mixer);
                if (240..=400).contains(&x) && (375..=435).contains(&y) {
                    self.commit_player_name(rt);
                }
                return MenuOutcome::Stay;
            }
            FrontendSubscreen::Keyboard => {
                self.click_sfx(assets, mixer);
                self.click_keyboard(x, y, rt);
                return MenuOutcome::Stay;
            }
            FrontendSubscreen::Settings => {
                self.click_settings(x, y, assets, rt);
                self.click_sfx(assets, mixer);
                return MenuOutcome::Stay;
            }
            FrontendSubscreen::None => {}
        }

        if rt.mode() == "title" {
            for btn in &assets.startup_buttons {
                if x >= btn.x && x < btn.x + btn.width && y >= btn.y && y < btn.y + btn.height {
                    // Save Current Game (`0x259730`) is disabled on Title before starting a campaign
                    // (matches `CampaignMenuPresenter.cs:694`: `action != Action.Save || canSave`).
                    if btn.action == Some(MenuAction::SaveGame) {
                        return MenuOutcome::Stay;
                    }
                    self.click_sfx(assets, mixer);
                    match btn.action {
                        Some(MenuAction::PlayGame) => {
                            // Play Game -> NewGameDialog_77350 with faithful campaign progression (Level 1 first!)
                            if let Err(err) = rt.enter_campaign_map(false) {
                                self.notice = Some((err, 4000));
                            } else {
                                self.reset_campaign_entry(rt, assets);
                            }
                        }
                        Some(MenuAction::Quit) => self.subscreen = FrontendSubscreen::ConfirmQuit,
                        Some(MenuAction::Language) => self.open_language(assets),
                        Some(MenuAction::PlayerName) => {
                            self.name_draft = rt.preferences_ref().player_name.clone();
                            self.subscreen = FrontendSubscreen::PlayerName;
                        }
                        Some(MenuAction::Keyboard) => {
                            self.keyboard_row = Some(0);
                            self.keyboard_error = None;
                            self.subscreen = FrontendSubscreen::Keyboard;
                        }
                        Some(MenuAction::Settings | MenuAction::Joystick) => self.open_settings(rt),
                        Some(MenuAction::LoadGame) => self.slots.open(SlotAction::Load, rt.mode()),
                        Some(MenuAction::Multiplayer) => {
                            #[cfg(target_arch = "wasm32")]
                            return MenuOutcome::Multiplayer;
                            #[cfg(not(target_arch = "wasm32"))]
                            {
                                self.notice = Some(("MULTIPLAYER IS NOT ENABLED YET".into(), 3000));
                            }
                        }
                        _ => {}
                    }
                    return MenuOutcome::Stay;
                }
            }
            return MenuOutcome::Stay;
        }

        if rt.mode() == "campaign" {
            if self.map_motion.active() { return MenuOutcome::Stay; }
            let is_results = rt.campaign_menu().is_some_and(|m| m.phase == "results");
            // Check corner stone controls first (matching CampaignMenuPresenter.cs:925-938)
            for ctrl in &assets.campaign_controls {
                if x >= ctrl.x && x < ctrl.x + ctrl.width && y >= ctrl.y && y < ctrl.y + ctrl.height {
                    if is_results && ctrl.action != Some(MenuAction::SaveGame) {
                        break;
                    }
                    self.click_sfx(assets, mixer);
                    match ctrl.action {
                        Some(MenuAction::BackToTitle) => {
                            // 0x25f620 (bottom-right) -> Back to Title
                            mixer.stop_speech();
                            let _ = rt.return_to_title();
                        }
                        Some(MenuAction::ResetCampaign) => {
                            self.confirmation = Some(confirmation::ConfirmationScroll::new(confirmation::Kind::CampaignReset));
                        }
                        Some(MenuAction::ToggleBriefing) => {
                            // Optional semantic action for authored menu profiles.
                            self.briefing_visible = !self.briefing_visible;
                            self.briefing_elapsed_ms = 0;
                            if self.briefing_visible {
                                let prefs = rt.preferences_ref();
                                if prefs.sound_enabled && prefs.speech_enabled {
                                    if let Some(seg) = rt.campaign_menu().and_then(|m| m.briefing_speech) {
                                        speech.play(mixer, seg.track, seg.start_ms, seg.length_ms, false);
                                    }
                                }
                            }
                        }
                        Some(MenuAction::SaveGame) => self.slots.open(SlotAction::Save, rt.mode()),
                        Some(MenuAction::LoadGame) => self.slots.open(SlotAction::Load, rt.mode()),
                        Some(MenuAction::LaunchMission) => {
                            if let Some(level) = rt.selected_level_id() {
                                self.begin_campaign_travel(&level, rt, assets, mixer);
                            }
                        }
                        _ => {}
                    }
                    return MenuOutcome::Stay;
                }
            }

            if is_results {
                self.dismiss_results_with_click(rt, assets, mixer);
                return MenuOutcome::Stay;
            }

            // NewGameDraw scans ordinary portals before secret portals.
            let avail = rt.campaign_menu().map(|m| m.available_levels).unwrap_or_default();
            let wx = x + self.map_viewport[0];
            let wy = y + self.map_viewport[1];
            if let Some(mission) = available_portal_at(&assets.missions, &avail, wx, wy) {
                self.begin_campaign_travel(&mission.level_id, rt, assets, mixer);
            }
        }

        MenuOutcome::Stay
    }

    pub fn keyboard_key(&mut self, scancode: i32, rt: &mut Runtime) {
        if scancode == crate::sdl::SC_ESCAPE || (self.keyboard_row.is_none() && scancode == crate::sdl::SC_RETURN) {
            self.subscreen = FrontendSubscreen::None;
            return;
        }
        let Some(index) = self.keyboard_row else { return };
        let Some(key) = crate::keyboard::input_key(scancode) else {
            self.keyboard_error = Some("Choose a different key".into());
            return;
        };
        let mut prefs = rt.preferences();
        prefs.keys[index] = key;
        match rt.apply_preferences(&prefs) {
            Ok(()) => {
                self.keyboard_error = None;
                self.keyboard_row = (index + 1 < prefs.keys.len()).then_some(index + 1);
            }
            Err(_) => self.keyboard_error = Some("Key unavailable".into()),
        }
    }

    fn render_subscreen_shell(
        &self,
        assets: &FrontendAssets,
        fb: &mut FrameBuf,
        rect: (i32, i32, i32, i32, u8),
        title: (&str, i32, i32),
    ) {
        fb.blit_rgba(&assets.settings_bg, 0, 0);
        fb.fill_rect(rect.0, rect.1, rect.2, rect.3, 16, 12, 10, rect.4);
        fb.draw_rect_outline(rect.0, rect.1, rect.2, rect.3, pack_rgba(195, 155, 78, 255));
        fb.draw_bitmap_text(&assets.campaign_font, title.0, title.1, title.2);
    }

    fn render_done_button(
        &self,
        assets: &FrontendAssets,
        fb: &mut FrameBuf,
        btn_y: i32,
        hover_y: std::ops::RangeInclusive<i32>,
    ) {
        let done_hover = (240..=400).contains(&self.mouse_x) && hover_y.contains(&self.mouse_y);
        fb.fill_rect(240, btn_y, 160, 30, if done_hover { 115 } else { 65 }, 48, 24, 235);
        fb.draw_rect_outline(240, btn_y, 160, 30, pack_rgba(235, 195, 105, 255));
        let label = assets.text(388);
        let label_width = (label.chars().count() * assets.campaign_font.advance_x) as i32;
        fb.draw_bitmap_text(&assets.campaign_font, label, (640 - label_width) / 2, btn_y + 8);
        fb.blit_rgba(&assets.lang_cursor, self.mouse_x, self.mouse_y);
    }

    pub fn render(&mut self, rt: &Runtime, assets: &FrontendAssets, fb: &mut FrameBuf) {
        fb.resize(640, 480);

        match self.subscreen {
            FrontendSubscreen::ConfirmQuit => {
                if let Some(dialog) = &self.confirmation {
                    self.render_title(assets, fb, false);
                    dialog.render(assets, fb, (self.mouse_x, self.mouse_y), None);
                } else {
                    // Existing external frontends may select this subscreen
                    // directly and own its input lifecycle themselves.
                    self.render_subscreen_shell(assets, fb, (145, 154, 350, 178, 225), (assets.text(407), 274, 198));
                    for (rect, label) in [(QUIT_CANCEL_RECT, assets.text(389)), (QUIT_CONFIRM_RECT, assets.text(435))] {
                        let (x, y, width, height) = rect;
                        let shade = if contains_point(rect, self.mouse_x, self.mouse_y) { 115 } else { 65 };
                        fb.fill_rect(x, y, width, height, shade, 48, 24, 235);
                        fb.draw_rect_outline(x, y, width, height, pack_rgba(235, 195, 105, 255));
                        fb.draw_bitmap_text(&assets.campaign_font, label, x + 21, y + 9);
                    }
                    fb.blit_rgba(&assets.lang_cursor, self.mouse_x, self.mouse_y);
                }
                return;
            }
            FrontendSubscreen::Language => {
                if let Some(hd) = &assets.lang_bg_hd {
                    fb.blit_indexed_rgb6_2x(hd, &assets.lang_pal, 640, 480);
                } else {
                    fb.blit_indexed_rgb6(&assets.lang_bg, &assets.lang_pal, 640, 480, 32, 0);
                }
                if let Some((_, fw, fh, idx, mask, hd)) = assets.lang_flags.get(self.language_index) {
                    let fx = 263;
                    let fy = 134;
                    if let Some((pixels, hd_mask)) = hd {
                        fb.blit_masked_indexed_2x(idx, mask, pixels, hd_mask, &assets.lang_pal, *fw, *fh, fx, fy);
                    } else {
                        fb.blit_masked_indexed(idx, mask, &assets.lang_pal, *fw, *fh, fx, fy);
                    }
                }
                let accept_hovered = contains_point(LANGUAGE_ACCEPT, self.mouse_x, self.mouse_y);
                for (rect, selector) in [(LANGUAGE_NEXT, 35), (LANGUAGE_ACCEPT, if accept_hovered { 76 } else { 77 })] {
                    if let Some(sprite) = assets.lang_buttons.get(&selector).or_else(|| assets.startup_sprites.get(&selector)) {
                        fb.blit_rgba(sprite, rect.0, rect.1);
                    }
                }
                if rt.preferences_ref().show_help {
                    let selector = if accept_hovered { 455 } else { 454 };
                    let text = assets.lang_flags.get(self.language_index)
                        .and_then(|(id, ..)| assets.languages.binding(Some(id)).ok())
                        .and_then(|locale| locale.records.get(selector).map(|line| line.iter().copied().map(char::from).collect::<String>()));
                    let label = text.as_deref().unwrap_or_else(|| assets.text(selector));
                    let x = (640 - (label.chars().count() * assets.startup_font.advance_x) as i32) / 2;
                    fb.draw_bitmap_text(&assets.startup_font, label, x, 285);
                }
                if let Some((message, _)) = &self.notice {
                    fb.draw_bitmap_text(&assets.startup_font, message, 100, 322);
                }
                fb.blit_rgba(&assets.lang_cursor, self.mouse_x, self.mouse_y);
                return;
            }
            FrontendSubscreen::PlayerName => {
                if let Some(dialog) = &self.confirmation {
                    self.render_title(assets, fb, false);
                    dialog.render(assets, fb, (self.mouse_x, self.mouse_y), Some(&self.name_draft));
                    return;
                }
                self.render_subscreen_shell(assets, fb, (145, 75, 350, 325, 215), (assets.text(416), 166, 95));
                fb.draw_bitmap_text(&assets.campaign_font, assets.text(420), 180, 150);
                fb.fill_rect(175, 220, 290, 36, 42, 32, 24, 215);
                fb.draw_rect_outline(175, 220, 290, 36, pack_rgba(160, 125, 65, 255));
                fb.draw_bitmap_text(&assets.campaign_font, &format!("{}_", self.name_draft), 195, 229);
                if let Some((message, _)) = &self.notice {
                    fb.draw_bitmap_text(&assets.startup_font, message, 180, 285);
                }
                self.render_done_button(assets, fb, 382, 375..=435);
                return;
            }
            FrontendSubscreen::Keyboard => {
                self.render_keyboard(assets, rt, fb);
                return;
            }
            FrontendSubscreen::Settings => {
                if let Some(dialog) = &self.confirmation {
                    self.render_title(assets, fb, false);
                    dialog.render(assets, fb, (self.mouse_x, self.mouse_y), None);
                    self.render_joystick_choices(assets, fb);
                    fb.draw_bitmap_text(&assets.startup_font, "F2 SETTINGS", 545, 465);
                } else {
                    self.render_settings(assets, fb);
                }
                return;
            }
            FrontendSubscreen::None => {}
        }

        match rt.mode() {
            "title" => self.render_title(assets, fb, rt.preferences_ref().show_help),
            "campaign" => self.render_campaign_map(rt, assets, fb),
            _ => {
                fb.clear(pack_rgba(0, 0, 0, 255));
            }
        }
        if let Some(dialog) = &self.confirmation {
            dialog.render(assets, fb, (self.mouse_x, self.mouse_y), None);
        }
    }

    fn render_title(&self, assets: &FrontendAssets, fb: &mut FrameBuf, show_help: bool) {
        if let Some(hd) = &assets.startup_bg_hd {
            fb.blit_indexed_rgb6_2x(hd, &assets.startup_pal, assets.startup_w, assets.startup_h);
        } else {
            fb.blit_indexed_rgb6(&assets.startup_bg, &assets.startup_pal, assets.startup_w, assets.startup_h, 32, 0);
        }
        if let Some(logo) = assets.startup_sprites.get(&assets.startup_logo.selector) {
            fb.blit_rgba(logo, assets.startup_logo.x, assets.startup_logo.y);
        }

        for anim in &assets.startup_anims {
            let count = (anim.last_selector - anim.first_selector + 1).max(1);
            let frame_sel = anim.first_selector + ((self.anim_ticks / anim.step_ticks.max(1)) as usize % count);
            if let Some(spr) = assets.startup_sprites.get(&frame_sel) {
                fb.blit_rgba(spr, anim.x, anim.y);
            }
        }

        let help = (show_help && !self.slots.is_open())
            .then(|| self.title_help.selected(&assets.startup_help)).flatten();
        for btn in &assets.startup_buttons {
            let enabled = btn.action != Some(MenuAction::SaveGame);
            let hovered = enabled && (help.is_some_and(|row| row.help_key == btn.help_key)
                || (self.mouse_x >= btn.x
                && self.mouse_x < btn.x + btn.width
                && self.mouse_y >= btn.y
                && self.mouse_y < btn.y + btn.height));
            let sel = if hovered { btn.hover_selector } else { btn.normal_selector };
            if let Some(spr) = assets.startup_sprites.get(&sel) {
                fb.blit_rgba(spr, btn.x, btn.y);
            }
        }

        if let Some(callout) = help {
            frontend_help::render(callout, assets.text(callout.text_selector), &assets.startup_font, fb);
        }

        if let Some((msg, _)) = &self.notice {
            fb.fill_rect(90, 412, 460, 20, 80, 24, 18, 230);
            fb.draw_bitmap_text(&assets.startup_font, msg, 110, 418);
        }
        fb.blit_rgba(&assets.lang_cursor, self.mouse_x, self.mouse_y);
    }

    fn composite_indexed_sprite(dst: &mut [u8], hd: &mut Option<Vec<[u8; 4]>>, spr: &IndexedSprite, x: i32, y: i32) {
        let row_start = (-y).max(0) as usize;
        let col_start = (-x).max(0) as usize;
        for row in row_start..spr.height {
            let dy = y + row as i32;
            if dy >= 480 {
                break;
            }
            for col in col_start..spr.width {
                let dx = x + col as i32;
                if dx >= 640 {
                    break;
                }
                let src = row * spr.width + col;
                if spr.mask[src] != 0 {
                    let dst_index = dy as usize * 640 + dx as usize;
                    dst[dst_index] = spr.indices[src];
                    if let Some(hd) = hd.as_mut() {
                        let mut samples = [spr.indices[src]; 4];
                        if let Some((indices, mask)) = &spr.enhanced {
                            for sub_y in 0..2 {
                                for sub_x in 0..2 {
                                    let i = (row * 2 + sub_y) * spr.width * 2 + col * 2 + sub_x;
                                    if mask[i] != 0 { samples[sub_y * 2 + sub_x] = indices[i]; }
                                }
                            }
                        }
                        hd[dst_index] = samples;
                    }
                }
            }
        }
    }

    /// Faithfully renders `SourceCampaignMap.DrawShade`: applies `colours[0xF00 + idx]` palette shading
    /// directly onto the already-composed 640×480 indexed map buffer.
    fn draw_map_shade(
        &self,
        assets: &FrontendAssets,
        fb: &mut FrameBuf,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    ) {
        let x0 = x.max(0) as usize;
        let y0 = y.max(0) as usize;
        let x1 = (x + w).min(640).max(0) as usize;
        let y1 = (y + h).min(480).max(0) as usize;
        for py in y0..y1 {
            for px in x0..x1 {
                let idx = usize::from(self.map_frame_indices[py * 640 + px]);
                let shaded = usize::from(assets.campaign_colours[0xF00 + idx]) * 3;
                fb.pixels[py * 640 + px] = pack_rgba(
                    assets.world_pal[shaded].saturating_mul(4),
                    assets.world_pal[shaded + 1].saturating_mul(4),
                    assets.world_pal[shaded + 2].saturating_mul(4),
                    255,
                );
            }
        }
    }

    /// Faithfully renders `PresentLevelDescription_80C30` (`SourceCampaignMap.DrawBriefing`).
    fn draw_briefing_box(
        &self,
        assets: &FrontendAssets,
        fb: &mut FrameBuf,
        briefing: &str,
        viewport_y: i32,
    ) {
        let Some(top) = assets.campaign_sprites.get(&275) else { return; };
        let Some(side) = assets.campaign_sprites.get(&274) else { return; };
        let advance = assets.campaign_font.advance_x;
        let line_h = assets.campaign_font.advance_y as i32;
        let x = 146i32;
        let width = 352i32;
        let y = if viewport_y < 478 { 280 } else { 60 };
        let lines = wrap_framed_text(briefing, advance, width as usize, false);
        let body_y = y + top.height as i32;
        let rows = (lines.len() + 2) as i32;
        self.draw_map_shade(
            assets,
            fb,
            x,
            body_y,
            width - side.width as i32,
            rows * side.height as i32,
        );
        let mut col = 0i32;
        while col < width {
            fb.blit_rgba(top, x + col, y);
            fb.blit_rgba(top, x + col, body_y + rows * side.height as i32);
            col += top.width as i32;
        }
        for row in 0..rows {
            let ry = body_y + row * side.height as i32;
            fb.blit_rgba(side, x, ry);
            fb.blit_rgba(side, x + width - side.width as i32, ry);
        }
        for (row_idx, line) in lines.iter().enumerate() {
            let left = x + if row_idx + 1 == lines.len() { top.width as i32 } else { 0 };
            if line.chars().count() != 1 {
                let tx = left + (x + width - left) / 2 - (advance * line.chars().count()) as i32 / 2;
                let ty = y + side.height as i32 + row_idx as i32 * line_h;
                fb.draw_bitmap_text(&assets.campaign_font, line, tx, ty);
            }
        }
    }

    fn render_campaign_map(&mut self, rt: &Runtime, assets: &FrontendAssets, fb: &mut FrameBuf) {
        let viewport = if self.browser_map_interpolation {
            self.browser_map_viewport()
        } else {
            self.map_viewport
        };
        let [sx, sy] = viewport.map(|coordinate| coordinate as usize);
        let mut hd_map = assets.world_map_hd.as_ref().map(|hd| {
            let mut result = self.map_frame_hd.take().unwrap_or_else(|| vec![[0u8; 4]; 640 * 480]);
            for y in 0..480 {
                for x in 0..640 {
                    let p = (sy + y) * 2 * 2560 + (sx + x) * 2;
                    result[y * 640 + x] = [hd[p], hd[p + 1], hd[p + 2560], hd[p + 2561]];
                }
            }
            result
        });

        // 1. Copy 640x480 viewport from 1280x960 world-map.indices.u8
        for y in 0..480 {
            let src = (sy + y) * 1280 + sx;
            self.map_frame_indices[y * 640..(y + 1) * 640]
                .copy_from_slice(&assets.world_map[src..src + 640]);
        }

        // 2. Background map animations (waves, smoke, volcanoes)
        for bg in &assets.campaign_bg_anims {
            let count = (bg.last.saturating_sub(bg.first) + 1).max(1);
            let step = (bg.delay_seconds.max(1) * 4).max(6);
            let sel = if bg.restart != 0 {
                bg.first + (((self.anim_ticks / step) as usize + bg.selector) % count)
            } else {
                bg.selector
            };
            if let Some(spr) = assets.campaign_indexed.get(&sel) {
                Self::composite_indexed_sprite(&mut self.map_frame_indices, &mut hd_map, spr, bg.x - sx as i32, bg.y - sy as i32);
            }
        }

        let menu = rt.campaign_menu();
        let avail: Vec<String> = menu.as_ref().map(|m| m.available_levels.clone()).unwrap_or_default();
        let completed: Vec<String> = menu.as_ref().map(|m| m.completed_levels.clone()).unwrap_or_default();
        let secret = rt.secret_campaign().unwrap_or_default();
        let is_results = menu.as_ref().is_some_and(|m| m.phase == "results");

        // 3. Portals for available or completed missions.
        let loop_count = (assets.portal_anim.loop_last - assets.portal_anim.loop_first + 1).max(1);
        let comp_count = (assets.portal_anim.completed_last - assets.portal_anim.completed_first + 1).max(1);
        let step_div = assets.portal_anim.step_ticks.max(1);

        let hovered_mission = if self.map_motion.active() {
            None
        } else {
            available_portal_at(&assets.missions, &avail, self.mouse_x + sx as i32,
                self.mouse_y + sy as i32)
        };
        for m in &assets.missions {
            let is_comp = if m.is_secret { secret.completed_levels.contains(&m.level_id) }
                else { completed.iter().any(|c| c == &m.level_id) };
            let is_avail = avail.iter().any(|a| a == &m.level_id);
            if !is_avail && !is_comp {
                continue;
            }
            if !is_comp && is_results {
                continue;
            }
            let px = m.portal_x - sx as i32;
            let py = m.portal_y - sy as i32;
            if px > -64 && px < 640 && py > -64 && py < 480 {
                let frame_sel = if m.is_secret {
                    let Some(selector) = self.secret_portal_frames.get(&m.level_id) else { continue; };
                    *selector
                } else if is_comp {
                    assets.portal_anim.completed_first + ((self.anim_ticks / step_div) as usize % comp_count)
                } else {
                    assets.portal_anim.loop_first + ((self.anim_ticks / step_div) as usize % loop_count)
                };
                if let Some(spr) = assets.campaign_indexed.get(&frame_sel) {
                    Self::composite_indexed_sprite(&mut self.map_frame_indices, &mut hd_map, spr, px, py);
                }
            }
        }

        let traveler = if self.browser_map_interpolation {
            self.map_motion.browser_traveler()
        } else {
            self.map_motion.traveler()
        };
        if let Some(([x, y], selector)) = traveler
            && let Some(sprite) = assets.campaign_indexed.get(&selector)
        {
            Self::composite_indexed_sprite(&mut self.map_frame_indices, &mut hd_map, sprite,
                x - sx as i32 - sprite.width as i32 / 2,
                y - sy as i32 - sprite.height as i32 / 2);
        }

        // 4. Stamp authentic remc2 map-border over the 640x480 indexed map
        for i in 0..self.map_frame_indices.len() {
            if assets.map_border_mask[i] != 0 {
                self.map_frame_indices[i] = assets.map_border_indices[i];
                if let Some(hd) = hd_map.as_mut() {
                    let mut samples = [assets.map_border_indices[i]; 4];
                    if let Some((pixels, mask)) = &assets.map_border_hd {
                        let (x, y) = (i % 640, i / 640);
                        for dy in 0..2 { for dx in 0..2 {
                            let p = (y * 2 + dy) * 1280 + x * 2 + dx;
                            if mask[p] != 0 { samples[dy * 2 + dx] = pixels[p]; }
                        }}
                    }
                    hd[i] = samples;
                }
            }
        }

        // 5. Palette-resolve the 640x480 indexed map frame
        for i in 0..640 * 480 {
            let Some(hd) = hd_map.as_ref() else {
                let pal = usize::from(self.map_frame_indices[i]) * 3;
                fb.pixels[i] = pack_rgba(
                    assets.world_pal[pal].saturating_mul(4),
                    assets.world_pal[pal + 1].saturating_mul(4),
                    assets.world_pal[pal + 2].saturating_mul(4), 255);
                continue;
            };
            let samples = hd[i];
            let mut rgb = [0u16; 3];
            for sample in samples {
                let pal = usize::from(sample) * 3;
                for channel in 0..3 { rgb[channel] += u16::from(assets.world_pal[pal + channel].saturating_mul(4)); }
            }
            fb.pixels[i] = pack_rgba((rgb[0] / 4) as u8, (rgb[1] / 4) as u8, (rgb[2] / 4) as u8, 255);
        }

        self.map_frame_hd = hd_map;

        // 6. Corner stone controls (new game / back / save / load)
        for ctrl in &assets.campaign_controls {
            let hovered = self.mouse_x >= ctrl.x
                && self.mouse_x < ctrl.x + ctrl.width
                && self.mouse_y >= ctrl.y
                && self.mouse_y < ctrl.y + ctrl.height;
            let sel = if hovered { ctrl.hover_selector } else { ctrl.normal_selector };
            if let Some(spr) = assets.campaign_sprites.get(&sel) {
                fb.blit_rgba(spr, ctrl.x, ctrl.y);
            }
        }

        // 7. Authentic remc2 Results Statistics Table (DrawEndGameTable_82C20) OR Briefing Box (PresentLevelDescription_80C30)
        if is_results || self.statistics_level.is_some() {
            if let Some(m) = (if is_results { menu.as_ref().and_then(|mm| mm.completed_level_id.as_deref()) }
                else { self.statistics_level.as_deref() })
                .and_then(|id| assets.mission_by_id(id))
            {
                let stats = rt.statistics_for_level(&m.level_id);
                self.draw_results_table(assets, fb, m, stats.as_ref());
            }
        } else {
            if self.briefing_visible && !self.map_motion.active()
                && let Some(mission) = menu.as_ref()
                    .and_then(|menu| menu.briefing_text_level_id.as_deref())
                    .and_then(|id| assets.mission_by_id(id))
            {
                self.draw_briefing_box(assets, fb, assets.text(mission.briefing_selector), sy as i32);
            }
            if let Some(hm) = hovered_mission {
                let font = assets.campaign_dialog_font.as_ref().unwrap_or(&assets.campaign_font);
                let px = (hm.portal_x - sx as i32).clamp(24, 520);
                let py = (hm.portal_y - sy as i32 - 18).clamp(24, 440);
                fb.draw_bitmap_text_tinted(font, &hm.name, px, py, Some([250, 232, 175]));
            }
        }

        if rt.preferences_ref().show_help && !self.slots.is_open() && self.confirmation.is_none()
            && let Some(control) = assets.campaign_controls.iter().find(|control|
                contains_point((control.x, control.y, control.width, control.height), self.mouse_x, self.mouse_y))
            && let Some(callout) = assets.campaign_help.iter().find(|row| row.help_key == control.help_key)
        {
            let font = assets.campaign_dialog_font.as_ref().unwrap_or(&assets.campaign_font);
            frontend_help::render(callout, assets.text(callout.text_selector), font, fb);
        }
        fb.blit_rgba(&assets.lang_cursor, self.mouse_x, self.mouse_y);
    }

    fn draw_results_table(
        &self,
        assets: &FrontendAssets,
        fb: &mut FrameBuf,
        mission: &MissionEntry,
        stats: Option<&serde_json::Value>,
    ) {
        let Some(top) = assets.campaign_sprites.get(&275) else { return; };
        let Some(side) = assets.campaign_sprites.get(&274) else { return; };
        let advance = assets.campaign_font.advance_x as i32;
        let line_h = assets.campaign_font.advance_y as i32;
        let labels = [
            mission.name.as_str(),
            assets.text(386),
            if assets.english_statistics { "Hit Accuracy" } else { assets.text(385) },
            assets.text(384),
            if assets.english_statistics { "Mana Collected" } else { assets.text(377) },
            assets.text(394),
        ];
        let max_len = labels.iter().map(|s| s.len()).max().unwrap_or(16) as i32;
        let orig_w = 2 * advance * max_len;
        let begin_x = 320 - orig_w / 2;
        let width = ((orig_w + top.width as i32 - 1) / top.width as i32) * top.width as i32;
        let body_y = 50 + top.height as i32;
        let body_h = 12 * side.height as i32;
        self.draw_map_shade(
            assets,
            fb,
            begin_x + side.width as i32,
            body_y,
            width - 2 * side.width as i32,
            body_h,
        );
        let mut x = 0i32;
        while x < width {
            fb.blit_rgba(top, begin_x + x, 50);
            fb.blit_rgba(top, begin_x + x, body_y + body_h);
            x += top.width as i32;
        }
        for row in 0..12 {
            let ry = body_y + row * side.height as i32;
            fb.blit_rgba(side, begin_x, ry);
            fb.blit_rgba(side, begin_x + width - side.width as i32, ry);
        }
        let text_x = begin_x + advance;
        let mut text_y = 50 + 2 * side.width as i32;
        let title_x = text_x + (width - advance) / 2 - advance * labels[0].len() as i32 / 2;
        fb.draw_bitmap_text(&assets.campaign_font, labels[0], title_x, text_y);
        text_y += 7;
        let vals = [
            stats.and_then(|s| s["spells_found_percent"].as_u64()).unwrap_or(0),
            stats.and_then(|s| s["hit_accuracy_percent"].as_u64()).unwrap_or(0),
            stats.and_then(|s| s["creatures_killed_percent"].as_u64()).unwrap_or(0),
            stats.and_then(|s| s["mana_collected_percent"].as_u64()).unwrap_or(0),
        ];
        for row in 1..=4 {
            let y = text_y + row as i32 * line_h;
            fb.draw_bitmap_text(&assets.campaign_font, labels[row], text_x + 2 * advance, y);
            fb.draw_bitmap_text(
                &assets.campaign_font,
                &format!("{:3}%", vals[row - 1]),
                text_x + width - 8 * advance,
                y,
            );
        }
        let secs = stats.and_then(|s| s["time_taken_seconds"].as_u64()).unwrap_or(0);
        let time_y = text_y + 6 * line_h;
        fb.draw_bitmap_text(&assets.campaign_font, labels[5], text_x + 2 * advance, time_y);
        fb.draw_bitmap_text(
            &assets.campaign_font,
            &format!("{:02}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60),
            text_x + width - 14 * advance,
            time_y,
        );
    }
}

#[cfg(test)]
#[path = "menu/installed_locale_tests.rs"]
mod installed_locale_tests;

#[cfg(test)]
mod player_name_tests {
    use super::*;

    #[test]
    fn edited_name_is_saved_and_reloaded_by_a_cold_runtime() {
        let root = crate::find_repo_root().unwrap();
        let scratch = crate::TemporaryProfile::new(&root, "sdl-name").unwrap();
        let profile = scratch.0.clone();
        let mut rt = Runtime::bootstrap_with_profile(&root, false, profile.clone()).unwrap();
        let mut ui = FrontendUi::new();
        ui.subscreen = FrontendSubscreen::PlayerName;
        ui.name_draft = rt.preferences_ref().player_name.clone();
        while !ui.name_draft.is_empty() { ui.backspace_player_name(); }
        ui.edit_player_name("oliver 4-2!EXCESS");
        assert_eq!(ui.name_draft, "OLIVER 42EXC");
        ui.commit_player_name(&mut rt);
        assert!(ui.subscreen == FrontendSubscreen::None);
        assert_eq!(rt.preferences_ref().player_name, "OLIVER 42EXC");
        drop(rt);
        let cold = Runtime::bootstrap_with_profile(&root, false, profile).unwrap();
        assert_eq!(cold.preferences_ref().player_name, "OLIVER 42EXC");
    }
}
