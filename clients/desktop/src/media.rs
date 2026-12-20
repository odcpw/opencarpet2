//! Faithful FrontendMedia player (welcome -> intro1 -> intro2, cutscenes, credits).
use serde::Deserialize;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::audio::{AudioMixer, PcmClip};
use crate::gfx::FrameBuf;
use crate::sim::{MediaAction, MediaSnapshot};

#[derive(Deserialize)]
struct MediaCatalogJson {
    audio: Vec<MediaAudioEntry>,
    glyphs: Vec<MediaGlyphEntry>,
    credits_art: Option<CreditsArtEntry>,
}

#[derive(Deserialize)]
struct MediaAudioEntry {
    path: String,
}

#[derive(Deserialize)]
struct MediaGlyphEntry {
    index: usize,
    width: usize,
    height: usize,
    path: String,
}

#[derive(Deserialize)]
struct CreditsArtEntry {
    frames_path: String,
    font_path: String,
    width: usize,
    height: usize,
    font_width: usize,
    advance_x: usize,
    advance_y: usize,
    glyphs: Vec<CreditsGlyph>,
}

#[derive(Deserialize)]
struct CreditsGlyph {
    index: usize,
    width: usize,
    height: usize,
}

struct SubGlyph {
    width: usize,
    height: usize,
    mask: Vec<u8>,
}

pub struct MediaPlayer {
    root: PathBuf,
    audio_clips: HashMap<String, Arc<PcmClip>>,
    glyphs: HashMap<usize, SubGlyph>,
    credits_art: Option<(CreditsArtEntry, Vec<u8>, Vec<u8>)>,
    current_clip_path: String,
    current_file: Option<File>,
    last_epoch: u32,
    last_frame_idx: i32,
    raw_frame: Vec<u8>,
    frame_image: Vec<u8>,
    credits_key: String,
    credits_pixels: Vec<u32>,
}

impl MediaPlayer {
    pub fn load(root: &Path) -> Result<Self, String> {
        let read = |path: &Path| fs::read(path).map_err(|e| format!("read {}: {e}", path.display()));
        let catalog_path = root.join("media.json");
        let catalog_bytes = read(&catalog_path)?;
        let catalog: MediaCatalogJson =
            serde_json::from_slice(&catalog_bytes).map_err(|e| format!("{}: {e}", catalog_path.display()))?;

        let mut audio_clips = HashMap::new();
        for a in &catalog.audio {
            let path = root.join(&a.path);
            let clip = PcmClip::from_wav_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            audio_clips.insert(a.path.clone(), Arc::new(clip));
        }

        let mut glyphs = HashMap::new();
        for g in catalog.glyphs {
            let path = root.join(&g.path);
            let mask = read(&path)?;
            if g.width.checked_mul(g.height) != Some(mask.len()) || g.width > 320 || g.height > 200 {
                return Err(format!("invalid subtitle glyph dimensions or length: {}", path.display()));
            }
            glyphs.insert(g.index, SubGlyph { width: g.width, height: g.height, mask });
        }

        let credits_art = if let Some(art) = catalog.credits_art {
            let font_mask = read(&root.join(&art.font_path))?;
            let bg = read(&root.join(&art.frames_path))?;
            if !(1..=640).contains(&art.width) || !(1..=480).contains(&art.height)
                || bg.len() != art.width * art.height + 768
            {
                return Err(format!("invalid credits frame dimensions or length: {}", art.frames_path));
            }
            if art.font_width == 0 || art.font_width > 640 || art.advance_x > art.width
                || art.advance_y > art.height || art.glyphs.iter().any(|g| {
                    let y = (g.index / 16).checked_mul(14);
                    let x = (g.index % 16) * 10;
                    g.width > 10 || g.height > 14 || x + g.width > art.font_width
                        || y.and_then(|y| y.checked_add(g.height)).is_none_or(|end| end > font_mask.len() / art.font_width)
                })
            {
                return Err(format!("invalid credits font geometry: {}", art.font_path));
            }
            Some((art, font_mask, bg))
        } else {
            None
        };

        Ok(Self {
            root: root.to_path_buf(),
            audio_clips,
            glyphs,
            credits_art,
            current_clip_path: String::new(),
            current_file: None,
            last_epoch: u32::MAX,
            last_frame_idx: -2,
            raw_frame: vec![0u8; 320 * 200 + 768],
            frame_image: vec![0u8; 320 * 200],
            credits_key: String::new(),
            credits_pixels: Vec::new(),
        })
    }

