use super::*;

#[test]
fn secret_announcement_uses_source_cd_units_statistics_width_and_distinct_reset_boundaries() {
    let mut input = level_three_input();
    input.objective_index = 4;
    input.secret_announcement_count = Some(0);
    let alert = service_objective_presentation(&mut 7, input);
    assert_eq!(alert.sound_id, Some(41));
    assert!(alert.palette_flash);
    let spoken = service_objective_presentation(&mut 8, input);
    assert_eq!(SPEECH_TRACKS[25].segments[0], (0, 375), "retain the original CD-frame table");
    assert_eq!(SPEECH_TRACKS[26].segments[0], (0, 375));
    assert_eq!(spoken.speech, Some(SpeechSegment { track: 26, segment: 0, start_ms: 0, length_ms: 4999 }));
    assert!(spoken.duck_audio && spoken.palette_flash);
    assert_eq!(spoken.sound_id, None, "special speech does not also emit ordinary objective61");
    input.secret_announcement_count = Some(1);
    assert_eq!(service_objective_presentation(&mut 8, input).speech,
        Some(SpeechSegment { track: 27, segment: 0, start_ms: 0, length_ms: 4999 }));
    input.speech_enabled = false;
    let silent = service_objective_presentation(&mut 7, input);
    assert_eq!((silent.sound_id, silent.textbox_ticks, silent.speech), (Some(41), Some(200), None));
    let mut state = SecretAnnouncementState { active: true, collected_count: 255 };
    state.collect_statistics(source_statistics_visits(0x0a, 11));
    assert_eq!(state.collected_count, 0, "CollectStats uses the source unsigned byte wrap");
    assert_eq!(state.text_record(), Some(284));
    state.collect_statistics(source_statistics_visits(0x1a, 32));
    assert_eq!(state.collected_count, 2, "literal secret-result source branch has two visits");
    assert_eq!(state.text_record(), Some(285));
    assert_eq!(state.after_level_init(), SecretAnnouncementState { active: true, collected_count: 0 });
    assert_eq!(source_statistics_visits(4, 24), 0);
    assert_eq!(source_statistics_visits(0x16, 32), 0,
        "retry rewrites mixed secret/completed flags to4 before the second branch");
    assert_eq!(source_statistics_visits(0x1e, 32), 0);
    assert_eq!(source_statistics_visits(0x18, 32), 0);
    let mut inactive = SecretAnnouncementState::default();
    inactive.collect_statistics(2);
    assert_eq!(inactive, SecretAnnouncementState::default());
    assert_eq!(inactive.text_record(), None);
}

#[test]
fn objective_expiry_context_uses_source_stage_mapping_and_keeps_pending_default() {
    for (stage, row) in [(0, 72), (1, 75), (2, 73), (3, 77), (5, 79), (7, 76), (8, 78), (9, 74), (-1, 80)] {
        assert_eq!(ObjectiveContextHelp::for_stage(false, Some(stage)), ObjectiveContextHelp::Select(row));
        assert_eq!(ObjectiveContextHelp::for_stage(true, Some(stage)), ObjectiveContextHelp::Select(80));
    }
    for stage in [None, Some(4), Some(6), Some(10)] {
        assert_eq!(ObjectiveContextHelp::for_stage(false, stage), ObjectiveContextHelp::KeepPending);
    }
    assert!(matches!(ObjectiveContextHelp::KeepPending.event(), crate::FlightEvent::ShowHelpHint { hint_index: 0, state: 8 }));
}

fn level_three_input() -> ObjectivePresentationInput {
    ObjectivePresentationInput {
        palette_mod: 3,
        objective_index: 0,
        level_ended: false,
        speech_enabled: true,
        show_foreign_text: false,
        source_level: 2,
        secret_announcement_count: None,
    }
}

#[test]
fn level_three_first_objective_waits_for_source_phases_and_exact_cd_segment() {
    let mut phase = 1;
    let mut input = level_three_input();
    input.palette_mod = 2;
    assert_eq!(
        service_objective_presentation(&mut phase, input),
        Default::default()
    );
    assert_eq!(phase, 1);
    input.palette_mod = 3;
    for expected_phase in 2..=7 {
        assert_eq!(
            service_objective_presentation(&mut phase, input),
            Default::default()
        );
        assert_eq!(phase, expected_phase);
    }
    let alert = service_objective_presentation(&mut phase, input);
    assert_eq!(phase, 8);
    assert_eq!(alert.sound_id, Some(41));
    assert!(alert.palette_flash);
    assert!(!alert.duck_audio);
    let spoken = service_objective_presentation(&mut phase, input);
    assert_eq!(phase, 9);
    assert_eq!(
        spoken.speech,
        Some(SpeechSegment {
            track: 3,
            segment: 1,
            start_ms: 12_999,
            length_ms: 8_999,
        })
    );
    assert!(spoken.duck_audio);
    assert_eq!(spoken.sound_id, None);
    assert_eq!(spoken.textbox_ticks, None);
}

