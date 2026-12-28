//! Draws the app icon: `cargo run --example icon -- assets/app.ico`

use nthing::dots;
use nthing::theme::Theme;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};

/// Drawn on a 64x64 grid: a dark tile with a dot-matrix N and one red dot.
fn draw(size: u32) -> Pixmap {
    let mut pixmap = Pixmap::new(size, size).unwrap();
    let scale = Transform::from_scale(size as f32 / 64.0, size as f32 / 64.0);
    let mut circles = |points: &[(f32, f32, f32)], color: Color| {
        let mut path = PathBuilder::new();
        for &(x, y, r) in points {
            path.push_circle(x, y, r);
        }
        let mut paint = Paint::default();
        paint.set_color(color);
        pixmap.fill_path(&path.finish().unwrap(), &paint, FillRule::Winding, scale, None);
    };
    let t = Theme::dark();
    circles(&[(32.0, 32.0, 32.0)], t.card);
    let glyph = dots::glyph('N');
    let mut ink = vec![];
    for row in 0..dots::ROWS {
        for col in 0..dots::COLS {
            if dots::lit(&glyph, col, row) {
                ink.push((19.0 + col as f32 * 6.5, 12.5 + row as f32 * 6.5, 3.1));
            }
        }
    }
    let corner = ink.iter().position(|p| p.0 > 44.0 && p.1 < 13.0).unwrap();
    let red = ink.remove(corner);
    circles(&ink, t.ink);
    circles(&[red], t.accent);
    pixmap
}

/// Classic 32-bit bitmap entry, which every icon loader understands.
fn bitmap(p: &Pixmap) -> Vec<u8> {
    let n = p.width();
    let mut out = vec![];
    out.extend(40u32.to_le_bytes());
    out.extend(n.to_le_bytes());
    out.extend((n * 2).to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend([0u8; 24]);
    for y in (0..n).rev() {
        for x in 0..n {
            let c = p.pixel(x, y).unwrap().demultiply();
            out.extend([c.blue(), c.green(), c.red(), c.alpha()]);
        }
    }
    // The old 1-bit mask is unused with an alpha channel, but must be present.
    out.resize(out.len() + (n.div_ceil(32) * 4 * n) as usize, 0);
    out
}

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "assets/app.ico".into());
    let images: Vec<(u32, Vec<u8>)> = [16, 20, 24, 32, 40, 48, 64, 256]
        .into_iter()
        .map(|n| {
            let p = draw(n);
            (n, if n == 256 { p.encode_png().unwrap() } else { bitmap(&p) })
        })
        .collect();
    let mut ico = vec![0, 0, 1, 0, images.len() as u8, 0];
    let mut offset = 6 + 16 * images.len() as u32;
    for (n, data) in &images {
        ico.extend([*n as u8, *n as u8, 0, 0, 1, 0, 32, 0]); // 256 is stored as 0
        ico.extend((data.len() as u32).to_le_bytes());
        ico.extend(offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in images {
        ico.extend(data);
    }
    std::fs::write(&path, ico).unwrap();
    println!("{path}");
}
