//! What the taskbar needs to know: open windows, icons and the volume. All of
//! it involves waiting for other programs, so it runs on a thread of its own.

use super::shell::wide;
use super::{Courier, Update, explorer};
use nthing::APP_NAME;
use nthing::bar::{Group, OpenWindow, Pin, arrange, from_windows, monochrome};
use nthing::theme::Theme;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};
use tiny_skia::{IntSize, Pixmap};
use windows::Win32::Foundation::{PROPERTYKEY, SIZE};
use windows::Win32::Graphics::Gdi::HBITMAP;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{
    IShellItem2, IShellItemImageFactory, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY, SIIGBF_ICONONLY,
};
use windows::core::{GUID, HSTRING, Interface, PWSTR, Result};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::BOOL;
use windows_sys::w;

/// How often to look at the volume, which can change by keyboard.
const VOLUME_EVERY: Duration = Duration::from_millis(300);
/// Windows announces new and closed windows; this catches what it misses.
const WINDOWS_EVERY: Duration = Duration::from_secs(2);
/// How often to check whether the user switched to other speakers.
const SPEAKERS_EVERY: Duration = Duration::from_secs(3);

pub enum Order {
    /// Something about the open windows changed.
    Look,
    /// A window wants attention.
    Flash(isize),
    Pins(Vec<Pin>),
    /// Theme, and side length of the icons in device pixels.
    Style(Theme, u32),
    /// Percent up or down.
    Volume(i32),
    Mute,
    Activate(isize),
    Minimize(isize),
    Close(Vec<isize>),
}

/// What the taskbar shows about an app.
#[derive(Clone)]
pub struct AppState {
    pub group: Group,
    pub icon: Option<Arc<Pixmap>>,
    pub active: bool,
    pub attention: bool,
}

impl PartialEq for AppState {
    fn eq(&self, other: &Self) -> bool {
        self.group == other.group
            && (self.active, self.attention) == (other.active, other.attention)
            && self.icon.as_ref().map(Arc::as_ptr) == other.icon.as_ref().map(Arc::as_ptr)
    }
}

#[derive(Clone, Default, PartialEq)]
pub struct BarNews {
    pub apps: Vec<AppState>,
    pub volume: Option<(u8, bool)>,
}

/// It ends when the sender is dropped.
pub fn start(courier: Courier, pins: Vec<Pin>, theme: Theme, icon_side: u32) -> Sender<Order> {
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let audio = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok();
        let worker = Worker {
            courier,
            audio,
            speakers: None,
            pins,
            theme,
            icon_side,
            order: vec![],
            attention: HashSet::new(),
            apps: HashMap::new(),
            icons: HashMap::new(),
        };
        worker.run(&receiver);
    });
    sender
}

struct Worker {
    courier: Courier,
    audio: Option<IMMDeviceEnumerator>,
    speakers: Option<(IAudioEndpointVolume, Instant)>,
    pins: Vec<Pin>,
    theme: Theme,
    icon_side: u32,
    /// See `arrange`.
    order: Vec<String>,
    attention: HashSet<isize>,
    /// Which app a window belongs to; it never changes.
    apps: HashMap<isize, Pin>,
    icons: HashMap<String, Option<Arc<Pixmap>>>,
}

