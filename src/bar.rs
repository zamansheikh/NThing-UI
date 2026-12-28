//! The taskbar: which apps it shows, where everything goes and how it looks.

use crate::canvas::{Align, Canvas};
use crate::icons;
use crate::screen::Area;
use crate::theme::Theme;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tiny_skia::{Color, ColorU8, IntSize, Pixmap};

/// An app the user keeps on the taskbar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    /// Tells apps apart: the id an app gives itself, or the path of its program.
    pub key: String,
    pub name: String,
    /// What to open to start it.
    pub target: String,
}

/// An open window and the app it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenWindow {
    pub id: isize,
    pub title: String,
    pub app: Pin,
}

/// One button: an app with all its windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub app: Pin,
    pub pinned: bool,
    /// Ids and titles; empty when the app is not running.
    pub windows: Vec<(isize, String)>,
}

/// Pinned apps come first, then the others in the order they were opened.
/// `order` remembers that between calls, because Windows lists windows by which
/// was used last, and buttons must not jump around.
pub fn arrange(pins: &[Pin], open: &[OpenWindow], order: &mut Vec<String>) -> Vec<Group> {
    let is_pinned = |key: &str| pins.iter().any(|p| p.key == key);
    order.retain(|key| open.iter().any(|w| w.app.key == *key) && !is_pinned(key));
    let mut sorted: Vec<_> = open.iter().collect();
    sorted.sort_by_key(|w| w.id);
    for w in &sorted {
        if !is_pinned(&w.app.key) && !order.contains(&w.app.key) {
            order.push(w.app.key.clone());
        }
    }
    let group = |app: Pin, pinned| {
        let own = sorted.iter().filter(|w| w.app.key == app.key);
        Group { windows: own.map(|w| (w.id, w.title.clone())).collect(), app, pinned }
    };
    let others = order.iter().filter_map(|key| open.iter().find(|w| w.app.key == *key)).map(|w| w.app.clone());
    pins.iter().cloned().map(|p| group(p, true)).chain(others.map(|a| group(a, false))).collect()
}

/// True if a window fills the whole monitor, like a game or a film. A maximised
/// window does not: it leaves the taskbar's space free.
pub fn is_full_screen(window: Area, monitor: Area) -> bool {
    window.left <= monitor.left
        && window.top <= monitor.top
        && window.right >= monitor.right
        && window.bottom >= monitor.bottom
}

/// Makes a picture from the pixels of a Windows bitmap, which come as blue,
/// green, red and transparency. `None` if there is nothing on it.
pub fn from_windows(mut pixels: Vec<u8>, size: IntSize) -> Option<Pixmap> {
    if pixels.iter().all(|&b| b == 0) {
        return None;
    }
    // Old icons come without transparency: then everything drawn is solid.
    let no_alpha = pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
    for p in pixels.as_chunks_mut::<4>().0 {
        let alpha = if no_alpha && *p != [0; 4] { 255 } else { p[3] };
        *p = [p[2].min(alpha), p[1].min(alpha), p[0].min(alpha), alpha];
    }
    Pixmap::from_vec(pixels, size)
}

/// Turns an app's icon grey so it suits the theme, keeping it visible: a dark
/// icon on a dark taskbar is shown inverted.
pub fn monochrome(icon: &Pixmap, theme: &Theme) -> Pixmap {
    let light = |c: ColorU8| (0.2126 * c.red() as f32 + 0.7152 * c.green() as f32 + 0.0722 * c.blue() as f32) / 255.0;
    let pixels = || icon.pixels().iter().map(|p| p.demultiply());
    let (sum, weight) = pixels().fold((0.0, 0.0), |(sum, weight), c| {
        let a = c.alpha() as f32;
        (sum + light(c) * a, weight + a)
    });
    let average = if weight > 0.0 { sum / weight } else { 0.5 };
    let card = light(theme.card.to_color_u8());
    let invert = (average - card).abs() < 0.3;

    let mut out = icon.clone();
    for (to, from) in out.pixels_mut().iter_mut().zip(pixels()) {
        let l = if invert { 1.0 - light(from) } else { light(from) };
        let v = (l * 255.0).round() as u8;
        *to = ColorU8::from_rgba(v, v, v, from.alpha()).premultiply();
    }
    out
}

#[derive(Clone, Debug)]
pub struct Button {
    /// `None` shows the first letter of the name.
    pub icon: Option<Arc<Pixmap>>,
    pub name: String,
    pub windows: usize,
    pub active: bool,
    /// The app asks to be looked at.
    pub attention: bool,
}

impl PartialEq for Button {
    fn eq(&self, other: &Self) -> bool {
        let same_icon = match (&self.icon, &other.icon) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        let state = |b: &Button| (b.windows, b.active, b.attention);
        same_icon && state(self) == state(other) && self.name == other.name
    }
}

