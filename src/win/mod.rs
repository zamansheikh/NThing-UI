//! Desktop windows for the widgets.
//!
//! One hidden "controller" window owns the timer, the tray icon and system
//! notifications. Each widget is its own layered window, owned by the desktop
//! so that it survives "Show desktop" and never covers other programs.
//!
//! `with_app` must not be held across a Windows call that can send messages:
//! those arrive in the window procedures below, which use `with_app` too.

mod apps;
mod bar;
mod dialogs;
mod explorer;
mod media;
mod net;
mod photos;
mod sensors;
mod shell;
mod sound;
mod wallpaper;

use nthing::calendar::Date;
use nthing::config::{Config, ThemeChoice};
use nthing::online::{City, Holiday, Weather, next_holiday};
use nthing::screen::{Area, keep_visible};
use nthing::spectrum::{Bars, FLAT};
use nthing::text::Fonts;
use nthing::theme::Theme;
use nthing::widgets::{Action, Drive, Kind, PHOTO_SIZE, Photo, Snapshot, Track, View};
use nthing::{APP_ID, APP_NAME};
use shell::{Command, WM_TRAY, wide};
use std::cell::RefCell;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::mpsc::Sender;
use std::time::Duration;
use tiny_skia::Pixmap;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::BOOL;
use windows_sys::w;

const CONTROLLER_CLASS: *const u16 = w!("NThingController");
const WIDGET_CLASS: *const u16 = w!("NThingWidget");

const WM_SHOW_MENU: u32 = WM_APP + 2;
/// `lparam` is a `Box<Update>`.
const WM_UPDATE: u32 = WM_APP + 3;
/// `wparam` is the kind, `lparam` the window that was destroyed.
const WM_WIDGET_GONE: u32 = WM_APP + 4;
const WM_REPAINT: u32 = WM_APP + 5;

const DRIVE_INTERVAL: Duration = Duration::from_secs(30);

/// News from the background threads.
enum Update {
    Drives(Vec<Drive>),
    Track(Option<Track>),
    Photo(Photo),
    Weather(Option<Weather>),
    Holidays(Vec<Holiday>),
    /// About 30 times a second while there is sound; `None` when it ends.
    Bars(Option<Bars>),
    Wallpaper(wallpaper::News),
    /// Open windows and volume, for the taskbar.
    Taskbar(apps::BarNews),
    /// The user picked a photo folder.
    Folder(PathBuf),
}

/// Brings updates to the window thread.
#[derive(Clone, Copy)]
struct Courier {
    controller: usize,
}

impl Courier {
    fn send(self, update: Update) {
        let update = Box::into_raw(Box::new(update));
        if unsafe { PostMessageW(self.controller as HWND, WM_UPDATE, 0, update as LPARAM) } == 0 {
            drop(unsafe { Box::from_raw(update) });
        }
    }
}

/// Orders for the background threads.
struct Workers {
    media: Sender<media::Message>,
    photos: Sender<photos::Request>,
    net: Sender<Option<City>>,
    sound: Sender<bool>,
}

struct Widget {
    hwnd: HWND,
    /// What is on screen now: contents, colours and dpi.
    shown: Option<(View, Theme, u32)>,
}

struct Drag {
    kind: Kind,
    cursor: POINT,
    window: (i32, i32),
    /// False until the mouse has clearly moved; until then it is a click.
    moved: bool,
}

