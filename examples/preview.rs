//! Draws every widget to a PNG, so the design can be checked on any computer:
//! `cargo run --example preview -- preview.png [scale] [photo.png]`

use nthing::calendar::Date;
use nthing::online::{Holiday, Sky, Weather};
use nthing::spectrum::{BANDS, Bar, ROWS};
use nthing::text::Fonts;
use nthing::theme::Theme;
use nthing::widgets::{Battery, Drive, Kind, Photo, Snapshot, Track, View};
use std::sync::Arc;
use tiny_skia::{Color, Pixmap, PixmapPaint, Transform};

/// A made-up photo: a red sun over hills.
fn sample_photo() -> Pixmap {
    let mut p = Pixmap::new(360, 360).unwrap();
    for y in 0..360u32 {
        for x in 0..360u32 {
            let (fx, fy) = (x as f32 / 360.0, y as f32 / 360.0);
            let hill = |base: f32, height: f32, speed: f32| fy > base - height * (fx * speed).sin();
            let (r, g, b) = match () {
                _ if hill(0.86, 0.10, 5.0) => (27, 28, 29),
                _ if hill(0.72, 0.12, 3.4) => (70, 66, 74),
                _ if (fx - 0.62).hypot(fy - 0.42) < 0.17 => (224, 52, 44),
                _ => ((236.0 - fy * 70.0) as u8, (214.0 - fy * 80.0) as u8, (204.0 - fy * 70.0) as u8),
            };
            p.pixels_mut()[(y * 360 + x) as usize] = tiny_skia::ColorU8::from_rgba(r, g, b, 255).premultiply();
        }
    }
    p
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().unwrap_or_else(|| "preview.png".into());
    let scale: f32 = args.next().map_or(1.0, |s| s.parse().expect("scale is a number"));
    let photo = args.next().map_or_else(sample_photo, |p| Pixmap::load_png(p).expect("the photo is a PNG"));

    let drive = |letter, free| Drive { letter, total: 100, free };
    let usual = Snapshot {
        hour: 17,
        minute: 28,
        date: Date { year: 2026, month: 12, day: 28 },
        battery: Battery { percent: Some(82), plugged_in: false, charging: false },
        ram_total: 16 << 30,
        ram_free: 6 << 30,
        drives: Some(vec![drive('C', 36), drive('D', 71)]),
        track: Some(Track {
            title: "আমার সোনার বাংলা".into(),
            artist: "Rabindranath Tagore".into(),
            playing: true,
            can_go_back: true,
            can_go_on: true,
        }),
        city: Some("Dhaka".into()),
        weather: Some(Weather {
            degrees: 23,
            high: 25,
            low: 18,
            daytime: true,
            sky: Sky::PartlyCloudy,
            label: "SOME CLOUDS",
        }),
        next_holiday: Some(Holiday {
            date: Date { year: 2027, month: 2, day: 21 },
            name: "Language Martyrs' Day".into(),
        }),
        photo: Photo::Picture(Arc::new(photo)),
        quote: 3,
        bars: Some(std::array::from_fn(|i| {
            // Shaped like a moment of real music.
            let x = i as f32 / BANDS as f32;
            let height = (1.0 - x * 0.45) * (0.62 + 0.38 * (i as f32 * 1.9).sin() * (i as f32 * 0.37).cos());
            let level = (height * ROWS as f32) as u8;
            Bar { level, peak: (level + 1 + (i % 5 == 2) as u8).min(ROWS) }
        })),
        ..Default::default()
    };
    let first_run = Snapshot {
        hour: 9,
        minute: 5,
        twelve_hour: true,
        date: Date { year: 2026, month: 8, day: 31 },
        battery: Battery { percent: Some(14), plugged_in: false, charging: false },
        ram_total: 128 << 30,
        drives: Some(vec![drive('C', 4), drive('D', 100), drive('E', 50)]),
        quote: 20,
        ..Default::default()
    };

    let mut fonts = Fonts::load(None);
    let (w, h) = ((804.0 * 2.0 * scale) as u32, (684.0 * scale) as u32);
    let mut sheet = Pixmap::new(w, h).unwrap();
    for (i, (theme, wall, snapshot)) in
        [(Theme::dark(), 0x5A6A78, &usual), (Theme::light(), 0x8FA3B0, &first_run)].into_iter().enumerate()
    {
        let mut half = Pixmap::new(w / 2, h).unwrap();
        half.fill(Color::from_rgba8((wall >> 16) as u8, (wall >> 8) as u8, wall as u8, 255));
        for kind in Kind::ALL {
            let c = View::new(kind, snapshot).draw(&theme, &mut fonts, scale);
            let (right, y) = kind.default_offset();
            let at = (((804.0 - right) * scale) as i32, (y * scale) as i32);
            half.draw_pixmap(at.0, at.1, c.pixmap.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        }
        let x = (w / 2) as i32 * i as i32;
        sheet.draw_pixmap(x, 0, half.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }
    sheet.save_png(&path).unwrap();
    println!("{path}");
}
