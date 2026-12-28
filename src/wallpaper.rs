//! Wallpapers, drawn for the screen they are shown on. Each one is a grid of
//! dots; a design only decides how large every dot is, and which are red.

use crate::theme::Theme;
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Design {
    Waves,
    Sunset,
    Planet,
    Orbits,
    Hills,
    Rain,
    Ripples,
    Calm,
}

/// One dot: its size from 0 (none) to 1 (touching its neighbours), how strongly
/// it stands out from 0 to 1, and whether it is red.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Dot {
    size: f32,
    strength: f32,
    red: bool,
}

/// Where the dots are. Everything is in units of the screen's height.
struct Grid {
    /// The centre of the first dot.
    first: (f32, f32),
    pitch: f32,
    /// Width of the screen.
    wide: f32,
}

impl Grid {
    /// The centre of the nearest dot: circles around it come out even.
    fn snap(&self, x: f32, y: f32) -> (f32, f32) {
        let near = |v: f32, first: f32| first + ((v - first) / self.pitch).round() * self.pitch;
        (near(x, self.first.0), near(y, self.first.1))
    }
}

/// Rows of dots on a screen, whatever its resolution.
const ROWS: f32 = 60.0;

/// The faint dots that fill the background of most designs.
const FAINT: Dot = Dot { size: 0.2, strength: 0.12, red: false };

