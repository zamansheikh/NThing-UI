//! The window of our taskbar. It takes the place of the Windows one, on the
//! main monitor.

use super::apps::{self, BarNews, Order, class, is_part_of_windows};
use super::explorer::{self, Hidden};
use super::shell::{choose, wide};
use super::{App, Courier, move_window, sensors, show_pixels, warn, with_app};
use nthing::APP_NAME;
use nthing::bar::{Bar, Button, Group, Target, icon_size, is_full_screen};
use nthing::calendar::Date;
use nthing::dates::{month_long, weekday_long};
use nthing::screen::Area;
use nthing::theme::Theme;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::mpsc::Sender;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

pub const CLASS: *const u16 = w!("NThingBar");

/// Seconds the Windows taskbar stays after the mouse has left it.
const LOOK_BACK: u32 = 4;
const VOLUME_STEP: i32 = 2;

pub struct BarWindow {
    hwnd: HWND,
    tip: HWND,
    /// In screen pixels.
    place: Area,
    news: BarNews,
    worker: Sender<Order>,
    hover: Option<Target>,
    /// A full-screen program is in front.
    covered: bool,
    /// Seconds left of showing the Windows taskbar.
    look_back: Option<u32>,
    /// What is on screen: contents, colours and dpi.
    shown: Option<(Bar, Theme, u32)>,
    /// Theme and icon size last sent to the worker.
    style: (Theme, u32),
    /// Sent by Windows when windows open, close or change.
    shell_message: u32,
    hidden: Option<Hidden>,
}

impl Drop for BarWindow {
    fn drop(&mut self) {
        // The Windows taskbar first: nothing after this can prevent it.
        self.hidden = None;
        unsafe {
            DeregisterShellHookWindow(self.hwnd);
            DestroyWindow(self.tip);
            DestroyWindow(self.hwnd);
        }
    }
}

fn marker() -> PathBuf {
    with_app(|a| a.config_path.with_file_name("taskbar-hidden.txt"))
}

/// At start-up: puts things right after a crash.
pub fn repair() {
    explorer::repair(&marker());
}

/// Asks first, as this changes how the PC is used.
pub fn confirm() -> bool {
    let text = "The Windows taskbar will be hidden and this one takes its place.\n\n\
        It comes back when you turn this off or quit NThing UI. To see it for a moment, for example for its \
        small icons, click the arrow next to the volume.\n\nUse the NThing UI taskbar?";
    let style = MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND;
    unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide(APP_NAME).as_ptr(), style) == IDYES }
}

/// Returns false, after saying why, if the Windows taskbar has to stay.
pub fn turn_on() -> bool {
    if with_app(|a| a.bar.is_some()) {
        return true;
    }
    let place = match explorer::check() {
        Ok(place) => place,
        Err(reason) => {
            warn(reason);
            return false;
        }
    };
    let (controller, pins, theme) = with_app(|a| (a.controller, a.config.pins.clone(), a.theme));
    let marker = marker();
    unsafe {
        let module = GetModuleHandleW(null());
        let (width, height) = (place.right - place.left, place.bottom - place.top);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            CLASS,
            wide("NThing UI taskbar").as_ptr(),
            WS_POPUP,
            place.left,
            place.top,
            width,
            height,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if hwnd.is_null() {
            return false;
        }
        let tip = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            TOOLTIPS_CLASSW,
            null(),
            WS_POPUP | TTS_NOPREFIX | TTS_ALWAYSTIP,
            0,
            0,
            0,
            0,
            hwnd,
            null_mut(),
            module,
            null(),
        );
        SendMessageW(tip, TTM_ADDTOOLW, 0, &raw const *tool(hwnd, &mut [0]) as LPARAM);
        SendMessageW(tip, TTM_SETMAXTIPWIDTH, 0, 400);

        let hidden = match Hidden::new(controller, marker) {
            Ok(hidden) => hidden,
            Err(reason) => {
                DestroyWindow(hwnd);
                warn(reason);
                return false;
            }
        };
        let style = (theme, icon_size(GetDpiForWindow(hwnd) as f32 / 96.0));
        let worker = apps::start(Courier { controller: controller as usize }, pins, style.0, style.1);
        let bar = BarWindow {
            hwnd,
            tip,
            place,
            news: BarNews::default(),
            worker,
            hover: None,
            covered: false,
            look_back: None,
            shown: None,
            style,
            shell_message: RegisterWindowMessageW(w!("SHELLHOOK")),
            hidden: Some(hidden),
        };
        with_app(|a| a.bar = Some(bar));
        RegisterShellHookWindow(hwnd);
        paint();
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    true
}