impl Worker {
    fn run(mut self, inbox: &Receiver<Order>) {
        let mut sent = None;
        let mut news = BarNews { apps: self.look(), volume: self.volume() };
        let mut looked = Instant::now();
        loop {
            if sent.as_ref() != Some(&news) {
                self.courier.send(Update::Taskbar(news.clone()));
                sent = Some(news.clone());
            }
            let first = match inbox.recv_timeout(VOLUME_EVERY) {
                Ok(order) => Some(order),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            let mut look = looked.elapsed() >= WINDOWS_EVERY;
            for order in first.into_iter().chain(inbox.try_iter()) {
                look |= self.carry_out(order);
            }
            if look {
                news.apps = self.look();
                looked = Instant::now();
            }
            news.volume = self.volume();
        }
    }

    /// Returns whether the windows need another look.
    fn carry_out(&mut self, order: Order) -> bool {
        match order {
            Order::Look => {}
            Order::Flash(id) => drop(self.attention.insert(id)),
            Order::Pins(pins) => self.pins = pins,
            Order::Style(theme, side) => {
                (self.theme, self.icon_side) = (theme, side);
                self.icons.clear();
            }
            Order::Volume(change) => {
                if let Some(volume) = self.speakers() {
                    unsafe {
                        let level = volume.GetMasterVolumeLevelScalar().unwrap_or(0.0) + change as f32 / 100.0;
                        let _ = volume.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null());
                        if change > 0 {
                            let _ = volume.SetMute(false, std::ptr::null());
                        }
                    }
                }
                return false;
            }
            Order::Mute => {
                if let Some(volume) = self.speakers() {
                    unsafe {
                        let muted = volume.GetMute().is_ok_and(|m| m.as_bool());
                        let _ = volume.SetMute(!muted, std::ptr::null());
                    }
                }
                return false;
            }
            Order::Activate(id) => unsafe {
                if IsIconic(id as HWND) != 0 {
                    ShowWindowAsync(id as HWND, SW_RESTORE);
                }
                SetForegroundWindow(id as HWND);
            },
            Order::Minimize(id) => unsafe {
                ShowWindowAsync(id as HWND, SW_MINIMIZE);
            },
            Order::Close(ids) => {
                for id in ids {
                    unsafe { PostMessageW(id as HWND, WM_SYSCOMMAND, SC_CLOSE as usize, 0) };
                }
            }
        }
        true
    }

    fn look(&mut self) -> Vec<AppState> {
        let front = unsafe { GetForegroundWindow() } as isize;
        let ids = open_windows();
        self.apps.retain(|id, _| ids.contains(id));
        self.attention.retain(|id| ids.contains(id) && *id != front);
        let open: Vec<_> = ids
            .into_iter()
            .map(|id| {
                let app = self.apps.entry(id).or_insert_with(|| app_of(id)).clone();
                OpenWindow { id, title: title(id), app }
            })
            .collect();
        let groups = arrange(&self.pins, &open, &mut self.order);
        groups
            .into_iter()
            .map(|group| {
                let has = |id: &isize| group.windows.iter().any(|w| w.0 == *id);
                AppState {
                    icon: self.icon(&group),
                    active: has(&front),
                    attention: self.attention.iter().any(has),
                    group,
                }
            })
            .collect()
    }

    fn icon(&mut self, group: &Group) -> Option<Arc<Pixmap>> {
        if let Some(icon) = self.icons.get(&group.app.key) {
            return icon.clone();
        }
        let icon = file_icon(&group.app.target, self.icon_side)
            .or_else(|| group.windows.first().and_then(|w| window_icon(w.0, self.icon_side)))
            .map(|icon| Arc::new(monochrome(&icon, &self.theme)));
        self.icons.insert(group.app.key.clone(), icon.clone());
        icon
    }

    fn speakers(&mut self) -> Option<IAudioEndpointVolume> {
        if let Some((speakers, since)) = &self.speakers
            && since.elapsed() < SPEAKERS_EVERY
        {
            return Some(speakers.clone());
        }
        self.speakers = self.find_speakers().map(|s| (s, Instant::now()));
        self.speakers.as_ref().map(|s| s.0.clone())
    }

    fn find_speakers(&self) -> Option<IAudioEndpointVolume> {
        unsafe { self.audio.as_ref()?.GetDefaultAudioEndpoint(eRender, eConsole).ok()?.Activate(CLSCTX_ALL, None).ok() }
    }

    fn volume(&mut self) -> Option<(u8, bool)> {
        let volume = self.speakers()?;
        unsafe {
            let level = volume.GetMasterVolumeLevelScalar().ok()?;
            Some(((level * 100.0).round() as u8, volume.GetMute().is_ok_and(|m| m.as_bool())))
        }
    }
}

/// The windows that belong on a taskbar.
fn open_windows() -> Vec<isize> {
    unsafe extern "system" fn add(hwnd: HWND, list: LPARAM) -> BOOL {
        if belongs_on_taskbar(hwnd) {
            // SAFETY: `list` is the vector below, which outlives the enumeration.
            unsafe { &mut *(list as *mut Vec<isize>) }.push(hwnd as isize);
        }
        1
    }
    let mut list: Vec<isize> = vec![];
    unsafe { EnumWindows(Some(add), &raw mut list as LPARAM) };
    list
}

