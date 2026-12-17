#![allow(dead_code)]
//! Shared RGBA/indexed framebuffer composition, bitmap font rendering, and debug font.

#[path = "hd_art.rs"]
pub(crate) mod hd_art;

pub struct FrameBuf {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct RgbaSprite {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct FontGlyph {
    pub index: usize,
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

#[derive(Clone, Debug)]
pub struct BitmapFont {
    pub width: usize,
    pub advance_x: usize,
    pub advance_y: usize,
    pub glyphs: Vec<FontGlyph>,
    pub rgba: Vec<u8>,
    pub plus_one: bool,
    pub proportional: bool,
}

/// Exact port of `Basic.cpp sub_7FCB0` (`SourceMenuText.WrapFramedText`).
pub fn wrap_framed_text(text: &str, advance: usize, width: usize, punctuation: bool) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut previous = 0usize;
    let mut line_boundary = 0usize;
    for index in 0..=bytes.len() {
        let end = index == bytes.len();
        if !end {
            let b = bytes[index];
            let is_delim = b == b' ' || (punctuation && (b == b',' || b == b'-' || b == b'.'));
            if !is_delim {
                continue;
            }
        }
        let seg_end = if end { index } else { index + 1 };
        if previous == 0 {
            current = text[..seg_end].to_string();
        } else {
            let segment = &text[previous + 1..seg_end];
            if advance * (index - line_boundary) > width.saturating_sub(3 * advance) {
                lines.push(std::mem::take(&mut current));
                current = segment.to_string();
                line_boundary = previous;
            } else {
                current.push_str(segment);
            }
        }
        previous = index;
    }
    lines.push(current);
    lines
}

#[inline]
pub fn pack_rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16) | (u32::from(a) << 24)
}

