//! Puts our wallpapers on the desktop, and the user's own back.

use super::{Courier, Update};
use nthing::config::OldWallpaper;
use nthing::theme::Theme;
use nthing::wallpaper::Design;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::UI::Shell::{
    DESKTOP_WALLPAPER_POSITION, DSS_SLIDESHOW, DWPOS_FILL, DesktopWallpaper, IDesktopWallpaper,
};
use windows::core::{HSTRING, PWSTR};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub enum News {
    /// What was there before, to be kept until it is wanted back.
    Remember(OldWallpaper),
    /// The user chose another one in Windows, so ours is no longer in use.
    Replaced,
    /// The user's own is back. True if it was a slideshow, which only Windows
    /// can start again.
    Restored {
        slideshow: bool,
    },
    Failed,
}

pub struct Request {
    /// `None` brings the user's own back.
    pub design: Option<Design>,
    pub theme: Theme,
    pub old: Option<OldWallpaper>,
    /// Where our pictures are kept.
    pub folder: PathBuf,
    /// Not asked for just now, but because the theme or a monitor changed.
    pub automatic: bool,
}

/// Drawing and setting takes a moment, so it is done in the background, one
/// request after the other.
pub fn start(request: Request, courier: Courier) {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    std::thread::spawn(move || {
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let desktop = Desktop::open();
        let screens = desktop.screens();
        let folder = request.folder.to_string_lossy().to_lowercase();
        let ours = |s: &Screen| s.picture.as_ref().is_some_and(|p| p.to_lowercase().starts_with(&folder));
        let all_known = !screens.is_empty() && screens.iter().all(|s| s.picture.is_some());
        let any_ours = screens.iter().any(ours);
        let news = match request.design {
            // Leave alone what the user has chosen since.
            _ if request.automatic && !any_ours => all_known.then_some(News::Replaced),
            Some(design) => {
                let own: Vec<_> = screens.iter().filter(|s| !ours(s)).collect();
                if request.old.is_none() && !own.is_empty() {
                    courier.send(Update::Wallpaper(News::Remember(OldWallpaper {
                        pictures: own
                            .iter()
                            .map(|s| (s.id.to_string_lossy(), s.picture.clone().unwrap_or_default()))
                            .collect(),
                        position: desktop.position(),
                        slideshow: desktop.is_slideshow(),
                    })));
                }
                let done = show(&desktop, &screens, design, &request);
                (!done).then_some(News::Failed)
            }
            None => {
                if any_ours && let Some(old) = &request.old {
                    desktop.restore(&screens, old);
                }
                clean(&request.folder, &[]);
                Some(News::Restored { slideshow: any_ours && request.old.is_some_and(|o| o.slideshow) })
            }
        };
        if let Some(news) = news {
            courier.send(Update::Wallpaper(news));
        }
    });
}

/// Returns whether every screen has its picture.
fn show(desktop: &Desktop, screens: &[Screen], design: Design, request: &Request) -> bool {
    let mut used = vec![];
    let mut all = !screens.is_empty() && fs::create_dir_all(&request.folder).is_ok();
    let shade = if request.theme == Theme::light() { "light" } else { "dark" };
    for s in screens {
        let name = format!("{}-{shade}-{}x{}.png", design.label().to_lowercase(), s.width, s.height);
        let path = request.folder.join(name);
        let ready = path.exists() || draw(design, s, &request.theme, &path);
        let shown = s.picture.as_ref().is_some_and(|p| Path::new(p) == path);
        let set = ready && (shown || desktop.set(s, &path.to_string_lossy()));
        all &= set;
        used.push(path);
    }
    if all {
        desktop.set_position(DWPOS_FILL.0);
        clean(&request.folder, &used);
    }
    all
}

/// Through a second file, so that an interrupted one is never used.
fn draw(design: Design, screen: &Screen, theme: &Theme, path: &Path) -> bool {
    let picture = design.draw(screen.width, screen.height, theme).and_then(|p| p.encode_png().ok());
    let unfinished = path.with_extension("tmp");
    picture.is_some_and(|png| fs::write(&unfinished, png).is_ok() && fs::rename(&unfinished, path).is_ok())
}

/// Deletes pictures of ours that are no longer on any screen.
fn clean(folder: &Path, keep: &[PathBuf]) {
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = file.path();
        if path.extension().is_some_and(|e| e == "png" || e == "tmp") && !keep.contains(&path) {
            let _ = fs::remove_file(path);
        }
    }
    if keep.is_empty() {
        let _ = fs::remove_dir(folder);
    }
}