pub fn turn_off() {
    with_app(|a| a.bar_due = None);
    // Taken out first: destroying its windows sends messages that use the app.
    let bar = with_app(|a| a.bar.take());
    drop(bar);
}

/// Windows insists on its own taskbar, so ours steps aside.
fn give_up() {
    turn_off();
    with_app(|a| a.config.taskbar = false);
    super::save();
    warn(
        "Windows keeps bringing its own taskbar back, so the NThing UI taskbar was turned off.\n\n\
        You can turn it on again in the menu.",
    );
}

pub fn receive(news: BarNews) {
    with_app(|a| {
        if let Some(bar) = &mut a.bar {
            bar.news = news;
        }
    });
    paint();
}

/// Pinned apps, theme or scale changed.
pub fn pins_changed() {
    with_app(|a| {
        if let Some(bar) = &a.bar {
            let _ = bar.worker.send(Order::Pins(a.config.pins.clone()));
        }
    });
}

fn time(a: &App) -> String {
    let t = sensors::now();
    if a.news.twelve_hour {
        format!("{}:{:02} {}", (t.wHour + 11) % 12 + 1, t.wMinute, if t.wHour < 12 { "AM" } else { "PM" })
    } else {
        format!("{:02}:{:02}", t.wHour, t.wMinute)
    }
}

impl BarWindow {
    fn contents(&self, a: &App, scale: f32) -> Bar {
        let battery = sensors::battery();
        let button = |app: &apps::AppState| Button {
            icon: app.icon.clone(),
            name: app.group.app.name.clone(),
            windows: app.group.windows.len(),
            active: app.active,
            attention: app.attention,
        };
        Bar {
            width: (self.place.right - self.place.left) as f32 / scale,
            height: (self.place.bottom - self.place.top) as f32 / scale,
            apps: self.news.apps.iter().map(button).collect(),
            volume: self.news.volume,
            battery: battery.percent.map(|p| (p, battery.charging)),
            time: time(a),
            hover: self.hover,
        }
    }
}

pub fn paint() {
    let Some(hwnd) = with_app(|a| a.bar.as_ref().map(|b| b.hwnd)) else { return };
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    let scale = dpi as f32 / 96.0;
    let next = with_app(|a| {
        // Out for a moment, so that the rest of the app can be read as well.
        let mut bar = a.bar.take()?;
        let style = (a.theme, icon_size(scale));
        if bar.style != style {
            bar.style = style;
            let _ = bar.worker.send(Order::Style(style.0, style.1));
        }
        let next = (bar.contents(a, scale), a.theme, dpi);
        let changed = bar.shown.as_ref() != Some(&next);
        a.bar = Some(bar);
        changed.then_some(next)
    });
    let Some(next) = next else { return };
    let canvas = next.0.draw(&next.1, scale);
    if show_pixels(hwnd, &canvas.pixmap) {
        with_app(|a| {
            if let Some(bar) = &mut a.bar {
                bar.shown = Some(next);
            }
        });
    }
}

/// At start-up with our taskbar turned on. Right after signing in, Explorer is
/// still busy with its own, so ours waits for that.
fn turn_on_when_ready() {
    let due = with_app(|a| {
        let seconds = a.bar_due.as_mut()?;
        *seconds = seconds.saturating_sub(1);
        (*seconds == 0 && explorer::is_ready()).then(|| a.bar_due = None)
    });
    if due.is_some() && !turn_on() {
        with_app(|a| a.config.taskbar = false);
        super::save();
    }
}

/// Every second: keeps the bar in its place and the Windows taskbar hidden.
pub fn tick() {
    turn_on_when_ready();
    let Some((hwnd, old_place, covered, look_back)) =
        with_app(|a| a.bar.as_ref().map(|b| (b.hwnd, b.place, b.covered, b.look_back)))
    else {
        return;
    };
    if !with_hidden(Hidden::tick).unwrap_or(true) {
        return give_up();
    }
    let (monitor, space) = explorer::place();
    if let Some(place) = space.filter(|p| *p != old_place) {
        with_app(|a| a.bar.as_mut().expect("checked above").place = place);
        move_window(hwnd, place);
    }
    if let Some(seconds) = look_back {
        let left = if mouse_uses_windows_taskbar(old_place) { LOOK_BACK } else { seconds.saturating_sub(1) };
        with_app(|a| a.bar.as_mut().expect("checked above").look_back = Some(left));
        if left == 0 {
            end_look_back();
        }
        return;
    }
    let now_covered = full_screen_in_front(monitor);
    if now_covered != covered {
        with_app(|a| a.bar.as_mut().expect("checked above").covered = now_covered);
        unsafe { ShowWindow(hwnd, if now_covered { SW_HIDE } else { SW_SHOWNOACTIVATE }) };
    }
    paint();
}

