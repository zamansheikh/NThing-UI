//! Understands the replies of the three internet services. Fetching them is
//! left to the Windows part, so everything here can be tested with saved text.

use crate::calendar::Date;
use serde::{Deserialize, Serialize};

pub const CITY_HOST: &str = "geocoding-api.open-meteo.com";
pub const WEATHER_HOST: &str = "api.open-meteo.com";
pub const HOLIDAY_HOST: &str = "calendar.google.com";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct City {
    pub name: String,
    #[serde(default)]
    pub region: String,
    #[serde(default)]
    pub country: String,
    /// Two capital letters, such as "BD".
    #[serde(default)]
    pub country_code: String,
    pub latitude: f64,
    pub longitude: f64,
}

impl City {
    /// "Paris, Texas, United States": enough to tell namesakes apart.
    pub fn full_name(&self) -> String {
        let mut parts = vec![self.name.as_str()];
        for part in [self.region.as_str(), self.country.as_str()] {
            if !part.is_empty() && !parts.contains(&part) {
                parts.push(part);
            }
        }
        parts.join(", ")
    }
}

fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn city_path(name: &str) -> String {
    format!("/v1/search?name={}&count=10&language=en&format=json", percent_encode(name.trim()))
}

pub fn parse_cities(json: &[u8]) -> Option<Vec<City>> {
    #[derive(Deserialize)]
    struct Reply {
        #[serde(default)]
        results: Vec<Place>,
    }
    #[derive(Deserialize)]
    struct Place {
        name: String,
        latitude: f64,
        longitude: f64,
        #[serde(default)]
        admin1: String,
        #[serde(default)]
        country: String,
        #[serde(default)]
        country_code: String,
    }
    let reply: Reply = serde_json::from_slice(json).ok()?;
    Some(
        reply
            .results
            .into_iter()
            .map(|p| City {
                name: p.name,
                region: p.admin1,
                country: p.country,
                country_code: p.country_code,
                latitude: p.latitude,
                longitude: p.longitude,
            })
            .collect(),
    )
}

/// Places where people read temperatures in Fahrenheit.
fn uses_fahrenheit(country_code: &str) -> bool {
    matches!(country_code, "US" | "PR" | "GU" | "VI" | "AS" | "MP" | "BS" | "BZ" | "KY" | "PW" | "FM" | "MH" | "LR")
}