struct Screen {
    /// Empty when there is only one way to set a wallpaper: for all screens.
    id: HSTRING,
    width: u32,
    height: u32,
    /// The file shown now; empty for a plain colour. `None` if Windows cannot
    /// say, for example while someone is still signing in.
    picture: Option<String>,
}

enum Desktop {
    PerScreen(IDesktopWallpaper),
    /// The older way, should the first not be available.
    Simple,
}

impl Desktop {
    fn open() -> Desktop {
        let desktop: windows::core::Result<IDesktopWallpaper> =
            unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) };
        match desktop {
            Ok(desktop) if unsafe { desktop.GetMonitorDevicePathCount() }.is_ok_and(|n| n > 0) => {
                Desktop::PerScreen(desktop)
            }
            _ => Desktop::Simple,
        }
    }

    fn screens(&self) -> Vec<Screen> {
        let Desktop::PerScreen(desktop) = self else {
            let mut path = [0u16; 512];
            unsafe {
                SystemParametersInfoW(SPI_GETDESKWALLPAPER, path.len() as u32, path.as_mut_ptr().cast(), 0);
                let end = path.iter().position(|&c| c == 0).unwrap_or(0);
                return vec![Screen {
                    id: HSTRING::new(),
                    width: GetSystemMetrics(SM_CXSCREEN) as u32,
                    height: GetSystemMetrics(SM_CYSCREEN) as u32,
                    picture: Some(String::from_utf16_lossy(&path[..end])),
                }];
            }
        };
        let count = unsafe { desktop.GetMonitorDevicePathCount() }.unwrap_or(0);
        (0..count)
            .filter_map(|i| unsafe {
                let id = take(desktop.GetMonitorDevicePathAt(i).ok()?);
                // Fails for screens that were connected once but are not now.
                let area = desktop.GetMonitorRECT(&id).ok()?;
                let (width, height) = ((area.right - area.left) as u32, (area.bottom - area.top) as u32);
                let picture = desktop.GetWallpaper(&id).map(|p| take(p).to_string_lossy()).ok();
                (width > 0 && height > 0).then_some(Screen { id, width, height, picture })
            })
            .collect()
    }

    fn set(&self, screen: &Screen, path: &str) -> bool {
        let path = HSTRING::from(path);
        unsafe {
            match self {
                Desktop::PerScreen(desktop) => desktop.SetWallpaper(&screen.id, &path).is_ok(),
                Desktop::Simple => {
                    let flags = SPIF_UPDATEINIFILE | SPIF_SENDCHANGE;
                    SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, path.as_ptr() as *mut _, flags) != 0
                }
            }
        }
    }

    fn restore(&self, screens: &[Screen], old: &OldWallpaper) {
        let mut plain = false;
        for s in screens {
            // A screen that is new since then gets the picture of the first.
            let same = old.pictures.iter().find(|(id, _)| *id == s.id.to_string_lossy()).or(old.pictures.first());
            match same {
                Some((_, picture)) if Path::new(picture).is_file() => {
                    self.set(s, picture);
                }
                _ => plain = true,
            }
        }
        self.set_position(old.position);
        if plain {
            match self {
                // This shows the plain background colour.
                Desktop::PerScreen(desktop) => drop(unsafe { desktop.Enable(false) }),
                Desktop::Simple => {
                    if let Some(s) = screens.first() {
                        self.set(s, "");
                    }
                }
            }
        }
    }

    fn position(&self) -> i32 {
        match self {
            Desktop::PerScreen(desktop) => unsafe { desktop.GetPosition() }.unwrap_or(DWPOS_FILL).0,
            Desktop::Simple => DWPOS_FILL.0,
        }
    }

    fn set_position(&self, position: i32) {
        if let Desktop::PerScreen(desktop) = self {
            let _ = unsafe { desktop.SetPosition(DESKTOP_WALLPAPER_POSITION(position)) };
        }
    }

    fn is_slideshow(&self) -> bool {
        match self {
            Desktop::PerScreen(desktop) => unsafe { desktop.GetStatus() }.is_ok_and(|s| s.0 & DSS_SLIDESHOW.0 != 0),
            Desktop::Simple => false,
        }
    }
}

/// Copies a text that Windows allocated, and frees it.
unsafe fn take(text: PWSTR) -> HSTRING {
    unsafe {
        let copy = text.to_hstring();
        CoTaskMemFree(Some(text.as_ptr().cast()));
        copy
    }
}
