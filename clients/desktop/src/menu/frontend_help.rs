//! Source title idle/hover help and map callout presentation.
use super::StartupHelpCallout;
use crate::gfx::{BitmapFont, FrameBuf, pack_rgba};

#[derive(Default)]
pub(super) struct TitleHelp {
    hovered: Option<u32>,
    last_hover: Option<u32>,
    idle_ms: u32,
    cycle_index: usize,
}

impl TitleHelp {
    pub(super) fn advance(
        &mut self,
        elapsed_ms: u32,
        hovered: Option<u32>,
        rows: &[StartupHelpCallout],
    ) {
        self.hovered = hovered;
        if let Some(key) = hovered {
            self.last_hover = Some(key);
            self.idle_ms = 0;
        } else {
            self.idle_ms = self.idle_ms.saturating_add(elapsed_ms);
            while self.idle_ms >= 2_000 {
                self.idle_ms -= 2_000;
                if self.last_hover.take().is_none() && !rows.is_empty() {
                    self.cycle_index = (self.cycle_index + 1) % rows.len();
                }
            }
        }
    }

    pub(super) fn selected<'a>(
        &self,
        rows: &'a [StartupHelpCallout],
    ) -> Option<&'a StartupHelpCallout> {
        if let Some(key) = self.hovered.or(self.last_hover) {
            rows.iter().find(|row| row.help_key == key)
        } else {
            rows.get(self.cycle_index % rows.len().max(1))
        }
    }
}

pub(super) fn render(row: &StartupHelpCallout, label: &str, font: &BitmapFont, fb: &mut FrameBuf) {
    fb.draw_line(
        row.line_x,
        row.line_y,
        row.line_end_x,
        row.line_end_y,
        pack_rgba(235, 198, 120, 255),
    );
    if !label.is_empty() {
        let w = (label.chars().count() * font.advance_x) as i32 + 8;
        fb.fill_rect(row.x - 2, row.y - 2, w, 12, 18, 14, 10, 200);
        fb.draw_rect_outline(row.x - 2, row.y - 2, w, 12, pack_rgba(180, 145, 78, 255));
        fb.draw_bitmap_text(font, label, row.x + 2, row.y + 1);
    }
}

#[cfg(test)]
#[path = "frontend_help_tests.rs"]
mod tests;