struct App {
    controller: HWND,
    config: Config,
    config_path: PathBuf,
    theme: Theme,
    /// Everything that is not read afresh for each `snapshot`.
    news: Snapshot,
    holidays: Vec<Holiday>,
    quote_clicks: u64,
    /// Whether the sound thread was told that the equalizer can be seen.
    equalizer_in_view: bool,
    workers: Workers,
    widgets: [Widget; Kind::ALL.len()],
    drag: Option<Drag>,
    /// What our wallpaper was last drawn for: dark or light, and the screens.
    wallpaper_for: Option<(bool, Vec<Area>)>,
    /// Our taskbar, if it is turned on.
    bar: Option<bar::BarWindow>,
    /// Seconds until our taskbar may be started, right after start-up.
    bar_due: Option<u32>,
    /// Sent by Explorer when it (re)starts.
    taskbar_created: u32,
    save_failed: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static FONTS: RefCell<Fonts> = RefCell::new(Fonts::load(Some(fonts_folder())));
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> R {
    APP.with_borrow_mut(|a| f(a.as_mut().expect("the app is set up before any window")))
}

fn fonts_folder() -> PathBuf {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    PathBuf::from(windows).join("Fonts")
}

impl App {
    fn snapshot(&self) -> Snapshot {
        let t = sensors::now();
        let (ram_total, ram_free) = sensors::ram();
        let date = Date { year: t.wYear as i32, month: t.wMonth as u8, day: t.wDay as u8 };
        Snapshot {
            hour: t.wHour as u8,
            minute: t.wMinute as u8,
            date,
            battery: sensors::battery(),
            ram_total,
            ram_free,
            city: self.config.city.as_ref().map(|c| c.name.clone()),
            next_holiday: next_holiday(&self.holidays, date).cloned(),
            // A new one every hour, or on a click.
            quote: date.day_number() as u64 * 24 + t.wHour as u64 + self.quote_clicks,
            ..self.news.clone()
        }
    }

    fn read_preferences(&mut self) {
        self.news.twelve_hour = sensors::twelve_hour();
        self.news.first_weekday = sensors::first_weekday();
        let light = match self.config.theme {
            ThemeChoice::System => sensors::windows_uses_light_theme(),
            ThemeChoice::Light => true,
            ThemeChoice::Dark => false,
        };
        self.theme = if light { Theme::light() } else { Theme::dark() };
    }

    /// Tells the background threads what is needed. Hidden widgets need nothing.
    fn brief_workers(&self) {
        let visible = |kind| self.config.get(kind).visible;
        let folder = self.config.photo_folder.clone().filter(|_| visible(Kind::Photos));
        let city = self.config.city.clone().filter(|_| visible(Kind::Weather) || visible(Kind::Calendar));
        let _ = self.workers.photos.send(photos::Request::Folder(folder));
        let _ = self.workers.net.send(city);
    }
}

pub fn run() {
    if explorer::run_as_guard() {
        return;
    }
    unsafe {
        // The handle is kept open for the life of the process on purpose.
        CreateMutexW(null(), 0, w!("Local\\NThing-UI"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return show_menu_of_running_copy();
        }

        let module = GetModuleHandleW(null());
        let cursor = LoadCursorW(null_mut(), IDC_ARROW);
        let classes = [
            (CONTROLLER_CLASS, controller_proc as _),
            (WIDGET_CLASS, widget_proc as _),
            (bar::CLASS, bar::bar_proc as _),
        ];
        for (name, proc) in classes {
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: module,
                hCursor: cursor,
                lpszClassName: name,
                ..Default::default()
            };
            RegisterClassW(&class);
        }

        // Hidden, but a normal top-level window: message-only windows do not
        // receive the system-wide notifications handled in `controller_proc`.
        let controller = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CONTROLLER_CLASS,
            wide(APP_NAME).as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if controller.is_null() {
            return;
        }
        let courier = Courier { controller: controller as usize };

        let folder = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default();
        let config_path = folder.join(APP_ID).join("config.json");
        let mut app = App {
            controller,
            config: Config::load(&config_path),
            config_path,
            theme: Theme::dark(),
            news: Snapshot::default(),
            holidays: vec![],
            quote_clicks: 0,
            equalizer_in_view: false,
            workers: Workers {
                media: media::start(courier),
                photos: photos::start(courier),
                net: net::start(courier),
                sound: sound::start(courier),
            },
            widgets: std::array::from_fn(|_| Widget { hwnd: null_mut(), shown: None }),
            drag: None,
            wallpaper_for: None,
            bar: None,
            bar_due: None,
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            save_failed: false,
        };
        app.read_preferences();
        APP.set(Some(app));

        shell::refresh_autostart();
        shell::add_tray(controller);
        sync();
        watch_drives(courier);
        bar::repair();
        if with_app(|a| a.config.taskbar) {
            with_app(|a| a.bar_due = Some(explorer::SETTLE));
        }
        update_wallpaper(true);
        SetTimer(controller, 1, 1000, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        bar::turn_off();
    }
}

/// Starting the program twice opens the menu of the first copy, so there is
/// always a way in, even with every widget hidden.
fn show_menu_of_running_copy() {
    unsafe {
        let hwnd = FindWindowW(CONTROLLER_CLASS, null());
        let mut process = 0;
        GetWindowThreadProcessId(hwnd, &mut process);
        AllowSetForegroundWindow(process);
        PostMessageW(hwnd, WM_SHOW_MENU, 0, 0);
    }
}

/// Reads the drives away from the window thread. The widgets share their input
/// queue with the desktop, so waiting for a disk there would freeze both.
fn watch_drives(courier: Courier) {
    std::thread::spawn(move || {
        loop {
            courier.send(Update::Drives(sensors::drives()));
            std::thread::sleep(DRIVE_INTERVAL);
        }
    });
}

/// Makes the open windows match the settings.
fn sync() {
    for kind in Kind::ALL {
        let (hwnd, visible) = with_app(|a| (a.widgets[kind as usize].hwnd, a.config.get(kind).visible));
        if visible && hwnd.is_null() {
            open(kind);
        } else if !visible && !hwnd.is_null() {
            with_app(|a| a.widgets[kind as usize] = Widget { hwnd: null_mut(), shown: None });
            unsafe { DestroyWindow(hwnd) };
        }
    }
    with_app(|a| a.brief_workers());
    paint();
}

/// The desktop window. Null while Explorer is not running.
fn desktop() -> HWND {
    unsafe { FindWindowW(w!("Progman"), null()) }
}

fn open(kind: Kind) {
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            WIDGET_CLASS,
            wide(kind.label()).as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            desktop(),
            null_mut(),
            GetModuleHandleW(null()),
            kind as usize as *const _,
        );
        if hwnd.is_null() {
            return;
        }
        with_app(|a| a.widgets[kind as usize].hwnd = hwnd);
        place(kind);
        paint();
        // New windows start above all others: send it down before anyone sees it.
        send_to_bottom(hwnd);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        send_to_bottom(hwnd);
    }
}

