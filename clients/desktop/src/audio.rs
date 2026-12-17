#![allow(dead_code)]
//! Native PCM WAV decoder, campaign speech cache, and real-time multi-voice stereo SDL audio mixer.
pub mod campaign_bank;
pub mod campaign_music;
mod speech;
pub use speech::SpeechBank;
use std::collections::HashMap;
use std::ffi::c_void;
use std::fs;
use std::os::raw::c_int;
use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::sdl::MIX_SAMPLE_RATE;

#[derive(Clone)]
pub struct PcmClip {
    pub sample_rate: u32,
    pub samples: Vec<[i16; 2]>,
}

impl PcmClip {
    pub fn from_wav_bytes(data: &[u8]) -> Result<Self, String> {
        if data.len() < 12 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
            return Err("invalid WAV header".into());
        }
        // Owner samples may have archive padding after the RIFF container.
        let riff_size = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
        let data = data.get(..riff_size.checked_add(8).ok_or("invalid WAV size")?)
            .ok_or("truncated WAV container")?;
        let mut pos = 12usize;
        let mut channels = 0u16;
        let mut sample_rate = 0u32;
        let mut bits = 0u16;
        let mut pcm_data: Option<&[u8]> = None;

        while pos + 8 <= data.len() {
            let tag = &data[pos..pos + 4];
            let size = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().unwrap()) as usize;
            pos += 8;
            let end = pos.checked_add(size).filter(|end| *end <= data.len())
                .ok_or_else(|| format!("truncated WAV chunk {}", String::from_utf8_lossy(tag)))?;
            if tag == b"fmt " && end - pos >= 16 {
                let format = u16::from_le_bytes([data[pos], data[pos + 1]]);
                if format != 1 {
                    return Err(format!("unsupported WAV format {format}"));
                }
                channels = u16::from_le_bytes([data[pos + 2], data[pos + 3]]);
                sample_rate = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().unwrap());
                bits = u16::from_le_bytes([data[pos + 14], data[pos + 15]]);
            } else if tag == b"data" {
                pcm_data = Some(&data[pos..end]);
            }
            pos = end + (size & 1);
        }

        let raw = pcm_data.ok_or_else(|| "WAV missing data chunk".to_string())?;
        if sample_rate == 0 || !matches!(channels, 1 | 2) || !matches!(bits, 8 | 16) {
            return Err(format!(
                "unsupported WAV geometry ch={channels} bits={bits} rate={sample_rate}"
            ));
        }
        let frame_bytes = (channels as usize) * (bits as usize / 8);
        if !raw.len().is_multiple_of(frame_bytes) {
            return Err("incomplete PCM sample frame".into());
        }
        let frames = raw.len() / frame_bytes;
        let mut out = Vec::with_capacity(frames);
        for f in 0..frames {
            let base = f * frame_bytes;
            let sample = |ch: usize| -> i16 {
                if bits == 8 {
                    (i16::from(raw[base + ch]) - 128) << 8
                } else {
                    let off = base + ch * 2;
                    i16::from_le_bytes([raw[off], raw[off + 1]])
                }
            };
            let left = sample(0);
            let right = if channels == 2 { sample(1) } else { left };
            out.push([left, right]);
        }
        Ok(Self {
            sample_rate,
            samples: out,
        })
    }

    pub fn from_wav_file(path: &Path) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        Self::from_wav_bytes(&bytes)
    }
}

#[derive(Clone, Copy)]
pub enum Pan {
    Stereo(f32),
    SourceSample(u8),
}

impl From<f32> for Pan {
    fn from(pan: f32) -> Self { Self::Stereo(pan) }
}

struct ActiveVoice {
    clip: Arc<PcmClip>,
    cursor: f64,
    end_sample: usize,
    step: f64,
    left_gain: f32,
    right_gain: f32,
    units: i32,
    fade_target: Option<i32>,
    looping: bool,
    is_speech: bool,
    completion: Option<(u16, u64)>,
}

