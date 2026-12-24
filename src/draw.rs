//! Software canvas, NT-style bevels, smooth lines and text.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use std::collections::HashMap;

/// Ruztpi palette (DESIGN.md in oldraspi-desktop).
pub const FACE: u32 = 0xced7c5;
pub const LIGHT: u32 = 0xffffff;
pub const SHADOW: u32 = 0x73866b;
pub const DARK: u32 = 0x000000;
pub const HILITE: u32 = 0x296931;
pub const BERRY: u32 = 0xb8143c;
pub const BERRY_DARK: u32 = 0x5a1030;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Rect { x, y, w, h }
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

#[derive(Clone)]
pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Self {
        Canvas {
            w,
            h,
            px: vec![FACE; (w * h) as usize],
        }
    }

    pub fn set(&mut self, x: i32, y: i32, c: u32) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.px[(y * self.w + x) as usize] = c;
        }
    }

    pub fn fill(&mut self, r: Rect, c: u32) {
        let (x0, x1) = (r.x.clamp(0, self.w), (r.x + r.w).clamp(0, self.w));
        for y in r.y.max(0)..(r.y + r.h).min(self.h) {
            let row = (y * self.w) as usize;
            if x0 < x1 {
                self.px[row + x0 as usize..row + x1 as usize].fill(c);
            }
        }
    }

    fn edge(&mut self, r: Rect, top_left: u32, bottom_right: u32) {
        self.fill(Rect::new(r.x, r.y, r.w - 1, 1), top_left);
        self.fill(Rect::new(r.x, r.y, 1, r.h - 1), top_left);
        self.fill(Rect::new(r.x, r.y + r.h - 1, r.w, 1), bottom_right);
        self.fill(Rect::new(r.x + r.w - 1, r.y, 1, r.h), bottom_right);
    }

    fn inner(r: Rect) -> Rect {
        Rect::new(r.x + 1, r.y + 1, r.w - 2, r.h - 2)
    }

    /// Raised button border.
    pub fn raised(&mut self, r: Rect) {
        self.edge(r, LIGHT, DARK);
        self.edge(Self::inner(r), FACE, SHADOW);
    }

    /// Pressed button border.
    pub fn pressed(&mut self, r: Rect) {
        self.edge(r, DARK, LIGHT);
        self.edge(Self::inner(r), SHADOW, FACE);
    }

    /// Sunken field of lists, inputs and the calendar.
    pub fn field(&mut self, r: Rect, inside: u32) {
        self.fill(r, inside);
        self.edge(r, SHADOW, LIGHT);
        self.edge(Self::inner(r), DARK, FACE);
    }

    pub fn frame(&mut self, r: Rect, c: u32) {
        self.edge(r, c, c);
    }

    /// Dotted rectangle that marks the keyboard focus.
    pub fn focus(&mut self, r: Rect, c: u32) {
        for x in r.x..r.x + r.w {
            for y in [r.y, r.y + r.h - 1] {
                if (x + y) & 1 == 0 {
                    self.set(x, y, c);
                }
            }
        }
        for y in r.y..r.y + r.h {
            for x in [r.x, r.x + r.w - 1] {
                if (x + y) & 1 == 0 {
                    self.set(x, y, c);
                }
            }
        }
    }

    fn blend(&mut self, x: i32, y: i32, c: u32, a: u32) {
        if a == 0 || x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let d = &mut self.px[(y * self.w + x) as usize];
        let mix = |s: u32| {
            let (f, b) = (c >> s & 255, *d >> s & 255);
            ((f * a + b * (255 - a) + 127) / 255) << s
        };
        *d = mix(16) | mix(8) | mix(0);
    }

    /// A smooth line of `width` pixels with round ends; a disc when both ends are equal.
    pub fn line(&mut self, from: (f32, f32), to: (f32, f32), width: f32, color: u32) {
        let r = width / 2.0;
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let len2 = dx * dx + dy * dy;
        let x0 = (from.0.min(to.0) - r - 1.0).floor() as i32;
        let x1 = (from.0.max(to.0) + r + 1.0).ceil() as i32;
        let y0 = (from.1.min(to.1) - r - 1.0).floor() as i32;
        let y1 = (from.1.max(to.1) + r + 1.0).ceil() as i32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (px, py) = (x as f32 + 0.5 - from.0, y as f32 + 0.5 - from.1);
                let t = if len2 > 0.0 {
                    ((px * dx + py * dy) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let d = ((px - t * dx).powi(2) + (py - t * dy).powi(2)).sqrt();
                let cover = (r + 0.5 - d).clamp(0.0, 1.0);
                self.blend(x, y, color, (cover * 255.0) as u32);
            }
        }
    }

    /// Smallest rectangle that differs from `old`.
    pub fn changed(&self, old: &Canvas) -> Option<Rect> {
        let w = self.w as usize;
        let (mut x0, mut x1, mut y0, mut y1) = (w, 0, 0, 0);
        for (y, (a, b)) in self.px.chunks_exact(w).zip(old.px.chunks_exact(w)).enumerate() {
            if a == b {
                continue;
            }
            let differs = |i: &usize| a[*i] != b[*i];
            x0 = x0.min((0..w).find(differs).unwrap_or(w));
            x1 = x1.max((0..w).rev().find(differs).map_or(0, |i| i + 1));
            if y1 == 0 {
                y0 = y;
            }
            y1 = y + 1;
        }
        (y1 > 0).then(|| Rect::new(x0 as i32, y0 as i32, (x1 - x0) as i32, (y1 - y0) as i32))
    }
}