/// Moves a widget to its saved or default position, always within reach.
/// The saved position is left alone, so a widget returns when its monitor does.
fn place(kind: Kind) {
    let (hwnd, saved, view) =
        with_app(|a| (a.widgets[kind as usize].hwnd, a.config.get(kind).position, View::new(kind, &a.snapshot())));
    if hwnd.is_null() {
        return;
    }
    let (primary, primary_dpi) = primary_monitor();
    let wanted = saved.unwrap_or_else(|| {
        let scale = primary_dpi as f32 / 96.0;
        let (right, down) = kind.default_offset();
        (primary.right - (right * scale).round() as i32, primary.top + (down * scale).round() as i32)
    });
    let scale = dpi_at(wanted) as f32 / 96.0;
    let (w, h) = view.size();
    let size = ((w * scale).round() as i32, (h * scale).round() as i32);
    move_to(hwnd, keep_visible(wanted, size, &monitors()));
}

fn send_to_bottom(hwnd: HWND) {
    unsafe { SetWindowPos(hwnd, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
}

fn move_to(hwnd: HWND, (x, y): (i32, i32)) {
    unsafe { SetWindowPos(hwnd, null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
}

fn move_window(hwnd: HWND, to: Area) {
    let flags = SWP_NOZORDER | SWP_NOACTIVATE;
    unsafe { SetWindowPos(hwnd, null_mut(), to.left, to.top, to.right - to.left, to.bottom - to.top, flags) };
}

fn position_of(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut r) };
    r
}

/// Free desktop area (without the taskbar) of a monitor.
fn work_area(monitor: HMONITOR) -> Option<Area> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let ok = unsafe { GetMonitorInfoW(monitor, &mut info) };
    let r = info.rcWork;
    (ok != 0).then_some(Area { left: r.left, top: r.top, right: r.right, bottom: r.bottom })
}

/// All monitors, in full.
fn screens() -> Vec<Area> {
    unsafe extern "system" fn add(_: HMONITOR, _: HDC, area: *mut RECT, list: LPARAM) -> BOOL {
        // SAFETY: Windows passes a valid area, and `list` outlives the enumeration.
        let (r, list) = unsafe { (*area, &mut *(list as *mut Vec<Area>)) };
        list.push(Area { left: r.left, top: r.top, right: r.right, bottom: r.bottom });
        1
    }
    let mut list: Vec<Area> = vec![];
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(add), &raw mut list as LPARAM) };
    list
}