impl Design {
    pub const ALL: [Design; 8] = [
        Design::Waves,
        Design::Sunset,
        Design::Planet,
        Design::Orbits,
        Design::Hills,
        Design::Rain,
        Design::Ripples,
        Design::Calm,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Design::Waves => "Waves",
            Design::Sunset => "Sunset",
            Design::Planet => "Planet",
            Design::Orbits => "Orbits",
            Design::Hills => "Hills",
            Design::Rain => "Rain",
            Design::Ripples => "Ripples",
            Design::Calm => "Calm",
        }
    }

    /// The dot at (x, y). The widgets start at the right, so the main shapes
    /// stay left of the middle.
    fn dot(self, x: f32, y: f32, grid: &Grid) -> Dot {
        let wide = grid.wide;
        let focus = grid.snap(wide * 0.32, 0.5);
        let from_focus = ((x - focus.0), (y - focus.1));
        let distance = from_focus.0.hypot(from_focus.1);
        match self {
            Design::Waves => {
                let bend = (x * 1.9).sin() * 0.16 + (x * 0.8 + 1.0).cos() * 0.10;
                let phase = (y + bend) * 5.5;
                let crest = (phase * TAU / 2.0).sin() * 0.5 + 0.5;
                let line = phase.div_euclid(2.0) as i32 == 1 && crest > 0.97;
                Dot { size: 0.12 + 0.78 * crest.powf(1.6), strength: 0.10 + 0.42 * crest, red: line }
            }
            Design::Sunset => {
                let center = grid.snap(focus.0, 0.46);
                let sun = (x - center.0).hypot(y - center.1) < 0.25;
                let horizon = 0.66;
                if y > horizon {
                    // The sea: rows that thin out towards the viewer, and a red path of light.
                    let depth = (y - horizon) / (1.0 - horizon);
                    let glitter = (x - focus.0).abs() < 0.05 + 0.20 * (1.0 - depth) * wobble(y * 60.0);
                    let size = 0.75 - 0.45 * depth;
                    return Dot { size, strength: 0.22 - 0.10 * depth, red: glitter && wobble(y * 37.0) > 0.45 };
                }
                if sun { Dot { size: 0.92, strength: 1.0, red: true } } else { FAINT }
            }
            Design::Planet => {
                let radius = 0.31;
                // A tilted ring around it, hidden where it passes behind.
                let (rx, ry) = (from_focus.0 * 0.94 + from_focus.1 * 0.34, from_focus.1 * 0.94 - from_focus.0 * 0.34);
                let ring = (rx / 0.51).hypot(ry / 0.125);
                let on_ring = (0.84..1.09).contains(&ring) && (distance > radius || ry > 0.0);
                if on_ring {
                    return Dot { size: 0.62, strength: 0.9, red: true };
                }
                if distance > radius {
                    return FAINT;
                }
                // A ball lit from the upper left.
                let height = (1.0 - (distance / radius).powi(2)).sqrt();
                let light = (-from_focus.0 * 0.55 - from_focus.1 * 0.55) / radius + height * 0.62;
                let light = light.clamp(0.0, 1.0);
                Dot { size: 0.24 + 0.70 * light, strength: 0.16 + 0.70 * light, red: false }
            }
            Design::Orbits => {
                for (ring, turn) in [(0.12, 0.10), (0.21, 0.62), (0.30, 0.35), (0.39, 0.85), (0.48, 0.05)] {
                    let angle = turn * TAU;
                    let planet = grid.snap(focus.0 + angle.cos() * ring, focus.1 + angle.sin() * ring);
                    if (x - planet.0).hypot(y - planet.1) < 0.030 {
                        return Dot { size: 0.95, strength: 1.0, red: ring == 0.30 };
                    }
                    if (distance - ring).abs() < 0.0085 {
                        return Dot { size: 0.42, strength: 0.42, red: false };
                    }
                }
                if distance < 0.047 { Dot { size: 0.95, strength: 1.0, red: false } } else { FAINT }
            }
            Design::Hills => {
                for (i, base) in [0.84, 0.70, 0.57, 0.46].into_iter().enumerate() {
                    let k = i as f32;
                    let ridge =
                        base - 0.085 * (x * (1.7 + k * 0.55) + k * 2.1).sin() - 0.035 * (x * (4.3 + k) + k * 1.3).sin();
                    if y > ridge {
                        let near = 1.0 - k / 4.0;
                        let edge = y - ridge < 1.0 / ROWS;
                        let size = 0.35 + 0.55 * near;
                        return Dot { size, strength: if edge { 0.75 } else { 0.10 + 0.22 * near }, red: false };
                    }
                }
                let center = grid.snap(wide * 0.42, 0.24);
                let sun = (x - center.0).hypot(y - center.1) < 0.077;
                if sun { Dot { size: 0.92, strength: 1.0, red: true } } else { FAINT }
            }
            Design::Rain => {
                let column = (x * ROWS).floor();
                let length = 0.12 + 0.30 * random(column);
                let head = random(column + 91.0) * 1.5 - 0.2;
                let behind = head - y;
                if !(0.0..length).contains(&behind) || random(column + 17.0) < 0.35 {
                    return FAINT;
                }
                let fade = 1.0 - behind / length;
                let red = behind < 1.0 / ROWS && random(column + 5.0) > 0.72;
                Dot { size: 0.25 + 0.6 * fade, strength: if red { 1.0 } else { 0.12 + 0.6 * fade * fade }, red }
            }
            Design::Ripples => {
                let center = grid.snap(wide * 0.72, 0.86);
                let other = (x - center.0).hypot(y - center.1);
                let wave = |d: f32| (d * 62.0).cos() * (-d * 1.5).exp();
                let sum = (wave(distance) + wave(other)).clamp(-1.0, 1.0) * 0.5 + 0.5;
                let red = distance < 0.03;
                Dot { size: 0.10 + 0.75 * sum, strength: if red { 1.0 } else { 0.08 + 0.40 * sum }, red }
            }
            Design::Calm => {
                let glow = (1.0 - (x - focus.0).hypot((y - 0.5) * 1.15) / 0.85).clamp(0.0, 1.0);
                let red = distance < grid.pitch * 0.5;
                let size = if red { 0.95 } else { 0.14 + 0.5 * glow * glow };
                Dot { size, strength: if red { 1.0 } else { 0.08 + 0.34 * glow * glow }, red }
            }
        }
    }

    /// Draws the wallpaper for a screen of this size.
    pub fn draw(self, width: u32, height: u32, theme: &Theme) -> Option<Pixmap> {
        let mut picture = Pixmap::new(width, height)?;
        let dark = theme.card.red() < 0.5;
        // A little apart from the widgets, so that they stand out.
        let back = if dark { Color::from_rgba8(12, 12, 14, 255) } else { Color::from_rgba8(214, 213, 221, 255) };
        picture.fill(back);

        // Whole pixels keep all dots equal. Centred, so the edges look alike.
        let pitch = (height as f32 / ROWS).max(4.0).floor();
        let (columns, rows) = ((width as f32 / pitch).ceil() as i32, (height as f32 / pitch).ceil() as i32);
        let left = (width as f32 - columns as f32 * pitch) / 2.0;
        let top = (height as f32 - rows as f32 * pitch) / 2.0;
        let unit = height as f32;
        let grid = Grid {
            first: ((left + pitch / 2.0) / unit, (top + pitch / 2.0) / unit),
            pitch: pitch / unit,
            wide: width as f32 / unit,
        };

        // Dots of the same shade are filled together, which is much faster.
        const SHADES: usize = 24;
        let mut shades: Vec<PathBuilder> = (0..=SHADES).map(|_| PathBuilder::new()).collect();
        let mut red = PathBuilder::new();
        for row in 0..rows {
            for column in 0..columns {
                let (cx, cy) = (left + (column as f32 + 0.5) * pitch, top + (row as f32 + 0.5) * pitch);
                let dot = self.dot(cx / unit, cy / unit, &grid);
                let radius = dot.size.clamp(0.0, 1.0) * pitch * 0.5;
                if radius < 0.3 {
                    continue;
                }
                let shade = (dot.strength.clamp(0.0, 1.0) * SHADES as f32).round() as usize;
                let path = if dot.red { &mut red } else { &mut shades[shade] };
                path.push_circle(cx, cy, radius);
            }
        }
        let mut fill = |path: PathBuilder, color: Color| {
            if let Some(path) = path.finish() {
                let mut paint = Paint::default();
                paint.set_color(color);
                paint.anti_alias = true;
                picture.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
            }
        };
        for (i, path) in shades.into_iter().enumerate() {
            fill(path, mix(back, theme.ink, i as f32 / SHADES as f32));
        }
        fill(red, theme.accent);
        Some(picture)
    }
}