pub fn weather_path(city: &City) -> String {
    // Two decimals is about a kilometre: plenty for weather, and less exact.
    format!(
        "/v1/forecast?latitude={:.2}&longitude={:.2}&current=temperature_2m,weather_code,is_day\
         &daily=temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=1&temperature_unit={}",
        city.latitude,
        city.longitude,
        if uses_fahrenheit(&city.country_code) { "fahrenheit" } else { "celsius" }
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    Clear,
    PartlyCloudy,
    Cloudy,
    Fog,
    Rain,
    Snow,
    Storm,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weather {
    pub degrees: i32,
    pub high: i32,
    pub low: i32,
    pub daytime: bool,
    pub sky: Sky,
    /// At most 12 characters, to fit the widget.
    pub label: &'static str,
}

/// Meaning of the WMO weather codes that Open-Meteo sends.
fn describe(code: u32) -> (Sky, &'static str) {
    match code {
        0 => (Sky::Clear, "CLEAR"),
        1 => (Sky::Clear, "MOSTLY CLEAR"),
        2 => (Sky::PartlyCloudy, "SOME CLOUDS"),
        3 => (Sky::Cloudy, "OVERCAST"),
        45 | 48 => (Sky::Fog, "FOG"),
        51 | 53 | 55 => (Sky::Rain, "DRIZZLE"),
        56 | 57 | 66 | 67 => (Sky::Rain, "ICY RAIN"),
        61 => (Sky::Rain, "LIGHT RAIN"),
        63 => (Sky::Rain, "RAIN"),
        65 => (Sky::Rain, "HEAVY RAIN"),
        71 | 73 | 75 | 77 => (Sky::Snow, "SNOW"),
        80 | 81 => (Sky::Rain, "SHOWERS"),
        82 => (Sky::Rain, "HEAVY RAIN"),
        85 | 86 => (Sky::Snow, "SNOW SHOWERS"),
        95 | 96 | 99 => (Sky::Storm, "THUNDERSTORM"),
        _ => (Sky::Cloudy, "CLOUDY"),
    }
}

pub fn parse_weather(json: &[u8]) -> Option<Weather> {
    #[derive(Deserialize)]
    struct Reply {
        current: Current,
        daily: Daily,
    }
    #[derive(Deserialize)]
    struct Current {
        temperature_2m: f64,
        weather_code: u32,
        is_day: u8,
    }
    #[derive(Deserialize)]
    struct Daily {
        temperature_2m_max: Vec<f64>,
        temperature_2m_min: Vec<f64>,
    }
    let r: Reply = serde_json::from_slice(json).ok()?;
    let (sky, label) = describe(r.current.weather_code);
    Some(Weather {
        degrees: r.current.temperature_2m.round() as i32,
        high: r.daily.temperature_2m_max.first()?.round() as i32,
        low: r.daily.temperature_2m_min.first()?.round() as i32,
        daytime: r.current.is_day != 0,
        sky,
        label,
    })
}

/// Google's public holiday calendars mostly go by country code; older ones
/// kept their names. "sa" is South Africa there, not Saudi Arabia.
pub fn holiday_path(country_code: &str) -> String {
    let code = country_code.to_ascii_lowercase();
    let name = match code.as_str() {
        "at" => "austrian",
        "au" => "australian",
        "bg" => "bulgarian",
        "br" => "brazilian",
        "ca" => "canadian",
        "cn" => "china",
        "cz" => "czech",
        "de" => "german",
        "dk" => "danish",
        "es" => "spain",
        "fi" => "finnish",
        "fr" => "french",
        "gb" => "uk",
        "gr" => "greek",
        "hk" => "hong_kong",
        "hr" => "croatian",
        "hu" => "hungarian",
        "id" => "indonesian",
        "ie" => "irish",
        "il" => "jewish",
        "in" => "indian",
        "it" => "italian",
        "jp" => "japanese",
        "kr" => "south_korea",
        "lt" => "lithuanian",
        "lv" => "latvian",
        "mx" => "mexican",
        "my" => "malaysia",
        "nl" => "dutch",
        "no" => "norwegian",
        "nz" => "new_zealand",
        "ph" => "philippines",
        "pl" => "polish",
        "pt" => "portuguese",
        "ro" => "romanian",
        "ru" => "russian",
        "sa" => "saudiarabian",
        "se" => "swedish",
        "sg" => "singapore",
        "si" => "slovenian",
        "sk" => "slovak",
        "tr" => "turkish",
        "tw" => "taiwan",
        "ua" => "ukrainian",
        "us" => "usa",
        "vn" => "vietnamese",
        "za" => "sa",
        other => other,
    };
    format!("/calendar/ical/en.{}%23holiday%40group.v.calendar.google.com/public/basic.ics", percent_encode(name))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Holiday {
    pub date: Date,
    pub name: String,
}

/// Reads the public holidays of an iCalendar file, in order of date. Other
/// entries, such as "Observance", are left out. `None` if it is no calendar.
pub fn parse_holidays(ics: &str) -> Option<Vec<Holiday>> {
    if !ics.trim_start().starts_with("BEGIN:VCALENDAR") {
        return None;
    }
    // Long lines are folded: a line break followed by a space continues them.
    let text = ics.replace("\r\n", "\n").replace("\n ", "");
    let mut list: Vec<Holiday> = text
        .split("BEGIN:VEVENT")
        .skip(1)
        .filter_map(|event| {
            let field =
                |name: &str| event.lines().find_map(|l| l.strip_prefix(name)?.split_once(':').map(|(_, value)| value));
            if !field("DESCRIPTION")?.starts_with("Public holiday") {
                return None;
            }
            let day = field("DTSTART")?;
            let number = |r: std::ops::Range<usize>| day.get(r)?.parse::<u16>().ok();
            let date = Date { year: number(0..4)? as i32, month: number(4..6)? as u8, day: number(6..8)? as u8 };
            let name = field("SUMMARY")?.replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\");
            ((1..=12).contains(&date.month) && (1..=31).contains(&date.day)).then_some(Holiday { date, name })
        })
        .collect();
    list.sort_by_key(|h| h.date);
    Some(list)
}

/// The first holiday today or later.
pub fn next_holiday(holidays: &[Holiday], today: Date) -> Option<&Holiday> {
    holidays.iter().find(|h| h.date >= today)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_city_search() {
        let json = br#"{"results":[
            {"id":1,"name":"Dhaka","latitude":23.7104,"longitude":90.40744,"country_code":"BD","country":"Bangladesh","admin1":"Dhaka Division"},
            {"id":2,"name":"Singapore","latitude":1.28,"longitude":103.85,"country_code":"SG","country":"Singapore"}],"generationtime_ms":0.5}"#;
        let cities = parse_cities(json).unwrap();
        assert_eq!(cities[0].full_name(), "Dhaka, Dhaka Division, Bangladesh");
        assert_eq!(cities[1].full_name(), "Singapore");
        // No match: the service leaves "results" out.
        assert_eq!(parse_cities(br#"{"generationtime_ms":0.5}"#), Some(vec![]));
        assert_eq!(parse_cities(b"<html>"), None);
    }

    #[test]
    fn city_names_are_safe_in_an_address() {
        assert!(city_path(" São Paulo ").contains("name=S%C3%A3o%20Paulo&"));
        assert!(city_path("ঢাকা").contains("name=%E0%A6%A2"));
        assert!(city_path("a&count=1#x").contains("name=a%26count%3D1%23x&count=10"));
    }

    #[test]
    fn reads_the_weather() {
        let json = br#"{"latitude":23.7,"current_units":{"time":"iso8601"},
            "current":{"time":"2026-12-28T18:00","interval":900,"temperature_2m":22.7,"weather_code":3,"is_day":0},
            "daily":{"time":["2026-12-28"],"temperature_2m_max":[25.4],"temperature_2m_min":[-0.4]}}"#;
        let w = parse_weather(json).unwrap();
        assert_eq!((w.degrees, w.high, w.low, w.daytime), (23, 25, 0, false));
        assert_eq!((w.sky, w.label), (Sky::Cloudy, "OVERCAST"));
        assert_eq!(parse_weather(br#"{"error":true,"reason":"x"}"#), None);
        assert!((0..=99).all(|c| describe(c).1.len() <= 12));
    }

    #[test]
    fn units_follow_the_country_of_the_city() {
        let city = |code: &str| City {
            name: "X".into(),
            region: String::new(),
            country: String::new(),
            country_code: code.into(),
            latitude: 23.7104,
            longitude: 90.40744,
        };
        assert!(weather_path(&city("BD")).contains("latitude=23.71&longitude=90.41&"));
        assert!(weather_path(&city("BD")).ends_with("temperature_unit=celsius"));
        assert!(weather_path(&city("US")).ends_with("temperature_unit=fahrenheit"));
    }

    #[test]
    fn holiday_calendars_by_country() {
        assert!(holiday_path("BD").contains("/en.bd%23holiday"));
        assert!(holiday_path("IN").contains("/en.indian%23holiday"));
        assert!(holiday_path("ZA").contains("/en.sa%23holiday"));
        assert!(holiday_path("SA").contains("/en.saudiarabian%23holiday"));
    }

    #[test]
    fn reads_public_holidays_only() {
        let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
            BEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20271216\r\nDESCRIPTION:Public holiday\r\nSUMMARY:Victory Day\r\nEND:VEVENT\r\n\
            BEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20270214\r\nDESCRIPTION:Observance\\nTo hide\r\nSUMMARY:Valentine's Day\r\nEND:VEVENT\r\n\
            BEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20270310\r\nDESCRIPTION:Public holiday\\nDate is ten\r\n tative\r\nSUMMARY:Eid ul-Fitr\\, a lo\r\n ng name\r\nEND:VEVENT\r\n\
            BEGIN:VEVENT\r\nDTSTART;VALUE=DATE:2027\r\nDESCRIPTION:Public holiday\r\nSUMMARY:Broken\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let list = parse_holidays(ics).unwrap();
        let names: Vec<_> = list.iter().map(|h| h.name.as_str()).collect();
        assert_eq!(names, ["Eid ul-Fitr, a long name", "Victory Day"]);

        let on = |year, month, day| next_holiday(&list, Date { year, month, day }).map(|h| h.date.month);
        assert_eq!(on(2027, 3, 10), Some(3));
        assert_eq!(on(2027, 3, 11), Some(12));
        assert_eq!(on(2028, 1, 1), None);
        assert_eq!(parse_holidays("<html>error</html>"), None);
    }
}
