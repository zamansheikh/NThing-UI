//! The city search window and the folder picker.

use super::shell::wide;
use super::{Courier, Update, net};
use nthing::online::City;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName,
    SIGDN_FILESYSPATH,
};
use windows::core::{HSTRING, Result};
use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

// These match the dialog in build.rs.
const DIALOG: usize = 200;
const NAME: i32 = 201;
const LIST: i32 = 202;
const STATUS: i32 = 203;

/// `wparam` is the number of the search, `lparam` a `Box<Option<Vec<City>>>`.
const WM_FOUND: u32 = WM_APP + 1;

#[derive(Default)]
struct CitySearch {
    /// Shown when the window opens.
    current: String,
    /// Counts searches, so a late answer to an old one can be ignored.
    number: usize,
    found: Vec<City>,
    chosen: Option<City>,
}

thread_local! {
    static SEARCH: RefCell<CitySearch> = RefCell::default();
}

/// Asks for a city. `None` means "cancelled"; `Some(None)` means "no city".
pub fn choose_city(current: Option<&City>) -> Option<Option<City>> {
    static OPEN: AtomicBool = AtomicBool::new(false);
    if OPEN.swap(true, Ordering::Relaxed) {
        return None;
    }
    let name = current.map(|c| c.name.clone()).unwrap_or_default();
    SEARCH.set(CitySearch { current: name, ..Default::default() });
    let done = unsafe {
        DialogBoxParamW(GetModuleHandleW(std::ptr::null()), DIALOG as _, std::ptr::null_mut(), Some(city_proc), 0)
    };
    OPEN.store(false, Ordering::Relaxed);
    (done == IDOK as isize).then(|| SEARCH.take().chosen)
}

fn set_text(dialog: HWND, item: i32, text: &str) {
    unsafe { SetDlgItemTextW(dialog, item, wide(text).as_ptr()) };
}

unsafe extern "system" fn city_proc(dialog: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    match msg {
        WM_INITDIALOG => {
            set_text(dialog, NAME, &SEARCH.with_borrow(|s| s.current.clone()));
            set_text(dialog, STATUS, "Leave the name empty to turn weather and holidays off.");
            unsafe { SetForegroundWindow(dialog) };
            1
        }
        WM_COMMAND => {
            let (item, event) = ((wparam & 0xFFFF) as i32, (wparam >> 16) as u32);
            match (item, event) {
                (IDCANCEL, _) => {
                    unsafe { EndDialog(dialog, IDCANCEL as isize) };
                }
                (IDOK, _) | (LIST, LBN_DBLCLK) => search_or_finish(dialog),
                (NAME, EN_CHANGE) => {
                    SEARCH.with_borrow_mut(|s| {
                        s.found.clear();
                        s.number += 1;
                    });
                    unsafe { SendDlgItemMessageW(dialog, LIST, LB_RESETCONTENT, 0, 0) };
                    set_text(dialog, IDOK, "Search");
                }
                _ => return 0,
            }
            1
        }
        WM_FOUND => {
            // SAFETY: only `search_or_finish` sends this, with a box it gave up.
            let found = *unsafe { Box::from_raw(lparam as *mut Option<Vec<City>>) };
            if SEARCH.with_borrow(|s| s.number) == wparam {
                show_results(dialog, found);
            }
            1
        }
        _ => 0,
    }
}

/// The main button searches first, then accepts the selected city.
fn search_or_finish(dialog: HWND) {
    let selected = unsafe { SendDlgItemMessageW(dialog, LIST, LB_GETCURSEL, 0, 0) };
    let city = SEARCH.with_borrow(|s| usize::try_from(selected).ok().and_then(|i| s.found.get(i).cloned()));
    let mut buffer = [0u16; 128];
    let length = unsafe { GetDlgItemTextW(dialog, NAME, buffer.as_mut_ptr(), buffer.len() as i32) } as usize;
    let name = String::from_utf16_lossy(&buffer[..length]).trim().to_owned();
    if city.is_some() || name.is_empty() {
        SEARCH.with_borrow_mut(|s| s.chosen = city);
        unsafe { EndDialog(dialog, IDOK as isize) };
        return;
    }

    let number = SEARCH.with_borrow_mut(|s| {
        s.number += 1;
        s.number
    });
    set_text(dialog, STATUS, "Searching…");
    let dialog = dialog as usize;
    std::thread::spawn(move || {
        let found = Box::into_raw(Box::new(net::search_city(&name)));
        if unsafe { PostMessageW(dialog as HWND, WM_FOUND, number, found as LPARAM) } == 0 {
            drop(unsafe { Box::from_raw(found) }); // the window was closed meanwhile
        }
    });
}

fn show_results(dialog: HWND, found: Option<Vec<City>>) {
    let status = match &found {
        None => "The city search could not be reached. Check your internet connection.",
        Some(list) if list.is_empty() => "No city with this name was found. Try the English spelling.",
        Some(_) => "Select your city, then press OK.",
    };
    set_text(dialog, STATUS, status);
    let found = found.unwrap_or_default();
    unsafe {
        SendDlgItemMessageW(dialog, LIST, LB_RESETCONTENT, 0, 0);
        for city in &found {
            SendDlgItemMessageW(dialog, LIST, LB_ADDSTRING, 0, wide(&city.full_name()).as_ptr() as LPARAM);
        }
        SendDlgItemMessageW(dialog, LIST, LB_SETCURSEL, 0, 0);
    }
    if !found.is_empty() {
        set_text(dialog, IDOK, "OK");
    }
    SEARCH.with_borrow_mut(|s| s.found = found);
}

/// Opens the folder picker and sends the choice. It has its own thread because
/// it can wait for network drives, and the widgets must not wait with it.
pub fn choose_folder(current: Option<PathBuf>, courier: Courier) {
    static OPEN: AtomicBool = AtomicBool::new(false);
    if OPEN.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        if let Ok(folder) = pick_folder(current) {
            courier.send(Update::Folder(folder));
        }
        OPEN.store(false, Ordering::Relaxed);
    });
}

/// An error also means "cancelled".
fn pick_folder(current: Option<PathBuf>) -> Result<PathBuf> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
        dialog.SetTitle(&HSTRING::from("Choose a folder with photos"))?;
        if let Some(folder) = current {
            let item: Result<IShellItem> = SHCreateItemFromParsingName(&HSTRING::from(folder.as_path()), None);
            if let Ok(item) = item {
                let _ = dialog.SetFolder(&item);
            }
        }
        // The widgets never take the focus, so without a focused owner the
        // picker could open behind other windows.
        let owner = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            windows_sys::w!("STATIC"),
            std::ptr::null(),
            WS_POPUP | WS_VISIBLE,
            GetSystemMetrics(SM_CXSCREEN) / 2,
            GetSystemMetrics(SM_CYSCREEN) / 2,
            1, // without any size it could not hold the keyboard focus
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        SetForegroundWindow(owner);
        let shown = dialog.Show(Some(windows::Win32::Foundation::HWND(owner)));
        DestroyWindow(owner);
        shown?;
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let folder = path.to_hstring();
        CoTaskMemFree(Some(path.as_ptr().cast()));
        Ok(PathBuf::from(folder.to_os_string()))
    }
}