    /// Keep the media host optional so a failed clip can release its resources
    /// and the runtime can continue to the menu or the next credits page.
    pub fn present(
        player: &mut Option<Self>,
        root: &Path,
        view: &MediaSnapshot,
        mixer: &AudioMixer,
        frame: &mut FrameBuf,
    ) -> Result<bool, String> {
        let returning = view.campaign_return.as_ref();
        let blocking = view.active || returning.is_some_and(|r| r.blocking) || view.clear_input;
        if player.is_none() && (view.active || returning.is_some_and(|r| r.credits.is_some())) {
            *player = Some(Self::load(root)?);
        }
        let Some(player) = player else { return Ok(blocking) };
        player.apply_actions(&view.actions, mixer);
        if blocking {
            player.render(view, frame)?;
            return Ok(true);
        }
        Ok(false)
    }

    pub fn apply_actions(&self, actions: &[MediaAction], mixer: &AudioMixer) {
        for act in actions {
            let op = act.op.to_ascii_uppercase();
            match op.as_str() {
                "X" | "B" => mixer.stop_music(),
                "E" => mixer.stop_all_voices(),
                "T" if act.value == 0 => mixer.stop_all_voices(),
                "S" if act.value == 0 => mixer.stop_all_voices(),
                "T" => mixer.stop_voice(i64::from(act.value)),
                "G" => {
                    if let Some(vol) = act.volume_units {
                        mixer.set_voice_gain(i64::from(act.value), vol);
                    }
                }
                "F" | "O" | "P" => {}
                "D" | "L" | "M" | "Z" => {
                    if let Some(path) = &act.asset_path {
                        if let Some(clip) = self.audio_clips.get(path) {
                            let units = if op == "D" { 100 } else { 127 };
                            mixer.play_music(clip.clone(), units);
                        }
                    }
                }
                "S" | "R" | "H" => {
                    if let Some(path) = &act.asset_path {
                        let key = i64::from(act.value);
                        if mixer.is_voice_playing(key) {
                            continue;
                        }
                        if let Some(clip) = self.audio_clips.get(path) {
                            let units = if op == "H" { 0 } else { 127 };
                            mixer.play_voice(
                                key,
                                clip.clone(),
                                units,
                                0.5,
                                1.0,
                                op != "S",
                                false,
                                None,
                            );
                        }
                    }
                }
                _ => {}
            }
        }
    }

    pub fn render(&mut self, view: &MediaSnapshot, fb: &mut FrameBuf) -> Result<(), String> {
        if view.epoch != self.last_epoch {
            self.last_epoch = view.epoch;
            self.last_frame_idx = -2;
            self.credits_key.clear();
            if !view.frames_path.is_empty() && view.frames_path != self.current_clip_path {
                self.current_file = Some(
                    File::open(self.root.join(&view.frames_path))
                        .map_err(|e| format!("open {}: {e}", view.frames_path))?,
                );
                self.current_clip_path = view.frames_path.clone();
            }
        }

        if let Some(ret) = &view.campaign_return {
            if ret.phase == "credits" {
                if let Some(page) = &ret.credits {
                    if self.credits_art.is_none() {
                        return Err(format!("missing credits_art in {}", self.root.join("media.json").display()));
                    }
                    self.render_credits(view, page.cursor, &page.lines, fb);
                    return Ok(());
                }
            }
        }

        if !view.active || view.frame_index < 0 {
            return Ok(());
        }
        let (width, height) = (view.width as usize, view.height as usize);
        let pixels = width * height;
        let stride = pixels + 768;
        fb.resize(width, height);
        self.raw_frame.resize(stride, 0);
        self.frame_image.resize(pixels, 0);
        if self.last_frame_idx != view.frame_index {
            let file = self.current_file.as_mut().ok_or("no active frames file")?;
            file.seek(SeekFrom::Start((view.frame_index as u64) * stride as u64))
                .and_then(|_| file.read_exact(&mut self.raw_frame))
                .map_err(|e| format!("{} frame {}: {e}", view.frames_path, view.frame_index))?;
            self.last_frame_idx = view.frame_index;
        }

        let offset = view.subtitle_viewport_offset.min(pixels);
        self.frame_image.fill(0);
        let copy_len = pixels - offset;
        self.frame_image[..copy_len].copy_from_slice(&self.raw_frame[offset..pixels]);
        let palette = &self.raw_frame[pixels..];

        if offset != 0 {
            if let Some(sub) = &view.subtitle {
                let white = nearest_white(palette);
                draw_subtitle(&self.glyphs, &mut self.frame_image, width, height, sub, white);
            }
        }

        fb.blit_indexed_rgb6(
            &self.frame_image,
            palette,
            width,
            height,
            view.fade_in_level,
            view.fade_out_level,
        );
        Ok(())
    }