#[test]
fn completion_foreign_text_and_speech_disabled_keep_source_branches() {
    let mut input = level_three_input();
    input.objective_index = 4;
    input.level_ended = true;
    input.show_foreign_text = true;
    let spoken = service_objective_presentation(&mut 8, input);
    assert_eq!(
        spoken.speech,
        Some(SpeechSegment {
            track: 3,
            segment: 9,
            start_ms: 46_999,
            length_ms: 4_999,
        })
    );
    assert_eq!(spoken.sound_id, Some(61));
    assert_eq!(spoken.textbox_ticks, Some(200));
    input.speech_enabled = false;
    let mut phase = 1;
    let text = service_objective_presentation(&mut phase, input);
    assert_eq!(phase, 0);
    assert_eq!(text.textbox_ticks, Some(200));
    assert_eq!(text.sound_id, Some(61));
    assert_eq!(text.speech, None);
    assert!(!text.duck_audio);
}

#[test]
fn level_four_uses_authored_briefing_two_objectives_and_completion_only() {
    for (segment, start_ms, length_ms) in [
        (0, 0, 6_999),
        (1, 7_999, 3_999),
        (2, 12_999, 5_999),
        (9, 19_999, 7_999),
    ] {
        assert_eq!(
            ordinary_speech_segment(3, segment),
            Some(SpeechSegment {
                track: 4,
                segment,
                start_ms,
                length_ms
            })
        );
    }
    for segment in 3..=8 {
        assert!(ordinary_speech_segment(3, segment).is_none());
    }
    let mut input = level_three_input();
    input.source_level = 3;
    input.objective_index = 1;
    assert_eq!(
        service_objective_presentation(&mut 8, input).speech,
        ordinary_speech_segment(3, 2)
    );
    input.level_ended = true;
    assert_eq!(
        service_objective_presentation(&mut 8, input).speech,
        ordinary_speech_segment(3, 9)
    );
}

#[test]
fn unsigned_source_tail_wraps_and_unbound_segments_do_not_substitute() {
    let input = level_three_input();
    let mut phase = 200;
    assert_eq!(
        service_objective_presentation(&mut phase, input),
        Default::default()
    );
    assert_eq!(phase, 201);
    phase = 255;
    assert_eq!(
        service_objective_presentation(&mut phase, input),
        Default::default()
    );
    assert_eq!(phase, 0);
    assert!(ordinary_speech_segment(2, 6).is_none());
    assert!(ordinary_speech_segment(2, 10).is_none());
    assert_eq!(ordinary_speech_segment(4, 1).unwrap().track, 5);
    assert!(ordinary_speech_segment(25, 1).is_none());
    assert_eq!(ordinary_speech_segment(0, 1).unwrap().track, 1);
    assert_eq!(ordinary_speech_segment(1, 1).unwrap().track, 2);
}

#[test]
#[ignore = "requires optional local retail CD table"]
fn all_cd_table_rows_match_the_pinned_source() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/remc2/remc2/engine/Type_DB080_CdTrack.h"),
    ).expect("optional retail CD table");
    let rows: Vec<Vec<u16>> = source
        .lines()
        .filter(|line| line.starts_with("{0x"))
        .map(|line| {
            line.split(|c: char| !c.is_ascii_hexdigit() && c != 'x')
                .filter_map(|word| word.strip_prefix("0x"))
                .map(|word| u16::from_str_radix(word, 16).unwrap())
                .collect()
        })
        .collect();
    assert_eq!(rows.len(), SPEECH_TRACKS.len());
    for (index, row) in rows.iter().enumerate() {
        assert_eq!(row.len(), 21);
        assert_eq!(row[0], u16::from(SPEECH_TRACKS[index].id));
        for segment in 0..10 {
            assert_eq!(
                SPEECH_TRACKS[index].segments[segment],
                (row[1 + segment * 2], row[2 + segment * 2])
            );
        }
    }
}

#[test]
fn secret_levels_use_source_aliases() {
    for source_level in 30..=34 {
        let mut input = level_three_input();
        input.source_level = source_level;
        input.objective_index = 3;
        assert_eq!(
            service_objective_presentation(&mut 8, input).speech,
            source_speech_segment(0, 4)
        );
        input.level_ended = true;
        assert_eq!(
            service_objective_presentation(&mut 8, input).speech,
            source_speech_segment(10, 9)
        );
    }
}
