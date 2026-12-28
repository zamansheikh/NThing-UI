//! Text in the system's own fonts, for words that can be in any language:
//! song titles, cities, holidays. Numbers and labels use the dot alphabet.

use cosmic_text::fontdb::{Database, Family, Query, Source};
use cosmic_text::{
    Attrs, Buffer, Color as TextColor, Ellipsize, EllipsizeHeightLimit, FontSystem, Metrics, Shaping, SwashCache,
    Weight, Wrap,
};
use std::path::PathBuf;
use tiny_skia::{Color, Pixmap, PremultipliedColorU8};

/// The interface font, then what Windows itself uses for other scripts.
/// Naming them avoids opening every font on the PC at start-up.
const WINDOWS_FONTS: [&str; 26] = [
    "segoeui.ttf",
    "seguisb.ttf",
    "seguiemj.ttf",
    "seguisym.ttf",
    "seguihis.ttf",
    "Nirmala.ttc",
    "Nirmala.ttf",
    "NirmalaB.ttf",
    "msyh.ttc",
    "msjh.ttc",
    "mingliub.ttc",
    "YuGothM.ttc",
    "YuGothR.ttc",
    "malgun.ttf",
    "LeelawUI.ttf",
    "LeelUIsl.ttf",
    "gadugi.ttf",
    "ebrima.ttf",
    "mmrtext.ttf",
    "himalaya.ttf",
    "monbaiti.ttf",
    "mvboli.ttf",
    "msyi.ttf",
    "javatext.ttf",
    "taile.ttf",
    "phagspa.ttf",
];

pub struct Fonts {
    system: FontSystem,
    cache: SwashCache,
}

#[derive(Clone, Copy)]
pub struct Style {
    /// Font size and line height in logical pixels.
    pub size: f32,
    pub line: f32,
    pub bold: bool,
    /// Longer text ends in "…".
    pub max_lines: usize,
    pub color: Color,
}

impl Fonts {
    /// Uses the Windows fonts when they are there, otherwise all system fonts.
    pub fn load(windows_fonts: Option<PathBuf>) -> Self {
        let mut db = Database::new();
        if let Some(folder) = windows_fonts {
            for path in WINDOWS_FONTS.map(|f| folder.join(f)).into_iter().filter(|p| p.is_file()) {
                db.load_font_source(Source::File(path));
            }
        }
        if db.is_empty() {
            db.load_system_fonts();
        }
        let has = |name| db.query(&Query { families: &[Family::Name(name)], ..Default::default() }).is_some();
        if let Some(name) = ["Segoe UI", "Helvetica Neue", "Noto Sans", "DejaVu Sans"].into_iter().find(|n| has(n)) {
            db.set_sans_serif_family(name);
        }
        let locale = std::env::var("LANG").ok().and_then(|l| l.split('.').next().map(|l| l.replace('_', "-")));
        let system = FontSystem::new_with_locale_and_db(locale.unwrap_or_else(|| "en-US".into()), db);
        Fonts { system, cache: SwashCache::new() }
    }