/// Everything the bar shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bar {
    /// Size in logical pixels.
    pub width: f32,
    pub height: f32,
    pub apps: Vec<Button>,
    /// Percent, and whether it is muted. `None` without speakers.
    pub volume: Option<(u8, bool)>,
    /// Percent, and whether it is charging. `None` without a battery.
    pub battery: Option<(u8, bool)>,
    pub time: String,
    pub hover: Option<Target>,
}

/// Something on the bar that can be clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Start,
    Search,
    App(usize),
    /// The apps that do not fit.
    More,
    /// Brings back the Windows taskbar for a moment, for its small icons.
    WindowsTaskbar,
    Volume,
    Battery,
    Clock,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub target: Target,
    pub x: f32,
    pub width: f32,
}

const GAP: f32 = 6.0;
const EDGE: f32 = 12.0;
/// Free space kept between the apps and the status area.
const APART: f32 = 24.0;
const ICON: f32 = 22.0;

/// Side length of app icons in device pixels.
pub fn icon_size(scale: f32) -> u32 {
    (ICON * scale).round() as u32
}

impl Bar {
    /// Diameter of the round buttons.
    fn button(&self) -> f32 {
        (self.height - 6.0).clamp(20.0, 40.0)
    }

    /// Volume, battery and clock share one pill at the right.
    fn status(&self) -> Vec<Spot> {
        let clock = crate::dots::text_columns(&self.time) as f32 * 2.0 + 30.0;
        let mut parts = vec![(Target::Clock, clock)];
        parts.extend(self.battery.map(|_| (Target::Battery, 42.0)));
        parts.extend(self.volume.map(|_| (Target::Volume, 40.0)));
        let mut x = self.width - EDGE;
        let spots = parts.into_iter().map(|(target, width)| {
            x -= width;
            Spot { target, x, width }
        });
        spots.collect()
    }

    /// Where everything is, for drawing and for clicks.
    pub fn spots(&self) -> Vec<Spot> {
        let d = self.button();
        let mut spots = self.status();
        let status_left = spots.last().map_or(self.width, |s| s.x);
        spots.push(Spot { target: Target::WindowsTaskbar, x: status_left - GAP - d, width: d });

        // Start, search and the apps, in the middle if there is room.
        let limit = status_left - GAP - d - APART;
        let fits = (((limit - EDGE + GAP) / (d + GAP)) as usize).max(3);
        let mut middle = vec![Target::Start, Target::Search];
        if middle.len() + self.apps.len() <= fits {
            middle.extend((0..self.apps.len()).map(Target::App));
        } else {
            middle.extend((0..fits - 3).map(Target::App));
            middle.push(Target::More);
        }
        let length = middle.len() as f32 * (d + GAP) - GAP;
        let left = ((self.width - length) / 2.0).min(limit - length).max(EDGE);
        let place = |(i, target)| Spot { target, x: left + i as f32 * (d + GAP), width: d };
        spots.extend(middle.into_iter().enumerate().map(place));
        spots
    }

    /// Apps behind the "more" button.
    pub fn hidden_apps(&self) -> std::ops::Range<usize> {
        let shown = self.spots().iter().filter(|s| matches!(s.target, Target::App(_))).count();
        shown..self.apps.len()
    }

    pub fn target_at(&self, x: f32) -> Option<Target> {
        self.spots().into_iter().find(|s| (s.x..s.x + s.width).contains(&x)).map(|s| s.target)
    }

