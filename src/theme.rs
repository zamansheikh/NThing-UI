use tiny_skia::Color;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub card: Color,
    pub ink: Color,
    /// Secondary text.
    pub muted: Color,
    /// Dots that are switched off.
    pub unlit: Color,
    pub accent: Color,
}

fn rgb(hex: u32) -> Color {
    Color::from_rgba8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255)
}

impl Theme {
    pub fn light() -> Self {
        Theme {
            card: rgb(0xF1F0F6),
            ink: rgb(0x1B1C1D),
            muted: rgb(0x65656D),
            unlit: rgb(0xDDDCE4),
            accent: rgb(0xD01A20),
        }
    }

    pub fn dark() -> Self {
        Theme {
            card: rgb(0x1B1C1D),
            ink: rgb(0xF1F0F6),
            muted: rgb(0x9A9AA3),
            unlit: rgb(0x303134),
            accent: rgb(0xFF4038),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Color, b: Color) -> f32 {
        let lum = |c: Color| {
            let f = |v: f32| {
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f(c.red()) + 0.7152 * f(c.green()) + 0.0722 * f(c.blue())
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn text_is_readable_in_both_themes() {
        for t in [Theme::light(), Theme::dark()] {
            for c in [t.ink, t.muted, t.accent] {
                assert!(contrast(c, t.card) >= 4.5, "{c:?} on {:?}: {}", t.card, contrast(c, t.card));
            }
        }
    }
}
