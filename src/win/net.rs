//! Fetches the weather and holidays, and searches for cities. Nothing here
//! runs until the user has asked for a city.

use super::{Courier, Update};
use nthing::online::{self, City};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, SystemTime};
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::w;

const WEATHER_EVERY: Duration = Duration::from_secs(30 * 60);
const HOLIDAYS_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const RETRY_AFTER: Duration = Duration::from_secs(2 * 60);
/// Older weather is not shown any more.
const WEATHER_EXPIRES: Duration = Duration::from_secs(3 * 60 * 60);
/// How often to look at the clock; short, so waking from sleep is noticed.
const TICK: Duration = Duration::from_secs(30);
const MAX_REPLY: usize = 4 << 20;

/// Remembers when something was fetched and when to try again.
#[derive(Default)]
struct Schedule {
    fetched: Option<SystemTime>,
    tried: Option<SystemTime>,
}

impl Schedule {
    fn is_due(&self, every: Duration) -> bool {
        older(self.fetched, every) && older(self.tried, RETRY_AFTER)
    }

    fn record(&mut self, success: bool) {
        self.tried = Some(SystemTime::now());
        if success {
            self.fetched = self.tried;
        }
    }
}

/// True if `time` is longer ago than `age`, unknown, or in the future because
/// the clock was changed.
fn older(time: Option<SystemTime>, age: Duration) -> bool {
    time.and_then(|t| t.elapsed().ok()).is_none_or(|passed| passed >= age)
}

/// Send it the city, or `None` to stay offline.
pub fn start(courier: Courier) -> Sender<Option<City>> {
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let mut city: Option<City> = None;
        let (mut weather, mut holidays) = (Schedule::default(), Schedule::default());
        loop {
            match receiver.recv_timeout(TICK) {
                Ok(new) if new != city => {
                    city = new;
                    (weather, holidays) = Default::default();
                    courier.send(Update::Weather(None));
                    courier.send(Update::Holidays(vec![]));
                }
                Ok(_) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let Some(city) = &city else { continue };
            if weather.is_due(WEATHER_EVERY) {
                let news = get(online::WEATHER_HOST, &online::weather_path(city));
                let news = news.and_then(|reply| online::parse_weather(&reply));
                weather.record(news.is_some());
                if news.is_some() || older(weather.fetched, WEATHER_EXPIRES) {
                    courier.send(Update::Weather(news));
                }
            }
            if holidays.is_due(HOLIDAYS_EVERY) && !city.country_code.is_empty() {
                let news = get(online::HOLIDAY_HOST, &online::holiday_path(&city.country_code));
                let news = news.and_then(|reply| online::parse_holidays(&String::from_utf8_lossy(&reply)));
                holidays.record(news.is_some());
                if let Some(list) = news {
                    courier.send(Update::Holidays(list));
                }
            }
        }
    });
    sender
}

/// `None` when the search service cannot be reached.
pub fn search_city(name: &str) -> Option<Vec<City>> {
    online::parse_cities(&get(online::CITY_HOST, &online::city_path(name))?)
}

/// Closes a WinHTTP handle when it goes out of scope.
struct Handle(*mut core::ffi::c_void);

impl Handle {
    fn new(handle: *mut core::ffi::c_void) -> Option<Handle> {
        (!handle.is_null()).then_some(Handle(handle))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Fetches a page over HTTPS. `None` for any problem or a status other than 200.
fn get(host: &str, path: &str) -> Option<Vec<u8>> {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (host, path) = (wide(host), wide(path));
    unsafe {
        let proxy = WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY;
        let session = Handle::new(WinHttpOpen(w!("NThing-UI"), proxy, null(), null(), 0))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 15_000);
        let server = Handle::new(WinHttpConnect(session.0, host.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            server.0,
            w!("GET"),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        if WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(request.0, null_mut()) == 0
        {
            return None;
        }
        let (mut status, mut size) = (0u32, size_of::<u32>() as u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut size,
            null_mut(),
        );
        if status != 200 {
            return None;
        }
        let mut reply = vec![];
        let mut chunk = [0u8; 16 * 1024];
        loop {
            let mut read = 0;
            if WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut read) == 0 {
                return None;
            }
            if read == 0 {
                return Some(reply);
            }
            reply.extend_from_slice(&chunk[..read as usize]);
            if reply.len() > MAX_REPLY {
                return None;
            }
        }
    }
}