fn with_hidden<R>(f: impl FnOnce(&mut Hidden) -> R) -> Option<R> {
    // Out of the app while in use: starting a guard takes a moment.
    let mut hidden = with_app(|a| a.bar.as_mut()?.hidden.take())?;
    let result = f(&mut hidden);
    with_app(|a| {
        if let Some(bar) = &mut a.bar {
            bar.hidden = Some(hidden);
        }
    });
    Some(result)
}

pub fn windows_taskbar_shown() {
    if !with_hidden(Hidden::keep_hidden).unwrap_or(true) {
        give_up();
    }
}

pub fn explorer_restarted() {
    with_app(|a| {
        if a.bar_due.is_some() {
            a.bar_due = Some(explorer::SETTLE);
        }
    });
    with_hidden(Hidden::explorer_restarted);
}

fn full_screen_in_front(monitor: Area) -> bool {
    unsafe {
        let front = GetForegroundWindow();
        if front.is_null() || is_part_of_windows(front) {
            return false;
        }
        let mut r = RECT::default();
        GetWindowRect(front, &mut r);
        is_full_screen(Area { left: r.left, top: r.top, right: r.right, bottom: r.bottom }, monitor)
    }
}

fn start_look_back() {
    with_hidden(|h| h.pause(true));
    let hwnd = with_app(|a| {
        a.bar.as_mut().map(|bar| {
            bar.look_back = Some(LOOK_BACK);
            bar.hover = None;
            bar.hwnd
        })
    });
    if let Some(hwnd) = hwnd {
        hide_tip();
        unsafe { ShowWindow(hwnd, SW_HIDE) };
    }
}

fn end_look_back() {
    with_hidden(|h| h.pause(false));
    let hwnd = with_app(|a| {
        a.bar.as_mut().map(|bar| {
            bar.look_back = None;
            bar.hwnd
        })
    });
    if let Some(hwnd) = hwnd {
        unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        paint();
    }
}

/// True while the mouse is over the Windows taskbar, or over something that was
/// opened from it.
fn mouse_uses_windows_taskbar(place: Area) -> bool {
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        if (place.left..place.right).contains(&p.x) && (place.top..place.bottom).contains(&p.y) {
            return true;
        }
        let window = GetAncestor(WindowFromPoint(p), GA_ROOT);
        let mut process = 0;
        GetWindowThreadProcessId(window, &mut process);
        match class(window).as_str() {
            "#32768" => true, // a menu, of any program
            "Progman" | "WorkerW" | "CabinetWClass" => false,
            _ => process == explorer::process_id(),
        }
    }
}

fn tool(hwnd: HWND, text: &mut [u16]) -> Box<TTTOOLINFOW> {
    Box::new(TTTOOLINFOW {
        cbSize: size_of::<TTTOOLINFOW>() as u32,
        uFlags: TTF_TRACK | TTF_ABSOLUTE | TTF_TRANSPARENT,
        hwnd,
        uId: 1,
        lpszText: text.as_mut_ptr(),
        ..Default::default()
    })
}

fn hide_tip() {
    if let Some((hwnd, tip)) = with_app(|a| a.bar.as_ref().map(|b| (b.hwnd, b.tip))) {
        unsafe { SendMessageW(tip, TTM_TRACKACTIVATE, 0, &raw const *tool(hwnd, &mut [0]) as LPARAM) };
    }
}

