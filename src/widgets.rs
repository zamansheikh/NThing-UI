//! The widgets. Each one turns a `Snapshot` into a `View` holding exactly
//! what is shown, and a `View` into pixels. A widget is redrawn only when its
//! `View` changes, so an idle desktop costs next to nothing.

use crate::calendar::{Date, month_cells};
use crate::canvas::{Align, Canvas, DotDisplay};
use crate::icons;
use crate::online::{Holiday, Weather};
use crate::quotes;
use crate::spectrum::{BANDS, Bars, FLAT, ROWS};
use crate::text::{Fonts, Style};
use crate::theme::Theme;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::f32::consts::TAU;
use std::sync::Arc;
use tiny_skia::Pixmap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Clock,
    Date,
    Battery,
    Ram,
    Storage,
    Music,
    Weather,
    Photos,
    Calendar,
    Quote,
    Equalizer,
}

impl Kind {
    pub const ALL: [Kind; 11] = [
        Kind::Clock,
        Kind::Date,
        Kind::Battery,
        Kind::Ram,
        Kind::Storage,
        Kind::Music,
        Kind::Weather,
        Kind::Photos,
        Kind::Calendar,
        Kind::Quote,
        Kind::Equalizer,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Clock => "Clock",
            Kind::Date => "Date",
            Kind::Battery => "Battery",
            Kind::Ram => "Memory",
            Kind::Storage => "Storage",
            Kind::Music => "Music",
            Kind::Weather => "Weather",
            Kind::Photos => "Photos",
            Kind::Calendar => "Calendar",
            Kind::Quote => "Quote",
            Kind::Equalizer => "Equalizer",
        }
    }

    /// Where the widget starts, from the top-right corner of the free desktop
    /// area: (distance from the right edge to the widget's left, distance down).
    pub fn default_offset(self) -> (f32, f32) {
        // Two blocks of the same shape side by side, and the quote below.
        let column = |n: f32| MARGIN + CARD + n * (CARD + GAP);
        let row2 = MARGIN + WIDE_H + GAP;
        let row3 = row2 + CARD + GAP;
        let row4 = row3 + CARD + GAP;
        match self {
            Kind::Clock => (column(1.0), MARGIN),
            Kind::Date => (column(1.0), row2),
            Kind::Battery => (column(0.0), row2),
            Kind::Ram => (column(1.0), row3),
            Kind::Storage => (column(0.0), row3),
            Kind::Music => (column(3.0), MARGIN),
            Kind::Weather => (column(3.0), row2),
            Kind::Photos => (column(2.0), row2),
            Kind::Calendar => (column(3.0), row3),
            Kind::Quote => (column(1.0), row4),
            Kind::Equalizer => (column(3.0), row4),
        }
    }
}

const CARD: f32 = 180.0;
const GAP: f32 = 12.0;
const MARGIN: f32 = 24.0;
const RADIUS: f32 = 30.0;
const PAD: f32 = 18.0;
/// Width of the widgets that span two columns.
const WIDE: f32 = CARD * 2.0 + GAP;
/// Height of the clock and music widgets.
const WIDE_H: f32 = 132.0;
/// Height of the quote and equalizer widgets.
const LOW_H: f32 = 108.0;
/// Side length of the photo widget, in logical pixels.
pub const PHOTO_SIZE: f32 = CARD;
const DRIVE_ROW: f32 = 42.0;

/// Raw readings from the system.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub hour: u8,
    pub minute: u8,
    pub twelve_hour: bool,
    pub date: Date,
    /// The day a week starts with; 0 is Sunday.
    pub first_weekday: u8,
    pub battery: Battery,
    pub ram_total: u64,
    pub ram_free: u64,
    /// `None` until the first reading arrives.
    pub drives: Option<Vec<Drive>>,
    /// What is playing, if anything.
    pub track: Option<Track>,
    pub city: Option<String>,
    /// `None` while loading or offline.
    pub weather: Option<Weather>,
    pub next_holiday: Option<Holiday>,
    pub photo: Photo,
    /// Which quote to show; see `quotes::pick`.
    pub quote: u64,
    /// `None` while there is nothing to hear.
    pub bars: Option<Bars>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub can_go_back: bool,
    pub can_go_on: bool,
}

