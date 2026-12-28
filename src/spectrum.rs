//! Turns sound into the bars of the equalizer.

use std::collections::VecDeque;
use std::f32::consts::PI;

pub const BANDS: usize = 36;
pub const ROWS: u8 = 8;

/// One column: how many dots are lit, and where its falling marker is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bar {
    pub level: u8,
    pub peak: u8,
}

pub type Bars = [Bar; BANDS];

/// All columns dark.
pub const FLAT: Bars = [Bar { level: 0, peak: 0 }; BANDS];

/// Samples per analysis: about a tenth of a second, enough to tell bass notes
/// apart. Must be a power of two.
const SIZE: usize = 4096;
const LOWEST: f32 = 50.0;
const HIGHEST: f32 = 16_000.0;
/// Loudness between an empty and a full column, in decibels.
const RANGE: f32 = 36.0;
/// Music has less energy the higher the note. This evens the columns out.
const TILT_PER_OCTAVE: f32 = 3.0;
/// The loudest column fills the display, but sounds quieter than this do not:
/// otherwise faint noise would look like a concert.
const QUIETEST_FULL_SCALE: f32 = -40.0;
/// How fast the display adapts to quieter music, in decibels per second.
const ADAPT: f32 = 4.0;
/// Rows per second.
const FALL: f32 = 20.0;
const PEAK_FALL: f32 = 7.0;
/// Seconds a marker waits before it falls.
const PEAK_HOLD: f32 = 0.45;

pub struct Analyzer {
    rate: f32,
    samples: VecDeque<f32>,
    window: Vec<f32>,
    full_scale: f32,
    heights: [f32; BANDS],
    peaks: [f32; BANDS],
    holds: [f32; BANDS],
}

impl Analyzer {
    /// `rate` is in samples per second.
    pub fn new(rate: u32) -> Self {
        Analyzer {
            rate: rate.max(1) as f32,
            samples: VecDeque::from(vec![0.0; SIZE]),
            // A Hann window: fades the ends, so tones do not smear over all columns.
            window: (0..SIZE).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / SIZE as f32).cos()).collect(),
            full_scale: QUIETEST_FULL_SCALE,
            heights: [0.0; BANDS],
            peaks: [0.0; BANDS],
            holds: [0.0; BANDS],
        }
    }

    pub fn push(&mut self, sample: f32) {
        self.samples.pop_front();
        self.samples.push_back(if sample.is_finite() { sample.clamp(-4.0, 4.0) } else { 0.0 });
    }

    /// The bars for now, `seconds` after the previous call.
    pub fn frame(&mut self, seconds: f32) -> Bars {
        let loudness = self.loudness();
        let loudest = loudness.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        self.full_scale = loudest.max(self.full_scale - ADAPT * seconds).max(QUIETEST_FULL_SCALE);

        std::array::from_fn(|i| {
            let rows = ROWS as f32;
            let target = ((loudness[i] - self.full_scale + RANGE) / RANGE * rows).clamp(0.0, rows);
            let height = target.max(self.heights[i] - FALL * seconds);
            self.heights[i] = height;
            if height >= self.peaks[i] {
                self.peaks[i] = height;
                self.holds[i] = PEAK_HOLD;
            } else {
                self.holds[i] -= seconds;
                if self.holds[i] <= 0.0 {
                    self.peaks[i] = (self.peaks[i] - PEAK_FALL * seconds).max(height);
                }
            }
            Bar { level: height.round() as u8, peak: self.peaks[i].round() as u8 }
        })
    }

    /// Decibels per column; a full-scale tone of 1 kHz is 0.
    fn loudness(&self) -> [f32; BANDS] {
        let mut re: Vec<f32> = self.samples.iter().zip(&self.window).map(|(s, w)| s * w).collect();
        let mut im = vec![0.0; SIZE];
        fft(&mut re, &mut im);
        // The window halves the amplitude, and half of it is in the mirrored part.
        let strength = |bin: usize| re[bin].hypot(im[bin]) * 4.0 / SIZE as f32;

        std::array::from_fn(|i| {
            let edge = |i: usize| LOWEST * (HIGHEST / LOWEST).powf(i as f32 / BANDS as f32);
            let (low, high) = (edge(i), edge(i + 1));
            let bin = |hz: f32| hz * SIZE as f32 / self.rate;
            let middle = bin((low * high).sqrt());
            if middle >= (SIZE / 2 - 1) as f32 {
                return f32::NEG_INFINITY; // higher than this sound can go
            }
            // Bass columns are narrower than one bin, so read between two bins.
            let part = middle.fract();
            let between = strength(middle as usize) * (1.0 - part) + strength(middle as usize + 1) * part;
            let last = (bin(high) as usize).min(SIZE / 2 - 1);
            let loudest = (bin(low).ceil() as usize..=last).map(strength).fold(between, f32::max);
            20.0 * loudest.log10() + TILT_PER_OCTAVE * ((low * high).sqrt() / 1000.0).log2()
        })
    }
}

/// Fast Fourier transform, in place. The length must be a power of two.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    debug_assert!(n.is_power_of_two() && im.len() == n);
    let shift = usize::BITS - n.trailing_zeros();
    for i in 1..n {
        let j = i.reverse_bits() >> shift;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut half = 1;
    while half < n {
        let turn = -PI / half as f32;
        for k in 0..half {
            let (sin, cos) = (turn * k as f32).sin_cos();
            for a in (k..n).step_by(half * 2) {
                let b = a + half;
                let (x, y) = (re[b] * cos - im[b] * sin, re[b] * sin + im[b] * cos);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                re[a] += x;
                im[a] += y;
            }
        }
        half *= 2;
    }
}