    pub fn draw(&self, t: &Theme, scale: f32) -> Canvas {
        let mut c = Canvas::new(self.width, self.height, scale);
        let (d, mid) = (self.button(), self.height / 2.0);
        let top = mid - d / 2.0;

        let status = self.status();
        if let (Some(first), Some(last)) = (status.last(), status.first()) {
            c.round_rect(first.x, top, last.x + last.width - first.x, d, d / 2.0, t.card);
        }
        for spot in self.spots() {
            let (x, hovered) = (spot.x + spot.width / 2.0, self.hover == Some(spot.target));
            let in_status = matches!(spot.target, Target::Volume | Target::Battery | Target::Clock);
            if !in_status {
                c.circle(x, mid, d / 2.0, if hovered { t.unlit } else { t.card });
            } else if hovered {
                c.round_rect(spot.x + 2.0, top + 3.0, spot.width - 4.0, d - 6.0, d / 2.0, t.unlit);
            }
            match spot.target {
                Target::Start => c.icon(icons::START, x, mid, 2.0, t.ink, t.accent),
                Target::Search => c.icon(icons::SEARCH, x, mid, 2.0, t.ink, t.accent),
                Target::WindowsTaskbar => c.icon(icons::UP, x, mid, 2.0, t.ink, t.accent),
                Target::App(i) => self.draw_app(&mut c, t, &self.apps[i], x, mid, d),
                Target::More => {
                    c.text(&format!("+{}", self.hidden_apps().len().min(99)), x, mid, 2.0, Align::Center, t.ink, None)
                }
                Target::Volume => {
                    let (percent, muted) = self.volume.unwrap_or_default();
                    let icon = if muted || percent == 0 { icons::MUTED } else { icons::SPEAKER };
                    c.icon(icon, x + 2.0, mid, 2.0, t.ink, t.accent);
                }
                Target::Battery => {
                    let (percent, charging) = self.battery.unwrap_or_default();
                    let (w, h) = (26.0, 13.0);
                    let left = x - w / 2.0 - 1.0;
                    c.round_rect(left, mid - h / 2.0, w, h, 4.0, if hovered { t.card } else { t.unlit });
                    c.round_rect(left + w + 1.0, mid - 2.5, 2.0, 5.0, 1.0, t.muted);
                    let color = if charging || percent <= 20 { t.accent } else { t.ink };
                    let filled = ((w - 4.0) * percent.min(100) as f32 / 100.0).max(2.0);
                    c.round_rect(left + 2.0, mid - h / 2.0 + 2.0, filled, h - 4.0, 2.0, color);
                }
                Target::Clock => c.text(&self.time, x, mid, 2.0, Align::Center, t.ink, None),
            }
        }
        c
    }