    fn render_credits(&mut self, view: &MediaSnapshot, cursor: usize, lines: &[String], fb: &mut FrameBuf) {
        let key = format!("{cursor}:{}:{}", view.fade_in_level, view.fade_out_level);
        if key == self.credits_key {
            if let Some((art, _, _)) = &self.credits_art {
                fb.resize(art.width, art.height);
                fb.pixels.copy_from_slice(&self.credits_pixels);
            }
            return;
        }
        let Some((art, mask, bg)) = &self.credits_art else {
            return;
        };
        fb.resize(art.width, art.height);
        let len = art.width * art.height;
        let mut pixels = bg[..len].to_vec();
        let palette = &bg[len..len + 768];
        let white = nearest_white(palette);
        for (idx, text) in lines.iter().enumerate() {
            if text.len() == 1 {
                continue;
            }
            let mut x = 315isize - ((art.advance_x * text.len()) as isize) / 2;
            let y = 200isize + (idx * (art.advance_y + 2)) as isize;
            for ch in text.bytes() {
                if let Some(g) = art.glyphs.get(usize::from(ch) + 1) {
                    if ch != b' ' && ch != b'\t' {
                        let gx = (g.index % 16) * 10;
                        let gy = (g.index / 16) * 14;
                        for dy in 0..g.height {
                            for dx in 0..g.width {
                                if mask[(gy + dy) * art.font_width + gx + dx] != 0 {
                                    let px = x + dx as isize;
                                    let py = y + dy as isize;
                                    if px >= 0 && px < art.width as isize && py >= 0 && py < art.height as isize {
                                        pixels[py as usize * art.width + px as usize] = white;
                                    }
                                }
                            }
                        }
                    }
                }
                x += art.advance_x as isize;
            }
        }
        fb.blit_indexed_rgb6(
            &pixels,
            palette,
            art.width,
            art.height,
            view.fade_in_level,
            view.fade_out_level,
        );
        self.credits_key = key;
        self.credits_pixels.clone_from(&fb.pixels);
    }
}

