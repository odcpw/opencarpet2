use super::*;
use serde_json::json;

#[test]
fn bound_glyph_pixels_are_used_and_missing_layout_falls_back() {
    let mut frame = FrameBuf::new(30, 10);
    let data = json!({"hud":{"font_glyphs":"A", "glyph_width":2, "glyph_height":1},
                      "font":{"width":2,"indices":[1,0],"palette_rgba8":[0,0,0,0,12,34,56,255]}});
    draw_text(&mut frame, &data, "A", 1, 1);
    assert_eq!(frame.pixels[31], pack_rgba(12, 34, 56, 255));
    assert_eq!(frame.pixels[32], 0xff00_0000);
    draw_text(&mut frame, &json!({}), "A", 5, 1);
    assert!(
        frame
            .pixels
            .iter()
            .any(|p| *p == pack_rgba(255, 255, 255, 255))
    );
}

#[test]
fn selected_spell_uses_bound_first_frame_and_absent_icon_is_noop() {
    let mut frame = FrameBuf::new(320, 200);
    let before = frame.pixels.clone();
    draw_spell_icon(&mut frame, &json!(null));
    assert_eq!(frame.pixels, before);
    draw_spell_icon(
        &mut frame,
        &json!({"spell":{"selected":true}, "image":{
            "width":1, "height":1, "indices":[1,0], "palette_rgba8":[0,0,0,0,12,34,56,255]
        }}),
    );
    assert_eq!(frame.pixels[4 * 320 + 292], pack_rgba(12, 34, 56, 255));
}