impl ActiveVoice {
    fn recompute_gains(&mut self, pan: Pan, sound_gain: f32, speech_gain: f32) {
        let base = (self.units.clamp(0, 127) as f32 / 127.0)
            * if self.is_speech { speech_gain } else { sound_gain };
        let (l, r) = match pan {
            Pan::SourceSample(units) => (f32::from(127 - units) / 127.0, f32::from(units) / 127.0),
            Pan::Stereo(pan) => (
                (1.0 - (pan - 0.5).max(0.0) * 2.0).clamp(0.0, 1.0),
                (1.0 - (0.5 - pan).max(0.0) * 2.0).clamp(0.0, 1.0),
            ),
        };
        self.left_gain = base * l;
        self.right_gain = base * r;
    }
}

pub struct MixerInner {
    music: Option<(Arc<PcmClip>, f64, f32)>,
    voices: HashMap<i64, (ActiveVoice, Pan)>,
    sound_gain: f32,
    music_gain: f32,
    speech_gain: f32,
    fade_clock: u32,
    fade_hz: u32,
    duck_scale: f32,
    ducked: bool,
    restoring: bool,
    completed: Vec<(u16, u64)>,
    // Pre-allocated real-time audio callback scratch buffers (zero heap allocs per callback!).
    accum_l: Vec<f32>,
    accum_r: Vec<f32>,
    finished: Vec<i64>,
}

impl MixerInner {
    fn new() -> Self {
        Self {
            music: None,
            voices: HashMap::new(),
            sound_gain: 1.0,
            music_gain: 1.0,
            speech_gain: 1.0,
            fade_clock: 0,
            fade_hz: 0,
            duck_scale: 1.0,
            ducked: false,
            restoring: false,
            completed: Vec::with_capacity(32),
            accum_l: vec![0.0_f32; 4096],
            accum_r: vec![0.0_f32; 4096],
            finished: Vec::with_capacity(32),
        }
    }

    fn mix_into(&mut self, out: &mut [i16]) {
        let frames = out.len() / 2;
        if self.accum_l.len() < frames {
            self.accum_l.resize(frames, 0.0);
            self.accum_r.resize(frames, 0.0);
        }
        let accum_l = &mut self.accum_l[..frames];
        let accum_r = &mut self.accum_r[..frames];
        accum_l.fill(0.0);
        accum_r.fill(0.0);

        if let Some((clip, cursor, track_gain)) = &mut self.music {
            if !clip.samples.is_empty() {
                let gain = *track_gain * self.music_gain * self.duck_scale;
                let step = f64::from(clip.sample_rate) / f64::from(MIX_SAMPLE_RATE);
                let n = clip.samples.len();
                for i in 0..frames {
                    let idx = (*cursor as usize) % n;
                    let next = (idx + 1) % n;
                    let frac = (*cursor - (*cursor).floor()) as f32;
                    let s0 = clip.samples[idx];
                    let s1 = clip.samples[next];
                    accum_l[i] += (f32::from(s0[0]) + (f32::from(s1[0]) - f32::from(s0[0])) * frac) * gain;
                    accum_r[i] += (f32::from(s0[1]) + (f32::from(s1[1]) - f32::from(s0[1])) * frac) * gain;
                    *cursor += step;
                    if *cursor >= n as f64 {
                        *cursor -= n as f64;
                    }
                }
            }
        }

        self.finished.clear();
        for (&key, (voice, pan)) in &mut self.voices {
            let mut fade_clock = self.fade_clock;
            if voice.clip.samples.is_empty() {
                self.finished.push(key);
                continue;
            }
            let n = voice.end_sample.min(voice.clip.samples.len());
            if n == 0 {
                self.finished.push(key);
                continue;
            }
            for i in 0..frames {
                if let Some(target) = voice.fade_target.filter(|_| voice.looping) {
                    fade_clock += self.fade_hz;
                    if fade_clock >= MIX_SAMPLE_RATE as u32 {
                        fade_clock -= MIX_SAMPLE_RATE as u32;
                        if voice.units != target {
                            voice.units += (target - voice.units).signum();
                            voice.recompute_gains(*pan, self.sound_gain, self.speech_gain);
                        }
                    }
                }
                let idx = voice.cursor as usize;
                if idx >= n {
                    if voice.looping {
                        voice.cursor %= n as f64;
                    } else {
                        self.finished.push(key);
                        break;
                    }
                }
                let idx = (voice.cursor as usize).min(n - 1);
                let next = if voice.looping { (idx + 1) % n } else { (idx + 1).min(n - 1) };
                let frac = (voice.cursor - voice.cursor.floor()) as f32;
                let s0 = voice.clip.samples[idx];
                let s1 = voice.clip.samples[next];
                accum_l[i] += (f32::from(s0[0]) + (f32::from(s1[0]) - f32::from(s0[0])) * frac)
                    * voice.left_gain
                    * if voice.is_speech { 1.0 } else { self.duck_scale };
                accum_r[i] += (f32::from(s0[1]) + (f32::from(s1[1]) - f32::from(s0[1])) * frac)
                    * voice.right_gain
                    * if voice.is_speech { 1.0 } else { self.duck_scale };
                voice.cursor += voice.step;
            }
        }
        self.fade_clock = ((u64::from(self.fade_clock) + frames as u64 * u64::from(self.fade_hz))
            % MIX_SAMPLE_RATE as u64) as u32;
        for key in self.finished.drain(..) {
            if let Some((voice, _)) = self.voices.remove(&key) {
                if let Some(done) = voice.completion {
                    self.completed.push(done);
                }
            }
        }

        for i in 0..frames {
            out[i * 2] = accum_l[i].clamp(-32768.0, 32767.0) as i16;
            out[i * 2 + 1] = accum_r[i].clamp(-32768.0, 32767.0) as i16;
        }
    }
}