fn belongs_on_taskbar(hwnd: HWND) -> bool {
    unsafe {
        if IsWindowVisible(hwnd) == 0 || GetWindowTextLengthW(hwnd) == 0 {
            return false;
        }
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if style & WS_EX_APPWINDOW == 0
            && (style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0 || !GetWindow(hwnd, GW_OWNER).is_null())
        {
            return false;
        }
        // Store apps in the background and windows on other virtual desktops
        // count as visible, but are "cloaked".
        let mut cloaked = 0u32;
        let size = size_of::<u32>() as u32;
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), size);
        cloaked == 0 && !is_part_of_windows(hwnd)
    }
}

/// The desktop, the Start menu, search, Task View and the like. Some of them
/// have a title or fill the screen, but they are no programs.
pub fn is_part_of_windows(hwnd: HWND) -> bool {
    match class(hwnd).as_str() {
        // The first is every Start-like surface; store apps have a frame around theirs.
        "Windows.UI.Core.CoreWindow" | "Progman" | "WorkerW" | "#32769" => true,
        // Folders, their dialogs, and copying files.
        "CabinetWClass" | "ExploreWClass" | "#32770" | "OperationStatusWindow" => false,
        _ => {
            let mut process = 0;
            unsafe { GetWindowThreadProcessId(hwnd, &mut process) };
            process == explorer::process_id()
        }
    }
}

pub fn class(hwnd: HWND) -> String {
    let mut buffer = [0u16; 128];
    let length = unsafe { GetClassNameW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
    String::from_utf16_lossy(&buffer[..length.max(0) as usize])
}

fn title(id: isize) -> String {
    let mut buffer = [0u16; 256];
    let length = unsafe { GetWindowTextW(id as HWND, buffer.as_mut_ptr(), buffer.len() as i32) };
    String::from_utf16_lossy(&buffer[..length.max(0) as usize])
}

fn app_of(id: isize) -> Pin {
    let program = program_of(id as HWND);
    // Apps can name themselves. Store apps have to, as they share one program.
    if let Some(own) = app_id(id as HWND) {
        let target = format!("shell:AppsFolder\\{own}");
        if let Ok(item) = shell_item(&target) {
            return Pin { name: name(&item).unwrap_or_else(|| title(id)), key: own, target };
        }
        if let Some(program) = &program {
            return Pin { name: program_name(program), key: own, target: program.clone() };
        }
    }
    match program {
        Some(program) => Pin { key: program.to_lowercase(), name: program_name(&program), target: program },
        None => Pin { key: format!("window {id}"), name: title(id), target: String::new() },
    }
}

fn program_of(hwnd: HWND) -> Option<String> {
    unsafe {
        let mut process = 0;
        GetWindowThreadProcessId(hwnd, &mut process);
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return None;
        }
        let mut buffer = [0u16; 1024];
        let mut length = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut length);
        CloseHandle(handle);
        (ok != 0).then(|| String::from_utf16_lossy(&buffer[..length as usize]))
    }
}

fn app_id(hwnd: HWND) -> Option<String> {
    /// PKEY_AppUserModel_ID
    const APP_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(windows::Win32::Foundation::HWND(hwnd)).ok()?;
        let value = store.GetValue(&APP_ID).ok()?;
        take(PropVariantToStringAlloc(&value).ok()?).filter(|id| !id.is_empty())
    }
}

fn shell_item(target: &str) -> Result<IShellItem2> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(target), None) }
}

fn name(item: &IShellItem2) -> Option<String> {
    unsafe { take(item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?) }
}

/// "Notepad" rather than "notepad.exe", if the program says so.
fn program_name(program: &str) -> String {
    /// PKEY_FileDescription
    const DESCRIPTION: PROPERTYKEY =
        PROPERTYKEY { fmtid: GUID::from_u128(0x0CEF7D53_FA64_11D1_A203_0000F81FEDEE), pid: 3 };
    let description = shell_item(program).and_then(|item| unsafe { item.GetString(&DESCRIPTION) });
    let description = description.ok().and_then(|text| unsafe { take(text) }).filter(|d| !d.trim().is_empty());
    description.unwrap_or_else(|| {
        // Not `Path`: this also has to make sense of paths that no longer exist.
        let file = program.rsplit('\\').next().unwrap_or(program);
        file.strip_suffix(".exe").unwrap_or(file).to_owned()
    })
}

