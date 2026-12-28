//! Settings: which widgets are on, where they are, and the theme.

use crate::bar::Pin;
use crate::online::City;
use crate::wallpaper::Design;
use crate::widgets::Kind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    /// Follow the light or dark setting in Windows.
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Placement {
    pub visible: bool,
    /// Top-left corner in screen pixels. `None` until the widget is dragged.
    pub position: Option<(i32, i32)>,
}

impl Default for Placement {
    fn default() -> Self {
        Placement { visible: true, position: None }
    }
}

/// What was on the desktop before our wallpaper.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OldWallpaper {
    /// The id of each screen and its picture; empty for a plain colour.
    pub pictures: Vec<(String, String)>,
    /// How pictures are fitted, as Windows numbers it.
    pub position: i32,
    pub slideshow: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub theme: ThemeChoice,
    /// For weather and holidays. Without it the program never goes online.
    pub city: Option<City>,
    pub photo_folder: Option<PathBuf>,
    /// `None` leaves the wallpaper alone.
    pub wallpaper: Option<Design>,
    /// The user's own, while one of ours is shown.
    pub old_wallpaper: Option<OldWallpaper>,
    /// Whether our taskbar replaces the one of Windows.
    pub taskbar: bool,
    /// Apps that stay on the taskbar.
    pub pins: Vec<Pin>,
    pub widgets: BTreeMap<Kind, Placement>,
}

impl Config {
    pub fn get(&self, kind: Kind) -> Placement {
        self.widgets.get(&kind).cloned().unwrap_or_default()
    }

    pub fn edit(&mut self, kind: Kind) -> &mut Placement {
        self.widgets.entry(kind).or_default()
    }

    /// A missing file means a first run. A damaged one is kept as `.bad` for
    /// inspection, and the defaults are used.
    pub fn load(path: &Path) -> Config {
        let Ok(text) = fs::read_to_string(path) else {
            return Config::default();
        };
        serde_json::from_str(&text).unwrap_or_else(|_| {
            let _ = fs::rename(path, path.with_extension("bad"));
            Config::default()
        })
    }

    /// Writes a new file and swaps it in, so a crash cannot leave half a file.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let temp = path.with_extension("tmp");
        fs::write(&temp, serde_json::to_string_pretty(self).map_err(io::Error::other)?)?;
        fs::rename(&temp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("nthing-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn saves_and_loads() {
        let dir = folder("roundtrip");
        let path = dir.join("new/config.json");
        let mut c = Config { theme: ThemeChoice::Dark, ..Default::default() };
        c.edit(Kind::Clock).position = Some((-1200, 40));
        c.edit(Kind::Ram).visible = false;
        c.photo_folder = Some("/photos/ঈদ".into());
        c.taskbar = true;
        c.wallpaper = Some(Design::Planet);
        c.old_wallpaper = Some(OldWallpaper {
            pictures: vec![("screen 1".into(), "C:\\my cat.jpg".into()), ("screen 2".into(), String::new())],
            position: 4,
            slideshow: false,
        });
        c.pins = vec![Pin { key: "a".into(), name: "A".into(), target: "C:\\a.exe".into() }];
        c.city = Some(City {
            name: "Dhaka".into(),
            region: String::new(),
            country: "Bangladesh".into(),
            country_code: "BD".into(),
            latitude: 23.7104,
            longitude: 90.40744,
        });
        c.save(&path).unwrap();
        c.save(&path).unwrap();
        assert_eq!(Config::load(&path), c);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_file_gives_defaults_with_everything_visible() {
        let c = Config::load(&folder("missing").join("config.json"));
        assert!(Kind::ALL.iter().all(|&k| c.get(k).visible && c.get(k).position.is_none()));
    }

    #[test]
    fn damaged_file_is_set_aside() {
        let dir = folder("damaged");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        fs::write(&path, "{ not json").unwrap();
        assert_eq!(Config::load(&path), Config::default());
        assert_eq!(fs::read_to_string(dir.join("config.bad")).unwrap(), "{ not json");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn older_files_with_fewer_settings_still_load() {
        let c: Config = serde_json::from_str(r#"{"widgets":{"clock":{"position":[5,6]}}}"#).unwrap();
        assert_eq!(c.get(Kind::Clock), Placement { visible: true, position: Some((5, 6)) });
        assert_eq!(c.theme, ThemeChoice::System);
        assert!(c.wallpaper.is_none(), "the wallpaper is only changed when asked");
        assert!(!c.taskbar, "the Windows taskbar is only replaced when asked");
    }
}