    fn draw_app(&self, c: &mut Canvas, t: &Theme, app: &Button, x: f32, mid: f32, d: f32) {
        let lift = if app.windows > 0 { 2.0 } else { 0.0 };
        match &app.icon {
            Some(icon) => c.image(icon, x, mid - lift, ICON),
            None => {
                let first = app.name.chars().find(|c| c.is_ascii_alphanumeric()).unwrap_or('/');
                c.text(&first.to_string(), x, mid - lift, 2.0, Align::Center, t.ink, None);
            }
        }
        // One mark per window, up to three.
        let y = mid + d / 2.0 - 4.5;
        let marks = app.windows.min(3);
        let color: Color = if app.active || app.attention { t.accent } else { t.muted };
        for i in 0..marks {
            c.circle(x + (i as f32 - (marks as f32 - 1.0) / 2.0) * 5.0, y, 1.6, color);
        }
        if app.attention {
            c.circle(x + d * 0.36, mid - d * 0.36, 3.5, t.accent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(key: &str) -> Pin {
        Pin { key: key.into(), name: key.to_uppercase(), target: format!("{key}.exe") }
    }

    fn window(id: isize, key: &str) -> OpenWindow {
        OpenWindow { id, title: format!("{key} {id}"), app: app(key) }
    }

    fn keys(groups: &[Group]) -> Vec<(&str, usize)> {
        groups.iter().map(|g| (g.app.key.as_str(), g.windows.len())).collect()
    }

    #[test]
    fn apps_are_grouped_and_stay_in_place() {
        let mut order = vec![];
        let pins = [app("mail"), app("web")];
        let open = [window(5, "web"), window(9, "notes"), window(2, "web"), window(7, "game")];
        let groups = arrange(&pins, &open, &mut order);
        assert_eq!(keys(&groups), [("mail", 0), ("web", 2), ("game", 1), ("notes", 1)]);
        assert_eq!(groups[1].windows, [(2, "web 2".to_owned()), (5, "web 5".to_owned())]);
        assert!(groups[0].pinned && !groups[2].pinned);

        // Windows lists them differently after a click, and a new one opens.
        let open = [window(1, "paint"), window(9, "notes"), window(7, "game")];
        assert_eq!(
            keys(&arrange(&pins, &open, &mut order)),
            [("mail", 0), ("web", 0), ("game", 1), ("notes", 1), ("paint", 1)]
        );
        // Pinning a running app moves it to the pins, once.
        let pins = [app("notes")];
        assert_eq!(keys(&arrange(&pins, &open, &mut order)), [("notes", 1), ("game", 1), ("paint", 1)]);
        // Closed apps leave; unpinned ones come back at the end.
        assert_eq!(keys(&arrange(&[], &open[1..2], &mut order)), [("notes", 1)]);
        assert_eq!(order, ["notes"]);
    }

    fn bar(width: f32, apps: usize) -> Bar {
        let button = Button { icon: None, name: "App".into(), windows: 1, active: false, attention: false };
        Bar {
            width,
            height: 48.0,
            apps: vec![button; apps],
            volume: Some((64, false)),
            battery: Some((82, false)),
            time: "12:28 PM".into(),
            hover: None,
        }
    }

    #[test]
    fn everything_fits_on_any_screen_without_overlap() {
        for width in [640.0, 800.0, 1097.0, 1280.0, 1536.0, 1920.0, 3840.0] {
            for apps in [0, 1, 5, 12, 40, 200] {
                let b = bar(width, apps);
                let mut spots = b.spots();
                spots.sort_by(|a, b| a.x.total_cmp(&b.x));
                assert!(spots[0].x >= EDGE - 0.01, "{width} {apps}: {:?}", spots[0]);
                let last = spots.last().unwrap();
                assert!(last.x + last.width <= width - EDGE + 0.01);
                for pair in spots.windows(2) {
                    assert!(pair[0].x + pair[0].width <= pair[1].x + 0.01, "{width} {apps}: {pair:?}");
                }
                let shown = spots.iter().filter(|s| matches!(s.target, Target::App(_))).count();
                assert_eq!(shown + b.hidden_apps().len(), apps, "every app is reachable");
                assert_eq!(b.hidden_apps().is_empty(), !spots.iter().any(|s| s.target == Target::More));
            }
        }
    }

    #[test]
    fn the_apps_are_centred_when_there_is_room() {
        let b = bar(1920.0, 5);
        let spots = b.spots();
        let find = |t| *spots.iter().find(|s| s.target == t).unwrap();
        let (first, last) = (find(Target::Start), find(Target::App(4)));
        assert!(((first.x + last.x + last.width) / 2.0 - 960.0).abs() < 0.01);
    }

    #[test]
    fn clicks_find_their_target() {
        let b = bar(1536.0, 3);
        for s in b.spots() {
            assert_eq!(b.target_at(s.x + s.width / 2.0), Some(s.target));
        }
        assert_eq!(b.target_at(2.0), None);
        let without = Bar { volume: None, battery: None, ..b };
        assert!(without.spots().iter().all(|s| !matches!(s.target, Target::Volume | Target::Battery)));
    }

    #[test]
    fn full_screen_is_not_the_same_as_maximised() {
        let monitor = Area { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert!(is_full_screen(monitor, monitor));
        assert!(is_full_screen(Area { left: -8, top: -8, right: 1928, bottom: 1088 }, monitor));
        assert!(!is_full_screen(Area { left: -8, top: -8, right: 1928, bottom: 1040 }, monitor));
        assert!(!is_full_screen(Area { left: 1920, top: 0, right: 3840, bottom: 1080 }, monitor));
    }

    #[test]
    fn reads_windows_pixels() {
        let size = IntSize::from_wh(2, 1).unwrap();
        let rgba = |bytes: [u8; 8]| from_windows(bytes.to_vec(), size).map(|p| p.data().to_vec());
        // Blue, green, red, alpha; the second pixel is half transparent.
        assert_eq!(rgba([10, 20, 30, 255, 5, 6, 7, 128]), Some(vec![30, 20, 10, 255, 7, 6, 5, 128]));
        // Without any transparency, drawn pixels are solid and the rest is clear.
        assert_eq!(rgba([10, 20, 30, 0, 0, 0, 0, 0]), Some(vec![30, 20, 10, 255, 0, 0, 0, 0]));
        // Colours brighter than their alpha allows would be invalid.
        assert_eq!(rgba([255, 255, 255, 100, 0, 0, 0, 0]), Some(vec![100, 100, 100, 100, 0, 0, 0, 0]));
        assert_eq!(rgba([0; 8]), None);
    }

    #[test]
    fn icons_stay_visible_in_both_themes() {
        for theme in [Theme::dark(), Theme::light()] {
            for shade in [0u8, 60, 128, 200, 255] {
                let mut icon = Pixmap::new(4, 4).unwrap();
                icon.fill(Color::from_rgba8(shade, shade, shade, 255));
                icon.pixels_mut()[0] = tiny_skia::PremultipliedColorU8::TRANSPARENT;
                let grey = monochrome(&icon, &theme);
                assert_eq!(grey.pixels()[0].alpha(), 0);
                let distance = (grey.pixels()[5].red() as i32 - (theme.card.red() * 255.0) as i32).abs();
                assert!(distance >= 60, "{shade} on {:?}: {distance}", theme.card);
            }
        }
        let empty = Pixmap::new(2, 2).unwrap();
        assert_eq!(monochrome(&empty, &Theme::dark()), empty);
    }

    #[test]
    fn draws_at_every_scale() {
        for (scale, height) in [(1.0, 48.0), (1.25, 48.0), (1.5, 40.0), (2.0, 30.0)] {
            let c = Bar { height, ..bar(900.0, 30) }.draw(&Theme::dark(), scale);
            assert_eq!((c.pixmap.width(), c.pixmap.height()), ((900.0 * scale) as u32, (height * scale) as u32));
            // The gaps stay clear, so the desktop shows through.
            assert_eq!(c.pixmap.pixel(2, 2).unwrap().alpha(), 0);
        }
    }
}