fn monitors() -> Vec<Area> {
    unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below, which outlives the enumeration.
        let list = unsafe { &mut *(list as *mut Vec<Area>) };
        list.extend(work_area(monitor));
        1
    }
    let mut list: Vec<Area> = vec![];
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(add), &raw mut list as LPARAM) };
    list
}

fn monitor_dpi(monitor: HMONITOR) -> u32 {
    let (mut x, mut y) = (96, 96);
    unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) };
    x
}

fn dpi_at((x, y): (i32, i32)) -> u32 {
    monitor_dpi(unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) })
}

fn primary_monitor() -> (Area, u32) {
    let monitor = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    let area = work_area(monitor).unwrap_or(Area { left: 0, top: 0, right: 1280, bottom: 720 });
    (area, monitor_dpi(monitor))
}

/// Redraws the widgets whose contents, colours or scale changed.
fn paint() {
    let (theme, jobs) = with_app(|a| {
        let snapshot = a.snapshot();
        let open = Kind::ALL.into_iter().filter(|&k| !a.widgets[k as usize].hwnd.is_null());
        let jobs: Vec<_> = open.map(|k| (k, a.widgets[k as usize].hwnd, View::new(k, &snapshot))).collect();
        (a.theme, jobs)
    });
    for (kind, hwnd, view) in jobs {
        paint_widget(kind, hwnd, view, theme);
    }
}

/// Does nothing if the same is on screen already.
fn paint_widget(kind: Kind, hwnd: HWND, view: View, theme: Theme) {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let next = (view, theme, dpi);
    if dpi == 0 || with_app(|a| a.widgets[kind as usize].shown.as_ref() == Some(&next)) {
        return;
    }
    if kind == Kind::Photos {
        let side = (PHOTO_SIZE * dpi as f32 / 96.0).round() as u32;
        let _ = with_app(|a| a.workers.photos.send(photos::Request::Size(side)));
    }
    let canvas = FONTS.with_borrow_mut(|fonts| next.0.draw(&theme, fonts, dpi as f32 / 96.0));
    if show_pixels(hwnd, &canvas.pixmap) {
        with_app(|a| a.widgets[kind as usize].shown = Some(next));
    }
}

/// Tells the sound thread whether anybody can see the equalizer.
fn watch_equalizer() {
    let hwnd = with_app(|a| a.widgets[Kind::Equalizer as usize].hwnd);
    let in_view = !hwnd.is_null() && is_in_view(hwnd);
    with_app(|a| {
        if a.equalizer_in_view != in_view {
            a.equalizer_in_view = in_view;
            let _ = a.workers.sound.send(in_view);
        }
    });
}

/// False when other windows, such as a maximised one or a game, cover the
/// middle and all four corners.
fn is_in_view(hwnd: HWND) -> bool {
    let r = position_of(hwnd);
    let (dx, dy) = ((r.right - r.left) / 5, (r.bottom - r.top) / 5);
    let points = [
        ((r.left + r.right) / 2, (r.top + r.bottom) / 2),
        (r.left + dx, r.top + dy),
        (r.right - dx, r.top + dy),
        (r.left + dx, r.bottom - dy),
        (r.right - dx, r.bottom - dy),
    ];
    points.into_iter().any(|(x, y)| unsafe { WindowFromPoint(POINT { x, y }) } == hwnd)
}