fn draw_subtitle(
    glyphs: &HashMap<usize, SubGlyph>,
    frame_image: &mut [u8],
    width: usize,
    height: usize,
    text: &str,
    white: u8,
) {
    let Some(cell) = glyphs.get(&65) else {
        return;
    };
    let advance = cell.width.max(1);
    let line_h = cell.height.max(1);
    let text_width = width.saturating_sub(5);
    let capacity = (text_width / advance).saturating_sub(3).max(1);
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > capacity {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    let mut y = height.saturating_sub(30);
    for row in lines {
        let mut x = text_width.saturating_sub(advance * row.chars().count()) / 2;
        for ch in row.chars() {
            if let Some(g) = glyphs.get(&(ch as usize)) {
                for gy in 0..g.height {
                    for gx in 0..g.width {
                        if g.mask[gy * g.width + gx] != 0 && x + gx < width && y + gy < height {
                            frame_image[(y + gy) * width + x + gx] = white;
                        }
                    }
                }
            }
            x += advance;
        }
        y += line_h;
    }
}

fn nearest_white(palette: &[u8]) -> u8 {
    let mut best = 0u8;
    let mut dist = i32::MAX;
    for i in 0..256 {
        let d = (0..3)
            .map(|c| {
                let delta = 63 - i32::from(palette[i * 3 + c]);
                delta * delta
            })
            .sum();
        if d < dist {
            dist = d;
            best = i as u8;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player() -> MediaPlayer {
        MediaPlayer {
            root: PathBuf::new(),
            audio_clips: HashMap::new(),
            glyphs: HashMap::new(),
            credits_art: None,
            current_clip_path: String::new(),
            current_file: None,
            last_epoch: u32::MAX,
            last_frame_idx: -2,
            raw_frame: vec![0; 320 * 200 + 768],
            frame_image: vec![0; 320 * 200],
            credits_key: String::new(),
            credits_pixels: Vec::new(),
        }
    }

    #[test]
    fn media_sound_respects_chunk_lengths_and_ignores_owner_archive_padding() {
        let root = crate::find_repo_root().unwrap();
        let path = root.join("private/generated/mc2-campaign-media-cache-decoded/audio/sound-1.wav");
        let mut wav = fs::read(path).unwrap();
        let riff_end = u32::from_le_bytes(wav[4..8].try_into().unwrap()) as usize + 8;
        let complete = PcmClip::from_wav_bytes(&wav).unwrap();
        assert!(wav.len() > riff_end);
        assert_eq!(PcmClip::from_wav_bytes(&wav[..riff_end]).unwrap().samples, complete.samples);
        wav.truncate(riff_end - 1);
        assert_eq!(PcmClip::from_wav_bytes(&wav).err().as_deref(), Some("truncated WAV container"));
        let shorter = (wav.len() as u32 - 8).to_le_bytes();
        wav[4..8].copy_from_slice(&shorter);
        assert_eq!(PcmClip::from_wav_bytes(&wav).err().as_deref(), Some("truncated WAV chunk data"));
    }

    #[test]
    fn fmv_sample_uses_sound_preference_when_speech_is_off() {
        let mut player = player();
        player.audio_clips.insert("sample.wav".into(), Arc::new(PcmClip {
            sample_rate: crate::sdl::MIX_SAMPLE_RATE as u32,
            samples: vec![[8000, 8000]; 32],
        }));
        let mixer = AudioMixer::new_headless();
        mixer.set_preferences(true, 127, true, 127, false);
        player.apply_actions(&[MediaAction {
            op: "S".into(), value: 3, asset_path: Some("sample.wav".into()), volume_units: None,
        }], &mixer);
        assert!(mixer.mix_test_peak(16) > 0);
    }

    #[test]
    fn clip_frame_offsets_and_palettes_follow_the_published_dimensions() {
        let root = crate::find_repo_root().unwrap();
        let scratch = crate::TemporaryProfile::new(&root, "sdl-small-clip").unwrap();
        let mut player = player();
        player.root = scratch.0.clone();
        let mut frames = Vec::new();
        for color in [[63, 0, 0], [0, 63, 0]] {
            let mut palette = [0u8; 768];
            palette[3..6].copy_from_slice(&color);
            frames.extend_from_slice(&[1; 8]);
            frames.extend_from_slice(&palette);
        }
        fs::write(scratch.0.join("small.frames"), frames).unwrap();
        let mut view = MediaSnapshot {
            epoch: 1, active: true, clip_id: "small".into(), frame_index: 0,
            fade_in_level: 32, fade_out_level: 0, frames_path: "small.frames".into(),
            width: 4, height: 2, subtitle: None, subtitle_index: None, subtitle_viewport_offset: 0,
            actions: Vec::new(), error: None, clear_input: false, campaign_return: None,
        };
        let mut fb = FrameBuf::new(320, 200);
        let colors = [crate::gfx::pack_rgba(252, 0, 0, 255), crate::gfx::pack_rgba(0, 252, 0, 255)];
        for (index, color) in colors.into_iter().enumerate() {
            view.frame_index = index as i32;
            player.render(&view, &mut fb).unwrap();
            assert_eq!((fb.width, fb.height), (4, 2));
            assert_eq!(fb.pixels.as_slice(), &[color; 8]);
        }
        player.glyphs.insert(65, SubGlyph { width: 5, height: 3, mask: vec![1; 15] });
        view.subtitle_viewport_offset = 0x26c0;
        view.subtitle = Some("AA AA".into());
        player.render(&view, &mut fb).unwrap();
        assert_eq!(fb.pixels.as_slice(), &[crate::gfx::pack_rgba(0, 252, 0, 255); 8]);
    }

    #[test]
    fn credits_redraw_restores_frame_after_overlay() {
        let mut player = player();
        let mut background = vec![1; 16];
        background.extend(vec![0; 768]);
        background[16 + 3..16 + 6].fill(63);
        player.credits_art = Some((CreditsArtEntry {
            frames_path: String::new(), font_path: String::new(), width: 4, height: 4,
            font_width: 0, advance_x: 8, advance_y: 14, glyphs: Vec::new(),
        }, Vec::new(), background));
        let view = MediaSnapshot {
            epoch: 1, active: false, clip_id: String::new(), frame_index: -1,
            fade_in_level: 32, fade_out_level: 0, frames_path: String::new(),
            width: 320, height: 200, subtitle: None, subtitle_index: None, subtitle_viewport_offset: 0,
            actions: Vec::new(), error: None, clear_input: false, campaign_return: None,
        };
        let mut fb = FrameBuf::new(4, 4);
        player.render_credits(&view, 0, &[], &mut fb);
        let expected = fb.pixels.clone();
        fb.clear(0);
        player.render_credits(&view, 0, &[], &mut fb);
        assert_eq!(fb.pixels, expected);
    }

    #[test]
    fn installed_campaign_media_frames_and_credits_render() {
        let root = crate::find_repo_root().unwrap().join("private/generated/mc2-campaign-media-cache-decoded");
        let catalog: serde_json::Value = serde_json::from_slice(&fs::read(root.join("media.json")).unwrap()).unwrap();
        let mut player = MediaPlayer::load(&root).unwrap();
        let mut fb = FrameBuf::new(320, 200);
        for number in 1..=6 {
            let id = format!("cut{number}");
            let clip = catalog["clips"].as_array().unwrap().iter().find(|c| c["id"] == id).unwrap();
            let view = MediaSnapshot {
                epoch: number, active: true, clip_id: id, frame_index: 0,
                fade_in_level: 32, fade_out_level: 0,
                frames_path: clip["frames_path"].as_str().unwrap().into(), width: 320, height: 200,
                subtitle: None, subtitle_index: None, subtitle_viewport_offset: 0, actions: Vec::new(),
                error: None, clear_input: false, campaign_return: None,
            };
            player.render(&view, &mut fb).unwrap();
            assert_eq!((fb.width, fb.height), (320, 200));
        }
        let credits = catalog["credits"].as_array().unwrap();
        let view = MediaSnapshot {
            epoch: 6, active: false, clip_id: "cut6".into(), frame_index: -1,
            fade_in_level: 32, fade_out_level: 0, frames_path: String::new(),
            width: 320, height: 200, subtitle: None, subtitle_index: None, subtitle_viewport_offset: 0,
            actions: Vec::new(), error: None, clear_input: true,
            campaign_return: Some(crate::sim::CampaignReturnSnapshot {
                phase: "credits".into(), blocking: true,
                credits: Some(crate::sim::CreditsSnapshot { cursor: 0, lines: credits.iter()
                    .take_while(|s| s.as_str() != Some("!"))
                    .map(|s| s.as_str().unwrap().to_owned()).collect() }),
            }),
        };
        player.render(&view, &mut fb).unwrap();
        assert_eq!((fb.width, fb.height), (640, 480));
        assert!(fb.pixels.iter().any(|pixel| *pixel != fb.pixels[0]));
        player.credits_art = None;
        let error = player.render(&view, &mut fb).unwrap_err();
        assert!(error.contains("credits_art") && error.contains("media.json"), "{error}");
    }

    #[test]
    fn full_installed_cut6_plays_ordered_frames_palette_and_audio() {
        use sim_core::game_runtime::media::{FrontendMedia, MediaCatalog, MediaCommand};
        let root = crate::find_repo_root().unwrap().join("private/generated/mc2-campaign-media-cache-decoded");
        let mut catalog: MediaCatalog = serde_json::from_slice(&fs::read(root.join("media.json")).unwrap()).unwrap();
        let cut = catalog.clips.iter().find(|clip| clip.id == "cut6").unwrap().clone();
        assert_eq!(cut.frame_count, 259);
        // Exercise the exact CUT6 data through the public media clock's
        // title-attract entry. The campaign-return producer is checked by
        // the separate controlled Level25 victory test.
        let intro = catalog.clips.iter_mut().find(|clip| clip.id == "intro1").unwrap();
        intro.frames_path = cut.frames_path.clone();
        intro.frame_count = cut.frame_count;
        intro.events = cut.events.clone();
        let mut owner = FrontendMedia::default();
        owner.command(MediaCommand::Install { catalog, startup: false, audio_available: true }).unwrap();
        let frame = |owner: &mut FrontendMedia, elapsed_us| {
            owner.command(MediaCommand::Frame { elapsed_us, input: false, escape: false }).unwrap();
            owner.snapshot().unwrap()
        };
        frame(&mut owner, 50_000);
        for _ in 0..12 { frame(&mut owner, 5_000_000); }
        assert!(frame(&mut owner, 1_000_000).active);
        let mut player = MediaPlayer::load(&root).unwrap();
        let mixer = AudioMixer::new_headless();
        let mut fb = FrameBuf::new(320, 200);
        let mut next_index = 0;
        let mut selected_audio = Vec::new();
        let mut audible = false;
        for _ in 0..300 {
            let snapshot = frame(&mut owner, 42_000);
            let view: MediaSnapshot = serde_json::from_value(serde_json::to_value(snapshot).unwrap()).unwrap();
            for action in &view.actions {
                if matches!((action.op.as_str(), action.value), ("M", 2) | ("S", 9) | ("S", 10)) {
                    assert!(action.asset_path.is_some(), "CUT6 audio is bound");
                    selected_audio.push((action.op.clone(), action.value, view.frame_index));
                }
            }
            player.apply_actions(&view.actions, &mixer);
            if view.active && view.frame_index >= 0 && view.frame_index == next_index {
                assert_eq!(view.frame_index, next_index);
                assert!(view.subtitle.is_none(), "CUT6 has no subtitle events");
                player.render(&view, &mut fb).unwrap();
                let color = usize::from(player.raw_frame[0]) * 3 + 64_000;
                assert_eq!(fb.pixels[0], crate::gfx::pack_rgba(
                    player.raw_frame[color] * 4, player.raw_frame[color + 1] * 4,
                    player.raw_frame[color + 2] * 4, 255), "frame {} palette", view.frame_index);
                next_index += 1;
            }
            audible |= mixer.mix_test_peak(1_852) > 0;
            if !view.active { break; }
        }
        assert_eq!(next_index, 259);
        assert_eq!(selected_audio, [("M".to_owned(), 2, 0), ("S".to_owned(), 9, 29), ("S".to_owned(), 10, 55)]);
        assert!(audible, "CUT6 music or samples reach the SDL mixer");
    }

    #[test]
    fn missing_media_catalog_returns_to_a_usable_title() {
        let root = crate::find_repo_root().unwrap();
        let scratch = crate::TemporaryProfile::new(&root, "sdl-missing-media").unwrap();
        let media = scratch.0.join("missing-movies");
        let mut manifest = crate::manifest::GameManifest::read(
            &root.join("games/mc2/game-manifest.json"),
        ).unwrap();
        manifest.frontend.media_cache_dir = Some(media.clone());
        let mut rt = crate::sim::Runtime::bootstrap_manifest(
            true, scratch.0.join("profile"), &manifest,
        ).unwrap();
        let state = rt.frontend_media().unwrap();
        assert!(!state.active);
        assert!(state.error.unwrap().contains(media.join("media.json").to_str().unwrap()));
        rt.enter_campaign_map(false).unwrap();
        assert_eq!(rt.mode(), "campaign");
    }

    #[test]
    fn capi_startup_and_idle_attract_reach_sdl_media_player() {
        let root = crate::find_repo_root().unwrap();
        let scratch = crate::TemporaryProfile::new(&root, "sdl-media").unwrap();
        let profile = scratch.0.clone();
        let mut rt = crate::sim::Runtime::bootstrap_with_profile(&root, true, profile).unwrap();
        let mut player = MediaPlayer::load(&root.join("private/generated/mc2-campaign-media-cache-decoded")).unwrap();
        let mixer = AudioMixer::new_headless();
        let mut fb = FrameBuf::new(320, 200);
        let mut step = |rt: &mut crate::sim::Runtime, elapsed_us: u64, input: bool| {
            rt.media_cmd(&serde_json::json!({"operation":"frame", "elapsed_us":elapsed_us, "input":input, "escape":false})).unwrap();
            let view = rt.frontend_media().unwrap();
            player.apply_actions(&view.actions, &mixer);
            if view.active { player.render(&view, &mut fb).unwrap(); }
            view
        };
        assert_eq!(rt.frontend_media().unwrap().clip_id, "welcome");
        step(&mut rt, 400_000, false);
        for (current, next) in [("welcome", Some("intro1")), ("intro1", Some("intro2")), ("intro2", None)] {
            assert_eq!(rt.frontend_media().unwrap().clip_id, current);
            step(&mut rt, 20_000, true);
            let mut reached = false;
            for _ in 0..30 {
                let view = step(&mut rt, 60_000, false);
                if next.is_some_and(|id| view.active && view.clip_id == id)
                    || (next.is_none() && !view.active && !view.clear_input) {
                    reached = true;
                    break;
                }
            }
            assert!(reached, "did not leave {current}");
        }
        for _ in 0..12 { step(&mut rt, 5_000_000, false); }
        let attract = step(&mut rt, 1_000_000, false);
        assert!(attract.active);
        assert_eq!(attract.clip_id, "intro1");
        step(&mut rt, 100_000, false);
        let drawn = step(&mut rt, 100_000, false);
        assert!(drawn.frame_index >= 0);
    }
}

#[cfg(test)]
#[path = "media_subtitle_tests.rs"]
mod subtitle_tests;
