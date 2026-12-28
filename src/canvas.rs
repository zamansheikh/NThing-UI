//! Drawing in logical pixels (96 dpi). The canvas applies the monitor's scale.

use crate::dots;
use crate::icons::Icon;
use crate::text::{Fonts, Style};
use tiny_skia::{
    Color, FillRule, FilterQuality, Paint, Path, PathBuilder, Pattern, Pixmap, PixmapPaint, Rect, SpreadMode, Transform,
};

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct Canvas {
    pub pixmap: Pixmap,
    scale: f32,
    /// Bounds of all text drawn so far, in device pixels.
    pub text_bounds: Option<Rect>,
}

impl Canvas {
    pub fn new(width: f32, height: f32, scale: f32) -> Self {
        let px = |v: f32| ((v * scale).round() as u32).max(1);
        Canvas {
            pixmap: Pixmap::new(px(width), px(height)).expect("widget size is never zero"),
            scale,
            text_bounds: None,
        }
    }

    fn paint(color: Color) -> Paint<'static> {
        let mut p = Paint::default();
        p.set_color(color);
        p.anti_alias = true;
        p
    }

    fn fill(&mut self, path: PathBuilder, color: Color, transform: Transform) {
        if let Some(path) = path.finish() {
            self.pixmap.fill_path(&path, &Self::paint(color), FillRule::Winding, transform, None);
        }
    }

    pub fn round_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: Color) {
        if let Some(path) = round_rect_path(x, y, w, h, r) {
            let scale = Transform::from_scale(self.scale, self.scale);
            self.pixmap.fill_path(&path, &Self::paint(color), FillRule::Winding, scale, None);
        }
    }

    /// Fills a rounded square with a picture.
    pub fn picture(&mut self, size: f32, radius: f32, picture: &Pixmap) {
        let Some(path) = round_rect_path(0.0, 0.0, size, size, radius) else { return };
        // The path is in logical pixels, so the picture is fitted to those.
        let fit = Transform::from_scale(size / picture.width() as f32, size / picture.height() as f32);
        let shader = Pattern::new(picture.as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, 1.0, fit);
        let paint = Paint { shader, anti_alias: true, ..Default::default() };
        let scale = Transform::from_scale(self.scale, self.scale);
        self.pixmap.fill_path(&path, &paint, FillRule::Winding, scale, None);
    }

    /// A square picture centred on (cx, cy), scaled to `size`.
    pub fn image(&mut self, image: &Pixmap, cx: f32, cy: f32, size: f32) {
        let size = (size * self.scale).round();
        let (x, y) = ((cx * self.scale - size / 2.0).round(), (cy * self.scale - size / 2.0).round());
        let (sx, sy) = (size / image.width() as f32, size / image.height() as f32);
        let paint = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
        let place = Transform::from_row(sx, 0.0, 0.0, sy, x, y);
        self.pixmap.draw_pixmap(0, 0, image.as_ref(), &paint, place, None);
    }

    pub fn polygon(&mut self, points: &[(f32, f32)], color: Color) {
        let mut p = PathBuilder::new();
        for (i, &(x, y)) in points.iter().enumerate() {
            if i == 0 { p.move_to(x, y) } else { p.line_to(x, y) }
        }
        p.close();
        self.fill(p, color, Transform::from_scale(self.scale, self.scale));
    }

    /// A dot picture centred on (cx, cy).
    pub fn icon(&mut self, icon: &Icon, cx: f32, cy: f32, pitch: f32, ink: Color, accent: Color) {
        let pitch = self.pitch(pitch);
        let left = (cx * self.scale - icon[0].len() as f32 * pitch / 2.0).round();
        let top = (cy * self.scale - icon.len() as f32 * pitch / 2.0).round();
        for (mark, color) in [('#', ink), ('o', accent)] {
            let mut p = PathBuilder::new();
            for (row, line) in icon.iter().enumerate() {
                for (col, _) in line.chars().enumerate().filter(|&(_, c)| c == mark) {
                    let at = |i: usize| i as f32 * pitch;
                    // As with text: tiny round dots would only look blurred.
                    if pitch < 4.0 {
                        p.push_rect(Rect::from_xywh(left + at(col), top + at(row), pitch, pitch).expect("has a size"));
                    } else {
                        let half = pitch / 2.0;
                        p.push_circle(left + at(col) + half, top + at(row) + half, pitch * 0.42);
                    }
                }
            }
            self.fill(p, color, Transform::identity());
        }
    }

    /// Fills a grid of dots centred on (cx, cy), all in one colour. Returns
    /// where it starts and its spacing, in device pixels.
    fn dots(&mut self, (columns, rows): (usize, usize), cx: f32, cy: f32, pitch: f32, color: Color) -> [usize; 3] {
        let pitch = self.pitch(pitch);
        let left = (cx * self.scale - columns as f32 * pitch / 2.0).round();
        let top = (cy * self.scale - rows as f32 * pitch / 2.0).round();
        let mut path = PathBuilder::new();
        for (col, row) in (0..columns).flat_map(|c| (0..rows).map(move |r| (c, r))) {
            let center = |i: usize| (i as f32 + 0.5) * pitch;
            path.push_circle(left + center(col), top + center(row), pitch * 0.42);
        }
        self.fill(path, color, Transform::identity());
        [left as usize, top as usize, pitch as usize]
    }

    /// Text in the system font. (x, y) is the top-left corner. Returns the
    /// height it took, in logical pixels.
    pub fn paragraph(&mut self, fonts: &mut Fonts, text: &str, x: f32, y: f32, width: f32, style: Style) -> f32 {
        let s = self.scale;
        let (w, h) = fonts.draw(&mut self.pixmap, text, (x * s, y * s), width * s, s, style);
        self.include_text(x * s, y * s, w.max(1.0), h);
        h / s
    }

    fn include_text(&mut self, left: f32, top: f32, width: f32, height: f32) {
        let Some(r) = Rect::from_xywh(left, top, width, height) else { return };
        self.text_bounds = Some(match self.text_bounds {
            None => r,
            Some(b) => Rect::from_ltrb(
                b.left().min(r.left()),
                b.top().min(r.top()),
                b.right().max(r.right()),
                b.bottom().max(r.bottom()),
            )
            .unwrap_or(b),
        });
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, color: Color) {
        let mut p = PathBuilder::new();
        p.push_circle(cx, cy, r);
        self.fill(p, color, Transform::from_scale(self.scale, self.scale));
    }

    /// Dot spacing in whole device pixels, so dots stay sharp at 125% and 150%.
    /// Rounding down means text never outgrows the space it was designed for.
    fn pitch(&self, pitch: f32) -> f32 {
        (pitch * self.scale + 0.01).floor().max(1.0)
    }

    /// The spacing `text` really uses for `pitch`, back in logical pixels.
    pub fn snapped(&self, pitch: f32) -> f32 {
        self.pitch(pitch) / self.scale
    }

    /// Dot-matrix text. `x` is the left, centre or right edge; `y` is the middle.
    /// With `unlit`, the dots that are off are drawn too, like a real display.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, text: &str, x: f32, y: f32, pitch: f32, align: Align, color: Color, unlit: Option<Color>) {
        // Large numerals are made of round dots. Smaller text uses solid squares,
        // because round dots of a few pixels only look blurred.
        let round = pitch >= 8.0;
        let pitch = self.pitch(pitch);
        let width = dots::text_columns(text) as f32 * pitch;
        let height = dots::ROWS as f32 * pitch;
        let left = match align {
            Align::Left => x * self.scale,
            Align::Center => x * self.scale - width / 2.0,
            Align::Right => x * self.scale - width,
        }
        .round();
        let top = (y * self.scale - height / 2.0).round();

        let mut on = PathBuilder::new();
        let mut off = PathBuilder::new();
        let mut col = 0;
        for c in text.chars() {
            let glyph = dots::glyph(c);
            for gc in dots::columns(c) {
                for row in 0..dots::ROWS {
                    let lit = dots::lit(&glyph, gc, row);
                    if !lit && unlit.is_none() {
                        continue;
                    }
                    let path = if lit { &mut on } else { &mut off };
                    let (px, py) = (left + col as f32 * pitch, top + row as f32 * pitch);
                    if round {
                        path.push_circle(px + pitch / 2.0, py + pitch / 2.0, pitch * 0.42);
                    } else if let Some(r) = Rect::from_xywh(px, py, pitch, pitch) {
                        path.push_rect(r);
                    }
                }
                col += 1;
            }
            col += 1;
        }
        if let Some(c) = unlit {
            self.fill(off, c, Transform::identity());
        }
        self.fill(on, color, Transform::identity());

        self.include_text(left, top, width.max(1.0), height);
    }
}

