//! Campaign bindings for remc2 objective CD speech.
//!
//! `PresentObjective_59820` owns the phase gate. The caller retains its existing
//! phase/textbox carriers and services this once per outer frame, including
//! paused frames. Playback, completion, interruption and volume restoration are
//! consumers of the returned actions, not an independent gameplay clock here.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SpeechSegment {
    pub track: u8,
    pub segment: u8,
    pub start_ms: u32,
    pub length_ms: u32,
}

/// Source D41A0 byte36E0B bit1 and the local player's byte3E4. The flag
/// survives inner LevelInitGame; sub_53160 resets the player byte. Only the
/// outer sub_48350 clears the flag. Neither is semantic secret progress.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct SecretAnnouncementState {
    pub active: bool,
    pub collected_count: u8,
}

impl SecretAnnouncementState {
    pub(crate) fn is_default(&self) -> bool { *self == Self::default() }

    pub(crate) fn text_record(self) -> Option<u16> {
        self.active.then_some(284 + u16::from(self.collected_count != 0))
    }

    /// Actual CollectLevelStats_5C530 visits, not unique secret completions.
    pub(crate) fn collect_statistics(&mut self, visits: u8) {
        if self.active { self.collected_count = self.collected_count.wrapping_add(visits); }
    }

    pub(crate) fn after_level_init(self) -> Self {
        Self { active: self.active, collected_count: 0 }
    }

    pub(crate) fn append_hash(self, hasher: &mut sha2::Sha256) {
        use sha2::Digest;
        if !self.is_default() {
            hasher.update(b"source-secret-announcement-v1");
            hasher.update([u8::from(self.active), self.collected_count]);
        }
    }
}

/// The two literal CollectLevelStats calls in source sub_46830. Bit4 retry
/// skips the first call; source-secret result bit0x10 and level>=24 can add
/// the second call. The caller commits this only at an accepted handoff.
pub(crate) const fn source_statistics_visits(result: u8, internal_level: u16) -> u8 {
    if result & 4 != 0 { return 0; } // source rewrites the result to4 first
    (result & 2 != 0) as u8
        + (result & 0x10 != 0 && internal_level >= 24 && result & 2 != 0) as u8
}

/// `sub_88BA0` writes the pending popup selector, then closes the current
/// popup with the eight-frame poll delay. Unmapped stage kinds deliberately
/// retain the presentation owner's pending selector; they do not repeat the
/// most recently displayed row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObjectiveContextHelp {
    KeepPending,
    Select(u16),
}

impl ObjectiveContextHelp {
    pub fn for_stage(level_ended: bool, stage: Option<i8>) -> Self {
        let row = match (level_ended, stage) {
            (true, _) | (_, Some(-1)) => 80,
            (_, Some(0)) => 72,
            (_, Some(1)) => 75,
            (_, Some(2)) => 73,
            (_, Some(3)) => 77,
            (_, Some(5)) => 79,
            (_, Some(7)) => 76,
            (_, Some(8)) => 78,
            (_, Some(9)) => 74,
            _ => return Self::KeepPending,
        };
        Self::Select(row)
    }

    pub(crate) fn event(self) -> crate::FlightEvent {
        crate::FlightEvent::ShowHelpHint {
            hint_index: match self {
                Self::KeepPending => 0,
                Self::Select(row) => row,
            },
            // State 8 is a context request, distinct from row promotion (6).
            state: 8,
        }
    }
}

struct SpeechTrack {
    id: u8,
    segments: [(u16, u16); 10],
}

const SPEECH_TRACKS: [SpeechTrack; 28] = include!(concat!(env!("OUT_DIR"), "/mc2_speech_tracks.rs"));

/// Preserve the floating literal and truncation in
/// `PlayCDTrackSegmentNumber_86EB0`, including its one-millisecond shortfall.
fn source_cd_milliseconds(frames: u16) -> u32 {
    (f64::from(frames) * 13.333_333_333_33) as u32
}