/// Text size in pixels per em, and whether it is bold.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Style(pub u8, pub bool);

pub const PLAIN: Style = Style(12, false);
pub const BOLD: Style = Style(12, true);

struct Glyph {
    left: i32,
    top: i32,
    w: i32,
    adv: i32,
    data: Vec<u8>,
}

/// DejaVu Sans, mapped from disk so that the kernel can drop its pages.
pub struct Fonts {
    faces: [Option<FontRef<'static>>; 2],
    cache: HashMap<(char, Style), Glyph>,
}

impl Fonts {
    pub fn load() -> Self {
        let find = |name: &str| {
            [
                "/usr/share/fonts/dejavu",
                "/usr/share/fonts/truetype/dejavu",
                "/usr/share/fonts/TTF",
            ]
            .iter()
            .find_map(|d| Self::map(&format!("{d}/{name}")))
        };
        let faces = [find("DejaVuSans.ttf"), find("DejaVuSans-Bold.ttf")];
        if faces[0].is_none() {
            eprintln!("rclock: DejaVu Sans tidak ditemukan (Alpine: apk add font-dejavu)");
        }
        Fonts {
            faces,
            cache: HashMap::new(),
        }
    }

    fn map(path: &str) -> Option<FontRef<'static>> {
        let file = std::fs::File::open(path).ok()?;
        // SAFETY: system font files are replaced, not rewritten in place, by the package manager.
        let map = unsafe { memmap2::Mmap::map(&file) }.ok()?;
        // The font lives as long as the process.
        FontRef::try_from_slice(Box::leak(Box::new(map))).ok()
    }

    fn glyph(&mut self, ch: char, style: Style) -> &Glyph {
        if self.cache.len() >= 400 && !self.cache.contains_key(&(ch, style)) {
            self.cache.clear();
        }
        let face = self.faces[usize::from(style.1)]
            .as_ref()
            .or(self.faces[0].as_ref());
        self.cache.entry((ch, style)).or_insert_with(|| {
            let mut bmp = Glyph {
                left: 0,
                top: 0,
                w: 0,
                adv: 0,
                data: Vec::new(),
            };
            let Some(face) = face else { return bmp };
            let em = face.units_per_em().unwrap_or(2048.0);
            let scale = PxScale::from(f32::from(style.0) * face.height_unscaled() / em);
            let id = face.glyph_id(ch);
            bmp.adv = face.as_scaled(scale).h_advance(id).round() as i32;
            if let Some(o) = face.outline_glyph(id.with_scale(scale)) {
                let b = o.px_bounds();
                (bmp.left, bmp.top, bmp.w) = (b.min.x as i32, b.min.y as i32, b.width() as i32);
                bmp.data = vec![0; bmp.w as usize * b.height() as usize];
                o.draw(|x, y, v| {
                    let i = y as usize * bmp.w as usize + x as usize;
                    if let Some(d) = bmp.data.get_mut(i) {
                        *d = (v.clamp(0.0, 1.0) * 255.0) as u8;
                    }
                });
            }
            bmp
        })
    }

    pub fn width(&mut self, s: &str, style: Style) -> i32 {
        s.chars().map(|c| self.glyph(c, style).adv).sum()
    }

    /// One line whose top-left corner is at (x, y).
    pub fn text(&mut self, c: &mut Canvas, x: i32, y: i32, s: &str, style: Style, color: u32) {
        let base = y + (i32::from(style.0) * 93 + 50) / 100;
        let mut pen = x;
        for ch in s.chars() {
            let g = self.glyph(ch, style);
            for (i, &a) in g.data.iter().enumerate() {
                let i = i as i32;
                c.blend(
                    pen + g.left + i % g.w,
                    base + g.top + i / g.w,
                    color,
                    u32::from(a),
                );
            }
            pen += g.adv;
        }
    }

    /// Text centred in a rectangle.
    pub fn center(&mut self, c: &mut Canvas, r: Rect, s: &str, style: Style, color: u32) {
        let x = r.x + (r.w - self.width(s, style)) / 2;
        let y = r.y + (r.h - i32::from(style.0) * 116 / 100) / 2;
        self.text(c, x, y, s, style, color);
    }

    /// Text shortened with an ellipsis to at most `max` pixels.
    pub fn fit(&mut self, s: &str, style: Style, max: i32) -> String {
        if self.width(s, style) <= max {
            return s.to_string();
        }
        let mut out: String = s.to_string();
        while !out.is_empty() && self.width(&out, style) + self.width("...", style) > max {
            out.pop();
        }
        out + "..."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawing_outside_the_canvas_is_clipped() {
        let mut c = Canvas::new(4, 4);
        c.fill(Rect::new(-5, -5, 100, 100), 1);
        assert!(c.px.iter().all(|&p| p == 1));
        c.line((-9.0, -9.0), (9.0, 9.0), 3.0, 2);
        c.raised(Rect::new(-2, -2, 9, 9));
    }
}