/// Copies a string that Windows allocated, and frees it.
unsafe fn take(text: PWSTR) -> Option<String> {
    unsafe {
        let copy = text.to_string().ok();
        CoTaskMemFree(Some(text.as_ptr().cast()));
        copy
    }
}

fn file_icon(target: &str, side: u32) -> Option<Pixmap> {
    if target.is_empty() {
        return None;
    }
    unsafe {
        let factory: IShellItemImageFactory = shell_item(target).ok()?.cast().ok()?;
        let bitmap: HBITMAP = factory.GetImage(SIZE { cx: side as i32, cy: side as i32 }, SIIGBF_ICONONLY).ok()?;
        let picture = read_bitmap(bitmap.0);
        DeleteObject(bitmap.0);
        picture
    }
}

/// The icon a window shows in its own title bar.
fn window_icon(id: isize, side: u32) -> Option<Pixmap> {
    unsafe {
        let hwnd = id as HWND;
        let ask = |kind| {
            let mut icon = 0;
            // A program that hangs gets a fifth of a second.
            SendMessageTimeoutW(hwnd, WM_GETICON, kind as usize, 0, SMTO_ABORTIFHUNG, 200, &mut icon);
            icon as HICON
        };
        let icon = [ask(ICON_BIG), GetClassLongPtrW(hwnd, GCLP_HICON) as HICON, ask(ICON_SMALL2)];
        let icon = icon.into_iter().find(|i| !i.is_null())?;

        let info = bitmap_info(side as i32, side as i32);
        let dc = CreateCompatibleDC(null_mut());
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let mut picture = None;
        if !bitmap.is_null() {
            let old = SelectObject(dc, bitmap);
            DrawIconEx(dc, 0, 0, icon, side as i32, side as i32, 0, null_mut(), DI_NORMAL);
            GdiFlush();
            SelectObject(dc, old);
            picture = read_bitmap(bitmap);
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        picture
    }
}

fn bitmap_info(width: i32, height: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // negative: first row at the top
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn read_bitmap(bitmap: windows_sys::Win32::Graphics::Gdi::HBITMAP) -> Option<Pixmap> {
    unsafe {
        let mut details = BITMAP::default();
        if GetObjectW(bitmap, size_of::<BITMAP>() as i32, (&raw mut details).cast()) == 0 {
            return None;
        }
        let (width, height) = (details.bmWidth, details.bmHeight.abs());
        let size = IntSize::from_wh(width as u32, height as u32)?;
        let mut pixels = vec![0u8; width as usize * height as usize * 4];
        let mut info = bitmap_info(width, height);
        let dc = CreateCompatibleDC(null_mut());
        let rows = GetDIBits(dc, bitmap, 0, height as u32, pixels.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS);
        DeleteDC(dc);
        if rows == 0 { None } else { from_windows(pixels, size) }
    }
}

/// Starts a program or app. Done on its own thread, as Windows may ask for
/// permission or search a slow drive first.
pub fn launch(pin: Pin) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        AllowSetForegroundWindow(ASFW_ANY);
        // Programs expect to be started in their own folder.
        let folder = Path::new(&pin.target).parent().filter(|_| !pin.target.starts_with("shell:"));
        let folder = folder.map(|f| wide(&f.to_string_lossy()));
        let folder = folder.as_ref().map_or(null(), |f| f.as_ptr());
        let result = ShellExecuteW(null_mut(), w!("open"), wide(&pin.target).as_ptr(), null(), folder, SW_SHOWNORMAL);
        // Up to 32 is an error. 5 means the user said no to a question.
        if (result as isize) <= 32 && result as isize != 5 {
            let text = format!("{} could not be opened. It may have been moved or removed.", pin.name);
            MessageBoxW(null_mut(), wide(&text).as_ptr(), wide(APP_NAME).as_ptr(), MB_OK | MB_ICONWARNING);
        }
    });
}