pub const SPEECH_VOICE_KEY: i64 = 999_500;

pub struct AudioMixer {
    inner: Arc<Mutex<MixerInner>>,
    owns_sdl_audio: bool,
    pub available: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for AudioMixer {
    fn drop(&mut self) {
        // Always stop the SDL audio callback thread BEFORE `self.inner` drops,
        // preventing any use-after-free regardless of local variable drop order!
        if self.owns_sdl_audio {
            unsafe { crate::sdl::mc_sdl_close_audio() };
        }
    }
}

pub extern "C" fn sdl_audio_callback(userdata: *mut c_void, stream: *mut i16, frames: c_int) {
    if userdata.is_null() || stream.is_null() || frames <= 0 {
        return;
    }
    let inner = unsafe { &*(userdata as *const Mutex<MixerInner>) };
    let len = (frames as usize) * 2;
    let slice = unsafe { std::slice::from_raw_parts_mut(stream, len) };
    if let Ok(mut guard) = inner.try_lock() {
        guard.mix_into(slice);
    } else {
        slice.fill(0);
    }
}

impl AudioMixer {
    fn lock(&self) -> std::sync::MutexGuard<'_, MixerInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn new(sdl: &crate::sdl::SdlHost) -> Self {
        let inner = Arc::new(Mutex::new(MixerInner::new()));
        let ptr = Arc::as_ptr(&inner) as *mut c_void;
        let available = sdl.open_audio(sdl_audio_callback, ptr).inspect_err(|error| eprintln!("{error}")).is_ok();
        Self {
            inner,
            owns_sdl_audio: available,
            available,
        }
    }

    pub fn new_headless() -> Self {
        Self {
            inner: Arc::new(Mutex::new(MixerInner::new())),
            owns_sdl_audio: false,
            available: true,
        }
    }

    #[cfg(feature = "browser-frontend")]
    pub(crate) fn mix_browser(&self, samples: &mut [i16]) { self.lock().mix_into(samples); }

    /// Mixes `frames` stereo samples into a scratch buffer and returns the peak absolute amplitude.
    /// Used by `--smoke` to prove real audible PCM output (never silent!).
    pub fn mix_test_peak(&self, frames: usize) -> i32 {
        let mut buf = vec![0i16; frames * 2];
        self.lock().mix_into(&mut buf);
        buf.iter().map(|&s| i32::from(s).abs()).max().unwrap_or(0)
    }