/// A display of dots that changes many times a second. Each colour is drawn once
/// for the whole display; after that, showing a picture is only copying dots.
pub struct DotDisplay {
    /// One finished picture per colour.
    pictures: Vec<Pixmap>,
    left: usize,
    top: usize,
    pitch: usize,
    columns: usize,
    rows: usize,
}

impl DotDisplay {
    /// `background` draws what is behind the dots. The first colour is for dots
    /// that are off.
    pub fn new(
        (width, height): (f32, f32),
        scale: f32,
        (columns, rows): (usize, usize),
        pitch: f32,
        colors: &[Color],
        background: impl Fn(&mut Canvas),
    ) -> Self {
        let mut place = [0; 3];
        let pictures = colors.iter().map(|&color| {
            let mut c = Canvas::new(width, height, scale);
            background(&mut c);
            place = c.dots((columns, rows), width / 2.0, height / 2.0, pitch, color);
            c.pixmap
        });
        let pictures = pictures.collect();
        let [left, top, pitch] = place;
        DotDisplay { pictures, left, top, pitch, columns, rows }
    }

    /// `color` gives the number of the colour for a column and row, counted
    /// from the top left.
    pub fn show(&self, color: impl Fn(usize, usize) -> usize) -> Pixmap {
        let mut picture = self.pictures[0].clone();
        let width = picture.width() as usize;
        for (col, row) in (0..self.columns).flat_map(|c| (0..self.rows).map(move |r| (c, r))) {
            let color = color(col, row);
            if color == 0 {
                continue;
            }
            let from = self.pictures[color].pixels();
            for y in self.top + row * self.pitch..self.top + (row + 1) * self.pitch {
                let start = y * width + self.left + col * self.pitch;
                let line = start..start + self.pitch;
                picture.pixels_mut()[line.clone()].copy_from_slice(&from[line]);
            }
        }
        picture
    }
}

fn round_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    // Control-point distance that makes a cubic curve match a quarter circle.
    let k = r * 0.447_715;
    let (l, t, rt, b) = (x, y, x + w, y + h);
    let mut p = PathBuilder::new();
    p.move_to(l + r, t);
    p.line_to(rt - r, t);
    p.cubic_to(rt - k, t, rt, t + k, rt, t + r);
    p.line_to(rt, b - r);
    p.cubic_to(rt, b - k, rt - k, b, rt - r, b);
    p.line_to(l + r, b);
    p.cubic_to(l + k, b, l, b - k, l, b - r);
    p.line_to(l, t + r);
    p.cubic_to(l, t + k, l + k, t, l + r, t);
    p.close();
    p.finish()
}
