use super::tests::{frame, media, skip};
use super::*;

#[test]
fn source_events_precede_deadline_palette_and_retained_subtitle_presentation() {
    let mut owner = media();
    skip(&mut owner);
    assert_eq!(owner.view.clip_id, "intro1");
    frame(&mut owner, 0, false);
    assert_eq!(owner.view.frame_index, -1);
    assert_eq!(owner.view.subtitle, None);
    assert_eq!(owner.view.subtitle_index, None);
    assert_eq!(owner.view.actions[0].op, 'S');
    frame(&mut owner, 83_999, false);
    assert_eq!(owner.view.frame_index, -1);
    frame(&mut owner, 1, false);
    assert_eq!(owner.view.frame_index, 0);
    assert_eq!(owner.view.subtitle.as_deref(), Some("owner localized line"));
    assert_eq!(owner.view.subtitle_index, Some(0));
    assert_eq!(owner.view.subtitle_viewport_offset, 0x26C0);
    assert!(owner.view.actions.is_empty());
    frame(&mut owner, 0, false);
    frame(&mut owner, 84_000, false);
    assert_eq!(owner.view.frame_index, 1);
    assert_eq!(owner.view.subtitle.as_deref(), Some("owner localized line"));
    assert_eq!(owner.view.subtitle_index, Some(0));
    owner.begin("intro2");
    assert_eq!(owner.view.subtitle_index, None);
}

#[test]
fn selected_language_changes_subtitle_policy_without_restarting_media() {
    let mut owner = media();
    let before = (owner.view.epoch, owner.clock, owner.view.clip_id.clone());
    owner.set_source_language(Some(2));
    assert_eq!(owner.catalog.as_ref().unwrap().language, Some(2));
    assert!(!owner.catalog.as_ref().unwrap().subtitles_enabled);
    owner.set_source_language(Some(5));
    assert!(owner.catalog.as_ref().unwrap().subtitles_enabled);
    owner.audio_available = false;
    owner.set_source_language(Some(2));
    assert!(owner.catalog.as_ref().unwrap().subtitles_enabled);
    owner.set_source_language(None);
    assert_eq!(owner.catalog.as_ref().unwrap().language, None);
    assert!(owner.catalog.as_ref().unwrap().subtitles_enabled);
    assert_eq!(
        (owner.view.epoch, owner.clock, owner.view.clip_id.clone()),
        before
    );
}