/// Hands the picture, with its transparency, to Windows.
fn show_pixels(hwnd: HWND, pixmap: &Pixmap) -> bool {
    let size = SIZE { cx: pixmap.width() as i32, cy: pixmap.height() as i32 };
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size.cx,
            biHeight: -size.cy, // negative: first row at the top
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let mut ok = false;
        if !bitmap.is_null() {
            // SAFETY: the bitmap was created with exactly this many bytes.
            let to = std::slice::from_raw_parts_mut(bits.cast::<u8>(), pixmap.data().len());
            // Both sides are premultiplied; only the channel order differs.
            for (to, from) in to.as_chunks_mut::<4>().0.iter_mut().zip(pixmap.data().as_chunks::<4>().0) {
                *to = [from[2], from[1], from[0], from[3]];
            }
            let old = SelectObject(dc, bitmap);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let origin = POINT { x: 0, y: 0 };
            ok = UpdateLayeredWindow(hwnd, null_mut(), null(), &size, dc, &origin, 0, &blend, ULW_ALPHA) != 0;
            SelectObject(dc, old);
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        ok
    }
}

fn save() {
    let error = with_app(|a| {
        let error = a.config.save(&a.config_path).err()?;
        // Say it once, not after every drag.
        (!std::mem::replace(&mut a.save_failed, true))
            .then(|| format!("Your settings could not be saved.\n\n{}\n{error}", a.config_path.display()))
    });
    if let Some(text) = error {
        warn(&text);
    }
}

fn warn(text: &str) {
    unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide(APP_NAME).as_ptr(), MB_OK | MB_ICONWARNING) };
}

fn show_menu() {
    let (controller, config) = with_app(|a| (a.controller, a.config.clone()));
    let Some(command) = shell::menu(controller, &config) else {
        return;
    };
    match command {
        Command::Toggle(kind) => {
            with_app(|a| {
                let widget = a.config.edit(kind);
                widget.visible = !widget.visible;
            });
            sync();
            save();
        }
        Command::Theme(choice) => {
            with_app(|a| {
                a.config.theme = choice;
                a.read_preferences();
            });
            paint();
            save();
            update_wallpaper(true);
        }
        Command::Autostart => {
            if !shell::toggle_autostart() {
                warn("Windows did not allow changing the start-up setting.");
            }
        }
        Command::ResetPositions => {
            with_app(|a| Kind::ALL.iter().for_each(|&k| a.config.edit(k).position = None));
            place_all();
            save();
        }
        Command::City => choose_city(),
        Command::PhotoFolder => choose_folder(),
        Command::Taskbar => toggle_taskbar(),
        Command::Wallpaper(design) => {
            with_app(|a| a.config.wallpaper = design);
            save();
            update_wallpaper(false);
        }
        Command::Quit => {
            bar::turn_off();
            shell::remove_tray(controller);
            unsafe { PostQuitMessage(0) };
        }
    }
}

fn receive(update: Update) {
    if let Update::Bars(bars) = update {
        // Only this widget: reading everything else 30 times a second is waste.
        let (hwnd, theme) = with_app(|a| {
            a.news.bars = bars;
            (a.widgets[Kind::Equalizer as usize].hwnd, a.theme)
        });
        if !hwnd.is_null() {
            paint_widget(Kind::Equalizer, hwnd, View::Equalizer { bars: bars.unwrap_or(FLAT) }, theme);
        }
        return;
    }
    if let Update::Taskbar(news) = update {
        return bar::receive(news);
    }
    if let Update::Wallpaper(news) = update {
        return receive_wallpaper(news);
    }
    if let Update::Folder(folder) = update {
        with_app(|a| {
            a.config.photo_folder = Some(folder);
            a.brief_workers();
        });
        return save();
    }
    with_app(|a| match update {
        Update::Drives(drives) => a.news.drives = Some(drives),
        Update::Track(track) => a.news.track = track,
        Update::Photo(photo) => a.news.photo = photo,
        Update::Weather(weather) => a.news.weather = weather,
        Update::Holidays(list) => a.holidays = list,
        Update::Bars(_) | Update::Taskbar(_) | Update::Wallpaper(_) | Update::Folder(_) => {
            unreachable!("handled above")
        }
    });
    paint();
}

