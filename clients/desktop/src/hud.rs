#![allow(dead_code)]
//! Faithful 640×480 `remc2` indexed HUD & In-Level Overlays compositor:
//! - Top Bar + circular Minimap + Spell Hands + 13×2 Bottom Spell Grid
//! - Full-Screen Tactical World Map (`Tab` / `M`) + Crosshair
//! - Objective Textbox Overlay (`O` + level start)
//! - Ability Improved (`0x101`) & Participant Notification Overlays
//! - Automatic In-Game Help Callouts with Leader Lines & Stone Frames (`Help Mode ON`)
//! - Sorcerer Scoreboard / Player Information (`Alt` on Map)
//! Mirrors `web/src/original-hud.ts`, `web/original_assets.py`, and `build_cache.py`.
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::gfx::{FrameBuf, pack_rgba};
use crate::menu::FrontendAssets;
use crate::sim::{
    HudSnapshot, HudSpellSlot, MinimapEntity, MinimapMark, MinimapSnapshot, ObjectiveStageState,
    PackageInput, PlayerSpellRow, RenderObservation, WorldMapSnapshot,
};

const OBJECTIVE_FIRST: [usize; 25] = [
    48, 54, 60, 66, 69, 72, 77, 79, 86, 92, 97, 102, 105, 110, 115, 118, 124, 126, 131, 133, 136,
    140, 143, 151, 156,
];
const OBJECTIVE_END: [usize; 25] = [
    53, 59, 65, 68, 71, 76, 78, 85, 91, 96, 101, 104, 109, 114, 117, 123, 125, 130, 132, 135, 139,
    142, 150, 156, 158,
];

// The low VGA bank is drawn at its native size into a 320×200 target.
// The compositor uses a 2× virtual canvas before the final downsample.
fn scale_pixels_2x(pixels: &[u8], width: usize, height: usize, channels: usize) -> Vec<u8> {
    let mut out = vec![0; width * height * channels * 4];
    for y in 0..height * 2 {
        for x in 0..width * 2 {
            let src = ((y / 2) * width + x / 2) * channels;
            let dst = (y * width * 2 + x) * channels;
            out[dst..dst + channels].copy_from_slice(&pixels[src..src + channels]);
        }
    }
    out
}

#[derive(Clone)]
struct HudSprite {
    width: usize,
    height: usize,
    runtime_width: usize,
    runtime_height: usize,
    indices: Vec<u8>,
    mask: Vec<u8>,
    enhanced: Option<(Vec<u8>, Vec<u8>)>,
}

impl HudSprite {
    fn sample(&self, dx: usize, dy: usize) -> Option<u8> {
        let sx = dx * self.width / self.runtime_width;
        let sy = dy * self.height / self.runtime_height;
        let i = sy * self.width + sx;
        if self.mask[i] == 0 { return None; }
        Some(self.enhanced.as_ref().and_then(|(indices, mask)| {
            let hd_x = dx * (self.width * 2) / self.runtime_width;
            let hd_y = dy * (self.height * 2) / self.runtime_height;
            let index = hd_y * self.width * 2 + hd_x;
            (mask[index] != 0).then_some(indices[index])
        }).unwrap_or(self.indices[i]))
    }
}

#[cfg(test)]
mod hd_sprite_tests {
    use super::{HFont3Glyph, HudScreen, HudSprite, HudSymbol};

    #[test]
    fn native_hud_operations_preserve_each_background_and_order() {
        let blend: Vec<u8> = (0..65536).map(|i| (((i >> 8) * 3 + (i & 255)) / 4) as u8).collect();
        let glyph = HFont3Glyph { width: 1, height: 1, mask: vec![1], enhanced_mask: Some(vec![1, 0, 0, 1]) };
        let mut native: Vec<u8> = (0..1440 * 1080).map(|i| ((i * 17 + i / 1440) % 251) as u8).collect();
        let original = native.clone();
        let mut logical = vec![0; 640 * 480];
        {
            let mut screen = HudScreen { pixels: &mut logical, native: Some(&mut native) };
            // The first logical pixel covers 3x3 native pixels, the next 2x2.
            for (x, y) in [(0, 0), (1, 1), (639, 479)] {
                let i = y * 640 + x;
                screen.apply(i, |background| blend[((background as usize) << 8) | 137]);
                screen.apply(i, |background| glyph.sample(0, 0, background, 71, &blend).unwrap());
                screen.apply(i, |background| blend[(99 << 8) | background as usize]);
            }
            screen.set(2 * 640 + 2, 83);
        }
        let start = |v: usize| (v * 9 + 3) / 4;
        for (x, y) in [(0, 0), (1, 1), (639, 479)] {
            for py in start(y)..start(y + 1) { for px in start(x)..start(x + 1) {
                let i = py * 1440 + px;
                let first = blend[((original[i] as usize) << 8) | 137];
                let second = glyph.sample(0, 0, first, 71, &blend).unwrap();
                assert_eq!(native[i], blend[(99 << 8) | second as usize]);
            }}
        }
        for py in start(2)..start(3) { for px in start(2)..start(3) {
            assert_eq!(native[py * 1440 + px], 83);
        }}
        assert_eq!(native[400 * 1440 + 400], original[400 * 1440 + 400]);
    }

    #[test]
    fn enhanced_samples_keep_runtime_geometry_and_original_mask() {
        let sprite = HudSprite { width: 2, height: 1, runtime_width: 4, runtime_height: 2,
            indices: vec![4, 9], mask: vec![1, 0],
            enhanced: Some((vec![4, 5, 9, 9, 4, 5, 9, 9], vec![1; 8])) };
        assert_eq!(sprite.sample(0, 0), Some(4));
        assert_eq!(sprite.sample(1, 0), Some(5));
        assert_eq!(sprite.sample(2, 0), None);
        assert_eq!(sprite.sample(3, 1), None);
    }

    #[test]
    fn high_hud_font_and_objective_frame_reduce_samples_in_the_live_palette() {
        let blend: Vec<u8> = (0..65536).map(|i| (((i >> 8) + (i & 255)) / 2) as u8).collect();
        let glyph = HFont3Glyph { width: 2, height: 1, mask: vec![1, 0],
            enhanced_mask: Some(vec![1, 1, 1, 1, 0, 0, 1, 1]) };
        assert_eq!(glyph.sample(0, 0, 20, 100, &blend), Some(60));
        assert_eq!(glyph.sample(1, 0, 20, 100, &blend), None);
        let symbol = HudSymbol { width: 2, height: 1, indices: vec![40, 80], mask: vec![1, 0],
            enhanced: Some((vec![40, 80, 80, 80, 40, 80, 80, 80], vec![1; 8])) };
        assert_eq!(symbol.sample(0, 0, 20, &blend), Some(60));
        assert_eq!(symbol.sample(1, 0, 20, &blend), None);
        let original = HudSymbol { enhanced: None, ..symbol.clone() };
        assert_eq!(original.sample(0, 0, 20, &blend), Some(40));
        let doubled = symbol.doubled();
        assert_eq!((doubled.width, doubled.height), (4, 2));
        assert_eq!(doubled.mask, [1, 1, 0, 0, 1, 1, 0, 0]);
        assert_eq!(doubled.indices[1], 80);
    }
}

#[derive(Clone)]
struct HudSymbol {
    width: usize,
    height: usize,
    indices: Vec<u8>,
    mask: Vec<u8>,
    enhanced: Option<(Vec<u8>, Vec<u8>)>,
}

// Reduce four indexed subpixels through the source palette's blend table.
// Uniform samples remain exact even when a blend table is not idempotent.
fn blend_four(table: &[u8], samples: [u8; 4]) -> u8 {
    let mix = |a: u8, b: u8| if a == b { a } else { table[(usize::from(a) << 8) | usize::from(b)] };
    mix(mix(samples[0], samples[1]), mix(samples[2], samples[3]))
}

// Draw one logical HUD operation either to the logical frame or to every
// native world sample covered by that logical pixel. Each sample retains its
// own background through palette blends and enhanced glyph/symbol reduction.
struct HudScreen<'a> {
    pixels: &'a mut [u8],
    native: Option<&'a mut [u8]>,
}

impl HudScreen<'_> {
    #[inline]
    fn apply(&mut self, index: usize, mut op: impl FnMut(u8) -> u8) {
        if let Some(native) = &mut self.native {
            let y = index / 640;
            let x = index % 640;
            let start = |v: usize| (v * 9 + 3) / 4;
            for py in start(y)..start(y + 1) {
                for px in start(x)..start(x + 1) {
                    let pixel = &mut native[py * 1440 + px];
                    *pixel = op(*pixel);
                }
            }
        } else {
            self.pixels[index] = op(self.pixels[index]);
        }
    }

    #[inline]
    fn set(&mut self, index: usize, color: u8) {
        self.apply(index, |_| color);
    }
}

impl HudSymbol {
    fn sample(&self, x: usize, y: usize, background: u8, blend: &[u8]) -> Option<u8> {
        let i = y * self.width + x;
        if self.mask[i] == 0 { return None; }
        let Some((pixels, mask)) = &self.enhanced else { return Some(self.indices[i]); };
        let mut samples = [background; 4];
        for dy in 0..2 { for dx in 0..2 {
            let p = (y * 2 + dy) * self.width * 2 + x * 2 + dx;
            if mask[p] != 0 { samples[dy * 2 + dx] = pixels[p]; }
        }}
        Some(blend_four(blend, samples))
    }

