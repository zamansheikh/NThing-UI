//! Draws all wallpapers on one sheet, or one in full size:
//! `cargo run --example preview_wallpaper -- sheet.png [design number] [width] [height] [light]`

use nthing::theme::Theme;
use nthing::wallpaper::Design;
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = args.first().cloned().unwrap_or_else(|| "wallpapers.png".into());
    let number = |i: usize, otherwise: u32| args.get(i).map_or(otherwise, |a| a.parse().expect("a number"));
    if args.len() > 1 {
        let theme = if args.iter().any(|a| a == "light") { Theme::light() } else { Theme::dark() };
        let design = Design::ALL[number(1, 0) as usize];
        design.draw(number(2, 1920), number(3, 1080), &theme).unwrap().save_png(&path).unwrap();
        return println!("{path}");
    }
    // Half dark and half light, two rows of four.
    let (w, h, gap) = (480, 270, 12);
    let mut sheet = Pixmap::new(4 * w + 3 * gap, 2 * h + gap).unwrap();
    for (i, design) in Design::ALL.into_iter().enumerate() {
        let theme = if (i + i / 4) % 2 == 0 { Theme::dark() } else { Theme::light() };
        let full = design.draw(w * 3, h * 3, &theme).unwrap();
        let (x, y) = ((i as u32 % 4) * (w + gap), (i as u32 / 4) * (h + gap));
        let paint = PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() };
        let place = Transform::from_row(1.0 / 3.0, 0.0, 0.0, 1.0 / 3.0, x as f32, y as f32);
        sheet.draw_pixmap(0, 0, full.as_ref(), &paint, place, None);
    }
    sheet.save_png(&path).unwrap();
    println!("{path}");
}