/// Shows the chosen wallpaper, or the user's own. `automatic` means that the
/// theme or a screen may have changed; then it only acts if one has.
fn update_wallpaper(automatic: bool) {
    let screens = screens();
    let request = with_app(|a| {
        let now = (a.theme == Theme::dark(), screens);
        if automatic && (a.config.wallpaper.is_none() || a.wallpaper_for.as_ref() == Some(&now)) {
            return None;
        }
        a.wallpaper_for = Some(now);
        let request = wallpaper::Request {
            design: a.config.wallpaper,
            theme: a.theme,
            old: a.config.old_wallpaper.clone(),
            folder: a.config_path.with_file_name("wallpapers"),
            automatic,
        };
        Some((request, Courier { controller: a.controller as usize }))
    });
    if let Some((request, courier)) = request {
        wallpaper::start(request, courier);
    }
}

fn receive_wallpaper(news: wallpaper::News) {
    use wallpaper::News;
    let message = with_app(|a| {
        let c = &mut a.config;
        match news {
            News::Remember(old) => {
                c.old_wallpaper.get_or_insert(old);
                None
            }
            News::Replaced => {
                (c.wallpaper, c.old_wallpaper) = (None, None);
                None
            }
            News::Restored { slideshow } => {
                // Unless a new one was chosen meanwhile.
                if c.wallpaper.is_none() {
                    c.old_wallpaper = None;
                }
                slideshow.then_some(
                    "Your last picture is back. You had a slideshow before: to start it again, open \
                     Settings > Personalization > Background.",
                )
            }
            News::Failed => Some("Windows did not accept the wallpaper."),
        }
    });
    save();
    if let Some(message) = message {
        warn(message);
    }
}

fn toggle_taskbar() {
    let on = if with_app(|a| a.config.taskbar) {
        bar::turn_off();
        false
    } else {
        bar::confirm() && bar::turn_on()
    };
    with_app(|a| a.config.taskbar = on);
    save();
}

fn choose_city() {
    let current = with_app(|a| a.config.city.clone());
    let Some(city) = dialogs::choose_city(current.as_ref()) else { return };
    with_app(|a| {
        a.config.city = city;
        a.brief_workers();
    });
    paint();
    save();
}

fn choose_folder() {
    let (folder, controller) = with_app(|a| (a.config.photo_folder.clone(), a.controller));
    dialogs::choose_folder(folder, Courier { controller: controller as usize });
}

/// `point` holds the mouse position inside the window, in device pixels.
fn click(kind: Kind, hwnd: HWND, point: LPARAM) {
    let scale = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
    let (x, y) = (point as i16 as f32 / scale, (point >> 16) as i16 as f32 / scale);
    let view = with_app(|a| View::new(kind, &a.snapshot()));
    let press = |button| {
        let _ = with_app(|a| a.workers.media.send(button));
    };
    match view.action(x, y) {
        None => {}
        Some(Action::PlayPause) => press(media::Message::PlayPause),
        Some(Action::NextTrack) => press(media::Message::Next),
        Some(Action::PreviousTrack) => press(media::Message::Previous),
        Some(Action::ChooseCity) => choose_city(),
        Some(Action::ChooseFolder) => choose_folder(),
        Some(Action::NextPhoto) => {
            let _ = with_app(|a| a.workers.photos.send(photos::Request::Next));
        }
        Some(Action::NextQuote) => {
            with_app(|a| a.quote_clicks += 1);
            paint();
        }
    }
}

fn place_all() {
    Kind::ALL.into_iter().for_each(place);
    paint();
}

