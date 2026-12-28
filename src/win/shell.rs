//! The tray icon, its menu, and "start with Windows".

use nthing::config::{Config, ThemeChoice};
use nthing::wallpaper::Design;
use nthing::widgets::Kind;
use nthing::{APP_ID, APP_NAME};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HWND, POINT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

pub const WM_TRAY: u32 = WM_APP + 1;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() }
}

/// Safe to call again: after Explorer restarts, the icon has to be re-added.
pub fn add_tray(hwnd: HWND) {
    let mut d = tray_data(hwnd);
    d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    d.uCallbackMessage = WM_TRAY;
    for (to, from) in d.szTip.iter_mut().zip(wide(APP_NAME)) {
        *to = from;
    }
    unsafe {
        let (cx, cy) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        // Resource 1 is the icon that build.rs puts in the .exe.
        d.hIcon = LoadImageW(GetModuleHandleW(null()), 1 as _, IMAGE_ICON, cx, cy, LR_SHARED);
        Shell_NotifyIconW(NIM_ADD, &d);
    }
}

pub fn remove_tray(hwnd: HWND) {
    unsafe { Shell_NotifyIconW(NIM_DELETE, &tray_data(hwnd)) };
}

#[derive(Clone, Copy, PartialEq)]
pub enum Command {
    Toggle(Kind),
    Theme(ThemeChoice),
    Autostart,
    ResetPositions,
    City,
    PhotoFolder,
    Taskbar,
    Wallpaper(Option<Design>),
    Quit,
}

/// Shows the menu at the mouse and waits for a choice.
pub fn menu(hwnd: HWND, config: &Config) -> Option<Command> {
    let mut commands = vec![];
    // Menu ids are positions in `commands`, counted from 1; 0 means "cancelled".
    let mut add = |menu: HMENU, label: &str, checked: bool, command: Command| unsafe {
        commands.push(command);
        let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
        AppendMenuW(menu, flags, commands.len(), wide(label).as_ptr());
    };
    unsafe {
        let menu = CreatePopupMenu();
        for kind in Kind::ALL {
            add(menu, kind.label(), config.get(kind).visible, Command::Toggle(kind));
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        let themes = CreatePopupMenu();
        for (label, choice) in
            [("Same as Windows", ThemeChoice::System), ("Light", ThemeChoice::Light), ("Dark", ThemeChoice::Dark)]
        {
            add(themes, label, config.theme == choice, Command::Theme(choice));
        }
        // Destroying `menu` also destroys this submenu.
        AppendMenuW(menu, MF_POPUP, themes as usize, w!("Theme"));
        let wallpapers = CreatePopupMenu();
        add(wallpapers, "My own", config.wallpaper.is_none(), Command::Wallpaper(None));
        AppendMenuW(wallpapers, MF_SEPARATOR, 0, null());
        for design in Design::ALL {
            add(wallpapers, design.label(), config.wallpaper == Some(design), Command::Wallpaper(Some(design)));
        }
        AppendMenuW(menu, MF_POPUP, wallpapers as usize, w!("Wallpaper"));
        // "&" would underline the next letter, so it is doubled.
        let city = config.city.as_ref().map_or("not set".into(), |c| c.name.replace('&', "&&"));
        add(menu, &format!("City: {city}…"), false, Command::City);
        add(menu, "Photo folder…", false, Command::PhotoFolder);
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        add(menu, "NThing taskbar", config.taskbar, Command::Taskbar);
        add(menu, "Start with Windows", autostart_command().is_some(), Command::Autostart);
        add(menu, "Reset positions", false, Command::ResetPositions);
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        add(menu, "Quit", false, Command::Quit);

        let mut p = POINT::default();
        GetCursorPos(&mut p);
        // Without these two calls the menu would not close when clicking elsewhere.
        SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, 0, hwnd, null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        (id as usize).checked_sub(1).and_then(|i| commands.get(i).copied())
    }
}

/// Shows a simple menu at the mouse. `None` items are lines between the others.
/// Returns the index of the chosen one.
pub fn choose(hwnd: HWND, items: &[Option<String>]) -> Option<usize> {
    unsafe {
        let menu = CreatePopupMenu();
        for (i, item) in items.iter().enumerate() {
            match item {
                Some(text) => AppendMenuW(menu, MF_STRING, i + 1, wide(&text.replace('&', "&&")).as_ptr()),
                None => AppendMenuW(menu, MF_SEPARATOR, 0, null()),
            };
        }
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, 0, hwnd, null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        (id as usize).checked_sub(1)
    }
}

const RUN_KEY: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

fn this_program() -> Option<Vec<u16>> {
    let path = std::env::current_exe().ok()?;
    Some(wide(&format!("\"{}\"", path.display())))
}

/// The registered start-up command, or `None` when autostart is off.
fn autostart_command() -> Option<Vec<u16>> {
    let mut buf = vec![0u16; 1024];
    let mut bytes = (buf.len() * 2) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            wide(APP_ID).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    buf.truncate(bytes as usize / 2);
    (result == ERROR_SUCCESS).then_some(buf)
}

/// Returns whether Windows accepted the change.
pub fn toggle_autostart() -> bool {
    if autostart_command().is_some() {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, wide(APP_ID).as_ptr()) == ERROR_SUCCESS }
    } else {
        register_autostart()
    }
}

fn register_autostart() -> bool {
    let Some(command) = this_program() else {
        return false;
    };
    let bytes = (command.len() * 2) as u32;
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, wide(APP_ID).as_ptr(), REG_SZ, command.as_ptr().cast(), bytes)
            == ERROR_SUCCESS
    }
}

/// If the .exe was moved, point the existing start-up entry at its new place.
pub fn refresh_autostart() {
    if let Some(old) = autostart_command()
        && Some(old) != this_program()
    {
        register_autostart();
    }
}
