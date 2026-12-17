use super::{AudioMixer, PcmClip};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fs, path::PathBuf, sync::Arc};

#[derive(Deserialize)]
struct Catalog {
    schema: String,
    sample_rate: u32,
    channels: u16,
    sample_width: u16,
    tracks: Vec<Track>,
}

#[derive(Deserialize)]
struct Track {
    track: u32,
    path: String,
    bytes: usize,
    frames: usize,
    sha256: String,
}

pub struct SpeechBank {
    dir: PathBuf,
    tracks: HashMap<u32, Track>,
    loaded: HashMap<u32, Arc<PcmClip>>,
}

impl SpeechBank {
    /// The browser plays compressed segments selected by the runtime.
    #[cfg(target_arch = "wasm32")]
    pub fn streamed() -> Self {
        Self { dir: PathBuf::new(), tracks: HashMap::new(), loaded: HashMap::new() }
    }

    #[cfg(test)]
    pub fn open(generated: &std::path::Path) -> Self {
        Self::open_at(generated.join("mc2-campaign-speech-current"))
    }

    pub fn open_at(dir: PathBuf) -> Self {
        let tracks = Self::catalog(&dir).unwrap_or_else(|error| {
            eprintln!("Campaign speech unavailable ({}): {error}", dir.display());
            HashMap::new()
        });
        Self {
            dir,
            tracks,
            loaded: HashMap::new(),
        }
    }

    fn catalog(dir: &std::path::Path) -> Result<HashMap<u32, Track>, String> {
        let bytes = fs::read(dir.join("speech.json")).map_err(|e| e.to_string())?;
        let catalog: Catalog = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if catalog.schema != "mc2-campaign-speech/v1"
            || (catalog.sample_rate, catalog.channels, catalog.sample_width) != (44_100, 2, 2)
        {
            return Err("invalid campaign CD audio format".into());
        }
        let mut tracks = HashMap::new();
        for track in catalog.tracks {
            let id = track.track;
            if id == 0
                || track.path != format!("TRACK{id:02}.wav")
                || track.frames == 0
                || tracks.insert(id, track).is_some()
            {
                return Err(format!("invalid campaign CD track {id}"));
            }
        }
        if tracks.is_empty() {
            return Err("empty campaign CD catalog".into());
        }
        Ok(tracks)
    }

    pub fn is_available(&self) -> bool {
        !self.tracks.is_empty()
    }

    pub fn get_track(&mut self, id: u32) -> Result<Arc<PcmClip>, String> {
        if let Some(clip) = self.loaded.get(&id) {
            return Ok(clip.clone());
        }
        let track = self
            .tracks
            .get(&id)
            .ok_or_else(|| format!("unbound track {id}"))?;
        let bytes = fs::read(self.dir.join(&track.path)).map_err(|e| e.to_string())?;
        if bytes.len() != track.bytes || format!("{:x}", Sha256::digest(&bytes)) != track.sha256 {
            return Err("track differs from its installed catalog".into());
        }
        let clip = Arc::new(PcmClip::from_wav_bytes(&bytes)?);
        if clip.sample_rate != 44_100 || clip.samples.len() != track.frames {
            return Err("track PCM differs from its installed catalog".into());
        }
        self.loaded.insert(id, clip.clone());
        Ok(clip)
    }

    pub fn play(&mut self, mixer: &AudioMixer, id: u32, start_ms: u32, length_ms: u32, duck: bool) {
        if !self.is_available() { return; }
        let result = self
            .get_track(id)
            .and_then(|clip| mixer.play_speech_segment(clip, start_ms, length_ms, duck));
        if let Err(error) = result {
            mixer.stop_speech();
            eprintln!("Campaign speech track {id} unavailable: {error}");
        }
    }
}