    pub fn set_preferences(
        &self,
        sound_enabled: bool,
        sound_vol: u8,
        music_enabled: bool,
        music_vol: u8,
        _speech_enabled: bool,
    ) {
        let mut g = self.lock();
        g.sound_gain = if sound_enabled { f32::from(sound_vol) / 127.0 } else { 0.0 };
        g.music_gain = if music_enabled { f32::from(music_vol) / 127.0 } else { 0.0 };
        // The speech switch gates future cues. Turning the sound device off stops the CD channel.
        g.speech_gain = g.sound_gain;
        if !sound_enabled {
            g.voices.remove(&SPEECH_VOICE_KEY);
            g.ducked = false;
            g.restoring = false;
            g.duck_scale = 1.0;
        }
        let (sg, spg) = (g.sound_gain, g.speech_gain);
        for (voice, pan) in g.voices.values_mut() {
            voice.recompute_gains(*pan, sg, spg);
        }
    }

    pub fn play_music(&self, clip: Arc<PcmClip>, units: i32) {
        self.lock().music = Some((clip, 0.0, units.clamp(0, 127) as f32 / 127.0));
    }

    fn sync_campaign_music(&self, clip: &Arc<PcmClip>, gain: f32, restart: bool) {
        let mut g = self.lock();
        let gain = gain.clamp(0.0, 1.0);
        if !restart && let Some((playing, _, current_gain)) = &mut g.music
            && Arc::ptr_eq(playing, clip)
        {
            *current_gain = gain;
        } else {
            g.music = Some((clip.clone(), 0.0, gain));
        }
    }

    pub fn stop_music(&self) {
        self.lock().music = None;
    }

    #[cfg(test)]
    pub fn music_cursor_for_test(&self, clip: &Arc<PcmClip>) -> Option<f64> {
        let mixer = self.lock();
        let (playing, cursor, _) = mixer.music.as_ref()?;
        Arc::ptr_eq(playing, clip).then_some(*cursor)
    }

    pub fn is_voice_playing(&self, key: i64) -> bool {
        self.lock().voices.contains_key(&key)
    }

    pub fn play_voice(
        &self,
        key: i64,
        clip: Arc<PcmClip>,
        units: i32,
        pan: impl Into<Pan>,
        rate_scale: f64,
        looping: bool,
        is_speech: bool,
        completion: Option<(u16, u64)>,
    ) {
        let pan = pan.into();
        let mut g = self.lock();
        let end_sample = clip.samples.len();
        let step = (f64::from(clip.sample_rate) / f64::from(MIX_SAMPLE_RATE)) * rate_scale.clamp(0.25, 4.0);
        let mut voice = ActiveVoice {
            clip,
            cursor: 0.0,
            end_sample,
            step,
            left_gain: 0.0,
            right_gain: 0.0,
            units: units.clamp(0, 127),
            fade_target: None,
            looping,
            is_speech,
            completion,
        };
        voice.recompute_gains(pan, g.sound_gain, g.speech_gain);
        g.voices.insert(key, (voice, pan));
    }

    fn play_speech_segment(
        &self,
        clip: Arc<PcmClip>,
        start_ms: u32,
        length_ms: u32,
        duck: bool,
    ) -> Result<(), String> {
        // remc2 PlayCdTrackSegment seeks to an integer second, then plays for milliseconds.
        let rate = u64::from(clip.sample_rate);
        let start = u64::from(start_ms / 1000) * rate;
        let length = (u64::from(length_ms) * rate).div_ceil(1000);
        let end = start + length;
        if length == 0 || end > clip.samples.len() as u64 {
            return Err(format!("speech interval {start_ms}+{length_ms} ms exceeds track"));
        }
        let start_sample = start as usize;
        let end_sample = end as usize;
        let mut g = self.lock();
        let step = f64::from(clip.sample_rate) / f64::from(MIX_SAMPLE_RATE);
        let mut voice = ActiveVoice {
            clip,
            cursor: start_sample as f64,
            end_sample,
            step,
            left_gain: 0.0,
            right_gain: 0.0,
            units: 127,
            fade_target: None,
            looping: false,
            is_speech: true,
            completion: None,
        };
        voice.recompute_gains(Pan::Stereo(0.5), g.sound_gain, g.speech_gain);
        g.voices.insert(SPEECH_VOICE_KEY, (voice, Pan::Stereo(0.5)));
        if duck {
            g.ducked = true;
            g.restoring = false;
            g.duck_scale = 1.0 / 3.0;
        }
        Ok(())
    }