unsafe extern "system" fn controller_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            watch_equalizer();
            paint();
            bar::tick();
        }
        WM_REPAINT => paint(),
        WM_TRAY if matches!(lparam as u32, WM_LBUTTONUP | WM_RBUTTONUP) => show_menu(),
        WM_SHOW_MENU => show_menu(),
        explorer::WM_TASKBAR_SHOWN => bar::windows_taskbar_shown(),
        WM_UPDATE => {
            // SAFETY: only `Courier::send` sends this, with a box it gave up.
            receive(*unsafe { Box::from_raw(lparam as *mut Update) });
        }
        WM_WIDGET_GONE => {
            let lost = with_app(|a| {
                let widget = &mut a.widgets[wparam];
                let lost = widget.hwnd == lparam as HWND;
                if lost {
                    *widget = Widget { hwnd: null_mut(), shown: None };
                }
                lost
            });
            if lost {
                sync();
            }
        }
        // Theme, time format, taskbar size or monitors changed.
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE => {
            let dragging = with_app(|a| {
                a.read_preferences();
                a.drag.is_some()
            });
            if dragging {
                paint()
            } else {
                place_all()
            }
            update_wallpaper(true);
            bar::tick();
        }
        _ if APP.with_borrow(|a| a.as_ref().is_some_and(|a| a.taskbar_created == msg)) => {
            // Explorer is back: give it the tray icon and the widgets again.
            shell::add_tray(hwnd);
            bar::explorer_restarted();
            let open = with_app(|a| a.widgets.each_ref().map(|w| w.hwnd));
            for widget in open.into_iter().filter(|w| !w.is_null()) {
                unsafe { SetWindowLongPtrW(widget, GWLP_HWNDPARENT, desktop() as isize) };
            }
            sync();
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    0
}

unsafe extern "system" fn widget_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let index = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as usize;
        match msg {
            WM_NCCREATE => {
                let create = &*(lparam as *const CREATESTRUCTW);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            // Stay underneath every other program.
            WM_WINDOWPOSCHANGING => {
                let pos = &mut *(lparam as *mut WINDOWPOS);
                if pos.flags & SWP_NOZORDER == 0 {
                    pos.hwndInsertAfter = HWND_BOTTOM;
                }
            }
            WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
            WM_LBUTTONDOWN => {
                let mut cursor = POINT::default();
                GetCursorPos(&mut cursor);
                let r = position_of(hwnd);
                with_app(|a| {
                    a.drag = Some(Drag { kind: Kind::ALL[index], cursor, window: (r.left, r.top), moved: false })
                });
                SetCapture(hwnd);
            }
            WM_MOUSEMOVE => {
                let mut p = POINT::default();
                GetCursorPos(&mut p);
                let slack = (GetSystemMetrics(SM_CXDRAG), GetSystemMetrics(SM_CYDRAG));
                let to = with_app(|a| {
                    let drag = a.drag.as_mut()?;
                    let (dx, dy) = (p.x - drag.cursor.x, p.y - drag.cursor.y);
                    drag.moved |= dx.abs() > slack.0 || dy.abs() > slack.1;
                    drag.moved.then_some((drag.window.0 + dx, drag.window.1 + dy))
                });
                if let Some(to) = to {
                    move_to(hwnd, to);
                }
            }
            // Ending the capture ends the drag, whoever caused it.
            WM_LBUTTONUP => {
                let clicked = with_app(|a| a.drag.as_ref().is_some_and(|d| !d.moved));
                ReleaseCapture();
                if clicked {
                    click(Kind::ALL[index], hwnd, lparam);
                }
            }
            WM_CAPTURECHANGED => finish_drag(hwnd),
            WM_RBUTTONUP => {
                PostMessageW(with_app(|a| a.controller), WM_SHOW_MENU, 0, 0);
            }
            // Moved to a monitor with another scale; redraw once the move is done.
            WM_DPICHANGED => {
                PostMessageW(with_app(|a| a.controller), WM_REPAINT, 0, 0);
            }
            WM_NCDESTROY => {
                PostMessageW(with_app(|a| a.controller), WM_WIDGET_GONE, index, hwnd as LPARAM);
            }
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
    0
}

fn finish_drag(hwnd: HWND) {
    let Some(drag) = with_app(|a| a.drag.take()) else {
        return;
    };
    if !drag.moved {
        return;
    }
    let r = position_of(hwnd);
    let position = keep_visible((r.left, r.top), (r.right - r.left, r.bottom - r.top), &monitors());
    move_to(hwnd, position);
    with_app(|a| a.config.edit(drag.kind).position = Some(position));
    save();
}
