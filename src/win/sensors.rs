//! Reads the time, battery, memory, drives and preferences from Windows.

use nthing::widgets::{Battery, Drive};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, SYSTEMTIME};
use windows_sys::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SSHORTTIME};
use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
};
use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::w;

const DRIVE_FIXED: u32 = 3;

pub fn now() -> SYSTEMTIME {
    let mut t = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut t) };
    t
}

pub fn battery() -> Battery {
    let mut s = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 {
        return Battery::default();
    }
    // Flag 255 and percent 255 both mean "unknown"; bit 128 means no battery.
    let known = s.BatteryFlag != 255 && s.BatteryFlag & 128 == 0 && s.BatteryLifePercent <= 100;
    Battery {
        percent: known.then_some(s.BatteryLifePercent),
        plugged_in: s.ACLineStatus == 1,
        charging: known && s.BatteryFlag & 8 != 0,
    }
}

/// Total and free memory in bytes.
pub fn ram() -> (u64, u64) {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m) };
    (m.ullTotalPhys, m.ullAvailPhys)
}

/// Built-in and external hard drives. This can take seconds while a sleeping
/// disk spins up, so it must not run on the window thread.
pub fn drives() -> Vec<Drive> {
    let present = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| present & (1 << i) != 0)
        .filter_map(|i| {
            let letter = (b'A' + i) as char;
            let root = [letter as u16, ':' as u16, '\\' as u16, 0];
            if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
                return None;
            }
            let (mut total, mut free) = (0, 0);
            let ok = unsafe { GetDiskFreeSpaceExW(root.as_ptr(), null_mut(), &mut total, &mut free) };
            (ok != 0 && total > 0).then_some(Drive { letter, total, free })
        })
        .collect()
}

/// Follows the short time format in Windows, the one the taskbar clock uses.
/// For example "h:mm tt" or "HH:mm".
pub fn twelve_hour() -> bool {
    let mut buf = [0u16; 80];
    let mut bytes = size_of_val(&buf) as u32;
    // The registry comes first: `GetLocaleInfoEx` may keep returning the format
    // from when the program started, so a change would not show until a restart.
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Control Panel\\International"),
            w!("sShortTime"),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
        )
    } == ERROR_SUCCESS;
    if !found {
        unsafe { GetLocaleInfoEx(null(), LOCALE_SSHORTTIME, buf.as_mut_ptr(), buf.len() as i32) };
    }
    buf.contains(&('h' as u16))
}

/// The day a week starts with, as set in Windows; 0 is Sunday.
pub fn first_weekday() -> u8 {
    let mut buf = [0u16; 4];
    let mut bytes = size_of_val(&buf) as u32;
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Control Panel\\International"),
            w!("iFirstDayOfWeek"),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
        )
    } == ERROR_SUCCESS;
    // Windows counts from Monday: "0" is Monday and "6" is Sunday.
    match buf[0] {
        day @ 0x30..=0x36 if found => ((day - 0x30 + 1) % 7) as u8,
        _ => 0,
    }
}

/// Windows 11 still calls itself 10; only the build number tells.
pub fn is_windows_11() -> bool {
    let mut text = [0u16; 16];
    let mut bytes = size_of_val(&text) as u32;
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            null_mut(),
            text.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    let end = text.iter().position(|&c| c == 0).unwrap_or(0);
    String::from_utf16_lossy(&text[..end]).parse::<u32>().is_ok_and(|build| build >= 22_000)
}

pub fn windows_uses_light_theme() -> bool {
    let mut value = 1u32;
    let mut size = size_of::<u32>() as u32;
    // `value` stays 1 (light) when the setting does not exist.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    value != 0
}