    pub fn stop_speech(&self) {
        let mut g = self.lock();
        g.voices.remove(&SPEECH_VOICE_KEY);
        g.ducked = false;
        g.restoring = false;
        g.duck_scale = 1.0;
    }

    pub fn is_speech_playing(&self) -> bool {
        self.lock().voices.contains_key(&SPEECH_VOICE_KEY)
    }

    #[cfg(test)]
    pub(crate) fn speech_uses_clip_for_test(&self, expected: &Arc<PcmClip>) -> bool {
        self.lock().voices.values().any(|(voice, _)| {
            voice.is_speech && Arc::ptr_eq(&voice.clip, expected)
        })
    }

    #[cfg(test)]
    pub(crate) fn speech_duck_scale_for_test(&self) -> f32 {
        self.lock().duck_scale
    }

    /// Faithfully mirrors `FadeUpSoundVolume_59B50` (120 Hz smooth restore after speech ends).
    pub fn tick_speech_ducking(&self, dt_ms: u32) {
        let mut g = self.lock();
        if g.ducked && !g.voices.contains_key(&SPEECH_VOICE_KEY) {
            g.ducked = false;
            g.restoring = true;
        }
        if g.restoring {
            let step = (dt_ms as f32 / 1000.0) * (120.0 / 127.0);
            g.duck_scale = (g.duck_scale + step).min(1.0);
            if g.duck_scale >= 1.0 {
                g.duck_scale = 1.0;
                g.restoring = false;
            }
        }
    }

    pub fn update_voice(&self, key: i64, units: i32, pan: f32, rate_scale: f64) {
        let mut g = self.lock();
        let (sg, spg) = (g.sound_gain, g.speech_gain);
        if let Some((voice, p)) = g.voices.get_mut(&key) {
            voice.units = units.clamp(0, 127);
            voice.step =
                (f64::from(voice.clip.sample_rate) / f64::from(MIX_SAMPLE_RATE)) * rate_scale.clamp(0.25, 4.0);
            *p = Pan::Stereo(pan);
            voice.recompute_gains(*p, sg, spg);
        }
    }

    pub fn set_voice_gain(&self, key: i64, units: i32) {
        let mut g = self.lock();
        let (sg, spg) = (g.sound_gain, g.speech_gain);
        if let Some((voice, pan)) = g.voices.get_mut(&key) {
            voice.units = units.clamp(0, 127);
            voice.recompute_gains(*pan, sg, spg);
        }
    }

    /// Update_Playing_Sample_Status starts one shared clock for the active sample bank.
    pub fn fade_gameplay_voice(&self, key: i64, target: i32, hz: u32) {
        let mut g = self.lock();
        if let Some((voice, _)) = g.voices.get_mut(&key) {
            if voice.fade_target.unwrap_or(voice.units) != target {
                voice.fade_target = Some(target);
                if g.fade_hz == 0 {
                    g.fade_hz = hz;
                    g.fade_clock = 0;
                }
            }
        }
    }

    pub fn stop_voice(&self, key: i64) {
        self.lock().voices.remove(&key);
    }

    pub fn stop_all_voices(&self) {
        let mut g = self.lock();
        g.voices.clear();
        g.completed.clear();
        g.fade_clock = 0;
        g.fade_hz = 0;
    }

    pub fn drain_completed(&self) -> Vec<(u16, u64)> {
        let mut g = self.lock();
        std::mem::take(&mut g.completed)
    }
}

#[cfg(test)]
mod tests;