#[derive(Clone, Debug, Default)]
pub enum Photo {
    #[default]
    NoFolder,
    Loading,
    /// The folder has no picture that can be opened.
    Nothing,
    Picture(Arc<Pixmap>),
}

impl PartialEq for Photo {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            // The same picture, without comparing every pixel each second.
            (Photo::Picture(a), Photo::Picture(b)) => Arc::ptr_eq(a, b),
            _ => std::mem::discriminant(self) == std::mem::discriminant(other),
        }
    }
}

/// What a click on a widget does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    PlayPause,
    NextTrack,
    PreviousTrack,
    ChooseCity,
    ChooseFolder,
    NextPhoto,
    NextQuote,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Battery {
    /// `None` when the PC has no battery or Windows does not know the level.
    pub percent: Option<u8>,
    pub plugged_in: bool,
    pub charging: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drive {
    pub letter: char,
    pub total: u64,
    pub free: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum View {
    Clock { hour: String, minute: String, pm: Option<bool> },
    Date { month: &'static str, day: String, weekday: &'static str },
    Battery { percent: Option<u8>, status: &'static str, charging: bool },
    Ram { percent: u8, used: String },
    Storage { drives: Option<Vec<(char, u8)>> },
    Music { track: Option<Track> },
    Weather { city: Option<String>, weather: Option<Weather> },
    Photos { photo: Photo },
    Calendar { today: Date, first_weekday: u8, holiday: Option<Holiday> },
    Quote { number: u64 },
    Equalizer { bars: Bars },
}

const MONTHS: [&str; 12] = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
const WEEKDAYS: [&str; 7] = ["SUNDAY", "MONDAY", "TUESDAY", "WEDNESDAY", "THURSDAY", "FRIDAY", "SATURDAY"];

fn month_name(month: u8) -> &'static str {
    MONTHS[(month.clamp(1, 12) - 1) as usize]
}

fn used_percent(total: u64, free: u64) -> u8 {
    if total == 0 {
        return 0;
    }
    let used = total.saturating_sub(free) as f64;
    (used / total as f64 * 100.0).round() as u8
}

/// Gigabytes the way Windows counts them (1024-based).
fn gigabytes(bytes: u64) -> String {
    let gb = bytes as f64 / (1u64 << 30) as f64;
    if gb < 99.95 { format!("{gb:.1}GB") } else { format!("{gb:.0}GB") }
}

impl View {
    pub fn new(kind: Kind, s: &Snapshot) -> View {
        match kind {
            Kind::Clock => {
                let (hour, pm) =
                    if s.twelve_hour { ((s.hour + 11) % 12 + 1, Some(s.hour >= 12)) } else { (s.hour, None) };
                // A 12-hour clock leaves the first digit dark: " 9", not "09".
                let hour = if s.twelve_hour { format!("{hour:>2}") } else { format!("{hour:02}") };
                View::Clock { hour, minute: format!("{:02}", s.minute), pm }
            }
            Kind::Date => View::Date {
                month: month_name(s.date.month),
                day: format!("{:02}", s.date.day),
                weekday: WEEKDAYS[s.date.weekday() as usize],
            },
            Kind::Battery => {
                let b = s.battery;
                let status = match (b.percent, b.charging, b.plugged_in) {
                    (None, _, _) => "NO BATTERY",
                    (_, true, _) => "CHARGING",
                    (_, _, true) => "PLUGGED IN",
                    _ => "ON BATTERY",
                };
                View::Battery {
                    percent: b.percent.map(|p| p.min(100)),
                    status,
                    charging: b.percent.is_some() && b.charging,
                }
            }
            Kind::Ram => View::Ram {
                percent: used_percent(s.ram_total, s.ram_free),
                used: gigabytes(s.ram_total.saturating_sub(s.ram_free)),
            },
            Kind::Storage => View::Storage {
                drives: s
                    .drives
                    .as_ref()
                    .map(|all| all.iter().map(|d| (d.letter, used_percent(d.total, d.free))).collect()),
            },
            Kind::Music => View::Music { track: s.track.clone() },
            Kind::Weather => View::Weather { city: s.city.clone(), weather: s.weather },
            Kind::Photos => View::Photos { photo: s.photo.clone() },
            Kind::Calendar => {
                View::Calendar { today: s.date, first_weekday: s.first_weekday, holiday: s.next_holiday.clone() }
            }
            Kind::Quote => View::Quote { number: s.quote },
            Kind::Equalizer => View::Equalizer { bars: s.bars.unwrap_or(FLAT) },
        }
    }

    /// Size in logical pixels.
    pub fn size(&self) -> (f32, f32) {
        match self {
            View::Clock { .. } | View::Music { .. } => (WIDE, WIDE_H),
            View::Calendar { .. } => (WIDE, CARD),
            View::Quote { .. } | View::Equalizer { .. } => (WIDE, LOW_H),
            View::Storage { drives: Some(d) } => (CARD, CARD + d.len().saturating_sub(3) as f32 * DRIVE_ROW),
            _ => (CARD, CARD),
        }
    }

    /// What a click at (x, y), in logical pixels, should do.
    pub fn action(&self, x: f32, y: f32) -> Option<Action> {
        // Slightly larger than the drawing, so the small arrows are easy to hit.
        let near = |(cx, cy): (f32, f32), r: f32| (x - cx).hypot(y - cy) <= r;
        match self {
            View::Music { track: Some(track) } => match () {
                _ if near(PLAY, PLAY_R) => Some(Action::PlayPause),
                _ if track.can_go_back && near(BACK, 18.0) => Some(Action::PreviousTrack),
                _ if track.can_go_on && near(FORWARD, 18.0) => Some(Action::NextTrack),
                _ => None,
            },
            View::Weather { city: None, .. } => Some(Action::ChooseCity),
            View::Photos { photo: Photo::NoFolder | Photo::Nothing } => Some(Action::ChooseFolder),
            View::Photos { photo: Photo::Picture(_) } => Some(Action::NextPhoto),
            View::Quote { .. } => Some(Action::NextQuote),
            _ => None,
        }
    }

    pub fn draw(&self, t: &Theme, fonts: &mut Fonts, scale: f32) -> Canvas {
        let (w, h) = self.size();
        let mut c = Canvas::new(w, h, scale);
        match self {
            View::Clock { hour, minute, pm } => draw_clock(&mut c, t, hour, minute, *pm),
            View::Date { month, day, weekday } => draw_date(&mut c, t, month, day, weekday),
            View::Battery { percent, status, charging } => draw_battery(&mut c, t, *percent, status, *charging),
            View::Ram { percent, used } => draw_ram(&mut c, t, *percent, used),
            View::Storage { drives } => draw_storage(&mut c, t, h, drives.as_deref()),
            View::Music { track } => draw_music(&mut c, t, fonts, track.as_ref()),
            View::Weather { city, weather } => draw_weather(&mut c, t, fonts, city.as_deref(), *weather),
            View::Photos { photo } => draw_photo(&mut c, t, photo),
            View::Calendar { today, first_weekday, holiday } => {
                draw_calendar(&mut c, t, fonts, *today, *first_weekday, holiday.as_ref())
            }
            View::Quote { number } => draw_quote(&mut c, t, fonts, *number),
            View::Equalizer { bars } => draw_equalizer(&mut c, t, scale, bars),
        }
        c
    }
}

/// How many of `count` marks to light. Never empty above 0%, never full below 100%.
fn marks(percent: u8, count: usize) -> usize {
    match percent {
        0 => 0,
        100.. => count,
        p => ((p as f32 / 100.0 * count as f32).round() as usize).clamp(1, count - 1),
    }
}

fn draw_clock(c: &mut Canvas, t: &Theme, hour: &str, minute: &str, pm: Option<bool>) {
    c.round_rect(0.0, 0.0, WIDE, WIDE_H, RADIUS, t.card);
    let mid = WIDE_H / 2.0;
    let x = if pm.is_some() { WIDE / 2.0 - 14.0 } else { WIDE / 2.0 };
    const PITCH: f32 = 12.0;
    // One empty column on each side of the colon.
    let gap = c.snapped(PITCH) * 1.5;
    c.text(hour, x - gap, mid, PITCH, Align::Right, t.ink, Some(t.unlit));
    c.text(":", x, mid, PITCH, Align::Center, t.accent, None);
    c.text(minute, x + gap, mid, PITCH, Align::Left, t.ink, Some(t.unlit));
    if let Some(pm) = pm {
        let x = WIDE - 30.0;
        c.text("AM", x, mid - 33.0, 2.0, Align::Center, if pm { t.unlit } else { t.accent }, None);
        c.text("PM", x, mid + 33.0, 2.0, Align::Center, if pm { t.accent } else { t.unlit }, None);
    }
}

fn draw_date(c: &mut Canvas, t: &Theme, month: &str, day: &str, weekday: &str) {
    let mid = CARD / 2.0;
    c.circle(mid, mid, mid, t.card);
    c.text(month, mid, 39.0, 2.0, Align::Center, t.muted, None);
    c.text(day, mid, mid, 8.0, Align::Center, t.ink, Some(t.unlit));
    c.text(weekday, mid, 141.0, 2.0, Align::Center, t.accent, None);
}

fn draw_battery(c: &mut Canvas, t: &Theme, percent: Option<u8>, status: &str, charging: bool) {
    c.round_rect(0.0, 0.0, CARD, CARD, RADIUS, t.card);
    let low = percent.is_some_and(|p| p <= 20) && !charging;
    c.text("BATTERY", PAD, 27.0, 2.0, Align::Left, t.muted, None);
    let number = percent.map_or("--".to_owned(), |p| format!("{p}%"));
    c.text(&number, PAD, 67.0, 5.0, Align::Left, if low { t.accent } else { t.ink }, None);

    const BARS: usize = 10;
    let gap = 5.0;
    let width = (CARD - PAD * 2.0 - gap * (BARS - 1) as f32) / BARS as f32;
    let lit = percent.map_or(0, |p| marks(p, BARS));
    let color = if low || charging { t.accent } else { t.ink };
    for i in 0..BARS {
        let x = PAD + i as f32 * (width + gap);
        c.round_rect(x, 100.0, width, 32.0, width / 2.0, if i < lit { color } else { t.unlit });
    }
    c.text(status, PAD, 153.0, 2.0, Align::Left, if charging { t.accent } else { t.muted }, None);
}

fn draw_ram(c: &mut Canvas, t: &Theme, percent: u8, used: &str) {
    c.round_rect(0.0, 0.0, CARD, CARD, RADIUS, t.card);
    let mid = CARD / 2.0;
    const DOTS: usize = 36;
    let lit = marks(percent, DOTS);
    for i in 0..DOTS {
        let (sin, cos) = (i as f32 / DOTS as f32 * TAU).sin_cos();
        let color = if i < lit { t.accent } else { t.unlit };
        c.circle(mid + sin * 71.0, mid - cos * 71.0, 4.6, color);
    }
    c.text("RAM", mid, 60.0, 2.0, Align::Center, t.muted, None);
    c.text(&format!("{percent}%"), mid, mid, 4.0, Align::Center, t.ink, None);
    c.text(used, mid, 120.0, 2.0, Align::Center, t.muted, None);
}

fn draw_storage(c: &mut Canvas, t: &Theme, height: f32, drives: Option<&[(char, u8)]>) {
    c.round_rect(0.0, 0.0, CARD, height, RADIUS, t.card);
    c.text("STORAGE", PAD, 27.0, 2.0, Align::Left, t.muted, None);
    let Some(drives) = drives else { return };
    let (top, bottom) = (44.0, height - 10.0);
    if drives.is_empty() {
        c.text("NO DRIVES", CARD / 2.0, (top + bottom) / 2.0, 2.0, Align::Center, t.muted, None);
        return;
    }
    const DOTS: usize = 14;
    let first = top + (bottom - top - drives.len() as f32 * DRIVE_ROW) / 2.0;
    for (row, (letter, percent)) in drives.iter().enumerate() {
        let y = first + row as f32 * DRIVE_ROW;
        c.text(&format!("{letter}:"), PAD, y + 12.0, 2.0, Align::Left, t.ink, None);
        let number = if *percent >= 90 { t.accent } else { t.ink };
        c.text(&format!("{percent}%"), CARD - PAD, y + 12.0, 2.0, Align::Right, number, None);
        let lit = marks(*percent, DOTS);
        let step = (CARD - PAD * 2.0 - 8.0) / (DOTS - 1) as f32;
        for i in 0..DOTS {
            let color = if i < lit { t.accent } else { t.unlit };
            c.circle(PAD + 4.0 + i as f32 * step, y + 30.0, 4.0, color);
        }
    }
}

/// Centres of the music buttons.
const PLAY: (f32, f32) = (66.0, WIDE_H / 2.0);
const PLAY_R: f32 = 38.0;
const BACK: (f32, f32) = (136.0, 98.0);
const FORWARD: (f32, f32) = (176.0, 98.0);

fn draw_music(c: &mut Canvas, t: &Theme, fonts: &mut Fonts, track: Option<&Track>) {
    c.round_rect(0.0, 0.0, WIDE, WIDE_H, RADIUS, t.card);
    let (x, y) = PLAY;
    c.circle(x, y, PLAY_R, if track.is_some() { t.accent } else { t.unlit });
    if track.is_some_and(|m| m.playing) {
        c.round_rect(x - 12.0, y - 14.0, 8.0, 28.0, 2.0, t.card);
        c.round_rect(x + 4.0, y - 14.0, 8.0, 28.0, 2.0, t.card);
    } else {
        c.polygon(&[(x - 9.0, y - 15.0), (x + 16.0, y), (x - 9.0, y + 15.0)], t.card);
    }
    let left = 124.0;
    let Some(track) = track else {
        c.text("NOTHING PLAYING", left, y, 2.0, Align::Left, t.muted, None);
        return;
    };
    let width = WIDE - PAD - left;
    let title = Style { size: 18.0, line: 24.0, bold: true, max_lines: 1, color: t.ink };
    let artist = Style { size: 14.0, line: 19.0, bold: false, max_lines: 1, color: t.muted };
    c.paragraph(fonts, &track.title, left, 22.0, width, title);
    c.paragraph(fonts, &track.artist, left, 48.0, width, artist);
    for ((x, y), direction, enabled) in [(BACK, -1.0, track.can_go_back), (FORWARD, 1.0, track.can_go_on)] {
        let color = if enabled { t.ink } else { t.unlit };
        c.polygon(&[(x - 7.0 * direction, y - 9.0), (x + 7.0 * direction, y), (x - 7.0 * direction, y + 9.0)], color);
        c.round_rect(x + 8.5 * direction - 1.5, y - 9.0, 3.0, 18.0, 1.0, color);
    }
    let status = if track.playing { "PLAYING" } else { "PAUSED" };
    let color = if track.playing { t.accent } else { t.muted };
    c.text(status, WIDE - PAD, BACK.1, 2.0, Align::Right, color, None);
}

/// A widget that still needs something from the user.
fn draw_request(c: &mut Canvas, t: &Theme, icon: &icons::Icon, lines: [&str; 2]) {
    c.round_rect(0.0, 0.0, CARD, CARD, RADIUS, t.card);
    let mid = CARD / 2.0;
    c.icon(icon, mid, 60.0, 5.0, t.muted, t.accent);
    c.text(lines[0], mid, 112.0, 2.0, Align::Center, t.ink, None);
    c.text(lines[1], mid, 136.0, 2.0, Align::Center, t.accent, None);
}

fn draw_weather(c: &mut Canvas, t: &Theme, fonts: &mut Fonts, city: Option<&str>, weather: Option<Weather>) {
    let Some(city) = city else {
        return draw_request(c, t, icons::PIN, ["WEATHER", "SET CITY"]);
    };
    c.round_rect(0.0, 0.0, CARD, CARD, RADIUS, t.card);
    let name = Style { size: 14.0, line: 18.0, bold: true, max_lines: 1, color: t.muted };
    c.paragraph(fonts, city, PAD, 17.0, CARD - PAD * 2.0, name);
    let Some(w) = weather else {
        c.text("--", PAD, 72.0, 5.0, Align::Left, t.ink, None);
        c.text("NO DATA YET", PAD, 153.0, 2.0, Align::Left, t.muted, None);
        return;
    };
    c.text(&format!("{}°", w.degrees), PAD, 72.0, 5.0, Align::Left, t.ink, None);
    c.icon(icons::weather(w.sky, w.daytime), CARD - PAD - 22.0, 72.0, 4.0, t.ink, t.accent);
    c.text(w.label, PAD, 125.0, 2.0, Align::Left, t.accent, None);
    c.text(&format!("H {}°", w.high), PAD, 153.0, 2.0, Align::Left, t.muted, None);
    c.text(&format!("L {}°", w.low), CARD - PAD, 153.0, 2.0, Align::Right, t.muted, None);
}

fn draw_photo(c: &mut Canvas, t: &Theme, photo: &Photo) {
    match photo {
        Photo::NoFolder => draw_request(c, t, icons::PICTURE, ["PHOTOS", "SET FOLDER"]),
        Photo::Nothing => draw_request(c, t, icons::PICTURE, ["NO PHOTOS", "SET FOLDER"]),
        Photo::Loading => draw_request(c, t, icons::PICTURE, ["PHOTOS", "LOADING"]),
        Photo::Picture(picture) => {
            // Behind pictures with transparent parts; inset so it never shows at the edge.
            c.round_rect(1.0, 1.0, CARD - 2.0, CARD - 2.0, RADIUS - 1.0, t.card);
            c.picture(CARD, RADIUS, picture);
        }
    }
}

fn draw_calendar(
    c: &mut Canvas,
    t: &Theme,
    fonts: &mut Fonts,
    today: Date,
    first_weekday: u8,
    holiday: Option<&Holiday>,
) {
    c.round_rect(0.0, 0.0, WIDE, CARD, RADIUS, t.card);
    let cell = |col: u8, row: u8| (33.0 + col as f32 * 31.0, 27.0 + row as f32 * 21.0);
    for col in 0..7 {
        let name = WEEKDAYS[((first_weekday + col) % 7) as usize];
        let (x, y) = cell(col, 0);
        c.text(&name[..1], x, y, 2.0, Align::Center, t.muted, None);
    }
    for (day, col, row) in month_cells(today, first_weekday) {
        let (x, y) = cell(col, row + 1);
        let is_today = day == today.day;
        if is_today {
            c.circle(x, y, 14.0, t.accent);
        }
        c.text(&day.to_string(), x, y, 2.0, Align::Center, if is_today { t.card } else { t.ink }, None);
    }

    let left = 254.0;
    c.text(month_name(today.month), left, 34.0, 4.0, Align::Left, t.ink, None);
    c.text(&today.year.to_string(), left, 64.0, 2.0, Align::Left, t.muted, None);
    let Some(holiday) = holiday else { return };
    let date = holiday.date;
    let when = if date == today { "TODAY".to_owned() } else { format!("{} {}", date.day, month_name(date.month)) };
    c.text(&when, left, 98.0, 2.0, Align::Left, t.accent, None);
    let name = Style { size: 13.0, line: 17.0, bold: false, max_lines: 3, color: t.ink };
    c.paragraph(fonts, &holiday.name, left, 110.0, WIDE - PAD - left, name);
}

fn draw_quote(c: &mut Canvas, t: &Theme, fonts: &mut Fonts, number: u64) {
    c.round_rect(0.0, 0.0, WIDE, LOW_H, RADIUS, t.card);
    let quote = quotes::pick(number);
    let text = Style { size: 14.0, line: 19.0, bold: false, max_lines: 3, color: t.ink };
    c.paragraph(fonts, quote.text, PAD + 4.0, 15.0, WIDE - (PAD + 4.0) * 2.0, text);
    c.text(quote.author, PAD + 4.0, 86.0, 2.0, Align::Left, t.accent, None);
}

fn draw_equalizer(c: &mut Canvas, t: &Theme, scale: f32, bars: &Bars) {
    thread_local! {
        /// Kept for the theme and scale it was made for.
        static DISPLAY: RefCell<Option<(Theme, f32, DotDisplay)>> = const { RefCell::new(None) };
    }
    DISPLAY.with_borrow_mut(|kept| {
        if kept.as_ref().is_none_or(|(theme, s, _)| (theme, *s) != (t, scale)) {
            let grid = (BANDS, ROWS as usize);
            let colors = [t.unlit, t.ink, t.accent];
            let display = DotDisplay::new((WIDE, LOW_H), scale, grid, 9.0, &colors, |c| {
                c.round_rect(0.0, 0.0, WIDE, LOW_H, RADIUS, t.card);
            });
            *kept = Some((*t, scale, display));
        }
        let (_, _, display) = kept.as_ref().expect("made above");
        c.pixmap = display.show(|col, row| {
            let (bar, height) = (bars[col], ROWS as usize - row);
            match () {
                _ if height == bar.peak as usize => 2,
                _ if height <= bar.level as usize => 1,
                _ => 0,
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::Sky;
    use crate::spectrum::Bar;
    use tiny_skia::Color;

    fn at(hour: u8, minute: u8, twelve_hour: bool) -> View {
        View::new(Kind::Clock, &Snapshot { hour, minute, twelve_hour, ..Default::default() })
    }

    #[test]
    fn clock_formats_both_styles() {
        let clock = |h: &str, m: &str, pm| View::Clock { hour: h.into(), minute: m.into(), pm };
        assert_eq!(at(0, 5, false), clock("00", "05", None));
        assert_eq!(at(17, 28, false), clock("17", "28", None));
        assert_eq!(at(0, 5, true), clock("12", "05", Some(false)));
        assert_eq!(at(9, 5, true), clock(" 9", "05", Some(false)));
        assert_eq!(at(12, 0, true), clock("12", "00", Some(true)));
        assert_eq!(at(23, 59, true), clock("11", "59", Some(true)));
    }

    #[test]
    fn battery_states() {
        let status = |percent, plugged_in, charging| {
            let battery = Battery { percent, plugged_in, charging };
            match View::new(Kind::Battery, &Snapshot { battery, ..Default::default() }) {
                View::Battery { status, .. } => status,
                _ => unreachable!(),
            }
        };
        assert_eq!(status(Some(50), false, false), "ON BATTERY");
        assert_eq!(status(Some(50), true, true), "CHARGING");
        assert_eq!(status(Some(100), true, false), "PLUGGED IN");
        assert_eq!(status(None, true, false), "NO BATTERY");
    }

    #[test]
    fn gauges_only_look_empty_or_full_when_they_are() {
        assert_eq!(marks(0, 10), 0);
        assert_eq!(marks(1, 10), 1);
        assert_eq!(marks(50, 10), 5);
        assert_eq!(marks(99, 10), 9);
        assert_eq!(marks(100, 10), 10);
    }

    #[test]
    fn percentages_and_sizes() {
        assert_eq!(used_percent(0, 0), 0);
        assert_eq!(used_percent(100, 36), 64);
        assert_eq!(used_percent(100, 200), 0);
        assert_eq!(gigabytes(8_482_560_410), "7.9GB");
        assert_eq!(gigabytes(137_438_953_472), "128GB");
    }

    /// Every widget in unusual states: long names, extreme numbers, no data.
    fn stress_cases() -> Vec<Snapshot> {
        let drive = |letter, free| Drive { letter, total: 100, free };
        let long = "An extraordinarily long name that goes on and on, বাংলা গানের শিরোনাম";
        let date = |day| Date { year: 2026, month: 9, day };
        let mut cases: Vec<_> = (0..quotes::pick_count())
            .map(|quote| Snapshot {
                date: date(24 + (quote % 7) as u8),
                hour: 22,
                minute: 48,
                twelve_hour: quote % 2 == 0,
                quote,
                ..Default::default()
            })
            .collect();
        for (percent, plugged_in, charging) in
            [(Some(100), true, false), (Some(8), false, false), (Some(100), true, true), (None, true, false)]
        {
            cases.push(Snapshot {
                battery: Battery { percent, plugged_in, charging },
                ram_total: 256 << 30,
                drives: Some(vec![drive('C', 0), drive('D', 50), drive('E', 99), drive('F', 0), drive('G', 1)]),
                date: date(30),
                track: Some(Track {
                    title: long.into(),
                    artist: long.into(),
                    playing: charging,
                    can_go_back: true,
                    can_go_on: false,
                }),
                city: Some(long.into()),
                weather: Some(Weather {
                    degrees: -128,
                    high: 129,
                    low: -118,
                    daytime: charging,
                    sky: Sky::Storm,
                    label: "THUNDERSTORM",
                }),
                next_holiday: Some(Holiday { date: date(30), name: long.into() }),
                ..Default::default()
            });
        }
        cases
    }

    #[test]
    fn text_stays_inside_the_card_at_every_scale() {
        let mut fonts = Fonts::load(None);
        let mut checked = std::collections::HashSet::new();
        for s in &stress_cases() {
            for kind in Kind::ALL {
                let view = View::new(kind, s);
                if !checked.insert(format!("{view:?}")) {
                    continue;
                }
                for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 3.0] {
                    let c = view.draw(&Theme::light(), &mut fonts, scale);
                    let Some(b) = c.text_bounds else { continue };
                    let pad = 13.0 * scale;
                    let (w, h) = (c.pixmap.width() as f32, c.pixmap.height() as f32);
                    assert!(
                        b.left() >= pad && b.top() >= pad && b.right() <= w - pad && b.bottom() <= h - pad,
                        "{view:?} at {scale}: {b:?} in {w}x{h}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_equalizer_shows_its_bars_after_theme_and_scale_changes() {
        let mut fonts = Fonts::load(None);
        let mut bars = FLAT;
        bars[0] = Bar { level: 3, peak: 5 };
        for (theme, scale) in
            [(Theme::dark(), 1.0), (Theme::light(), 1.0), (Theme::light(), 1.25), (Theme::dark(), 2.0)]
        {
            let c = View::Equalizer { bars }.draw(&theme, &mut fonts, scale);
            assert_eq!((c.pixmap.width(), c.pixmap.height()), ((WIDE * scale) as u32, (LOW_H * scale) as u32));
            let pitch = (9.0 * scale).floor();
            let left = (WIDE * scale - BANDS as f32 * pitch) / 2.0;
            let bottom = (LOW_H * scale + ROWS as f32 * pitch) / 2.0;
            let dot = |col: f32, height: f32| {
                let at = |v: f32| v.round() as u32;
                let p = c.pixmap.pixel(at(left + (col + 0.5) * pitch - 0.5), at(bottom - (height - 0.5) * pitch - 0.5));
                let p = p.unwrap().demultiply();
                Color::from_rgba8(p.red(), p.green(), p.blue(), p.alpha())
            };
            assert_eq!([dot(0.0, 1.0), dot(0.0, 3.0)], [theme.ink; 2], "{scale}");
            assert_eq!([dot(0.0, 4.0), dot(0.0, 5.0), dot(1.0, 1.0)], [theme.unlit, theme.accent, theme.unlit]);
        }
    }

    #[test]
    fn clicks_reach_the_right_button() {
        let track = |can_go_on| Track { can_go_back: true, can_go_on, ..Default::default() };
        let music = |on| View::Music { track: Some(track(on)) };
        let click = |view: &View, (x, y): (f32, f32)| view.action(x, y);
        assert_eq!(click(&music(true), PLAY), Some(Action::PlayPause));
        assert_eq!(click(&music(true), BACK), Some(Action::PreviousTrack));
        assert_eq!(click(&music(true), FORWARD), Some(Action::NextTrack));
        assert_eq!(click(&music(false), FORWARD), None);
        assert_eq!(click(&music(true), (300.0, 30.0)), None);
        assert_eq!(click(&View::Music { track: None }, PLAY), None);

        let s = Snapshot::default();
        assert_eq!(View::new(Kind::Weather, &s).action(9.0, 9.0), Some(Action::ChooseCity));
        assert_eq!(View::new(Kind::Photos, &s).action(9.0, 9.0), Some(Action::ChooseFolder));
        assert_eq!(View::new(Kind::Clock, &s).action(9.0, 9.0), None);
    }

    #[test]
    fn default_positions_do_not_overlap() {
        let s = Snapshot { drives: Some(vec![Drive { letter: 'C', total: 1, free: 0 }]), ..Default::default() };
        let rects: Vec<_> = Kind::ALL
            .iter()
            .map(|&k| {
                let ((right, y), (w, h)) = (k.default_offset(), View::new(k, &s).size());
                (-right, y, -right + w, y + h)
            })
            .collect();
        for (i, a) in rects.iter().enumerate() {
            assert!(a.2 <= -MARGIN);
            for b in &rects[..i] {
                assert!(a.0 >= b.2 || b.0 >= a.2 || a.1 >= b.3 || b.1 >= a.3, "{a:?} overlaps {b:?}");
            }
        }
    }
}