fn show_tip(target: Target) {
    let Some((hwnd, tip, place, text, x)) = with_app(|a| {
        let bar = a.bar.as_ref()?;
        let (shown, _, dpi) = bar.shown.as_ref()?;
        let spot = shown.spots().into_iter().find(|s| s.target == target)?;
        let x = bar.place.left + ((spot.x + spot.width / 2.0) * *dpi as f32 / 96.0) as i32;
        Some((bar.hwnd, bar.tip, bar.place, bar.describe(target)?, x))
    }) else {
        return;
    };
    unsafe {
        let mut text = wide(&text);
        let tool = tool(hwnd, &mut text);
        let tool = &raw const *tool as LPARAM;
        SendMessageW(tip, TTM_UPDATETIPTEXTW, 0, tool);
        let size = SendMessageW(tip, TTM_GETBUBBLESIZE, 0, tool);
        let (width, height) = ((size & 0xFFFF) as i32, (size >> 16 & 0xFFFF) as i32);
        // Above the bar, or below it when it is at the top of the screen.
        let y = if place.top > 0 { place.top - height - 6 } else { place.bottom + 6 };
        let x = (x - width / 2).clamp(place.left, (place.right - width).max(place.left));
        SendMessageW(tip, TTM_TRACKPOSITION, 0, (y as isize) << 16 | (x as isize & 0xFFFF));
        SendMessageW(tip, TTM_TRACKACTIVATE, 1, tool);
    }
}

impl BarWindow {
    fn group(&self, index: usize) -> Option<&Group> {
        self.news.apps.get(index).map(|a| &a.group)
    }

    fn describe(&self, target: Target) -> Option<String> {
        Some(match target {
            Target::Start => "Start".into(),
            Target::Search => "Search".into(),
            Target::WindowsTaskbar => "Show the Windows taskbar for a moment".into(),
            Target::More => "More apps".into(),
            Target::App(i) => {
                let group = self.group(i)?;
                match group.windows.as_slice() {
                    [] => group.app.name.clone(),
                    [(_, title)] => title.clone(),
                    many => format!("{} ({} windows)", group.app.name, many.len()),
                }
            }
            Target::Volume => {
                let (percent, muted) = self.news.volume?;
                let state = if muted { "Muted".into() } else { format!("Volume {percent}%") };
                format!("{state}. Scroll to change, click to mute.")
            }
            Target::Battery => {
                let b = sensors::battery();
                let state = if b.charging { ", charging" } else { "" };
                format!("Battery {}%{state}", b.percent?)
            }
            Target::Clock => {
                let t = sensors::now();
                let date = Date { year: t.wYear as i32, month: t.wMonth as u8, day: t.wDay as u8 };
                format!("{}, {} {} {}", weekday_long(date), date.day, month_long(date.month), date.year)
            }
        })
    }
}

/// Presses keys together, as if on the keyboard.
fn press_keys(keys: &[VIRTUAL_KEY]) {
    let key = |&key: &VIRTUAL_KEY, up| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: key, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, ..Default::default() },
        },
    };
    let down = keys.iter().map(|k| key(k, false));
    let up = keys.iter().rev().map(|k| key(k, true));
    let all: Vec<INPUT> = down.chain(up).collect();
    unsafe { SendInput(all.len() as u32, all.as_ptr(), size_of::<INPUT>() as i32) };
}

fn send(order: Order) {
    with_app(|a| {
        if let Some(bar) = &a.bar {
            let _ = bar.worker.send(order);
        }
    });
}

fn group(index: usize) -> Option<Group> {
    with_app(|a| a.bar.as_ref()?.group(index).cloned())
}

fn click(target: Target) {
    match target {
        Target::Start => press_keys(&[VK_LWIN]),
        Target::Search => press_keys(&[VK_LWIN, b'S' as u16]),
        Target::Clock if sensors::is_windows_11() => press_keys(&[VK_LWIN, b'N' as u16]),
        Target::Clock => press_keys(&[VK_LWIN, VK_MENU, b'D' as u16]),
        Target::Volume => send(Order::Mute),
        Target::Battery => unsafe {
            ShellExecuteW(null_mut(), w!("open"), w!("ms-settings:powersleep"), null(), null(), SW_SHOWNORMAL);
        },
        Target::WindowsTaskbar => start_look_back(),
        Target::More => choose_hidden_app(),
        Target::App(index) => {
            if let Some(group) = group(index) {
                open(group);
            }
        }
    }
}

/// Like the Windows taskbar: start it, bring it to the front, or put it away.
fn open(group: Group) {
    match group.windows.as_slice() {
        [] => apps::launch(group.app),
        [(id, _)] => {
            let in_front = unsafe { GetForegroundWindow() } as isize == *id;
            send(if in_front { Order::Minimize(*id) } else { Order::Activate(*id) });
        }
        many => {
            let titles: Vec<_> = many.iter().map(|(_, title)| Some(title.clone())).collect();
            if let Some(choice) = choose(with_app(|a| a.controller), &titles) {
                send(Order::Activate(many[choice].0));
            }
        }
    }
}

