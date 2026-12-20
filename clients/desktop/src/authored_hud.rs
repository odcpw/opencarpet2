//! Presentation of engine-published HUD labels, vitals, and bound font art.
use crate::gfx::{FrameBuf, pack_rgba};
use serde_json::Value;

pub fn draw(frame: &mut FrameBuf, observation: &Value, snapshot: &Value, objectives: &Value) {
    draw_spell_icon(frame, &observation["spell_icon"]);
    let hud = &observation["hud"];
    let life = observation.pointer("/vitals/life").and_then(Value::as_i64);
    let max_life = observation
        .pointer("/vitals/max_life")
        .and_then(Value::as_i64);
    let mana = observation
        .pointer("/vitals/mana")
        .and_then(Value::as_i64)
        .or_else(|| snapshot.pointer("/value/mana").and_then(Value::as_i64))
        .unwrap_or(0);
    let mana_label = hud
        .get("mana_label")
        .and_then(Value::as_str)
        .filter(|label| !label.is_empty())
        .unwrap_or("MANA");
    let health_label = hud
        .get("health_label")
        .and_then(Value::as_str)
        .filter(|label| !label.is_empty())
        .unwrap_or("LIFE");
    let vitals = match (life, max_life) {
        (Some(life), Some(max)) => format!("{health_label} {life}/{max}   {mana_label} {mana}"),
        _ => format!("{mana_label} {mana}"),
    };
    let id = objectives
        .pointer("/value/progress/current_objective")
        .and_then(Value::as_str);
    let objective = observation
        .get("objective_text")
        .and_then(Value::as_str)
        .or_else(|| {
            id.and_then(|id| {
                hud.get("objective_text")
                    .and_then(|v| v.get(id))
                    .and_then(Value::as_str)
            })
        })
        .or(id)
        .unwrap_or("Objective complete");
    frame.fill_rect(0, 178, 320, 22, 0, 0, 0, 190);
    draw_text(frame, observation, &vitals, 5, 181);
    draw_text(frame, observation, objective, 5, 190);
}

/// Paint the first frame of an acquired semantic icon without interpreting
/// any MC2 sprite-bank selectors. An absent binding leaves the HUD unchanged.
fn draw_spell_icon(frame: &mut FrameBuf, icon: &Value) {
    if icon.pointer("/spell/selected").and_then(Value::as_bool) != Some(true) {
        return;
    }
    let image = &icon["image"];
    let (Some(width), Some(height), Some(indices), Some(palette)) = (
        image.get("width").and_then(Value::as_u64),
        image.get("height").and_then(Value::as_u64),
        image.get("indices").and_then(Value::as_array),
        image.get("palette_rgba8").and_then(Value::as_array),
    ) else {
        return;
    };
    if width == 0
        || height == 0
        || width > 4096
        || height > 4096
        || width * height > indices.len() as u64
    {
        return;
    }
    let (width, height) = (width as usize, height as usize);
    let extent = width.max(height);
    let draw_width = (width * 24 / extent).max(1);
    let draw_height = (height * 24 / extent).max(1);
    let x = frame.width as i32 - draw_width as i32 - 4;
    frame.fill_rect(
        x - 2,
        2,
        draw_width as i32 + 4,
        draw_height as i32 + 4,
        0,
        0,
        0,
        190,
    );
    for dy in 0..draw_height {
        for dx in 0..draw_width {
            let index = (dy * height / draw_height) * width + dx * width / draw_width;
            let Some(color) = indices[index]
                .as_u64()
                .and_then(|i| usize::try_from(i).ok())
                .and_then(|i| i.checked_mul(4))
            else {
                continue;
            };
            let Some(rgba) = palette.get(color..color.saturating_add(4)) else {
                continue;
            };
            let (Some(r), Some(g), Some(b), Some(a)) = (
                rgba[0].as_u64(),
                rgba[1].as_u64(),
                rgba[2].as_u64(),
                rgba[3].as_u64(),
            ) else {
                continue;
            };
            if r <= 255 && g <= 255 && b <= 255 && a <= 255 && a != 0 {
                frame.blend(
                    x + dx as i32,
                    4 + dy as i32,
                    r as u8,
                    g as u8,
                    b as u8,
                    a as u8,
                );
            }
        }
    }
}

fn draw_text(frame: &mut FrameBuf, observation: &Value, text: &str, mut x: i32, y: i32) {
    let hud = &observation["hud"];
    let font = &observation["font"];
    let layout = hud
        .get("font_glyphs")
        .and_then(Value::as_str)
        .zip(hud.get("glyph_width").and_then(Value::as_u64))
        .zip(hud.get("glyph_height").and_then(Value::as_u64));
    let Some(((glyphs, width), height)) = layout else {
        frame.draw_tiny_text(text, x, y, pack_rgba(255, 255, 255, 255));
        return;
    };
    let (Some(stride), Some(indices), Some(palette)) = (
        font.get("width").and_then(Value::as_u64),
        font.get("indices").and_then(Value::as_array),
        font.get("palette_rgba8").and_then(Value::as_array),
    ) else {
        frame.draw_tiny_text(text, x, y, pack_rgba(255, 255, 255, 255));
        return;
    };
    for ch in text.chars().flat_map(char::to_uppercase) {
        if let Some(glyph) = glyphs.chars().position(|v| v == ch) {
            for row in 0..height as usize {
                for col in 0..width as usize {
                    let index = row * stride as usize + glyph * width as usize + col;
                    let Some(color) = indices
                        .get(index)
                        .and_then(Value::as_u64)
                        .map(|v| v as usize * 4)
                    else {
                        continue;
                    };
                    let component = |offset| {
                        palette
                            .get(color + offset)
                            .and_then(Value::as_u64)
                            .unwrap_or(0) as u8
                    };
                    let (r, g, b, a) = (component(0), component(1), component(2), component(3));
                    if a != 0 {
                        frame.blend(x + col as i32, y + row as i32, r, g, b, a);
                    }
                }
            }
            x += width as i32;
        } else {
            frame.draw_tiny_text(&ch.to_string(), x, y, pack_rgba(255, 255, 255, 255));
            x += 6;
        }
        if x >= frame.width as i32 {
            break;
        }
    }
}

#[cfg(test)]
#[path = "authored_hud_tests.rs"]
mod tests;
