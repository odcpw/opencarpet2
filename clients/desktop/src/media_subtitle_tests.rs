use super::{SubGlyph, draw_subtitle};
use std::collections::HashMap;

#[test]
fn source_byte_glyphs_center_as_characters_in_subtitles() {
    let glyph = || SubGlyph {
        width: 2,
        height: 1,
        mask: vec![1, 1],
    };
    let glyphs = HashMap::from([(65, glyph()), (233, glyph())]);
    let mut image = vec![0; 40 * 40];
    draw_subtitle(&glyphs, &mut image, 40, 40, "Aé", 9);
    assert_eq!(&image[10 * 40 + 14..10 * 40 + 20], &[0, 9, 9, 9, 9, 0]);
}