fn choose_hidden_app() {
    let Some(groups) = with_app(|a| {
        let bar = a.bar.as_ref()?;
        let hidden = bar.shown.as_ref()?.0.hidden_apps();
        Some(bar.news.apps.get(hidden)?.iter().map(|a| a.group.clone()).collect::<Vec<_>>())
    }) else {
        return;
    };
    let names: Vec<_> = groups.iter().map(|g| Some(g.app.name.clone())).collect();
    if let Some(choice) = choose(with_app(|a| a.controller), &names) {
        open(groups[choice].clone());
    }
}

/// The menu of an app: open another, keep or remove it, close it.
fn app_menu(index: usize) {
    let Some(group) = group(index) else { return };
    let mut items = vec![];
    if !group.app.target.is_empty() {
        items.push(Some(group.app.name.clone()));
        items.push(Some(if group.pinned { "Remove from taskbar" } else { "Keep on taskbar" }.to_owned()));
    }
    let can_start = !items.is_empty();
    if !group.windows.is_empty() {
        items.push(None);
        items.push(Some(if group.windows.len() == 1 { "Close window" } else { "Close all windows" }.to_owned()));
    }
    match choose(with_app(|a| a.controller), &items) {
        Some(0) if can_start => apps::launch(group.app),
        Some(1) if can_start => {
            with_app(|a| {
                if group.pinned {
                    a.config.pins.retain(|p| p.key != group.app.key);
                } else {
                    a.config.pins.push(group.app);
                }
            });
            pins_changed();
            super::save();
        }
        Some(_) => send(Order::Close(group.windows.iter().map(|w| w.0).collect())),
        None => {}
    }
}

fn target_at(hwnd: HWND, x: i32) -> Option<Target> {
    let scale = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
    with_app(|a| a.bar.as_ref()?.shown.as_ref()?.0.target_at(x as f32 / scale))
}

fn set_hover(hover: Option<Target>) {
    let changed = with_app(|a| a.bar.as_mut().is_some_and(|b| std::mem::replace(&mut b.hover, hover) != hover));
    if changed {
        paint();
        match hover {
            Some(target) => show_tip(target),
            None => hide_tip(),
        }
    }
}

pub unsafe extern "system" fn bar_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let x = lparam as i16 as i32;
    match msg {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_MOUSEMOVE => {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            unsafe { TrackMouseEvent(&mut track) };
            set_hover(target_at(hwnd, x));
        }
        WM_MOUSELEAVE => set_hover(None),
        WM_LBUTTONUP => {
            hide_tip();
            if let Some(target) = target_at(hwnd, x) {
                click(target);
            }
        }
        // As on the Windows taskbar: another window of the same program.
        WM_MBUTTONUP => {
            if let Some(Target::App(index)) = target_at(hwnd, x)
                && let Some(group) = group(index)
            {
                apps::launch(group.app);
            }
        }
        WM_RBUTTONUP => {
            hide_tip();
            match target_at(hwnd, x) {
                Some(Target::App(index)) => app_menu(index),
                _ => super::show_menu(),
            }
        }
        WM_MOUSEWHEEL => {
            let mut p = POINT { x, y: 0 };
            unsafe { windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut p) };
            if target_at(hwnd, p.x) == Some(Target::Volume) {
                let notches = (wparam >> 16) as i16 as i32;
                send(Order::Volume(notches.signum() * VOLUME_STEP));
            }
        }
        _ => {
            if with_app_if_ready(|a| a.bar.as_ref().is_some_and(|b| b.shell_message == msg)) {
                /// HSHELL_FLASH: "redraw" with the highest bit set.
                const FLASH: usize = 0x8006;
                send(if wparam == FLASH { Order::Flash(lparam) } else { Order::Look });
                return 0;
            }
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
    }
    0
}

/// For messages that can arrive while the app is in use further up: creating
/// and destroying windows sends some.
fn with_app_if_ready(f: impl FnOnce(&App) -> bool) -> bool {
    super::APP.with(|a| a.try_borrow().is_ok_and(|a| a.as_ref().is_some_and(f)))
}