    fn doubled(&self) -> Self {
        let mut indices = scale_pixels_2x(&self.indices, self.width, self.height, 1);
        let mask = scale_pixels_2x(&self.mask, self.width, self.height, 1);
        if let Some((pixels, hd_mask)) = &self.enhanced {
            for i in 0..indices.len() {
                if mask[i] != 0 && hd_mask[i] != 0 { indices[i] = pixels[i]; }
            }
        }
        Self { width: self.width * 2, height: self.height * 2, indices, mask, enhanced: None }
    }
}

#[derive(Clone)]
struct HudTier {
    width: usize,
    height: usize,
    color: u8,
    rgba: Vec<u8>,
}

#[derive(Clone)]
struct HFont3Glyph {
    width: usize,
    height: usize,
    mask: Vec<u8>,
    enhanced_mask: Option<Vec<u8>>,
}

impl HFont3Glyph {
    fn sample(&self, x: usize, y: usize, background: u8, color: u8, blend: &[u8]) -> Option<u8> {
        if self.mask[y * self.width + x] == 0 { return None; }
        let Some(mask) = &self.enhanced_mask else { return Some(color); };
        let mut samples = [background; 4];
        for dy in 0..2 { for dx in 0..2 {
            let p = (y * 2 + dy) * self.width * 2 + x * 2 + dx;
            if mask[p] != 0 { samples[dy * 2 + dx] = color; }
        }}
        Some(blend_four(blend, samples))
    }
}

#[derive(Clone)]
struct HelpRowDef {
    row_id: u8,
    text_record: usize,
    duration: i32,
    age_threshold: i32,
    priority: i32,
    x: i32,
    y: i32,
}

mod map_hint;
pub use map_hint::{ActiveMapHint, MapHintTracker};


#[derive(Clone)]
pub struct OriginalHudAssets {
    normal_blend: Vec<u8>, // 65536 bytes: normal[(dst << 8) | src]
    aperture: Vec<u8>,     // 256 bytes
    objective_background: u8,
    text_color: u8,
    map_cross_color: u8,
    internal_level: usize,
    sprites: HashMap<u16, HudSprite>,
    symbols: HashMap<u16, HudSymbol>,
    tiers: HashMap<u8, HudTier>,
    frame_sprites: [Option<HudSymbol>; 3], // 171 (corner), 172 (side), 173 (horizontal)
    hfont3: HashMap<usize, HFont3Glyph>,
    font1: HashMap<usize, HFont3Glyph>,
    low_resolution: bool,
    help_rows: HashMap<u8, HelpRowDef>,
}

#[derive(Deserialize)]
struct HudLevel1Json {
    bitmap_assets: Vec<HudBitmapAssetJson>,
    spells: HudSpellsJson,
}

#[derive(Deserialize)]
struct HudBitmapAssetJson {
    selector: u16,
    stored_width: usize,
    stored_height: usize,
    runtime_width: usize,
    runtime_height: usize,
    indices_path: String,
    mask_path: String,
}

#[derive(Deserialize)]
struct HudSpellsJson {
    tier_rows: Vec<HudTierRowJson>,
}

#[derive(Deserialize)]
struct HudTierRowJson {
    tier: u8,
    palette_index: u8,
    render_width: usize,
    render_height: usize,
    render_path: String,
}

#[derive(Deserialize)]
struct EnvDescriptorJson {
    profile: EnvProfileJson,
    bitmap_banks: Vec<EnvBitmapBankJson>,
}

#[derive(Deserialize)]
struct EnvProfileJson {
    sprites: String,
    internal_level: usize,
    map_type: EnvMapTypeJson,
}

#[derive(Deserialize)]
struct EnvMapTypeJson {
    name: String,
}

#[derive(Deserialize)]
struct EnvBitmapBankJson {
    bank: String,
    bitmaps: Vec<EnvBitmapRowJson>,
}

#[derive(Deserialize)]
struct EnvBitmapRowJson {
    selector: u16,
    #[serde(default)]
    source_empty: bool,
    width: usize,
    height: usize,
    #[serde(default)]
    indices_path: String,
    #[serde(default)]
    mask_path: String,
}

#[derive(Deserialize)]
struct MenuObjectiveManifestJson {
    objective: MenuObjectiveSectionJson,
}

#[derive(Deserialize)]
struct MenuObjectiveSectionJson {
    profiles: Vec<MenuObjectiveProfileJson>,
}

#[derive(Deserialize)]
struct MenuObjectiveProfileJson {
    id: String,
    sprites: Vec<MenuObjectiveSpriteJson>,
}

#[derive(Deserialize)]
struct MenuObjectiveSpriteJson {
    selector: u16,
    width: usize,
    height: usize,
    indices_path: String,
    mask_path: String,
}

#[derive(Deserialize)]
struct LanguageFontsManifestJson {
    fonts: Vec<LanguageFontJson>,
}

#[derive(Deserialize)]
struct LanguageFontJson {
    id: String,
    masks_path: String,
    glyphs: Vec<LanguageFontGlyphJson>,
}

#[derive(Deserialize)]
struct LanguageFontGlyphJson {
    index: usize,
    width: usize,
    height: usize,
    offset: usize,
    length: usize,
}

#[derive(Deserialize)]
struct GameplayHelpTableJson {
    rows: Vec<GameplayHelpRowJson>,
}

#[derive(Deserialize)]
struct GameplayHelpRowJson {
    row: u8,
    text_record: usize,
    duration: i32,
    age_threshold: i32,
    priority: i32,
    x: i32,
    y: i32,
}

