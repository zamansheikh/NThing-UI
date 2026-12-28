//! Draws the taskbar with made-up apps, in both themes:
//! `cargo run --example preview_bar -- bar.png [scale]`

use nthing::bar::{Bar, Button, Target, icon_size, monochrome};
use nthing::theme::Theme;
use std::sync::Arc;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Transform};

/// Simple stand-ins for real app icons, in colour like the real ones.
fn sample_icon(kind: usize, size: u32) -> Pixmap {
    let mut p = Pixmap::new(size, size).unwrap();
    let scale = Transform::from_scale(size as f32 / 24.0, size as f32 / 24.0);
    let mut fill = |color: (u8, u8, u8), build: &dyn Fn(&mut PathBuilder)| {
        let mut path = PathBuilder::new();
        build(&mut path);
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(color.0, color.1, color.2, 255));
        p.fill_path(&path.finish().unwrap(), &paint, FillRule::EvenOdd, scale, None);
    };
    let rect = |x, y, w, h| Rect::from_xywh(x, y, w, h).unwrap();
    match kind % 5 {
        0 => {
            fill((230, 170, 40), &|b| {
                b.push_rect(rect(2.0, 5.0, 9.0, 4.0));
                b.push_rect(rect(2.0, 9.0, 20.0, 11.0));
            });
        }
        1 => {
            fill((40, 120, 220), &|b| b.push_circle(12.0, 12.0, 10.0));
            fill((240, 240, 255), &|b| b.push_circle(12.0, 12.0, 4.5));
        }
        2 => {
            fill((30, 32, 36), &|b| b.push_rect(rect(2.0, 3.0, 20.0, 18.0)));
            fill((120, 220, 140), &|b| b.push_rect(rect(5.0, 14.0, 8.0, 2.5)));
        }
        3 => {
            fill((30, 190, 90), &|b| b.push_circle(12.0, 12.0, 10.0));
            fill((10, 40, 20), &|b| {
                b.push_rect(rect(6.0, 8.0, 12.0, 2.0));
                b.push_rect(rect(7.0, 12.0, 10.0, 2.0));
                b.push_rect(rect(8.0, 16.0, 8.0, 2.0));
            });
        }
        _ => {
            fill((235, 235, 240), &|b| b.push_rect(rect(4.0, 2.0, 16.0, 20.0)));
            fill((120, 130, 150), &|b| {
                (0..4).for_each(|i| b.push_rect(rect(7.0, 6.0 + i as f32 * 3.5, 10.0, 1.5)));
            });
        }
    }
    p
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().unwrap_or_else(|| "bar.png".into());
    let scale: f32 = args.next().map_or(1.0, |s| s.parse().expect("scale is a number"));

    let rows = [(Theme::dark(), 0x5A6A78, 960.0, 6, Some(Target::App(3))), (Theme::light(), 0x8FA3B0, 960.0, 6, None)];
    let (width, height, row) = (960.0, 48.0, 64.0);
    let mut sheet = Pixmap::new((width * scale) as u32, (row * rows.len() as f32 * scale) as u32).unwrap();
    for (i, (theme, wall, bar_width, apps, hover)) in rows.into_iter().enumerate() {
        let button = |k: usize| Button {
            icon: (k != 5).then(|| Arc::new(monochrome(&sample_icon(k, icon_size(scale)), &theme))),
            name: "Zen".into(),
            windows: [1, 2, 0, 1, 4, 1][k % 6],
            active: k == 1,
            attention: k == 3,
        };
        let bar = Bar {
            width: bar_width,
            height,
            apps: (0..apps).map(button).collect(),
            volume: Some((64, i == 1)),
            battery: Some((if i == 1 { 14 } else { 82 }, false)),
            time: if i == 1 { "5:28 PM".into() } else { "17:28".into() },
            hover,
        };
        let y = row * i as f32 * scale;
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8((wall >> 16) as u8, (wall >> 8) as u8, wall as u8, 255));
        let back = Rect::from_xywh(0.0, y, bar_width * scale, row * scale).unwrap();
        sheet.fill_rect(back, &paint, Transform::identity(), None);
        let picture = bar.draw(&theme, scale).pixmap;
        let at = (y + 8.0 * scale) as i32;
        sheet.draw_pixmap(0, at, picture.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }
    sheet.save_png(&path).unwrap();
    println!("{path}");
}