#[must_use]
pub fn ordinary_speech_segment(source_level: u8, segment: u8) -> Option<SpeechSegment> {
    if source_level >= 25 {
        return None;
    }
    source_speech_segment(source_level, segment)
}

fn source_speech_segment(source_level: u8, segment: u8) -> Option<SpeechSegment> {
    let track = SPEECH_TRACKS.get(usize::from(source_level))?;
    let &(start, length) = track.segments.get(usize::from(segment))?;
    (track.id != 0 && length != 0).then(|| SpeechSegment {
        track: track.id,
        segment,
        start_ms: source_cd_milliseconds(start),
        length_ms: source_cd_milliseconds(length),
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ObjectivePresentationInput {
    pub palette_mod: u8,
    /// Source `ObjectiveText_1`, a stage ordinal rather than a language ID.
    pub objective_index: u8,
    pub level_ended: bool,
    pub speech_enabled: bool,
    /// Source `autoShowObjectivesForForeignLanguages && SelectedLangIndex != 2`.
    pub show_foreign_text: bool,
    pub source_level: u8,
    /// Some is the source special announcement flag, carrying byte3E4.
    pub secret_announcement_count: Option<u8>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ObjectivePresentationActions {
    pub sound_id: Option<u16>,
    pub palette_flash: bool,
    pub textbox_ticks: Option<u8>,
    pub speech: Option<SpeechSegment>,
    /// `FadeDownSoundVolume_59A50`: divide current sound/music units by three;
    /// a new segment replaces the old CD playback. Completion starts the
    /// source 120 Hz, one-volume-unit-at-a-time restoration.
    pub duck_audio: bool,
}

/// Ordinary single-player branch of `PresentObjective_59820`. The caller
/// decrements an existing textbox before this service and clears pending
/// objective presentation for multiplayer before selecting this branch.
#[must_use]
pub fn service_objective_presentation(
    phase: &mut u8,
    input: ObjectivePresentationInput,
) -> ObjectivePresentationActions {
    let mut actions = ObjectivePresentationActions::default();
    if *phase == 0 || input.palette_mod < 3 {
        return actions;
    }
    if !input.speech_enabled {
        *phase = 0;
        actions.textbox_ticks = Some(200);
        actions.sound_id = if input.secret_announcement_count.is_some() { Some(41) }
            else { (input.objective_index != 0).then_some(61) };
        return actions;
    }
    match *phase {
        7 => {
            *phase = 8;
            actions.palette_flash = true;
            actions.sound_id = Some(41);
        }
        8 => {
            *phase = 9;
            actions.palette_flash = true;
            actions.sound_id = if input.secret_announcement_count.is_some() { None }
                else { (input.objective_index != 0).then_some(61) };
            let segment = if input.level_ended {
                9
            } else {
                input.objective_index.wrapping_add(1)
            };
            actions.speech = if let Some(count) = input.secret_announcement_count {
                // Deliberate owner-media-supported adaptation: 86F20 omits
                // 86EB0's CD-frame conversion, so SDL cuts these 375-frame
                // announcements after375ms. Actual TRACK26/27 speech lasts
                // over4s. Use the same source conversion as ordinary speech
                // (375 frames ->4999ms), retaining its literal/truncation.
                source_speech_segment(25 + u8::from(count != 0), 0)
            } else if (30..=34).contains(&input.source_level) {
                if input.level_ended {
                    source_speech_segment(10, 9)
                } else {
                    source_speech_segment(0, 4)
                }
            } else {
                ordinary_speech_segment(input.source_level, segment)
            };
            actions.duck_audio = true;
            if input.show_foreign_text {
                actions.textbox_ticks = Some(200);
            }
        }
        // The pinned C++ declares v3 unsigned char, then compares it with -56.
        // Integer promotion makes that comparison true even at 200: preserve
        // the compiled source's increment/wrap, not a signed-byte inference.
        _ => *phase = phase.wrapping_add(1),
    }
    actions
}

#[cfg(test)]
mod tests;