fn split_objective_lines(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(1);
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split(' ') {
        if cur.is_empty() {
            cur.push_str(word);
        } else if cur.chars().count() + 1 + word.chars().count() <= max_chars {
            cur.push(' ');
            cur.push_str(word);
        } else {
            lines.push(std::mem::take(&mut cur));
            cur.push_str(word);
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

fn participant_notice_record(kind: &str) -> Option<usize> {
    Some(match kind {
        "participant.died" => 374,
        "participant.banished" => 283,
        "participant.help_mode_on" => 400,
        "participant.help_mode_off" => 401,
        "participant.flight_assistance_on" => 398,
        "participant.flight_assistance_off" => 399,
        "participant.game_speed_normal" => 381,
        "participant.game_speed_fast" => 382,
        "participant.game_speed_super_fast" => 383,
        "participant.sound_on" => 390,
        "participant.sound_off" => 391,
        "participant.music_on" => 392,
        "participant.music_off" => 393,
        "participant.speech_on" => 469,
        "participant.speech_off" => 470,
        "participant.player_names_on" => 402,
        "participant.player_names_off" => 403,
        "participant.icons_map_visible" => 365,
        "participant.icons_map_hidden" => 366,
        "participant.panel_transparency_on" => 440,
        "participant.panel_transparency_off" => 441,
        "participant.flat_shading_on" => 442,
        "participant.flat_shading_off" => 443,
        "participant.reflections_on" => 359,
        "participant.reflections_off" => 360,
        "participant.sky_on" => 363,
        "participant.sky_off" => 364,
        "participant.shadows_on" => 357,
        "participant.shadows_off" => 358,
        "participant.dynamic_lighting_on" => 395,
        "participant.dynamic_lighting_off" => 396,
        _ => return None,
    })
}

impl OriginalHudAssets {
    pub fn load_for_package(hud_root: &Path, menu_root: &Path, pkg: &PackageInput) -> Result<Self, String> {
        let env_root = [&pkg.presentation_cache_path, &pkg.owner_cache_path]
            .into_iter()
            .map(PathBuf::from)
            .find(|p| p.join("materials/descriptor.json").is_file())
            .ok_or_else(|| format!("no materials/descriptor.json for package {}", pkg.package_dir))?;

        let hud_raw = fs::read(hud_root.join("hud/level1.json"))
            .map_err(|e| format!("read hud/level1.json: {e}"))?;
        let hud_json: HudLevel1Json = serde_json::from_slice(&hud_raw).map_err(|e| e.to_string())?;

        let tables = fs::read(env_root.join("palette/tables.u8"))
            .map_err(|e| format!("read palette/tables.u8: {e}"))?;
        if tables.len() < 0x14400 {
            return Err(format!("palette/tables.u8 too short: {}", tables.len()));
        }
        let normal_blend = tables[0x4000..0x14000].to_vec();
        let aperture = tables[0x14300..0x14400].to_vec();

        let colors = fs::read(env_root.join("palette/colors.u8"))
            .map_err(|e| format!("read palette/colors.u8: {e}"))?;
        let objective_background = colors.first().copied().unwrap_or(0);
        let text_color = colors.get(3840).copied().unwrap_or(255);
        let map_cross_color = colors.get(4095).copied().unwrap_or(255);

        let desc_raw = fs::read(env_root.join("materials/descriptor.json"))
            .map_err(|e| format!("read materials/descriptor.json: {e}"))?;
        let desc: EnvDescriptorJson = serde_json::from_slice(&desc_raw).map_err(|e| e.to_string())?;
        let profile_name = desc.profile.map_type.name.to_ascii_lowercase();

        let bank = desc
            .bitmap_banks
            .iter()
            .find(|b| b.bank == desc.profile.sprites)
            .ok_or_else(|| format!("missing sprite bank {}", desc.profile.sprites))?;
        let hd_art = crate::gfx::hd_art::HudArt::from_env(&desc.profile.sprites);

        let mut env_sprites: HashMap<u16, &EnvBitmapRowJson> = HashMap::new();
        let mut symbols = HashMap::new();
        for row in &bank.bitmaps {
            if row.source_empty || row.width == 0 || row.height == 0 {
                continue;
            }
            env_sprites.insert(row.selector, row);
            if let (Ok(indices), Ok(mask)) = (
                fs::read(env_root.join(&row.indices_path)),
                fs::read(env_root.join(&row.mask_path)),
            ) {
                if indices.len() == row.width * row.height && mask.len() == indices.len() {
                    let enhanced = hd_art.as_ref().and_then(|art|
                        art.pixels(row.selector, row.width, row.height, &indices, &mask));
                    symbols.insert(
                        row.selector,
                        HudSymbol {
                            width: row.width,
                            height: row.height,
                            indices,
                            mask,
                            enhanced,
                        },
                    );
                }
            }
        }

        let mut sprites = HashMap::new();
        for row in &hud_json.bitmap_assets {
            let (width, height, indices, mask) = if let Some(er) = env_sprites.get(&row.selector) {
                let idx = fs::read(env_root.join(&er.indices_path)).map_err(|e| e.to_string())?;
                let msk = fs::read(env_root.join(&er.mask_path)).map_err(|e| e.to_string())?;
                (er.width, er.height, idx, msk)
            } else {
                let idx = fs::read(hud_root.join(&row.indices_path)).map_err(|e| e.to_string())?;
                let msk = fs::read(hud_root.join(&row.mask_path)).map_err(|e| e.to_string())?;
                (row.stored_width, row.stored_height, idx, msk)
            };
            if indices.len() == width * height && mask.len() == indices.len() {
                let enhanced = hd_art.as_ref().and_then(|art|
                    art.pixels(row.selector, width, height, &indices, &mask));
                sprites.insert(
                    row.selector,
                    HudSprite {
                        width,
                        height,
                        runtime_width: row.runtime_width,
                        runtime_height: row.runtime_height,
                        indices,
                        mask,
                        enhanced,
                    },
                );
            }
        }

        let mut tiers = HashMap::new();
        for tr in &hud_json.spells.tier_rows {
            if let Ok(rgba) = fs::read(hud_root.join(&tr.render_path)) {
                if rgba.len() == tr.render_width * tr.render_height * 4 {
                    tiers.insert(
                        tr.tier,
                        HudTier {
                            width: tr.render_width,
                            height: tr.render_height,
                            color: tr.palette_index,
                            rgba,
                        },
                    );
                }
            }
        }

        // Load objective/help stone frame sprites (171, 172, 173) for Night/Day/Cave
        let mut frame_sprites: [Option<HudSymbol>; 3] = [None, None, None];
        let menu_hd_art = crate::gfx::hd_art::MenuArt::from_env();
        if let Ok(mraw) = fs::read(menu_root.join("manifest.json")) {
            if let Ok(mobj) = serde_json::from_slice::<MenuObjectiveManifestJson>(&mraw) {
                if let Some(prof) = mobj.objective.profiles.iter().find(|p| p.id == profile_name) {
                    for s in &prof.sprites {
                        if let Some(slot) = match s.selector {
                            171 => Some(0),
                            172 => Some(1),
                            173 => Some(2),
                            _ => None,
                        } {
                            if let (Ok(indices), Ok(mask)) = (
                                fs::read(menu_root.join(&s.indices_path)),
                                fs::read(menu_root.join(&s.mask_path)),
                            ) {
                                if indices.len() != s.width * s.height || mask.len() != indices.len() { continue; }
                                let enhanced = menu_hd_art.as_ref().and_then(|art|
                                    art.indexed(&s.indices_path, s.width, s.height, &indices, Some(&mask)))
                                    .and_then(|(pixels, mask)| Some((pixels, mask?)));
                                frame_sprites[slot] = Some(HudSymbol {
                                    width: s.width,
                                    height: s.height,
                                    indices,
                                    mask,
                                    enhanced,
                                });
                            }
                        }
                    }
                }
            }
        }

        // Load HFONT3 glyph masks from language cache
        let mut hfont3 = HashMap::new();
        let mut font1 = HashMap::new();
        let hd_font = crate::gfx::hd_art::HudArt::from_env("FONT1");
        let hd_hfont = crate::gfx::hd_art::HudArt::from_env("HFONT3");
        let lang_root = menu_root.join("language");
        if let Ok(lraw) = fs::read(lang_root.join("manifest.json")) {
            if let Ok(lf) = serde_json::from_slice::<LanguageFontsManifestJson>(&lraw) {
                for (id, target) in [("hfont3", &mut hfont3), ("font1", &mut font1)] {
                  if let Some(font) = lf.fonts.iter().find(|f| f.id == id) {
                    if let Ok(masks) = fs::read(lang_root.join(&font.masks_path)) {
                        for g in &font.glyphs {
                            if g.offset + g.length <= masks.len() {
                                let mask = masks[g.offset..g.offset + g.length].to_vec();
                                let enhanced_mask = (if id == "font1" { &hd_font } else { &hd_hfont })
                                    .as_ref().and_then(|art| art.glyph_mask(g.index, g.width, g.height, &mask));
                                target.insert(
                                    g.index,
                                    HFont3Glyph {
                                        width: g.width,
                                        height: g.height,
                                        mask,
                                        enhanced_mask,
                                    },
                                );
                            }
                        }
                    }
                  }
                }
            }
        }

        // Original map/status and objective help rows.
        let mut help_rows = HashMap::new();
        if let Ok(hraw) = fs::read(menu_root.join("gameplay-help.json")) {
            if let Ok(table) = serde_json::from_slice::<GameplayHelpTableJson>(&hraw) {
                for r in table.rows {
                    if matches!(r.row, 2 | 18 | 19 | 20 | 22 | 25 | 26 | 27 | 29..=35 | 72..=81 | 83) {
                        help_rows.insert(
                            r.row,
                            HelpRowDef {
                                row_id: r.row,
                                text_record: r.text_record,
                                duration: r.duration,
                                age_threshold: r.age_threshold,
                                priority: r.priority,
                                x: r.x,
                                y: r.y,
                            },
                        );
                    }
                }
            }
        }

        Ok(Self {
            normal_blend,
            aperture,
            objective_background,
            text_color,
            map_cross_color,
            internal_level: desc.profile.internal_level,
            sprites,
            symbols,
            tiers,
            frame_sprites,
            hfont3,
            font1,
            low_resolution: false,
            help_rows,
        })
    }

    /// Bind the actual medium sprite bank and FONT1 used after the source
    /// switches to VGA=1. Geometry remains in source 640×400 coordinates.
    pub fn low_resolution_variant(&self) -> Result<Self, String> {
        if self.font1.is_empty() { return Err("low-resolution FONT1 is unavailable".into()); }
        let mut result = self.clone();
        result.low_resolution = true;
        result.hfont3 = self.font1.iter().map(|(&id, glyph)| (id, HFont3Glyph {
            width: glyph.width * 2, height: glyph.height * 2,
            mask: glyph.enhanced_mask.clone().unwrap_or_else(|| scale_pixels_2x(&glyph.mask, glyph.width, glyph.height, 1)),
            enhanced_mask: None,
        })).collect();
        for sprite in result.sprites.values_mut() {
            sprite.runtime_width = sprite.width * 2;
            sprite.runtime_height = sprite.height * 2;
        }
        for (i, selector) in [171, 172, 173].into_iter().enumerate() {
            result.frame_sprites[i] = self.symbols.get(&selector).map(HudSymbol::doubled);
        }
        Ok(result)
    }

    pub fn low_pause_assets(&self, source: &crate::menu::PauseProfileAssets) -> Result<(crate::menu::PauseProfileAssets, crate::gfx::BitmapFont), String> {
        use crate::gfx::{BitmapFont, FontGlyph, RgbaSprite};
        let mut bitmaps = HashMap::new();
        let mut disabled = HashMap::new();
        for selector in (168u16..=178).chain([257, 258]) {
            let symbol = self.symbols.get(&selector).ok_or_else(|| format!("missing low-resolution sprite {selector}"))?;
            let mut normal = Vec::with_capacity(symbol.indices.len() * 4);
            let mut shaded = Vec::with_capacity(symbol.indices.len() * 4);
            for (&index, &mask) in symbol.indices.iter().zip(&symbol.mask) {
                let [r, g, b] = source.palette_rgb8[usize::from(index)];
                let alpha = if mask == 0 { 0 } else { 255 };
                normal.extend_from_slice(&[r, g, b, alpha]);
                let colour = source.colour_indices[0].min(255);
                let once = self.normal_blend[(colour << 8) | usize::from(index)];
                let twice = self.normal_blend[(colour << 8) | usize::from(once)];
                let [r, g, b] = source.palette_rgb8[usize::from(twice)];
                shaded.extend_from_slice(&[r, g, b, alpha]);
            }
            bitmaps.insert(usize::from(selector), RgbaSprite { width: symbol.width * 2, height: symbol.height * 2,
                rgba: scale_pixels_2x(&normal, symbol.width, symbol.height, 4) });
            disabled.insert(usize::from(selector), RgbaSprite { width: symbol.width * 2, height: symbol.height * 2,
                rgba: scale_pixels_2x(&shaded, symbol.width, symbol.height, 4) });
        }
        let cell_w = self.font1.values().map(|g| g.width).max().unwrap_or(0);
        let cell_h = self.font1.values().map(|g| g.height).max().unwrap_or(0);
        let count = self.font1.keys().copied().max().unwrap_or(0) + 1;
        if cell_w == 0 || cell_h == 0 || count < 128 { return Err("low-resolution FONT1 is incomplete".into()); }
        let width = cell_w * 16;
        let rows = count.div_ceil(16);
        let mut rgba = vec![0; width * rows * cell_h * 4];
        let mut glyphs = Vec::with_capacity(count);
        for index in 0..count {
            let x = (index % 16) * cell_w;
            let y = (index / 16) * cell_h;
            let glyph = self.font1.get(&index);
            let (gw, gh) = glyph.map_or((0, 0), |g| (g.width, g.height));
            if let Some(glyph) = glyph {
                for gy in 0..gh { for gx in 0..gw {
                    if glyph.mask[gy * gw + gx] != 0 {
                        let at = ((y + gy) * width + x + gx) * 4;
                        rgba[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
                    }
                }}
            }
            glyphs.push(FontGlyph { index, x, y, width: gw, height: gh });
        }
        let atlas_height = rows * cell_h;
        let rgba = scale_pixels_2x(&rgba, width, atlas_height, 4);
        for glyph in &mut glyphs {
            glyph.x *= 2; glyph.y *= 2; glyph.width *= 2; glyph.height *= 2;
        }
        Ok((crate::menu::PauseProfileAssets { palette_rgb8: source.palette_rgb8,
            colour_indices: source.colour_indices, building_colours: source.building_colours,
            bitmaps, disabled }, BitmapFont { width: width * 2, advance_x: cell_w * 2, advance_y: cell_h * 2,
            glyphs, rgba, plus_one: true, proportional: true }))
    }

    pub fn objective_record(&self, stage: &ObjectiveStageState, announcement: Option<u16>) -> Option<usize> {
        if let Some(rec) = announcement {
            return Some(rec as usize);
        }
        if self.internal_level < OBJECTIVE_FIRST.len() {
            if stage.is_level_end != 0 {
                Some(OBJECTIVE_END[self.internal_level])
            } else {
                Some(OBJECTIVE_FIRST[self.internal_level] + usize::from(stage.text_selector))
            }
        } else if (30..=34).contains(&self.internal_level) {
            Some(if stage.is_level_end != 0 { 101 } else { 51 })
        } else {
            None
        }
    }

    pub fn hit_test_spell_menu(
        &self,
        x: i32,
        y: i32,
        obs: &RenderObservation,
        cur_slot: u8,
        cur_tier: u8,
    ) -> Option<(u8, u8, Option<String>)> {
        let (left, top, cell_w, cell_h) = self.spell_menu_layout();
        let bottom = if self.low_resolution { 400 } else { 480 };
        if !obs.spells_open || !(0..640).contains(&x) || !(0..bottom).contains(&y) {
            return None;
        }
        let mut slot = cur_slot.min(25);
        let tier;
        let _ = cur_tier;
        if y >= top {
            let row = ((y - top) / cell_h).clamp(0, 1) as u8;
            let col = ((x - left) / cell_w).clamp(0, 12) as u8;
            slot = row * 13 + col;
            tier = obs
                .player_spells
                .iter()
                .find(|s| s.menu_slot == slot)
                .and_then(|s| s.menu_help.as_ref())
                .map(|h| h.selected_tier.clamp(0, 2) as u8)
                .unwrap_or(0);
        } else {
            let panel = self.sprites.get(&163)?;
            let pw = panel.runtime_width as i32;
            let ph = panel.runtime_height as i32;
            let start = (left + (slot as i32 % 13) * cell_w + cell_w / 2 - (3 * pw) / 2).clamp(0, 640 - 3 * pw);
            if y < top - ph || x < start || x >= start + 3 * pw {
                return None;
            }
            tier = ((x - start) / pw).clamp(0, 2) as u8;
        }
        let spell = obs.player_spells.iter().find(|s| s.menu_slot == slot);
        let admitted = spell.is_some_and(|s| {
            s.acquired
                && s.holder_actor.is_some()
                && s.menu_help.as_ref().is_some_and(|h| h.definition_enabled)
                && tier <= s.unlocked_tier
        });
        Some((slot, tier, if admitted { spell.map(|s| s.id.clone()) } else { None }))
    }

    fn spell_menu_layout(&self) -> (i32, i32, i32, i32) {
        let width = self.sprites.get(&89).map_or(48, |sprite| sprite.runtime_width as i32).max(1);
        let height = self.sprites.get(&89).map_or(36, |sprite| sprite.runtime_height as i32).max(1);
        let left = self.sprites.get(&88).map_or(8, |sprite| sprite.runtime_width as i32);
        let bottom = if self.low_resolution { 400 } else { 480 };
        (left, bottom - 2 * height, width, height)
    }

    fn draw_hfont3_text(&self, screen: &mut HudScreen<'_>, text: &str, start_x: i32, y: i32, color: u8) {
        let mut x = start_x;
        let space_w = self.hfont3.get(&33).map(|g| g.width as i32).unwrap_or(4);
        for glyph_code in text.chars() {
            let Ok(b) = u8::try_from(u32::from(glyph_code)) else { continue };
            if b == 0 {
                break;
            }
            let Some(glyph) = self.hfont3.get(&(usize::from(b) + 1)) else {
                x += space_w;
                continue;
            };
            if b != b' ' && b != b'\t' {
                for gy in 0..glyph.height {
                    let py = y + gy as i32;
                    if !(0..480).contains(&py) {
                        continue;
                    }
                    for gx in 0..glyph.width {
                        let px = x + gx as i32;
                        if (0..640).contains(&px) {
                            let index = py as usize * 640 + px as usize;
                            if glyph.mask[gy * glyph.width + gx] != 0 {
                                screen.apply(index, |background| glyph.sample(gx, gy, background, color, &self.normal_blend).unwrap());
                            }
                        }
                    }
                }
            }
            x += if b == b' ' || b == b'\t' { space_w } else { glyph.width as i32 };
        }
    }

    fn draw_symbol_1x(&self, screen: &mut HudScreen<'_>, sym: &HudSymbol, x: i32, y: i32) {
        for dy in 0..sym.height {
            let py = y + dy as i32;
            if !(0..480).contains(&py) {
                continue;
            }
            for dx in 0..sym.width {
                let px = x + dx as i32;
                if !(0..640).contains(&px) {
                    continue;
                }
                let i = py as usize * 640 + px as usize;
                if sym.mask[dy * sym.width + dx] != 0 {
                    screen.apply(i, |background| sym.sample(dx, dy, background, &self.normal_blend).unwrap());
                }
            }
        }
    }

    fn draw_objective_textbox(&self, screen: &mut HudScreen<'_>, text: &str) {
        self.draw_center_textbox(screen, text, 300);
    }

    fn draw_center_textbox(&self, screen: &mut HudScreen<'_>, text: &str, center_y: i32) {
        if text.is_empty() {
            return;
        }
        let (Some(corner), Some(side), Some(horiz)) = (
            self.frame_sprites[0].as_ref(),
            self.frame_sprites[1].as_ref(),
            self.frame_sprites[2].as_ref(),
        ) else {
            return;
        };

        let char_w = if self.low_resolution { self.hfont3.get(&66).map_or(4, |g| g.width as i32).max(1) } else { 8 };
        let char_h = if self.low_resolution { self.hfont3.get(&66).map_or(7, |g| g.height as i32).max(1) } else { 14 };
        let text_w = char_w * text.chars().count() as i32;
        let mut box_w = 320i32;
        if text_w <= box_w {
            box_w = text_w;
        } else if text_w % box_w < box_w / 2 {
            while box_w > char_w && text_w % box_w < box_w / 2 {
                box_w -= char_w;
            }
        }
        let lines = split_objective_lines(text, (box_w / char_w).max(1) as usize);
        let box_h = char_h * lines.len() as i32;

        let cw = corner.width as i32;
        let ch = corner.height as i32;
        let sw = side.width as i32;
        let sh = side.height as i32;
        let hw = horiz.width as i32;
        let hh = horiz.height as i32;

        let mut text_x = (320 - box_w / 2).max(40 + cw);
        let mut text_y = (center_y - box_h / 2).max(80 + ch);
        if text_x + box_w >= 600 {
            text_x = 600 - box_w;
        }
        if text_y + box_h >= 260 {
            text_y = 260 - box_h;
        }

        let frame_w = hw * ((hw - 1 + box_w + 8) / hw);
        let frame_x = text_x - (frame_w - box_w) / 2;
        let frame_h = ((sh - 1 + box_h) / sh) * sh + 2 * (ch - hh);
        let frame_y = text_y - (frame_h - box_h) / 2;

        // Translucent TABLESN[CLRN[0] << 8 | dst] shaded background
        let bg = self.objective_background as usize;
        for py in frame_y.max(0)..(frame_y + frame_h).min(480) {
            for px in frame_x.max(0)..(frame_x + frame_w).min(640) {
                let pos = py as usize * 640 + px as usize;
                screen.apply(pos, |background| self.normal_blend[(bg << 8) | background as usize]);
            }
        }

        // Stone frame: corners (171), sides (172), top/bottom bars (173)
        let top_y = frame_y - hh;
        let bottom_y = frame_y + frame_h;
        for x in [frame_x - sw, frame_x + frame_w] {
            self.draw_symbol_1x(screen, corner, x, top_y);
            for row in 0..lines.len() as i32 {
                self.draw_symbol_1x(screen, side, x, top_y + ch + row * sh);
            }
            self.draw_symbol_1x(screen, corner, x, top_y + ch + lines.len() as i32 * sh);
        }
        let mut hx = frame_x;
        while hx < frame_x + frame_w {
            self.draw_symbol_1x(screen, horiz, hx, top_y);
            self.draw_symbol_1x(screen, horiz, hx, bottom_y);
            hx += hw;
        }

        // HFONT3 objective text lines
        for (i, line) in lines.iter().enumerate() {
            self.draw_hfont3_text(screen, line, text_x, text_y + i as i32 * char_h, self.text_color);
        }
    }

    fn draw_help_callout(&self, screen: &mut HudScreen<'_>, hint: &ActiveMapHint, text: &str, native_minimap: bool) {
        if text.is_empty() {
            return;
        }
        let (Some(corner), Some(side), Some(horiz)) = (
            self.frame_sprites[0].as_ref(),
            self.frame_sprites[1].as_ref(),
            self.frame_sprites[2].as_ref(),
        ) else {
            return;
        };

        let char_w = if self.low_resolution { self.hfont3.get(&66).map_or(4, |g| g.width as i32).max(1) } else { 8 };
        let char_h = if self.low_resolution { self.hfont3.get(&66).map_or(7, |g| g.height as i32).max(1) } else { 14 };
        let mut box_w = (char_w * text.chars().count() as i32).min(220);
        if char_w * text.chars().count() as i32 > box_w {
            while box_w > char_w && (char_w * text.chars().count() as i32) % box_w < box_w / 2 {
                box_w -= char_w;
            }
        }
        let lines = split_objective_lines(text, (box_w / char_w).max(1) as usize);
        let box_h = char_h * lines.len() as i32;

        let anchor_x = hint.x;
        let anchor_y = map_hint::help_anchor_y(self.low_resolution, native_minimap, hint.row, hint.y);

        let cw = corner.width as i32;
        let ch = corner.height as i32;
        let sw = side.width as i32;
        let sh = side.height as i32;
        let hw = horiz.width as i32;
        let hh = horiz.height as i32;

        let center_x = if anchor_x + 135 > 600 { anchor_x - 135 } else { anchor_x + 25 };
        let center_y = if anchor_y - 94 + 28 < 80 { anchor_y + 66 } else { anchor_y - 94 };
        let text_x = (center_x - box_w / 2).clamp(40 + cw, (600 - box_w).max(40 + cw));
        let text_y = (center_y - box_h / 2).clamp(80 + ch, (260 - box_h).max(80 + ch));

        let frame_w = hw * ((box_w + 8 + hw - 1) / hw);
        let frame_h = ((box_h + sh - 1) / sh) * sh + 2 * (ch - hh);
        let frame_x = text_x - (frame_w - box_w) / 2;
        let frame_y = text_y - (frame_h - box_h) / 2;

        let line_x = if anchor_x < frame_x - 30 {
            frame_x - 2
        } else if anchor_x > frame_x + frame_w + 30 {
            frame_x + frame_w
        } else {
            text_x + box_w / 2
        };
        let line_y = if anchor_y < frame_y - 30 {
            frame_y - 2
        } else if anchor_y > frame_y + frame_h + 30 {
            frame_y + frame_h
        } else {
            text_y + box_h / 2
        };

        // Bresenham double leader line
        let draw_line = |scr: &mut HudScreen<'_>, mut x0: i32, mut y0: i32, mut x1: i32, mut y1: i32, col: u8| {
            if y0 > y1 {
                std::mem::swap(&mut x0, &mut x1);
                std::mem::swap(&mut y0, &mut y1);
            }
            let dx = (x1 - x0).abs();
            let dy = y1 - y0;
            let dir = if x1 < x0 { -1 } else { 1 };
            let major = dx.max(dy);
            let minor = dx.min(dy);
            let mut err = 2 * minor - major;
            if (0..640).contains(&x0) && (0..480).contains(&y0) {
                scr.set(y0 as usize * 640 + x0 as usize, col);
            }
            for _ in 0..major {
                if dx >= dy {
                    x0 += dir;
                } else {
                    y0 += 1;
                }
                if err >= 0 {
                    if dx >= dy {
                        y0 += 1;
                    } else {
                        x0 += dir;
                    }
                    err += 2 * (minor - major);
                } else {
                    err += 2 * minor;
                }
                if (0..640).contains(&x0) && (0..480).contains(&y0) {
                    scr.set(y0 as usize * 640 + x0 as usize, col);
                }
            }
        };
        if line_x != text_x + box_w / 2 || line_y != text_y + box_h / 2 {
            draw_line(screen, anchor_x, anchor_y, line_x, line_y, self.map_cross_color);
            draw_line(screen, anchor_x + 1, anchor_y, line_x + 1, line_y, self.map_cross_color);
        }

        // Solid background fill + stone frame + text
        for py in frame_y.max(0)..(frame_y + frame_h).min(480) {
            for px in frame_x.max(0)..(frame_x + frame_w).min(640) {
                screen.set(py as usize * 640 + px as usize, self.objective_background);
            }
        }
        let top_y = frame_y - hh;
        let bottom_y = frame_y + frame_h;
        for x in [frame_x - sw, frame_x + frame_w] {
            self.draw_symbol_1x(screen, corner, x, top_y);
            for row in 0..lines.len() as i32 {
                self.draw_symbol_1x(screen, side, x, top_y + ch + row * sh);
            }
            self.draw_symbol_1x(screen, corner, x, top_y + ch + lines.len() as i32 * sh);
        }
        let mut hx = frame_x;
        while hx < frame_x + frame_w {
            self.draw_symbol_1x(screen, horiz, hx, top_y);
            self.draw_symbol_1x(screen, horiz, hx, bottom_y);
            hx += hw;
        }
        for (i, line) in lines.iter().enumerate() {
            self.draw_hfont3_text(screen, line, text_x, text_y + i as i32 * char_h, self.map_cross_color);
        }
    }

    fn draw_scoreboard(&self, screen: &mut HudScreen<'_>, obs: &RenderObservation) {
        if !obs.player_information_open || obs.scoreboard.is_empty() {
            return;
        }
        let (Some(large), Some(mini)) = (self.symbols.get(&85), self.symbols.get(&86)) else {
            return;
        };
        let scale = 2;
        let draw_tile_2x = |scr: &mut HudScreen<'_>, sym: &HudSymbol, x: i32, y: i32| {
            for dy in 0..sym.height * scale {
                let py = y + dy as i32;
                if !(0..480).contains(&py) {
                    continue;
                }
                for dx in 0..sym.width * scale {
                    let px = x + dx as i32;
                    if !(0..640).contains(&px) {
                        continue;
                    }
                    let i = (dy / scale) * sym.width + (dx / scale);
                    if sym.mask[i] != 0 {
                        scr.set(py as usize * 640 + px as usize, sym.indices[i]);
                    }
                }
            }
        };
        let draw_outline = |scr: &mut HudScreen<'_>, x: i32, y: i32, w: i32, h: i32, col: u8| {
            for dx in 0..w {
                if (0..640).contains(&(x + dx)) {
                    if (0..480).contains(&y) {
                        scr.set(y as usize * 640 + (x + dx) as usize, col);
                    }
                    if (0..480).contains(&(y + h - 1)) {
                        scr.set((y + h - 1) as usize * 640 + (x + dx) as usize, col);
                    }
                }
            }
            for dy in 1..h - 1 {
                if (0..480).contains(&(y + dy)) {
                    if (0..640).contains(&x) {
                        scr.set((y + dy) as usize * 640 + x as usize, col);
                    }
                    if (0..640).contains(&(x + w - 1)) {
                        scr.set((y + dy) as usize * 640 + (x + w - 1) as usize, col);
                    }
                }
            }
        };

        let lw = (large.width * scale) as i32;
        let lh = (large.height * scale) as i32;
        let mw = (mini.width * scale) as i32;
        let mh = (mini.height * scale) as i32;
        let count = obs.scoreboard.len() as i32;
        let x = (640 - (count * mw + mw)) / 2;
        let mut y = ((if self.low_resolution { 400 } else { 480 }) - count * lh) / 2;
        for player in &obs.scoreboard {
            draw_tile_2x(screen, large, x, y);
            draw_outline(screen, x + 4, y + 4, lw - 8, lh - 8, player.outline_palette_index);
            self.draw_hfont3_text(screen, &player.display_name, x + 8, y + 6, player.text_palette_index);
            self.draw_hfont3_text(screen, &player.max_mana.to_string(), x + 8, y + 20, player.text_palette_index);
            let mut mx = x + lw;
            for opp in &obs.scoreboard {
                draw_tile_2x(screen, mini, mx, y);
                let own = opp.source_slot == player.source_slot;
                draw_outline(
                    screen,
                    mx + 4,
                    y + 4,
                    mw - 8,
                    mh - 8,
                    if own { self.objective_background } else { opp.outline_palette_index },
                );
                if !own {
                    let kills = player.kills8[usize::from(opp.source_slot.min(7))];
                    let fmt = if kills < 0 {
                        format!("-{:02}", -kills)
                    } else {
                        format!("{:03}", kills)
                    };
                    self.draw_hfont3_text(screen, &fmt, mx + 8, y + 10, opp.text_palette_index);
                }
                mx += mw;
            }
            y += mh;
        }
    }

    /// Conservative extent of the ordinary-flight top bar and minimap.
    pub(crate) fn flight_overlay_height(&self) -> usize {
        let sprite_height = self.sprites.values().map(|s| s.runtime_height).max().unwrap_or(0);
        let tier_height = self.tiers.values().map(|t| t.height).max().unwrap_or(0);
        128usize.max(sprite_height.saturating_add(2)).max(tier_height.saturating_add(2)).min(480)
    }

    /// Composes the 320×200 software world + circular minimap (or full-screen world map) +
    /// 640×480 `remc2` Top Bar + Spell Hands + Spell Menu + Objective Textbox + Notifications +
    /// Help Callout + Scoreboard into the 640×480 `FrameBuf`.
    #[allow(clippy::too_many_arguments)]
    pub fn compose_into(
        &self,
        scene_320x200: &[u8],
        scene_640x480: Option<&[u8]>,
        palette_rgb8: &[u8],
        hud: Option<&HudSnapshot>,
        obs: Option<&RenderObservation>,
        minimap: Option<&MinimapSnapshot>,
        world_map: Option<&WorldMapSnapshot>,
        objective_stage: Option<&ObjectiveStageState>,
        ability_notice: Option<&str>,
        active_hint: Option<&ActiveMapHint>,
        paused: bool,
        top_bar_visible: bool,
        hovered_slot: u8,
        hovered_tier: u8,
        frontend: &FrontendAssets,
        screen: &mut [u8],
        fb: &mut FrameBuf,
        output_rows: usize,
        native_output: Option<&mut [u8]>,
    ) {
        fb.resize(640, 480);
        if scene_320x200.len() < 64_000 || palette_rgb8.len() < 768 || screen.len() < 640 * 480 {
            return;
        }
        let full_map = obs.is_some_and(|o| o.map_open) && world_map.is_some();
        let mut work = [0u8; 64_000];
        let active_pal: &[u8] = if let Some(wm) = world_map.filter(|_| full_map) {
            work.copy_from_slice(&wm.indices[..64_000]);
            &wm.palette_rgb8
        } else {
            work.copy_from_slice(&scene_320x200[..64_000]);
            palette_rgb8
        };

        let panels_opaque = obs.is_some_and(|o| o.panels_opaque);
        let blend = &self.normal_blend;

        // 1. Minimap (0..64) OR Full-Screen World Map (0..191 x 0..200)
        if hud.is_some() {
            let (entities, marks): (&[MinimapEntity], &[MinimapMark]) = if full_map {
                let wm = world_map.unwrap();
                (&wm.entities, &wm.marks)
            } else if let Some(mm) = minimap {
                (&mm.entities, &mm.marks)
            } else {
                (&[], &[])
            };

            let map_w = if full_map { 191i32 } else { 64i32 };
            let map_h = if full_map { 200i32 } else { 64i32 };
            let scale = if full_map { 1i32 } else { 2i32 };

            let in_aperture = |sx: i32, sy: i32| -> bool {
                if !(0..128).contains(&sx) || !(0..128).contains(&sy) {
                    return false;
                }
                let phase = if sy < 64 { 63 - sy } else { sy - 64 } as usize;
                let half = (64 * i32::from(self.aperture[phase * 4])) >> 8;
                sx >= 64 - half && sx < 64 + half
            };

            if !full_map && top_bar_visible {
                if let Some(mm) = minimap {
                    if mm.terrain.len() == 4096 && mm.coverage.len() == 4096 {
                        for y in 0..64i32 {
                            for x in 0..64i32 {
                                let i = (y * 64 + x) as usize;
                                let pos = (y * 320 + x) as usize;
                                if in_aperture(x * 2, y * 2) {
                                    let terrain = mm.terrain[i];
                                    if panels_opaque {
                                        work[pos] = terrain;
                                    } else if mm.coverage[i] != 0 {
                                        work[pos] = blend[((work[pos] as usize) << 8) | terrain as usize];
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if full_map || top_bar_visible {
                for row in entities {
                    if row.visible == 0 {
                        continue;
                    }
                    let sym = if row.kind == 2 {
                        self.symbols.get(&row.selector)
                    } else {
                        None
                    };
                    if row.kind == 2 && sym.is_none() {
                        continue;
                    }
                    let mut x0 = i32::from(row.x) / scale;
                    let mut y0 = i32::from(row.y) / scale;
                    let w = sym.map(|s| s.width as i32).unwrap_or_else(|| {
                        if row.kind == 3 {
                            1
                        } else {
                            ((i32::from(row.size).max(1)) + scale - 1) / scale
                        }
                    });
                    let h = sym.map(|s| s.height as i32).unwrap_or(w);
                    if sym.is_some() && row.anchor == 3 {
                        x0 -= w / 2;
                    }
                    if sym.is_some() && (row.anchor == 2 || row.anchor == 3) {
                        y0 -= h;
                    }
                    for dy in 0..h {
                        for dx in 0..w {
                            let x = x0 + dx;
                            let y = y0 + dy;
                            if !(0..map_w).contains(&x)
                                || !(0..map_h).contains(&y)
                                || (!full_map && !in_aperture(x * 2, y * 2))
                            {
                                continue;
                            }
                            let color = if let Some(s) = sym {
                                let si = (dy as usize) * s.width + dx as usize;
                                if s.mask[si] == 0 {
                                    continue;
                                }
                                s.indices[si]
                            } else {
                                row.palette_index
                            };
                            let pos = (y * 320 + x) as usize;
                            work[pos] = if row.kind == 3 {
                                blend[((work[pos] as usize) << 8) | color as usize]
                            } else {
                                color
                            };
                        }
                    }
                }

                if full_map {
                    let cross = |wbuf: &mut [u8], x: i32, y: i32| {
                        let pos = (y * 320 + x) as usize;
                        wbuf[pos] = blend[((self.map_cross_color as usize) << 8) | wbuf[pos] as usize];
                    };
                    cross(&mut work, 94, 100);
                    for arm in 1..=15 {
                        cross(&mut work, 94 - arm, 100);
                        cross(&mut work, 94 + arm, 100);
                        cross(&mut work, 94, 100 - arm);
                        cross(&mut work, 94, 100 + arm);
                    }
                }

                let mut ordinal = 0usize;
                while ordinal < marks.len() {
                    let mark = &marks[ordinal];
                    if mark.kind == 3 && ordinal + 7 <= marks.len() {
                        if mark.visible != 0 {
                            for i in 0..7 {
                                let from = &marks[ordinal + i];
                                let to = &marks[ordinal + ((i + 1) % 7)];
                                let mut x = i32::from(from.x) / scale;
                                let mut y = i32::from(from.y) / scale;
                                let x1 = i32::from(to.x) / scale;
                                let y1 = i32::from(to.y) / scale;
                                let dx = (x1 - x).abs();
                                let sx = if x < x1 { 1 } else { -1 };
                                let dy = -(y1 - y).abs();
                                let sy = if y < y1 { 1 } else { -1 };
                                let mut err = dx + dy;
                                loop {
                                    if (0..map_w).contains(&x) && (0..map_h).contains(&y) {
                                        work[(y * 320 + x) as usize] = mark.palette_index;
                                    }
                                    if x == x1 && y == y1 {
                                        break;
                                    }
                                    let twice = 2 * err;
                                    if twice >= dy {
                                        err += dy;
                                        x += sx;
                                    }
                                    if twice <= dx {
                                        err += dx;
                                        y += sy;
                                    }
                                }
                            }
                        }
                        ordinal += 7;
                        continue;
                    }
                    if mark.visible != 0 && mark.kind == 2 {
                        let x = i32::from(mark.x) / scale;
                        let y = i32::from(mark.y) / scale;
                        if (3..map_w - 3).contains(&x) && (3..map_h - 3).contains(&y) {
                            let ok = if full_map {
                                true
                            } else {
                                let sy2 = y * 2;
                                let phase = if sy2 < 64 { 63 - sy2 } else { sy2 - 64 } as usize;
                                let half = (32 * i32::from(self.aperture[phase * 4])) >> 8;
                                x >= 32 - half + 3 && x < 32 + half - 3
                            };
                            if ok {
                                for dy in -1..=1 {
                                    for dx in -1..=1 {
                                        if dx != 0 || dy != 0 {
                                            work[((y + dy) * 320 + x + dx) as usize] = mark.palette_index;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    ordinal += 1;
                }
            }
        }

        // 2. Upscale 320x200 indexed scene to 640x480 indexed screen (reusing caller buffer)
        let mut tracked = HudScreen { pixels: &mut screen[..640 * 480], native: native_output };
        let screen = &mut tracked;
        if let Some(high) = scene_640x480.filter(|pixels| pixels.len() == 640 * 480) {
            let count = output_rows.min(480) * 640;
            if screen.native.is_none() { screen.pixels[..count].copy_from_slice(&high[..count]); }
            if full_map {
                for y in 0..480usize { for x in 0..384usize {
                    screen.set(y * 640 + x, work[(y * 200 / 480) * 320 + x / 2]);
                }}
            } else if top_bar_visible {
                if let Some(mm) = minimap.filter(|m| m.coverage.len() == 4096) {
                    for y in 0..128usize { for x in 0..128usize {
                        let source = (y / 2) * 320 + x / 2;
                        let mask = (y / 2) * 64 + x / 2;
                        if mm.coverage[mask] != 0 || work[source] != scene_320x200[source] {
                            screen.set(y * 640 + x, work[source]);
                        }
                    }}
                }
            }
        } else {
            for y in 0..480usize {
                let src_y = if self.low_resolution { (y / 2).min(199) } else { (y * 200) / 480 };
                let dst_row = &mut screen.pixels[y * 640..(y + 1) * 640];
                let src_row = &work[src_y * 320..(src_y + 1) * 320];
                for (x, &px) in src_row.iter().enumerate() {
                    dst_row[x * 2] = px;
                    dst_row[x * 2 + 1] = px;
                }
            }
        }

        let put_px = |scr: &mut HudScreen<'_>, x: i32, y: i32, idx: u8, transparent: bool| {
            if (0..640).contains(&x) && (0..480).contains(&y) {
                let pos = (y as usize) * 640 + x as usize;
                if transparent {
                    scr.apply(pos, |background| blend[((background as usize) << 8) | idx as usize]);
                } else {
                    scr.set(pos, idx);
                }
            }
        };

        let draw_fill = |scr: &mut HudScreen<'_>, x: i32, y: i32, w: i32, h: i32, color: u8| {
            for dy in 0..h {
                for dx in 0..w {
                    put_px(scr, x + dx, y + dy, color, false);
                }
            }
        };

        let draw_sprite = |scr: &mut HudScreen<'_>, selector: u16, x: i32, y: i32, transparent: bool, tint: Option<u8>| {
            let Some(row) = self.sprites.get(&selector) else { return; };
            for dy in 0..row.runtime_height {
                for dx in 0..row.runtime_width {
                    if let Some(sampled) = row.sample(dx, dy) {
                        put_px(
                            scr,
                            x + dx as i32,
                            y + dy as i32,
                            tint.unwrap_or(sampled),
                            transparent,
                        );
                    }
                }
            }
        };

        let bar_w = |val: i32, denom: i32| -> i32 {
            if denom <= 0 {
                0
            } else {
                ((i64::from(val) * 64) / i64::from(denom)).clamp(0, 64) as i32
            }
        };

        let draw_hand = |scr: &mut HudScreen<'_>, slot: &HudSpellSlot, x: i32, h: &HudSnapshot| {
            if slot.holder_entity_index == 0 || slot.draw_admitted == 0 {
                return;
            }
            draw_sprite(scr, slot.frame_selector, x, 2, !panels_opaque, None);
            draw_sprite(scr, slot.icon_selector, x, 2, false, None);
            if let Some(frame_row) = self.sprites.get(&slot.frame_selector) {
                if let Some(tier) = self.tiers.get(&slot.level_text_selector) {
                    let tier_x = x + frame_row.runtime_width as i32 - tier.width as i32 - 2;
                    for dy in 0..tier.height {
                        for dx in 0..tier.width {
                            if tier.rgba[(dy * tier.width + dx) * 4 + 3] != 0 {
                                put_px(scr, tier_x + dx as i32, 2 + dy as i32, tier.color, false);
                            }
                        }
                    }
                }
            }
            if slot.max_mana > 0 {
                let rem = slot.caster_mana.max(0) % slot.max_mana;
                let fill_w = ((i64::from(rem) * 56) / i64::from(slot.max_mana)) as i32;
                draw_fill(scr, x + 4, 38, fill_w, 4, h.mana_max_palette_index);
                let mut charges = slot.caster_mana.max(0) / slot.max_mana;
                for col in 0..27 {
                    for row in 0..2 {
                        if charges <= 0 {
                            break;
                        }
                        draw_fill(scr, x + 2 * (col + 2), 38 + 2 * row, 2, 2, h.mana_palette_index);
                        charges -= 1;
                    }
                    if charges <= 0 {
                        break;
                    }
                }
            }
        };

        // 3. Top Status Bar + Left/Right Spell Hands
        if let Some(h) = hud {
            if !full_map && top_bar_visible {
                draw_hand(screen, &h.left, 510, h);
                draw_hand(screen, &h.right, 574, h);
                let minimap_w = self
                    .sprites
                    .get(&h.minimap_panel_selector)
                    .map(|s| s.runtime_width as i32)
                    .unwrap_or(124);
                let panel_w = self
                    .sprites
                    .get(&h.castle_panel_selector)
                    .map(|s| s.runtime_width as i32)
                    .unwrap_or(128);
                let castle_x = 2 + minimap_w;
                let balloon_x = castle_x + panel_w;
                let player_x = balloon_x + panel_w;

                draw_sprite(screen, h.minimap_panel_selector, 2, 2, !panels_opaque, None);

                let top_status = obs.map(|o| &o.top_status);
                let castle = top_status.and_then(|s| s.castle.as_ref());
                draw_sprite(
                    screen,
                    castle.map(|c| c.panel_selector).unwrap_or(h.castle_panel_selector),
                    castle_x,
                    2,
                    !panels_opaque,
                    None,
                );
                if let Some(c) = castle {
                    if c.stage != 0 {
                        draw_sprite(screen, c.icon_selector, castle_x + 2, 2, false, None);
                        draw_sprite(screen, h.life_mana_icon_selector, castle_x + 38, 2, false, None);
                        let bar_x = castle_x + 58;
                        let total = c.mana + c.owner_mana_aggregate;
                        draw_fill(screen, bar_x, 10, bar_w(c.life, c.max_life), 10, h.life_palette_index);
                        if total != c.max_mana {
                            draw_fill(
                                screen,
                                bar_x,
                                28,
                                bar_w(c.max_mana, h.global_mana_denominator),
                                10,
                                h.mana_max_palette_index,
                            );
                        }
                        let full = total == c.max_mana && h.color_phase_2 == 1;
                        draw_fill(
                            screen,
                            bar_x,
                            28,
                            bar_w(if full { c.max_mana } else { total }, h.global_mana_denominator),
                            10,
                            if full { h.mana_max_palette_index } else { h.mana_palette_index },
                        );
                        if let Some(st) = top_status {
                            if st.mana_goal_percent != 0 {
                                let gx = bar_x + (i32::from(st.mana_goal_percent) * 64) / 100;
                                draw_fill(screen, gx, 26, 2, 2, st.goal_palette_index);
                                draw_fill(screen, gx, 38, 2, 2, st.goal_palette_index);
                            }
                        }
                    }
                }

                let b_panel = top_status
                    .filter(|s| s.balloon_panel_selector != 0)
                    .map(|s| s.balloon_panel_selector)
                    .unwrap_or(h.balloon_panel_selector);
                draw_sprite(screen, b_panel, balloon_x, 2, !panels_opaque, None);
                if let (Some(c), Some(st)) = (castle, top_status) {
                    if st.balloon_icon_selector != 0 {
                        draw_sprite(screen, st.balloon_icon_selector, balloon_x + 2, 2, false, None);
                        draw_sprite(screen, h.life_mana_icon_selector, balloon_x + 38, 2, false, None);
                        let count = if c.stage == 0 {
                            0
                        } else if c.stage <= 3 {
                            1
                        } else if c.stage <= 5 {
                            2
                        } else {
                            3
                        };
                        for i in 0..count {
                            let b = &st.balloons[i];
                            if !b.present {
                                continue;
                            }
                            if b.life >= 0 {
                                draw_fill(
                                    screen,
                                    balloon_x + 58,
                                    12 + 2 * i as i32,
                                    bar_w(b.life, b.max_life),
                                    2,
                                    h.life_palette_index,
                                );
                            }
                            draw_fill(
                                screen,
                                balloon_x + 58,
                                30 + 2 * i as i32,
                                bar_w(b.mana, b.max_mana),
                                2,
                                h.mana_palette_index,
                            );
                        }
                    }
                }

                draw_sprite(screen, h.player_panel_selector, player_x, 2, !panels_opaque, None);
                draw_sprite(screen, h.player_icon_selector, player_x + 2, 2, false, None);
                draw_sprite(screen, h.life_mana_icon_selector, player_x + 38, 2, false, None);
                draw_fill(
                    screen,
                    player_x + 58,
                    10,
                    bar_w(h.local_player_life, h.local_player_max_life),
                    10,
                    h.life_palette_index,
                );
                draw_fill(
                    screen,
                    player_x + 58,
                    28,
                    bar_w(h.local_player_max_mana, h.global_mana_denominator),
                    10,
                    h.mana_max_palette_index,
                );
                draw_fill(
                    screen,
                    player_x + 58,
                    28,
                    bar_w(h.local_player_mana, h.global_mana_denominator),
                    10,
                    h.mana_palette_index,
                );
            } else if full_map {
                if let Some(o) = obs {
                    if o.hand_flash_ticks[0] > 0 {
                        draw_hand(screen, &h.left, 510, h);
                    }
                    if o.hand_flash_ticks[1] > 0 {
                        draw_hand(screen, &h.right, 574, h);
                    }
                }
            }
        }

        // 4. Interactive 13x2 Bottom Spell Menu (`DrawBottomSpellsMenu_2ECC0`)
        if let Some(o) = obs {
            if o.spells_open {
                let (left, top, cell_w, cell_h) = self.spell_menu_layout();
                let transparent = !o.panels_opaque;
                draw_sprite(screen, 88, 0, top, transparent, None);
                draw_sprite(screen, 88, left + 13 * cell_w, top, transparent, None);
                let hslot = hovered_slot.min(25);
                let htier = hovered_tier.min(2);
                for index in 0..26u8 {
                    let x = left + (index as i32 % 13) * cell_w;
                    let y = top + (index as i32 / 13) * cell_h;
                    let spell: Option<&PlayerSpellRow> = o.player_spells.iter().find(|s| s.menu_slot == index);
                    let help = spell.and_then(|s| s.menu_help.as_ref());
                    let Some((sp, hp)) = spell.zip(help) else {
                        draw_sprite(screen, 89, x, y, transparent, None);
                        continue;
                    };
                    let tier = if index == hslot {
                        htier as usize
                    } else {
                        hp.selected_tier.clamp(0, 2) as usize
                    };
                    if !hp.definition_enabled {
                        draw_sprite(screen, 89, x, y, transparent, None);
                    } else if hp.is_standard {
                        if !hp.blink_hidden {
                            let allowed = !hp.castle_blocked[tier];
                            if allowed && index == hslot {
                                let cost = hp.tier_mana_costs[tier];
                                if cost > 0 {
                                    draw_sprite(screen, 87, x, y, false, None);
                                    let rem_w = ((i64::from(o.player_mana.max(0) % cost) * 36) / i64::from(cost)) as i32;
                                    draw_fill(screen, x + 6, y + 28, rem_w, 4, o.wizard_colors[1]);
                                    let mut shots = o.player_mana.max(0) / cost;
                                    let mut sx = 0i32;
                                    while sx < 36 && shots > 0 {
                                        let mut sy = 0i32;
                                        while sy < 4 && shots > 0 {
                                            draw_fill(screen, x + 6 + sx, y + 28 + sy, 2, 2, o.wizard_colors[0]);
                                            shots -= 1;
                                            sy += 2;
                                        }
                                        sx += 2;
                                    }
                                }
                            } else {
                                draw_sprite(screen, if allowed { 89 } else { 91 }, x, y, transparent, None);
                            }
                            if let Some(art) = &sp.menu_artwork {
                                draw_sprite(screen, art.grid_icon, x, y, !allowed, None);
                            }
                        }
                        if hp.blink_hidden || index == hslot {
                            if sp.marked_hand == 1 {
                                draw_sprite(screen, 149, x, y, true, None);
                            } else if sp.marked_hand == 2 {
                                let mw = self.sprites.get(&149).map(|s| s.runtime_width as i32).unwrap_or(16);
                                draw_sprite(screen, 150, x + cell_w - mw, y, true, None);
                            }
                        }
                    } else {
                        draw_sprite(screen, 89, x, y, transparent, None);
                        if hp.discovered {
                            if let Some(art) = &sp.menu_artwork {
                                draw_sprite(screen, art.grid_icon, x, y, false, Some(0xa6));
                            }
                        }
                    }
                }
                draw_sprite(
                    screen,
                    90,
                    left + (hslot as i32 % 13) * cell_w,
                    top + (hslot as i32 / 13) * cell_h,
                    false,
                    None,
                );
                if let Some(hovered) = o.player_spells.iter().find(|s| s.menu_slot == hslot) {
                    if let (Some(hp), Some(art), Some(panel)) = (
                        hovered.menu_help.as_ref(),
                        hovered.menu_artwork.as_ref(),
                        self.sprites.get(&163),
                    ) {
                        if hp.is_standard {
                            let pw = panel.runtime_width as i32;
                            let ph = panel.runtime_height as i32;
                            let start = (left + (hslot as i32 % 13) * cell_w + cell_w / 2 - (3 * pw) / 2).clamp(0, 640 - 3 * pw);
                            for tier in 0..3usize {
                                let x = start + tier as i32 * pw;
                            let y = top - ph;
                                let unlocked = tier <= hovered.unlocked_tier as usize;
                                let allowed = !hp.castle_blocked[tier];
                                let cost = hp.tier_mana_costs[tier];
                                let bg = if !unlocked {
                                    163
                                } else if allowed && cost >= 0 && o.player_mana >= cost {
                                    161
                                } else {
                                    162
                                };
                                draw_sprite(screen, bg, x, y, false, None);
                                if unlocked {
                                    draw_sprite(screen, 165 + tier as u16, x + 6, y + 10, false, None);
                                    draw_sprite(screen, art.tier_icons[tier], x + 18, y + 6, !allowed, None);
                                    if tier < 2 {
                                        let progress = if tier == hovered.unlocked_tier as usize {
                                            let delta = hp.experience_thresholds[tier + 1] - hp.experience_thresholds[tier];
                                            if delta > 0 {
                                                ((i64::from(hp.experience - hp.experience_thresholds[tier]) * 54)
                                                    / i64::from(delta))
                                                .clamp(0, 54) as i32
                                            } else {
                                                0
                                            }
                                        } else {
                                            54
                                        };
                                        draw_fill(screen, x + 6, y + 28, 54, 2, self.objective_background);
                                        draw_fill(screen, x + 6, y + 28, progress, 2, 119);
                                    }
                                }
                                if tier == htier as usize {
                                    draw_sprite(screen, 164, x, y, false, None);
                                }
                            }
                        }
                    }
                }
            }
        }

        // 5. Ability & Participant Notifications (`original-hud.ts:805-833`)
        if let Some(o) = obs {
            let death_view = o.player_life < 0;
            let start_x = if full_map || death_view { 6 } else { 132 };
            let mut nx = start_x + if paused { 8 * 9 } else { 0 };
            let mut ny = if full_map || death_view { 6 } else { 50 };
            if objective_stage.is_some_and(|s| s.is_level_end != 0) {
                ny += 14;
            }
            let has_local_notice = o
                .participant_notifications
                .iter()
                .any(|n| n.is_local && participant_notice_record(&n.kind).is_some());
            if let Some(ab) = ability_notice {
                if !has_local_notice {
                    self.draw_hfont3_text(screen, ab, nx, ny, self.text_color);
                    nx = start_x;
                    ny += 14;
                }
            }
            for row in &o.participant_notifications {
                let Some(rec) = participant_notice_record(&row.kind) else {
                    continue;
                };
                let base = frontend.text(rec);
                if base.is_empty() {
                    continue;
                }
                let text = if row.kind == "participant.died" || row.kind == "participant.banished" {
                    format!("{} {}", row.display_name, base)
                } else {
                    base.to_string()
                };
                self.draw_hfont3_text(screen, &text, nx, ny, self.text_color);
                nx = start_x;
                ny += 14;
            }
        }

        // 6. Objective Textbox Overlay (`DrawObjectiveTextbox` when `objective_textbox_ticks > 0`)
        if let (Some(o), Some(stage)) = (obs, objective_stage) {
            if o.objective_textbox_ticks > 0 {
                if let Some(rec) = self.objective_record(stage, o.objective_secret_announcement_record) {
                    let obj_text = frontend.text(rec);
                    if !obj_text.is_empty() {
                        self.draw_objective_textbox(screen, obj_text);
                    }
                }
            }
        }

        // 7. Sorcerer Scoreboard / Player Information (`Alt` on World Map)
        if let Some(o) = obs {
            self.draw_scoreboard(screen, o);
        }

        // 8. Automatic In-Game Help Callout (`Help Mode ON`, `gameplay-help.json` rows 18..35, 83)
        if let Some(hint) = active_hint {
            if let Some(def) = self.help_rows.get(&hint.row) {
                let text = frontend.text(def.text_record);
                if !text.is_empty() {
                    if (72..=80).contains(&hint.row) {
                        self.draw_center_textbox(screen, text, 80);
                    } else {
                        self.draw_help_callout(screen, hint, text,
                            !full_map && scene_640x480.is_some_and(|pixels| pixels.len() == 640 * 480));
                    }
                }
            }
        }

        // 9. Resolve 640x480 indexed buffer to RGBA using a pre-packed 256-entry palette LUT
        if screen.native.is_some() { return; }
        let mut lut = [0u32; 256];
        for i in 0..256 {
            let pal = i * 3;
            lut[i] = pack_rgba(active_pal[pal], active_pal[pal + 1], active_pal[pal + 2], 255);
        }
        let count = output_rows.min(480) * 640;
        for (dst, &idx) in fb.pixels[..count].iter_mut().zip(screen.pixels[..count].iter()) {
            *dst = lut[usize::from(idx)];
        }
    }
}