fn mix(from: Color, to: Color, part: f32) -> Color {
    let channel = |a: f32, b: f32| (a + (b - a) * part).clamp(0.0, 1.0);
    Color::from_rgba(
        channel(from.red(), to.red()),
        channel(from.green(), to.green()),
        channel(from.blue(), to.blue()),
        1.0,
    )
    .unwrap_or(from)
}

/// The same "random" number between 0 and 1 for the same input.
fn random(n: f32) -> f32 {
    let x = (n as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let x = (x ^ (x >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    ((x >> 40) as f32) / ((1u64 << 24) as f32)
}

fn wobble(n: f32) -> f32 {
    random(n.floor())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_design_fills_every_kind_of_screen() {
        for design in Design::ALL {
            for (width, height) in [(960, 540), (683, 384), (540, 960), (1720, 720), (320, 240)] {
                for theme in [Theme::dark(), Theme::light()] {
                    let p = design.draw(width, height, &theme).unwrap();
                    assert_eq!((p.width(), p.height()), (width, height));
                    assert!(p.pixels().iter().all(|p| p.alpha() == 255), "{design:?} has holes");
                    let back = p.pixels()[0];
                    let drawn = p.pixels().iter().filter(|p| **p != back).count();
                    assert!(drawn * 100 > p.pixels().len(), "{design:?} is nearly empty at {width}x{height}");
                }
            }
        }
    }

    #[test]
    fn designs_are_the_same_every_time_and_differ_from_each_other() {
        let draw = |d: Design| d.draw(480, 270, &Theme::dark()).unwrap();
        for (i, a) in Design::ALL.into_iter().enumerate() {
            assert_eq!(draw(a), draw(a));
            assert!(Design::ALL[..i].iter().all(|&b| draw(a) != draw(b) && a.label() != b.label()));
        }
    }

    #[test]
    fn impossible_sizes_are_refused() {
        assert!(Design::Calm.draw(0, 100, &Theme::dark()).is_none());
        assert!(Design::Calm.draw(3, 3, &Theme::dark()).is_some());
    }

    #[test]
    fn random_numbers_are_spread_out() {
        let numbers: Vec<_> = (0..1000).map(|i| random(i as f32)).collect();
        assert!(numbers.iter().all(|n| (0.0..1.0).contains(n)));
        let average = numbers.iter().sum::<f32>() / 1000.0;
        assert!((average - 0.5).abs() < 0.05, "{average}");
    }
}
