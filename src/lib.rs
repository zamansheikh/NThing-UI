//! Everything that does not touch Windows: readings, layout, drawing, settings.
//! It builds on any system, so widgets can be previewed and tested without a PC.

pub mod bar;
pub mod calendar;
pub mod canvas;
pub mod config;
pub mod dates;
pub mod dots;
pub mod icons;
pub mod online;
pub mod photo;
pub mod quotes;
pub mod screen;
pub mod spectrum;
pub mod text;
pub mod theme;
pub mod wallpaper;
pub mod widgets;

/// Shown in the tray, the menu and message boxes.
pub const APP_NAME: &str = "NThing UI";
/// Used for the settings folder and the "start with Windows" entry.
pub const APP_ID: &str = "NThing-UI";