impl FrameBuf {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![0xFF00_0000; width * height],
        }
    }

    pub fn resize(&mut self, width: usize, height: usize) {
        if self.width != width || self.height != height {
            self.width = width;
            self.height = height;
            self.pixels.resize(width * height, 0xFF00_0000);
        }
    }

    /// Source VGA=1 draws the 640×400 virtual UI into a 320×200 target.
    /// The virtual image already uses the low sprite/font banks and geometry.
    pub fn finish_low_resolution(&mut self) {
        if self.width != 640 || self.height < 400 { return; }
        for y in 0..200 {
            for x in 0..320 {
                self.pixels[y * 320 + x] = self.pixels[(y * 2) * 640 + x * 2];
            }
        }
        self.width = 320;
        self.height = 200;
        self.pixels.truncate(320 * 200);
    }

    pub fn clear(&mut self, color: u32) {
        self.pixels.fill(color);
    }

    pub fn put(&mut self, x: i32, y: i32, color: u32) {
        if x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height {
            self.pixels[y as usize * self.width + x as usize] = color;
        }
    }

    pub fn blend(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8) {
        if a == 0 || x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let idx = y as usize * self.width + x as usize;
        if a == 255 {
            self.pixels[idx] = pack_rgba(r, g, b, 255);
            return;
        }
        let dst = self.pixels[idx];
        let dr = (dst & 0xFF) as u16;
        let dg = ((dst >> 8) & 0xFF) as u16;
        let db = ((dst >> 16) & 0xFF) as u16;
        let alpha = u16::from(a);
        let inv = 255 - alpha;
        let nr = ((u16::from(r) * alpha + dr * inv) / 255) as u8;
        let ng = ((u16::from(g) * alpha + dg * inv) / 255) as u8;
        let nb = ((u16::from(b) * alpha + db * inv) / 255) as u8;
        self.pixels[idx] = pack_rgba(nr, ng, nb, 255);
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, r: u8, g: u8, b: u8, a: u8) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.width as i32);
        let y1 = (y + h).min(self.height as i32);
        for py in y0..y1 {
            for px in x0..x1 {
                self.blend(px, py, r, g, b, a);
            }
        }
    }

    pub fn draw_rect_outline(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        for px in x..x + w {
            self.put(px, y, color);
            self.put(px, y + h - 1, color);
        }
        for py in y..y + h {
            self.put(x, py, color);
            self.put(x + w - 1, py, color);
        }
    }

    pub fn draw_line(&mut self, mut x0: i32, mut y0: i32, x1: i32, y1: i32, color: u32) {
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            self.put(x0, y0, color);
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }

    pub fn blit_indexed_rgb6(
        &mut self,
        indices: &[u8],
        palette_rgb6: &[u8],
        src_w: usize,
        src_h: usize,
        fade_in: u32,
        fade_out: u32,
    ) {
        let ch = |v: u8| -> u8 {
            let scaled = (i32::from(v) * fade_in as i32) / 32;
            let faded = scaled + (-scaled * fade_out as i32) / 16;
            (faded.clamp(0, 63) * 4) as u8
        };
        let mut lut = [0u32; 256];
        for i in 0..256 {
            let p = i * 3;
            lut[i] = pack_rgba(
                ch(palette_rgb6[p]),
                ch(palette_rgb6[p + 1]),
                ch(palette_rgb6[p + 2]),
                255,
            );
        }
        let w = src_w.min(self.width);
        let h = src_h.min(self.height);
        for y in 0..h {
            let src_row = &indices[y * src_w..y * src_w + w];
            let dst_row = &mut self.pixels[y * self.width..y * self.width + w];
            for (dst, &idx) in dst_row.iter_mut().zip(src_row.iter()) {
                *dst = lut[usize::from(idx)];
            }
        }
    }

    pub fn blit_indexed_rgb8(&mut self, indices: &[u8], palette_rgb8: &[u8], src_w: usize, src_h: usize) {
        let mut lut = [0u32; 256];
        for i in 0..256 {
            let p = i * 3;
            lut[i] = pack_rgba(palette_rgb8[p], palette_rgb8[p + 1], palette_rgb8[p + 2], 255);
        }
        let w = src_w.min(self.width);
        let h = src_h.min(self.height);
        for y in 0..h {
            let src_row = &indices[y * src_w..y * src_w + w];
            let dst_row = &mut self.pixels[y * self.width..y * self.width + w];
            for (dst, &idx) in dst_row.iter_mut().zip(src_row.iter()) {
                *dst = lut[usize::from(idx)];
            }
        }
    }

    /// Resolve each enhanced subpixel through the current palette before
    /// reducing to the original logical UI extent.
    pub fn blit_indexed_rgb6_2x(&mut self, indices: &[u8], palette: &[u8], w: usize, h: usize) {
        for y in 0..h.min(self.height) {
            for x in 0..w.min(self.width) {
                let mut rgb = [0u16; 3];
                for dy in 0..2 {
                    for dx in 0..2 {
                        let index = usize::from(indices[(2*y+dy)*2*w + 2*x+dx]) * 3;
                        for channel in 0..3 { rgb[channel] += u16::from(palette[index+channel].min(63)) * 4; }
                    }
                }
                self.pixels[y*self.width+x] = pack_rgba((rgb[0]/4) as u8, (rgb[1]/4) as u8, (rgb[2]/4) as u8, 255);
            }
        }
    }

    pub fn blit_rgba(&mut self, sprite: &RgbaSprite, dst_x: i32, dst_y: i32) {
        for sy in 0..sprite.height {
            let py = dst_y + sy as i32;
            if py < 0 || py as usize >= self.height {
                continue;
            }
            for sx in 0..sprite.width {
                let px = dst_x + sx as i32;
                if px < 0 || px as usize >= self.width {
                    continue;
                }
                let off = (sy * sprite.width + sx) * 4;
                let a = sprite.rgba[off + 3];
                if a != 0 {
                    self.blend(px, py, sprite.rgba[off], sprite.rgba[off + 1], sprite.rgba[off + 2], a);
                }
            }
        }
    }

    pub fn blit_masked_indexed(
        &mut self,
        indices: &[u8],
        mask: &[u8],
        palette_rgb6: &[u8],
        src_w: usize,
        src_h: usize,
        dst_x: i32,
        dst_y: i32,
    ) {
        for sy in 0..src_h {
            let py = dst_y + sy as i32;
            if py < 0 || py as usize >= self.height {
                continue;
            }
            for sx in 0..src_w {
                let px = dst_x + sx as i32;
                if px < 0 || px as usize >= self.width {
                    continue;
                }
                let idx = sy * src_w + sx;
                if mask[idx] == 0 {
                    continue;
                }
                let pal = usize::from(indices[idx]) * 3;
                self.put(
                    px,
                    py,
                    pack_rgba(
                        palette_rgb6[pal].saturating_mul(4),
                        palette_rgb6[pal + 1].saturating_mul(4),
                        palette_rgb6[pal + 2].saturating_mul(4),
                        255,
                    ),
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn blit_masked_indexed_2x(&mut self, indices: &[u8], mask: &[u8], hd: &[u8], hd_mask: &[u8],
        palette: &[u8], w: usize, h: usize, dst_x: i32, dst_y: i32) {
        for y in 0..h {
            for x in 0..w {
                let i = y*w+x;
                if mask[i] == 0 { continue; }
                let mut rgb = [0u16; 3];
                for dy in 0..2 {
                    for dx in 0..2 {
                        let p = (y*2+dy)*w*2+x*2+dx;
                        let index = usize::from(if hd_mask[p] != 0 { hd[p] } else { indices[i] })*3;
                        for channel in 0..3 { rgb[channel] += u16::from(palette[index+channel].saturating_mul(4)); }
                    }
                }
                self.put(dst_x+x as i32, dst_y+y as i32, pack_rgba((rgb[0]/4) as u8,(rgb[1]/4) as u8,(rgb[2]/4) as u8,255));
            }
        }
    }

    pub fn draw_bitmap_text(&mut self, font: &BitmapFont, text: &str, start_x: i32, start_y: i32) {
        self.draw_bitmap_text_tinted(font, text, start_x, start_y, None);
    }

    pub fn draw_bitmap_text_tinted(
        &mut self,
        font: &BitmapFont,
        text: &str,
        start_x: i32,
        start_y: i32,
        tint: Option<[u8; 3]>,
    ) {
        let mut x = start_x;
        let mut y = start_y;
        let space_w = font.glyphs.get(33).map(|g| g.width).unwrap_or(font.advance_x);
        for ch in text.chars() {
            if ch == '\r' {
                continue;
            }
            if ch == '\n' {
                x = start_x;
                y += font.advance_y as i32;
                continue;
            }
            if x >= self.width as i32 {
                break;
            }
            let code = ch as u32;
            let idx = if font.plus_one {
                (code + 1) as usize
            } else {
                code as usize
            };
            if let Some(glyph) = font.glyphs.get(idx) {
                if ch != ' ' && ch != '\t' && glyph.width > 0 && glyph.height > 0 {
                    for gy in 0..glyph.height {
                        let py = y + gy as i32;
                        for gx in 0..glyph.width {
                            let off = ((glyph.y + gy) * font.width + (glyph.x + gx)) * 4;
                            if off + 3 < font.rgba.len() {
                                let a = font.rgba[off + 3];
                                if a != 0 {
                                    let (r, g, b) = if let Some([tr, tg, tb]) = tint {
                                        (
                                            ((u16::from(font.rgba[off]) * u16::from(tr)) / 255) as u8,
                                            ((u16::from(font.rgba[off + 1]) * u16::from(tg)) / 255) as u8,
                                            ((u16::from(font.rgba[off + 2]) * u16::from(tb)) / 255) as u8,
                                        )
                                    } else {
                                        (font.rgba[off], font.rgba[off + 1], font.rgba[off + 2])
                                    };
                                    self.blend(x + gx as i32, py, r, g, b, a);
                                }
                            }
                        }
                    }
                }
                x += if font.proportional {
                    if ch == ' ' || ch == '\t' {
                        space_w as i32
                    } else {
                        glyph.width as i32
                    }
                } else {
                    font.advance_x as i32
                };
            } else {
                x += font.advance_x as i32;
            }
        }
    }

    /// Tiny crisp 5x7 ASCII debug/console font (used only for the ~ / ? / F10 dev console).
    pub fn draw_tiny_text(&mut self, text: &str, mut x: i32, y: i32, color: u32) {
        for b in text.bytes() {
            let bits = tiny_glyph(b);
            for row in 0..7 {
                let line = bits[row];
                for col in 0..5 {
                    if (line >> (4 - col)) & 1 != 0 {
                        self.put(x + col, y + row as i32, color);
                    }
                }
            }
            x += 6;
        }
    }
}

fn tiny_glyph(b: u8) -> [u8; 7] {
    match b.to_ascii_uppercase() {
        b'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        b'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        b'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        b'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        b'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        b'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        b'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        b'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        b'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        b'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        b'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        b'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        b'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        b'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        b'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        b'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        b'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        b'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        b'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        b'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        b'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        b'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        b'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        b'0' => [0b01110, 0b10011, 0b10101, 0b10101, 0b11001, 0b10001, 0b01110],
        b'1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        b'3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        b'4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        b'5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        b'6' => [0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        b'7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        b'8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        b'9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        b'.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00110, 0b00110],
        b',' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00110, 0b00100, 0b01000],
        b':' => [0b00000, 0b00110, 0b00110, 0b00000, 0b00110, 0b00110, 0b00000],
        b'-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        b'/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        b'>' => [0b10000, 0b01000, 0b00100, 0b00010, 0b00100, 0b01000, 0b10000],
        b'[' => [0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110],
        b']' => [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110],
        b'(' => [0b00100, 0b01000, 0b10000, 0b10000, 0b10000, 0b01000, 0b00100],
        b')' => [0b00100, 0b00010, 0b00001, 0b00001, 0b00001, 0b00010, 0b00100],
        b'?' => [0b01110, 0b10001, 0b00010, 0b00100, 0b00100, 0b00000, 0b00100],
        b'_' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
        b'=' => [0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000],
        b'+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        b'~' => [0b00000, 0b01001, 0b10110, 0b00000, 0b00000, 0b00000, 0b00000],
        b'!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100],
        _ => [0; 7],
    }
}
