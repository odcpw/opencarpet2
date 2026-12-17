use super::*;

fn constant_pcm(frames: usize) -> Arc<PcmClip> {
    Arc::new(PcmClip {
        sample_rate: 44_100,
        samples: vec![[10_000, 10_000]; frames],
    })
}

#[test]
fn interrupted_speech_checks_segment_before_ducking_and_releases_old_voice() {
    let mixer = AudioMixer::new_headless();
    let root = crate::find_repo_root().unwrap();
    let mut bank = SpeechBank::open(&root.join("private/generated"));
    bank.play(&mixer, 1, 0, 500, true);
    assert!(mixer.is_speech_playing());
    assert_eq!(mixer.speech_duck_scale_for_test(), 1.0 / 3.0);
    mixer.set_preferences(true, 127, true, 127, false);
    assert!(mixer.mix_test_peak(16_384) > 0);
    bank.play(&mixer, 1, u32::MAX, 100, true);
    assert!(!mixer.is_speech_playing());
    assert_eq!(mixer.speech_duck_scale_for_test(), 1.0);
}

#[test]
fn ambient_fades_to_silence_and_returns_on_the_same_voice_while_a_finite_sample_ends() {
    let mixer = AudioMixer::new_headless();
    mixer.play_voice(
        1,
        constant_pcm(800),
        0,
        0.5,
        1.0,
        true,
        false,
        Some((1, 10)),
    );
    mixer.fade_gameplay_voice(1, 2, 60);
    let interval = MIX_SAMPLE_RATE as usize / 60;
    assert_eq!(mixer.mix_test_peak(interval - 1), 0);
    let first = mixer.mix_test_peak(1);
    let second = mixer.mix_test_peak(interval);
    assert!(first > 0 && second > first);
    mixer.fade_gameplay_voice(1, 0, 60);
    mixer.mix_test_peak(interval * 2);
    assert_eq!(mixer.mix_test_peak(interval), 0);
    assert!(mixer.is_voice_playing(1));
    mixer.fade_gameplay_voice(1, 2, 60);
    assert!(mixer.mix_test_peak(interval) > 0);
    mixer.play_voice(
        2,
        constant_pcm(800),
        100,
        0.5,
        1.0,
        false,
        false,
        Some((2, 11)),
    );
    mixer.fade_gameplay_voice(2, 0, 120);
    assert!(mixer.mix_test_peak(801) >= 7_000);
    assert_eq!(mixer.drain_completed(), vec![(2, 11)]);
}

#[test]
fn source_speech_pcm_obeys_muted_intermediate_and_restored_volume() {
    let root = crate::find_repo_root().unwrap();
    let mut bank = SpeechBank::open(&root.join("private/generated"));
    assert!(bank.is_available());
    let mixer = AudioMixer::new_headless();
    let peak_at = |bank: &mut SpeechBank, volume| {
        mixer.stop_speech();
        mixer.set_preferences(true, volume, false, 0, true);
        bank.play(&mixer, 1, 0, 500, false);
        assert!(mixer.is_speech_playing());
        mixer.mix_test_peak(16_384)
    };
    let full = peak_at(&mut bank, 127);
    let muted = peak_at(&mut bank, 0);
    let mid = peak_at(&mut bank, 64);
    let restored = peak_at(&mut bank, 127);
    assert!(full > 0);
    assert_eq!(muted, 0);
    assert!((mid - full * 64 / 127).abs() <= 2, "source speech peak {full} at 127 and {mid} at 64");
    assert_eq!(restored, full);
    eprintln!("source speech PCM peaks: mute={muted}, volume64={mid}, volume127={full}, restored={restored}");
}