/// How the bytes of one sample are to be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Float32,
    Int16,
    Int32,
}

/// Mixes all channels of interleaved sound into one.
pub fn mix(bytes: &[u8], encoding: Encoding, channels: usize) -> impl Iterator<Item = f32> + '_ {
    let width = if encoding == Encoding::Int16 { 2 } else { 4 };
    let channels = channels.max(1);
    bytes.chunks_exact(width * channels).map(move |frame| {
        let sum: f32 = frame
            .chunks_exact(width)
            .map(|s| match encoding {
                Encoding::Float32 => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
                Encoding::Int16 => i16::from_le_bytes([s[0], s[1]]) as f32 / 32_768.0,
                Encoding::Int32 => i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / 2_147_483_648.0,
            })
            .sum();
        sum / channels as f32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 30.0;

    fn tone(a: &mut Analyzer, hz: f32, volume: f32, seconds: f32) {
        for i in 0..(a.rate * seconds) as usize {
            a.push((2.0 * PI * hz * i as f32 / a.rate).sin() * volume);
        }
    }

    fn column(hz: f32) -> usize {
        ((hz / LOWEST).ln() / (HIGHEST / LOWEST).ln() * BANDS as f32) as usize
    }

    #[test]
    fn fft_matches_the_definition() {
        let n = 32;
        let input: Vec<f32> = (0..n).map(|i| ((i * i * 7 + 3) % 17) as f32 - 8.0).collect();
        let (mut re, mut im) = (input.clone(), vec![0.0; n]);
        fft(&mut re, &mut im);
        for k in 0..n {
            let part = |f: fn(f32) -> f32| -> f32 {
                input.iter().enumerate().map(|(i, x)| x * f(-2.0 * PI * (i * k) as f32 / n as f32)).sum()
            };
            assert!((re[k] - part(f32::cos)).abs() < 0.01 && (im[k] - part(f32::sin)).abs() < 0.01, "bin {k}");
        }
    }

    #[test]
    fn a_tone_lights_its_own_column() {
        for rate in [44_100, 48_000, 96_000] {
            for hz in [60.0, 110.0, 440.0, 1000.0, 5000.0, 12_000.0] {
                let mut a = Analyzer::new(rate);
                tone(&mut a, hz, 0.5, 0.5);
                let bars = a.frame(FRAME);
                let best = (0..BANDS).max_by(|&x, &y| a.heights[x].total_cmp(&a.heights[y])).unwrap();
                assert!(best.abs_diff(column(hz)) <= 1, "{hz} Hz at {rate}: column {best}, not {}", column(hz));
                assert_eq!(bars[best].level, ROWS);
                let far = (0..BANDS).filter(|i| i.abs_diff(best) > 6).map(|i| bars[i].level).max().unwrap();
                assert!(far <= 1, "{hz} Hz at {rate} also lights distant columns: {far}");
            }
        }
    }

    #[test]
    fn silence_is_dark_and_bars_fall_to_nothing() {
        let mut a = Analyzer::new(48_000);
        assert_eq!(a.frame(FRAME), FLAT);
        tone(&mut a, 1000.0, 0.8, 0.3);
        assert!(a.frame(FRAME).iter().any(|b| b.level == ROWS));
        (0..SIZE).for_each(|_| a.push(0.0));
        let next = a.frame(FRAME);
        assert!(next.iter().any(|b| b.level > 0 && b.peak == ROWS), "bars must fall, not vanish");
        let frames = (0..90).position(|_| a.frame(FRAME) == FLAT);
        assert!(frames.is_some_and(|n| n < 60), "{frames:?}");
    }

    #[test]
    fn quiet_music_still_moves_but_noise_does_not() {
        let mut a = Analyzer::new(48_000);
        tone(&mut a, 1000.0, 0.02, 0.3);
        assert_eq!(a.frame(FRAME).iter().map(|b| b.level).max(), Some(ROWS));
        let mut a = Analyzer::new(48_000);
        tone(&mut a, 1000.0, 0.0001, 0.3);
        assert_eq!(a.frame(FRAME).iter().map(|b| b.level).max(), Some(0));
    }

    #[test]
    fn strange_input_is_harmless() {
        for rate in [0, 8000, 384_000] {
            let mut a = Analyzer::new(rate);
            for x in [f32::NAN, f32::INFINITY, -1e30, 1.0].into_iter().cycle().take(SIZE) {
                a.push(x);
            }
            let bars = a.frame(FRAME);
            assert!(bars.iter().all(|b| b.level <= ROWS && b.peak <= ROWS && b.peak >= b.level));
        }
    }

    #[test]
    fn channels_are_mixed() {
        let floats: Vec<u8> = [1.0f32, 0.0, -0.5, -0.5].iter().flat_map(|v| v.to_le_bytes()).collect();
        assert_eq!(mix(&floats, Encoding::Float32, 2).collect::<Vec<_>>(), [0.5, -0.5]);
        let shorts: Vec<u8> = [16_384i16, -32_768].iter().flat_map(|v| v.to_le_bytes()).collect();
        assert_eq!(mix(&shorts, Encoding::Int16, 1).collect::<Vec<_>>(), [0.5, -1.0]);
        let longs = (1i32 << 30).to_le_bytes();
        assert_eq!(mix(&longs, Encoding::Int32, 1).collect::<Vec<_>>(), [0.5]);
        // An incomplete frame at the end is ignored.
        assert_eq!(mix(&floats[..13], Encoding::Float32, 2).count(), 1);
    }
}
