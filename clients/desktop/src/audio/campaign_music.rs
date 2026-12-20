//! Play the qualified mission PCM from the native campaign music state.

use super::{AudioMixer, PcmClip};
use crate::sim::{MusicSnapshot, Runtime};
use std::sync::Arc;

pub struct CampaignMusicTrack {
    pub id: u8,
    pub clip: Arc<PcmClip>,
}

#[derive(Default)]
pub struct CampaignMusic {
    track: Option<CampaignMusicTrack>,
    playback: Option<(u64, u32, bool)>,
    timer: Option<(u64, u32, u8)>,
    timer_remainder: u32,
}

impl CampaignMusic {
    pub fn reset(&mut self, track: Option<CampaignMusicTrack>, mixer: &AudioMixer) {
        if let Some(track) = track {
            self.track = Some(track);
        }
        self.playback = None;
        self.timer = None;
        self.timer_remainder = 0;
        mixer.stop_music();
    }

    pub fn step(&mut self, rt: &Runtime, mixer: &AudioMixer) {
        let Some(mut row) = rt.music_state() else {
            self.sync_playback(None, false, false, mixer);
            return;
        };
        let timer = (row.generation, row.start_count, row.target_mode);
        if row.timer_active == 0 || self.timer != Some(timer) {
            self.timer_remainder = 0;
        }
        self.timer = Some(timer);
        if row.timer_active != 0 {
            self.timer_remainder += u32::from(row.timer_hz);
            let callbacks = self.timer_remainder / 30;
            self.timer_remainder %= 30;
            if callbacks > 0 {
                row = rt.advance_music(row, callbacks).unwrap_or(row);
            }
        }
        self.sync_playback(Some(row), rt.preferences_ref().music_enabled, false, mixer);
    }

    /// A frame with no flight turn can start or stop playback. Only a flight
    /// turn advances the native timer.
    pub fn sync(&mut self, rt: &Runtime, mixer: &AudioMixer, volume_preview: bool) {
        self.sync_playback(
            rt.music_state(),
            rt.preferences_ref().music_enabled,
            volume_preview,
            mixer,
        );
    }

    fn sync_playback(
        &mut self,
        row: Option<MusicSnapshot>,
        enabled: bool,
        volume_preview: bool,
        mixer: &AudioMixer,
    ) {
        if let Some((row, track)) = row.zip(self.track.as_ref())
            && enabled
            && row.loaded != 0
            && row.track == track.id
            && (row.playing != 0 || volume_preview)
        {
            let playback = (row.generation, row.start_count, row.playing == 0);
            // The source fades the danger layer. The owner XMIDI is rendered
            // as a single PCM track, with the same gain adaptation as Unity.
            let idle_gain = 0.55;
            let combat_gain = 0.80;
            let danger = f32::from(row.current_units) / 127.0;
            let volume = f32::from(row.volume) / 127.0;
            let gain = (idle_gain + (combat_gain - idle_gain) * danger) * volume;
            mixer.sync_campaign_music(&track.clip, gain, self.playback != Some(playback));
            self.playback = Some(playback);
        } else if self.playback.take().is_some() {
            mixer.stop_music();
        }
    }

    #[cfg(test)]
    pub fn clip(&self) -> Option<&Arc<PcmClip>> {
        self.track.as_ref().map(|track| &track.clip)
    }
}
