//! Authored one-shot sound from a guarded semantic event and its bound WAV.
//! Draft against the additive ABI; pending end-to-end authored runtime proof.
use crate::audio::{AudioMixer, PcmClip};
use serde_json::Value;
use std::sync::Arc;

unsafe extern "C" {
    fn mc_game_runtime_authored_audio_copy_v1(
        handle: u64,
        runtime_generation: u64,
        session_generation: u64,
        expected_tick: u64,
        event_sequence: u64,
        buffer: *mut u8,
        capacity: u32,
        out_written: *mut u32,
    ) -> i32;
}

#[derive(Default)]
pub struct AuthoredAudio {
    next_voice: i64,
}

impl AuthoredAudio {
    /// `observation` is the neutral session audio response for this event.
    /// Unsupported loop/voice actions fail explicitly until their owner exists.
    pub fn play_event(
        &mut self,
        mixer: &AudioMixer,
        handle: u64,
        runtime_generation: u64,
        session_generation: u64,
        tick: u64,
        event_sequence: u64,
        observation: &Value,
    ) -> Result<(), String> {
        let command = observation
            .get("value")
            .ok_or("authored audio observation lacks value")?;
        let action = command
            .get("action")
            .and_then(Value::as_str)
            .ok_or("authored audio lacks action")?;
        if action != "start" && action != "restart" {
            return Err(format!("unsupported authored audio action {action}"));
        }
        if command
            .get("loop_count")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            != 0
        {
            return Err("authored loop lifetime is not yet supported".into());
        }
        let sequence = command
            .get("event_sequence")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<u64>().ok())
            .ok_or("invalid audio event sequence")?;
        if sequence != event_sequence {
            return Err("authored audio event identity mismatch".into());
        }
        let mut needed = 0_u32;
        // SAFETY: querying size uses a null buffer and a valid output pointer.
        let rc = unsafe {
            mc_game_runtime_authored_audio_copy_v1(
                handle,
                runtime_generation,
                session_generation,
                tick,
                sequence,
                std::ptr::null_mut(),
                0,
                &mut needed,
            )
        };
        if rc != 11 || needed == 0 || needed > 16 * 1024 * 1024 {
            return Err(format!(
                "authored audio size query failed: status {rc}, bytes {needed}"
            ));
        }
        let mut bytes = vec![0_u8; needed as usize];
        let mut written = 0_u32;
        // SAFETY: `bytes` is writable for its complete declared capacity.
        let rc = unsafe {
            mc_game_runtime_authored_audio_copy_v1(
                handle,
                runtime_generation,
                session_generation,
                tick,
                sequence,
                bytes.as_mut_ptr(),
                needed,
                &mut written,
            )
        };
        if rc != 0 || written != needed {
            return Err(format!(
                "authored audio copy failed: status {rc}, bytes {written}/{needed}"
            ));
        }
        let clip = Arc::new(PcmClip::from_wav_bytes(&bytes)?);
        let volume = command
            .get("volume_q15")
            .and_then(Value::as_u64)
            .ok_or("audio volume missing")?
            .min(32767);
        let pan = command
            .get("pan_q16")
            .and_then(Value::as_u64)
            .ok_or("audio pan missing")?
            .min(65535);
        let rate = command
            .get("playback_rate_hz")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let rate_scale = if rate == 0 {
            1.0
        } else {
            rate as f64 / f64::from(clip.sample_rate)
        };
        let voice = self.next_voice;
        self.next_voice = self
            .next_voice
            .checked_sub(1)
            .ok_or("authored voice key exhausted")?;
        mixer.play_voice(
            voice,
            clip,
            ((volume * 127 + 16383) / 32767) as i32,
            pan as f32 / 65535.0,
            rate_scale,
            false,
            false,
            None,
        );
        Ok(())
    }
}
