//! Neutral, ordinary-input smoke runner. Runtime implementation must be the
//! same one used by the SDL player; this does not construct a test world.
use crate::audio::AudioMixer;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SmokeReplay {
    pub schema: String,
    pub steps: Vec<SmokeStep>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SmokeStep {
    #[serde(default)]
    pub start_mission: Option<String>,
    pub command: Value,
    #[serde(default = "once")]
    pub repeat: u32,
    /// JSON pointers into the engine's neutral snapshot after this step.
    #[serde(default)]
    pub expect: Vec<SmokeExpectation>,
    /// Request the ordinary guarded completion transition after checks.
    #[serde(default)]
    pub accept_completion: bool,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SmokeExpectation {
    pub pointer: String,
    pub equals: Value,
}
fn once() -> u32 {
    1
}

pub trait LiveSmokeSession {
    fn start_mission(&mut self, level_id: &str) -> Result<(), String>;
    fn snapshot(&mut self) -> Result<Value, String>;
    fn step(&mut self, command: &Value) -> Result<(), String>;
    fn render(&mut self) -> Result<(), String>;
    fn accept_completion(&mut self) -> Result<bool, String>;
    fn service_audio(&mut self, mixer: &AudioMixer) -> Result<u32, String>;
}

pub fn read_replay(path: &Path) -> Result<SmokeReplay, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("read smoke replay {}: {e}", path.display()))?;
    if bytes.len() > 1024 * 1024 {
        return Err("smoke replay exceeds 1 MiB".into());
    }
    let replay: SmokeReplay =
        serde_json::from_slice(&bytes).map_err(|e| format!("parse smoke replay: {e}"))?;
    if replay.schema != "flying-carpet-smoke-input/v1" {
        return Err("unsupported smoke replay schema".into());
    }
    if replay.steps.is_empty() {
        return Err("smoke replay has no steps".into());
    }
    Ok(replay)
}

pub fn run(
    session: &mut impl LiveSmokeSession,
    mixer: &AudioMixer,
    supplied: Option<SmokeReplay>,
) -> Result<Value, String> {
    let scripted = supplied.is_some();
    let replay = supplied.unwrap_or_else(|| SmokeReplay {
        schema: "flying-carpet-smoke-input/v1".into(),
        steps: vec![SmokeStep {
            start_mission: None,
            command: json!({"longitudinal":"accelerate", "roll_axis":12}),
            repeat: 12,
            expect: vec![],
            accept_completion: false,
        }],
    });
    let before = session.snapshot()?;
    let mut turns = 0_u32;
    let mut checks = 0_u32;
    let mut frames = 0_u32;
    let mut transitions = 0_u32;
    let mut audio_events = 0_u32;
    let mut audio_peak = 0_i32;
    let mut after = before.clone();
    session.render()?;
    frames += 1;
    for step in replay.steps {
        if let Some(level_id) = &step.start_mission {
            session.start_mission(level_id)?;
            mixer.stop_all_voices();
        }
        if !step.command.is_object() || step.repeat == 0 {
            return Err("each smoke step needs a command object and a positive repeat".into());
        }
        turns = turns
            .checked_add(step.repeat)
            .filter(|&n| n <= 100_000)
            .ok_or("smoke replay exceeds 100000 turns")?;
        for _ in 0..step.repeat {
            session.step(&step.command)?;
            audio_events += session.service_audio(mixer)?;
            audio_peak = audio_peak.max(mixer.mix_test_peak(1_470));
        }
        session.render()?;
        frames += 1;
        after = session.snapshot()?;
        for expect in step.expect {
            let actual = after
                .pointer(&expect.pointer)
                .ok_or_else(|| format!("smoke snapshot lacks {}", expect.pointer))?;
            if actual != &expect.equals {
                return Err(format!(
                    "smoke assertion {}: expected {}, got {}",
                    expect.pointer, expect.equals, actual
                ));
            }
            checks += 1;
        }
        if step.accept_completion {
            if !session.accept_completion()? {
                return Err("the engine did not admit the requested completion transition".into());
            }
            transitions += 1;
        }
    }
    fn pose(snapshot: &Value) -> Option<&Value> {
        snapshot
            .pointer("/value/pose")
            .or_else(|| snapshot.pointer("/value/player_pose"))
    }
    let moved = pose(&before).zip(pose(&after)).map(|(a, b)| a != b);
    Ok(
        json!({"scripted":scripted,"turns":turns,"rendered_frames":frames,
        "assertions":checks,"accepted_transitions":transitions,"player_pose_changed":moved,
        "audio_events":audio_events,"audio_peak":audio_peak,
        "initial_tick":before.pointer("/identity/tick"),"final_tick":after.pointer("/identity/tick")}),
    )
}