    /// Draws into `pixmap` with the top-left corner at (x, y), in device pixels.
    /// Returns the size of the drawn text.
    pub(crate) fn draw(
        &mut self,
        pixmap: &mut Pixmap,
        text: &str,
        (x, y): (f32, f32),
        width: f32,
        scale: f32,
        style: Style,
    ) -> (f32, f32) {
        let metrics = Metrics::new(style.size * scale, style.line * scale);
        let mut buffer = Buffer::new(&mut self.system, metrics);
        buffer.set_size(Some(width), None);
        buffer.set_wrap(if style.max_lines == 1 { Wrap::None } else { Wrap::WordOrGlyph });
        buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(style.max_lines)));
        let weight = if style.bold { Weight::SEMIBOLD } else { Weight::NORMAL };
        // Titles are data from other programs: keep them on their own lines.
        let text = text.replace(['\n', '\r', '\t'], " ");
        buffer.set_text(&text, &Attrs::new().weight(weight), Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.system, false);
        let size = buffer
            .layout_runs()
            .fold((0f32, 0f32), |(w, h), run| (w.max(run.line_w), h.max(run.line_top + run.line_height)));

        let c = style.color.to_color_u8();
        let (left, top) = (x.round() as i32, y.round() as i32);
        let (w, h) = (pixmap.width() as i32, pixmap.height() as i32);
        let pixels = pixmap.pixels_mut();
        let color = TextColor::rgb(c.red(), c.green(), c.blue());
        buffer.draw(&mut self.system, &mut self.cache, color, |px, py, pw, ph, color| {
            for y in top + py..top + py + ph as i32 {
                for x in left + px..left + px + pw as i32 {
                    if (0..w).contains(&x) && (0..h).contains(&y) {
                        let pixel = &mut pixels[(y * w + x) as usize];
                        *pixel = blend(*pixel, color);
                    }
                }
            }
        });
        size
    }
}

fn blend(under: PremultipliedColorU8, over: TextColor) -> PremultipliedColorU8 {
    let a = over.a() as u32;
    let mix = |o: u8, u: u8| ((o as u32 * a + u as u32 * (255 - a) + 127) / 255) as u8;
    let alpha = mix(255, under.alpha());
    let channel = |o, u| mix(o, u).min(alpha);
    PremultipliedColorU8::from_rgba(
        channel(over.r(), under.red()),
        channel(over.g(), under.green()),
        channel(over.b(), under.blue()),
        alpha,
    )
    .unwrap_or(under)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(max_lines: usize) -> Style {
        Style { size: 16.0, line: 20.0, bold: false, max_lines, color: Color::BLACK }
    }

    fn draw(text: &str, max_lines: usize) -> ((f32, f32), usize) {
        let mut pixmap = Pixmap::new(300, 100).unwrap();
        pixmap.fill(Color::WHITE);
        let size = Fonts::load(None).draw(&mut pixmap, text, (10.0, 10.0), 200.0, 1.0, style(max_lines));
        (size, pixmap.pixels().iter().filter(|p| p.red() < 128).count())
    }

    #[test]
    fn long_text_is_shortened_to_the_space() {
        let ((short, line), _) = draw("Hello", 1);
        assert!(short > 20.0 && short < 80.0 && line == 20.0, "{short} {line}");
        let long = "A very long song title that cannot possibly fit in this space, no matter what";
        let ((w, h), _) = draw(long, 1);
        assert!(w <= 200.0 && h == 20.0, "{w}x{h}");
        let ((w, h), _) = draw(long, 2);
        assert!(w <= 200.0 && h == 40.0, "{w}x{h}");
    }

    #[test]
    fn line_breaks_in_titles_do_not_add_lines() {
        assert_eq!(draw("One\r\nTwo\nThree", 1).0.1, 20.0);
    }

    #[test]
    fn other_scripts_and_emoji_draw_something() {
        for text in ["আমার সোনার বাংলা", "音楽", "음악", "موسيقى", "Музыка"]
        {
            assert!(draw(text, 1).1 > 20, "{text} is blank");
        }
        draw("🎵🎶", 1);
        draw("", 1);
    }

    #[test]
    fn blending_keeps_valid_colours() {
        let clear = PremultipliedColorU8::TRANSPARENT;
        assert_eq!(blend(clear, TextColor::rgba(200, 100, 0, 0)), clear);
        let half = blend(clear, TextColor::rgba(200, 100, 0, 128));
        assert_eq!((half.red(), half.green(), half.alpha()), (100, 50, 128));
        let solid = blend(half, TextColor::rgba(10, 20, 30, 255));
        assert_eq!((solid.red(), solid.green(), solid.blue(), solid.alpha()), (10, 20, 30, 255));
    }
}
