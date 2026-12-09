//! Tiny software renderer: palette-indexed atlas -> small ARGB canvas -> scaled buffer.

use crate::atlas::{ATLAS, ATLAS_W, PALETTE};

/// A sprite rectangle in the atlas. (ax, ay) is an anchor (top of head for goose frames).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spr {
    pub x: u16,
    pub y: u16,
    pub w: u8,
    pub h: u8,
    pub ax: i8,
    pub ay: i8,
}

/// Logical-resolution canvas (one u32 0xAARRGGBB per pixel, alpha is 0 or 255).
pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Self {
        Canvas { w, h, px: vec![0; (w * h) as usize] }
    }

    pub fn clear(&mut self) {
        self.px.iter_mut().for_each(|p| *p = 0);
    }

    pub fn set(&mut self, x: i32, y: i32, c: u32) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.px[(y * self.w + x) as usize] = c;
        }
    }

    #[allow(dead_code)]
    pub fn get(&self, x: i32, y: i32) -> u32 {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.px[(y * self.w + x) as usize]
        } else {
            0
        }
    }

    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.set(xx, yy, c);
            }
        }
    }

    /// Draw a sprite. `flip` mirrors horizontally.
    pub fn blit(&mut self, s: Spr, x: i32, y: i32, flip: bool) {
        self.blit_pal(s, x, y, flip, &PALETTE);
    }

    /// Draw a sprite with a recoloured palette.
    pub fn blit_pal(&mut self, s: Spr, x: i32, y: i32, flip: bool, pal: &[u32]) {
        for sy in 0..s.h as i32 {
            let row = (s.y as usize + sy as usize) * ATLAS_W + s.x as usize;
            for sx in 0..s.w as i32 {
                let idx = ATLAS[row + sx as usize] as usize;
                if idx == 0 {
                    continue;
                }
                let dx = if flip { s.w as i32 - 1 - sx } else { sx };
                self.set(x + dx, y + sy, pal[idx]);
            }
        }
    }

    /// Draw a sprite with every opaque pixel replaced by `c` (used for tinted text).
    pub fn blit_tint(&mut self, s: Spr, x: i32, y: i32, c: u32) {
        for sy in 0..s.h as i32 {
            let row = (s.y as usize + sy as usize) * ATLAS_W + s.x as usize;
            for sx in 0..s.w as i32 {
                if ATLAS[row + sx as usize] != 0 {
                    self.set(x + sx, y + sy, c);
                }
            }
        }
    }

    /// Draw text using the glyph sprites (digits, ':', 'x', '+'). Returns width.
    pub fn text(&mut self, s: &str, x: i32, y: i32, c: u32) -> i32 {
        let mut cx = x;
        for ch in s.chars() {
            if let Some(g) = glyph(ch) {
                self.blit_tint(g, cx, y, c);
                cx += g.w as i32 + 1;
            } else {
                cx += 2;
            }
        }
        cx - x - 1
    }

    /// Nearest-neighbour upscale into a premultiplied BGRA buffer (Windows DIB layout).
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub fn scale_into(&self, scale: i32, out: &mut [u32]) {
        let ow = (self.w * scale) as usize;
        for y in 0..self.h {
            let src = &self.px[(y * self.w) as usize..((y + 1) * self.w) as usize];
            let base = (y * scale) as usize * ow;
            {
                let line = &mut out[base..base + ow];
                for (x, &p) in src.iter().enumerate() {
                    // alpha is 0 or 255 so colour is already premultiplied
                    let v = if p >> 24 == 0 { 0 } else { p };
                    line[x * scale as usize..(x + 1) * scale as usize].iter_mut().for_each(|o| *o = v);
                }
            }
            for k in 1..scale as usize {
                out.copy_within(base..base + ow, base + k * ow);
            }
        }
    }
}

pub fn text_width(s: &str) -> i32 {
    s.chars().map(|c| glyph(c).map(|g| g.w as i32 + 1).unwrap_or(2)).sum::<i32>() - 1
}

fn glyph(ch: char) -> Option<Spr> {
    use crate::atlas::*;
    Some(match ch {
        '0' => GLYPH_D0,
        '1' => GLYPH_D1,
        '2' => GLYPH_D2,
        '3' => GLYPH_D3,
        '4' => GLYPH_D4,
        '5' => GLYPH_D5,
        '6' => GLYPH_D6,
        '7' => GLYPH_D7,
        '8' => GLYPH_D8,
        '9' => GLYPH_D9,
        ':' => GLYPH_COLON,
        'x' => GLYPH_TIMES,
        '+' => GLYPH_PLUS,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas;

    #[test]
    fn atlas_size_matches() {
        assert_eq!(atlas::ATLAS.len(), atlas::ATLAS_W * atlas::ATLAS_H);
    }

    #[test]
    fn all_atlas_indices_are_in_palette() {
        assert!(atlas::ATLAS.iter().all(|&i| (i as usize) < atlas::PALETTE.len()));
    }

    #[test]
    fn blit_and_flip_mirror_each_other() {
        let s = atlas::IDLE_0;
        let mut a = Canvas::new(s.w as i32, s.h as i32);
        let mut b = Canvas::new(s.w as i32, s.h as i32);
        a.blit(s, 0, 0, false);
        b.blit(s, 0, 0, true);
        for y in 0..a.h {
            for x in 0..a.w {
                assert_eq!(a.get(x, y), b.get(a.w - 1 - x, y));
            }
        }
        assert!(a.px.iter().any(|&p| p != 0));
    }

    #[test]
    fn scale_into_replicates_pixels() {
        let mut c = Canvas::new(2, 1);
        c.set(0, 0, 0xFF112233);
        let mut out = vec![0u32; 2 * 3 * 3];
        c.scale_into(3, &mut out);
        assert_eq!(&out[0..6], &[0xFF112233, 0xFF112233, 0xFF112233, 0, 0, 0]);
        assert_eq!(&out[12..18], &[0xFF112233, 0xFF112233, 0xFF112233, 0, 0, 0]);
    }

    #[test]
    fn text_renders_digits() {
        let mut c = Canvas::new(30, 6);
        let w = c.text("25:00", 0, 0, 0xFF000000);
        assert_eq!(w, text_width("25:00"));
        assert!(c.px.iter().any(|&p| p != 0));
    }

    #[test]
    fn clipping_is_safe() {
        let mut c = Canvas::new(4, 4);
        c.blit(atlas::IDLE_0, -20, -20, false);
        c.blit(atlas::IDLE_0, 3, 3, true);
        c.fill(-5, -5, 100, 100, 1);
    }
}
