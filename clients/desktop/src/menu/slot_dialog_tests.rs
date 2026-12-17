use super::{SlotAction, SlotPicker};
use crate::sdl::Event;

#[test]
fn low_scroll_pointer_selects_the_visible_row_and_edits_its_name() {
    let root = crate::find_repo_root().unwrap();
    let scratch = crate::TemporaryProfile::new(&root, "sdl-low-slot").unwrap();
    let mut picker = SlotPicker::at(scratch.0.join("slots"));
    picker.open_with_low_resolution(SlotAction::Save, "paused", true);
    picker.scroll.as_mut().unwrap().height = 200;
    assert!(picker.handle(&Event::MouseDown {
        button: 1,
        x: 260,
        y: 72
    }));
    assert!(picker.handle(&Event::TextInput("LOW VGA".to_owned())));
    let scroll = picker.scroll.as_ref().unwrap();
    assert_eq!(scroll.selected, Some(0));
    assert_eq!(scroll.draft, "LOW VGA");
}
