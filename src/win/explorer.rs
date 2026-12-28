//! Hides the taskbar of Windows, and always brings it back.
//!
//! Only its window is hidden. No Windows setting is changed, so signing out or
//! restarting Explorer brings it back in any case. While it is hidden, a second
//! copy of this program, the guard, waits for this one to end for any reason,
//! including a crash, and then shows the taskbar again.

use super::shell::wide;
use nthing::screen::{Area, space_beside};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::ptr::null;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint};
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::Shell::{ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

/// Sent to the controller window when Windows shows its taskbar again.
pub const WM_TASKBAR_SHOWN: u32 = WM_APP + 6;

const START_GUARD: &str = "--start-guard";
const GUARD: &str = "--guard";
const SYNCHRONIZE: u32 = 0x0010_0000;

/// Seconds to leave a restarting Explorer alone. Hiding the taskbar while it is
/// still being built can make Explorer crash again and again.
pub const SETTLE: u32 = 4;
/// If Windows shows its taskbar this often within a minute, let it win.
const MAX_RETURNS: usize = 20;

fn taskbar() -> HWND {
    unsafe { FindWindowW(w!("Shell_TrayWnd"), null()) }
}

/// Whether Explorer has shown its taskbar.
pub fn is_ready() -> bool {
    is_shown()
}

pub fn process_id() -> u32 {
    let mut id = 0;
    unsafe { GetWindowThreadProcessId(taskbar(), &mut id) };
    id
}

// Asynchronous, so a busy Explorer cannot hold this program up.
fn show() {
    unsafe { ShowWindowAsync(taskbar(), SW_SHOWNA) };
}

fn hide() {
    unsafe { ShowWindowAsync(taskbar(), SW_HIDE) };
}

fn is_shown() -> bool {
    unsafe { IsWindowVisible(taskbar()) != 0 }
}

/// The main monitor, and the space kept free for the taskbar on it.
pub fn place() -> (Area, Option<Area>) {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY), &mut info) };
    let area = |r: RECT| Area { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
    let (monitor, work) = (area(info.rcMonitor), area(info.rcWork));
    // Wine keeps no space for a taskbar; pretend, to be able to test there.
    let work = if cfg!(feature = "wine") { Area { bottom: monitor.bottom - 48, ..monitor } } else { work };
    (monitor, space_beside(monitor, work))
}

/// The place of the taskbar, or why ours cannot take it.
pub fn check() -> Result<Area, &'static str> {
    if taskbar().is_null() {
        return Err("The Windows taskbar was not found. Please try again in a moment.");
    }
    let mut data = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
    let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) } as u32;
    if state & ABS_AUTOHIDE != 0 && !cfg!(feature = "wine") {
        return Err("The Windows taskbar is set to hide automatically.\n\n\
            Please turn that off first: Settings > Personalization > Taskbar > Taskbar behaviors.");
    }
    place().1.ok_or("Please move the Windows taskbar to the bottom or the top of the screen first.")
}

/// While this exists, the taskbar of Windows is hidden.
pub struct Hidden {
    /// A file that says so, in case even the guard was stopped.
    marker: PathBuf,
    /// Tells the guard that all is well.
    finished: HANDLE,
    hook: HWINEVENTHOOK,
    settle: u32,
    returns: Vec<Instant>,
    /// True while the user wants to see the Windows taskbar for a moment.
    paused: bool,
}

impl Hidden {
    pub fn new(controller: HWND, marker: PathBuf) -> Result<Hidden, &'static str> {
        CONTROLLER.store(controller as isize, Ordering::Relaxed);
        let own = std::process::id();
        let finished = unsafe { CreateEventW(null(), 1, 0, wide(&event_name(own)).as_ptr()) };
        // It may still exist from a moment ago, when the taskbar was turned off.
        unsafe { ResetEvent(finished) };
        let mut hidden =
            Hidden { marker, finished, hook: std::ptr::null_mut(), settle: 0, returns: vec![], paused: false };
        // Nothing is hidden before the guard is known to be there.
        if !start_guard() {
            return Err(
                "The helper that brings the Windows taskbar back could not be started, so nothing was changed.",
            );
        }
        let _ = fs::write(&hidden.marker, "The Windows taskbar is hidden by NThing UI.");
        hidden.listen();
        hide();
        Ok(hidden)
    }

    /// Asks to be told when Explorer shows a window.
    fn listen(&mut self) {
        unsafe {
            if !self.hook.is_null() {
                UnhookWinEvent(self.hook);
            }
            let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
            let explorer = process_id();
            self.hook = SetWinEventHook(
                EVENT_OBJECT_SHOW,
                EVENT_OBJECT_SHOW,
                std::ptr::null_mut(),
                Some(on_show),
                explorer,
                0,
                flags,
            );
        }
    }

    /// Explorer has restarted, and has a new taskbar.
    pub fn explorer_restarted(&mut self) {
        self.settle = SETTLE;
        self.listen();
    }

    /// Shows the Windows taskbar for a moment, or hides it again.
    pub fn pause(&mut self, paused: bool) {
        self.paused = paused;
        if paused { show() } else { hide() }
    }

    /// Hides the taskbar again if Windows brought it back. Returns false when
    /// it should be left alone, because Windows insists.
    pub fn keep_hidden(&mut self) -> bool {
        if self.paused || self.settle > 0 || !is_shown() {
            return true;
        }
        self.returns.retain(|t| t.elapsed() < Duration::from_secs(60));
        // Windows reports one comeback several times, while hiding is on its way.
        if self.returns.last().is_none_or(|t| t.elapsed() > Duration::from_millis(400)) {
            self.returns.push(Instant::now());
        }
        hide();
        self.returns.len() < MAX_RETURNS
    }

    /// To be called every second. Returns false like `keep_hidden`, or when
    /// there is no guard any more and no new one can be started.
    pub fn tick(&mut self) -> bool {
        self.settle = self.settle.saturating_sub(1);
        self.keep_hidden() && (guard_exists(std::process::id()) || start_guard())
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        unsafe {
            if !self.hook.is_null() {
                UnhookWinEvent(self.hook);
            }
            show();
            let _ = fs::remove_file(&self.marker);
            SetEvent(self.finished);
            CloseHandle(self.finished);
        }
    }
}

static CONTROLLER: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn on_show(_: HWINEVENTHOOK, _: u32, hwnd: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object == OBJID_WINDOW && hwnd == taskbar() {
        unsafe { PostMessageW(CONTROLLER.load(Ordering::Relaxed) as HWND, WM_TASKBAR_SHOWN, 0, 0) };
    }
}

/// After a crash of both this program and its guard, the taskbar may still be
/// hidden. Called at start-up.
pub fn repair(marker: &PathBuf) {
    if marker.exists() {
        show();
        let _ = fs::remove_file(marker);
    }
}

fn event_name(process: u32) -> String {
    format!("Local\\NThing-UI-finished-{process}")
}

fn guard_name(process: u32) -> String {
    format!("Local\\NThing-UI-guard-{process}")
}

fn guard_exists(process: u32) -> bool {
    unsafe {
        let mutex = OpenMutexW(SYNCHRONIZE, 0, wide(&guard_name(process)).as_ptr());
        !mutex.is_null() && CloseHandle(mutex) != 0
    }
}

/// Starts the guard and waits until it is there.
fn start_guard() -> bool {
    let own = std::process::id();
    let started =
        std::env::current_exe().and_then(|exe| Command::new(exe).args([START_GUARD, &own.to_string()]).spawn());
    if started.is_err() {
        return false;
    }
    (0..60).any(|_| {
        std::thread::sleep(Duration::from_millis(50));
        guard_exists(own)
    })
}

/// Handles the command lines above. Returns true if this process was only
/// needed for that.
pub fn run_as_guard() -> bool {
    let mut arguments = std::env::args().skip(1);
    let (Some(kind), Some(process)) = (arguments.next(), arguments.next()) else { return false };
    let Ok(process) = process.parse::<u32>() else { return false };
    match kind.as_str() {
        // One step in between, so the guard is not a child of the program it
        // watches: ending a program with all its children must not end the guard.
        START_GUARD => {
            if let Ok(exe) = std::env::current_exe() {
                let _ = Command::new(exe).args([GUARD, &process.to_string()]).spawn();
            }
            true
        }
        GUARD => {
            guard(process);
            true
        }
        _ => false,
    }
}

fn guard(process: u32) {
    unsafe {
        let mutex = CreateMutexW(null(), 0, wide(&guard_name(process)).as_ptr());
        if mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            return; // there is one already
        }
        let finished = OpenEventW(SYNCHRONIZE, 0, wide(&event_name(process)).as_ptr());
        let watched = OpenProcess(SYNCHRONIZE, 0, process);
        if !finished.is_null() && !watched.is_null() {
            let both = [finished, watched];
            if WaitForMultipleObjects(2, both.as_ptr(), 0, INFINITE) == WAIT_OBJECT_0 {
                return; // turned off normally
            }
        }
    }
    // The program is gone. Make sure, in case Explorer is busy or restarting.
    for _ in 0..40 {
        show();
        std::thread::sleep(Duration::from_millis(250));
        if is_shown() {
            return;
        }
    }
}
