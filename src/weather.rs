// SPDX-License-Identifier: GPL-3.0-or-later
//! The weather and a three day forecast, from wttr.in, for the center menu and
//! the weather window.

use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, SystemTime};

use amane::Service;

const REFRESH: Duration = Duration::from_secs(15 * 60);
const RETRY: Duration = Duration::from_secs(45);
// Checked against the wall clock in short steps: a single long sleep does not
// advance while the machine is suspended.
const TICK: Duration = Duration::from_millis(500);

static REFETCH: AtomicBool = AtomicBool::new(false);

// weather.conf has changed, so the next reading is wanted now
pub fn refetch() {
    REFETCH.store(true, Ordering::Relaxed);
}

#[derive(Clone, PartialEq)]
pub struct Reading {
    pub place: String,
    pub condition: String,
    pub code: u16,
    pub temperature: String,
    pub feels_like: String,
    pub high: String,
    pub low: String,
    // percent of the sky covered
    pub cloud: u8,
    // the amounts that drive the weather window's effects, always metric
    pub precipitation_mm: f32,
    pub wind_kmph: f32,
    // the direction the wind comes from, clockwise from north
    pub wind_degrees: f32,
    // the rest is text in the chosen units, empty when wttr.in left it out
    pub wind: String,
    pub precipitation: String,
    pub humidity: String,
    pub pressure: String,
    pub visibility: String,
    pub uv: String,
    // minutes the place's clock is ahead of UTC
    pub utc_offset: Option<i32>,
    // today first
    pub days: Vec<Day>,
}

#[derive(Clone, PartialEq, Default)]
pub struct Day {
    // "2026-12-04"
    pub date: String,
    pub high: String,
    pub low: String,
    // minutes after the place's midnight; None where the sun does not rise or set
    pub sunrise: Option<u32>,
    pub sunset: Option<u32>,
    pub moon_phase: String,
    // percent of the moon that is lit
    pub moon_light: Option<u8>,
    pub hours: Vec<Hour>,
}

#[derive(Clone, PartialEq)]
pub struct Hour {
    // minutes after midnight
    pub minute: u32,
    pub temperature: String,
    pub code: u16,
    pub rain_chance: u8,
    pub snow_chance: u8,
}

pub enum Weather {
    Loading,
    Unavailable,
    // boxed: a reading with its forecast is far larger than the other two
    Ready(Box<Reading>),
}

impl Service for Weather {
    // Never touches the network: this runs on whichever thread reads first.
    fn new() -> Self {
        Self::Loading
    }

    // The request runs without the lock, so a slow network never stalls the bar.
    fn listen() {
        loop {
            let fetched = fetch(&Settings::load());
            let wait = if fetched.is_some() { REFRESH } else { RETRY };

            match fetched {
                Some(reading) => {
                    let same = matches!(&*Self::read(), Self::Ready(old) if **old == reading);
                    if !same {
                        *Self::write() = Self::Ready(Box::new(reading));
                    }
                }
                // keep showing the last good reading through a failed refresh
                None => {
                    let loading = matches!(*Self::read(), Self::Loading);
                    if loading {
                        *Self::write() = Self::Unavailable;
                    }
                }
            }

            let fetched_at = SystemTime::now();
            while fetched_at.elapsed().is_ok_and(|elapsed| elapsed < wait) {
                if REFETCH.swap(false, Ordering::Relaxed) {
                    break;
                }
                thread::sleep(TICK);
            }
        }
    }
}

// Read from ~/.config/amane/weather.conf, one key=value per line:
//   location=Chicago     (left out: wttr.in guesses from your IP address)
//   units=F              (F or C; left out: follows the locale)
#[derive(Default)]
struct Settings {
    location: String,
    fahrenheit: bool,
}

impl Settings {
    fn load() -> Self {
        let text = crate::amane_config_dir()
            .and_then(|dir| fs::read_to_string(dir.join("weather.conf")).ok())
            .unwrap_or_default();
        Self::parse(&text, locale_uses_fahrenheit())
    }

    fn parse(text: &str, fahrenheit_by_default: bool) -> Self {
        let mut settings = Self {
            location: String::new(),
            fahrenheit: fahrenheit_by_default,
        };
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "location" => value.clone_into(&mut settings.location),
                "units" if value.eq_ignore_ascii_case("f") => settings.fahrenheit = true,
                "units" if value.eq_ignore_ascii_case("c") => settings.fahrenheit = false,
                _ => {}
            }
        }
        settings
    }
}

pub fn locale_uses_fahrenheit() -> bool {
    ["LC_ALL", "LC_MEASUREMENT", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.is_empty())
        .is_some_and(|value| value.starts_with("en_US"))
}

fn encode_location(location: &str) -> String {
    let mut encoded = String::new();
    for byte in location.bytes() {
        if byte.is_ascii_alphanumeric() || b",.-_~".contains(&byte) {
            encoded.push(char::from(byte));
        } else if byte == b' ' {
            encoded.push('+');
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn fetch(settings: &Settings) -> Option<Reading> {
    // One record per line with tabs between its fields, as parse_reading expects:
    // "now" once, then each "day" followed by its "hour"s.
    const SCRIPT: &str = r#"
curl -fsS --globoff --max-time 10 "$1" 2>/dev/null | jq -r '
    (
        .current_condition[0] as $now |
        [
            "now", .nearest_area[0].areaName[0].value,
            $now.weatherDesc[0].value, $now.weatherCode,
            $now.temp_C, $now.temp_F, $now.FeelsLikeC, $now.FeelsLikeF,
            $now.cloudcover, $now.humidity,
            $now.precipMM, $now.precipInches,
            $now.windspeedKmph, $now.windspeedMiles,
            $now.winddir16Point, $now.winddirDegree,
            $now.pressure, $now.pressureInches,
            $now.visibility, $now.visibilityMiles,
            $now.uvIndex, $now.localObsDateTime, $now.observation_time
        ]
    ),
    (
        .weather[] |
        (
            [
                "day", .date, .maxtempC, .maxtempF, .mintempC, .mintempF,
                .astronomy[0].sunrise, .astronomy[0].sunset,
                .astronomy[0].moon_phase, .astronomy[0].moon_illumination
            ]
        ),
        (
            .hourly[]? |
            ["hour", .time, .tempC, .tempF, .weatherCode, .chanceofrain, .chanceofsnow]
        )
    )
    | map(. // "" | tostring | gsub("[\\t\\r\\n]+"; " ")) | join("\t")
' 2>/dev/null
"#;

    let url = format!(
        "https://wttr.in/{}?format=j1",
        encode_location(&settings.location)
    );
    let output = Command::new("sh")
        .args(["-c", SCRIPT, "amane-weather"])
        .arg(url)
        .output()
        .ok()
        .filter(|output| output.status.success())?;

    parse_reading(&String::from_utf8_lossy(&output.stdout), settings)
}

fn degrees(settings: &Settings, celsius: &str, fahrenheit: &str) -> Option<String> {
    let value = if settings.fahrenheit {
        fahrenheit
    } else {
        celsius
    };
    value.parse::<i32>().ok().map(|value| format!("{value}°"))
}

// the value in the chosen units with its unit, or nothing if it is missing
fn measure(settings: &Settings, metric: (&str, &str), imperial: (&str, &str)) -> String {
    let (value, unit) = if settings.fahrenheit {
        imperial
    } else {
        metric
    };
    if value.is_empty() {
        String::new()
    } else {
        format!("{value}{unit}")
    }
}

// "07:05 AM" as minutes after midnight
pub fn clock_minutes(text: &str) -> Option<u32> {
    let (time, half) = text.trim().split_once(' ')?;
    let (hour, minute) = time.split_once(':')?;
    let hour: u32 = hour.parse().ok()?;
    let minute: u32 = minute.parse().ok()?;
    let afternoon = match half.trim() {
        "AM" => 0,
        "PM" => 12,
        _ => return None,
    };
    ((1..=12).contains(&hour) && minute < 60).then_some((hour % 12 + afternoon) * 60 + minute)
}

// How far the place's clock is ahead of UTC, from the same observation told on
// both: "2026-12-04 05:48 PM" there and "11:48 PM" in UTC.
fn utc_offset(local: &str, utc: &str) -> Option<i32> {
    let (_, local) = local.trim().split_once(' ')?;
    let mut ahead = clock_minutes(local)? as i32 - clock_minutes(utc)? as i32;
    // clocks run from 12 hours behind to 14 ahead; past that the date differs
    if ahead > 14 * 60 {
        ahead -= 24 * 60;
    } else if ahead < -12 * 60 {
        ahead += 24 * 60;
    }
    // every zone is a whole number of quarter hours
    Some((ahead as f32 / 15.0).round() as i32 * 15)
}

fn parse_day(fields: &[&str], settings: &Settings) -> Option<Day> {
    let [
        _,
        date,
        high_c,
        high_f,
        low_c,
        low_f,
        sunrise,
        sunset,
        moon_phase,
        moon_light,
    ] = fields[..]
    else {
        return None;
    };
    Some(Day {
        date: date.to_owned(),
        high: degrees(settings, high_c, high_f)?,
        low: degrees(settings, low_c, low_f)?,
        sunrise: clock_minutes(sunrise),
        sunset: clock_minutes(sunset),
        moon_phase: moon_phase.to_owned(),
        moon_light: moon_light.parse().ok(),
        hours: Vec::new(),
    })
}

fn parse_hour(fields: &[&str], settings: &Settings) -> Option<Hour> {
    let [_, time, celsius, fahrenheit, code, rain, snow] = fields[..] else {
        return None;
    };
    // "0", "300" up to "2100"
    let time: u32 = time.parse().ok()?;
    Some(Hour {
        minute: time / 100 * 60 + time % 100,
        temperature: degrees(settings, celsius, fahrenheit)?,
        code: code.parse().ok()?,
        rain_chance: rain.parse().unwrap_or(0),
        snow_chance: snow.parse().unwrap_or(0),
    })
}

fn parse_reading(text: &str, settings: &Settings) -> Option<Reading> {
    let records: Vec<Vec<&str>> = text
        .lines()
        .map(|line| line.split('\t').map(str::trim).collect())
        .collect();

    let mut days: Vec<Day> = Vec::new();
    for fields in &records {
        match fields.first() {
            Some(&"day") => days.push(parse_day(fields, settings)?),
            Some(&"hour") => {
                if let (Some(day), Some(hour)) = (days.last_mut(), parse_hour(fields, settings)) {
                    day.hours.push(hour);
                }
            }
            _ => {}
        }
    }

    let now = records
        .iter()
        .find(|fields| fields.first() == Some(&"now"))?;
    let [
        _,
        area,
        condition,
        code,
        temperature_c,
        temperature_f,
        feels_c,
        feels_f,
        cloud,
        humidity,
        precipitation_mm,
        precipitation_in,
        wind_kmph,
        wind_mph,
        wind_from,
        wind_degrees,
        pressure_hpa,
        pressure_in,
        visibility_km,
        visibility_miles,
        uv,
        observed_local,
        observed_utc,
    ] = now[..]
    else {
        return None;
    };

    // a named location reads better than the weather station wttr.in picked
    let place = if settings.location.is_empty() {
        area
    } else {
        &settings.location
    };
    let mut wind = measure(settings, (wind_kmph, " km/h"), (wind_mph, " mph"));
    if !wind.is_empty() && !wind_from.is_empty() {
        wind = format!("{wind} {wind_from}");
    }
    let today = days.first()?;

    Some(Reading {
        place: place.to_owned(),
        condition: condition.to_owned(),
        code: code.parse().ok()?,
        temperature: degrees(settings, temperature_c, temperature_f)?,
        feels_like: degrees(settings, feels_c, feels_f)?,
        high: today.high.clone(),
        low: today.low.clone(),
        cloud: cloud.parse().unwrap_or(0),
        precipitation_mm: precipitation_mm.parse().unwrap_or(0.0),
        wind_kmph: wind_kmph.parse().unwrap_or(0.0),
        wind_degrees: wind_degrees.parse().unwrap_or(0.0),
        wind,
        precipitation: measure(
            settings,
            (precipitation_mm, " mm"),
            (precipitation_in, " in"),
        ),
        humidity: measure(settings, (humidity, "%"), (humidity, "%")),
        pressure: measure(settings, (pressure_hpa, " hPa"), (pressure_in, " inHg")),
        visibility: measure(settings, (visibility_km, " km"), (visibility_miles, " mi")),
        uv: uv.to_owned(),
        utc_offset: utc_offset(observed_local, observed_utc),
        days,
    })
}

// Nerd Font weather glyphs for the World Weather Online codes wttr.in uses.
pub fn icon(code: u16) -> &'static str {
    match code {
        113 => "\u{f0599}",
        116 => "\u{f0595}",
        119 | 122 => "\u{f0590}",
        143 | 248 | 260 => "\u{f0591}",
        200 | 386..=395 => "\u{f0593}",
        179..=185 | 227 | 230 | 317..=338 | 350 | 362..=377 => "\u{f0598}",
        299..=314 | 356 | 359 => "\u{f0596}",
        176 | 263..=296 | 353 => "\u{f0597}",
        _ => "\u{f0590}",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "now\tAustin\tPartly cloudy\t116\t8\t46\t5\t41\t50\t70\t0.4\t0.0\t18\t11\tNW\t315\t1019\t30\t16\t9\t2\t2026-12-04 05:48 PM\t11:48 PM\n\
day\t2026-12-04\t12\t54\t4\t39\t07:12 AM\t05:31 PM\tWaning Crescent\t22\n\
hour\t0\t6\t43\t113\t0\t0\n\
hour\t2100\t7\t45\t296\t81\t0\n\
day\t2026-12-05\t14\t57\t6\t43\tNo sunrise\t\tNew Moon\t\n";

    #[test]
    fn reads_both_units() {
        let imperial = parse_reading(SAMPLE, &Settings::parse("", true)).unwrap();
        assert_eq!(imperial.temperature, "46°");
        assert_eq!(imperial.low, "39°");
        assert_eq!(imperial.place, "Austin");
        assert_eq!(imperial.wind, "11 mph NW");
        assert_eq!(imperial.pressure, "30 inHg");

        let metric = parse_reading(SAMPLE, &Settings::parse("units = C", true)).unwrap();
        assert_eq!(metric.temperature, "8°");
        assert_eq!(metric.high, "12°");
        assert_eq!(metric.wind, "18 km/h NW");
        assert_eq!(metric.precipitation, "0.4 mm");
    }

    #[test]
    fn reads_the_forecast_and_the_places_clock() {
        let reading = parse_reading(SAMPLE, &Settings::default()).unwrap();
        assert_eq!(reading.utc_offset, Some(-360));
        assert_eq!(reading.days.len(), 2);
        assert_eq!(reading.days[0].sunrise, Some(7 * 60 + 12));
        assert_eq!(reading.days[0].sunset, Some(17 * 60 + 31));
        assert_eq!(reading.days[0].hours.len(), 2);
        assert_eq!(reading.days[0].hours[1].minute, 21 * 60);
        assert_eq!(reading.days[0].hours[1].rain_chance, 81);
        assert_eq!(reading.days[1].sunrise, None);
        assert_eq!(reading.days[1].moon_light, None);
    }

    #[test]
    fn rejects_empty_or_partial_answers() {
        let settings = Settings::default();
        assert!(parse_reading("", &settings).is_none());
        assert!(parse_reading("now\tAustin\tSunny\t113\n", &settings).is_none());
        // the current conditions alone, without a day
        let first = SAMPLE.lines().next().unwrap();
        assert!(parse_reading(first, &settings).is_none());
    }

    #[test]
    fn the_clock_offset_survives_a_change_of_date() {
        // 1:30 in the morning in Delhi, still the evening before in UTC
        assert_eq!(
            utc_offset("2026-12-05 01:30 AM", "08:00 PM"),
            Some(5 * 60 + 30)
        );
        assert_eq!(utc_offset("2026-12-04 06:00 PM", "02:00 AM"), Some(-480));
        assert_eq!(utc_offset("", "02:00 AM"), None);
    }

    #[test]
    fn location_is_safe_to_put_in_a_url() {
        let settings = Settings::parse("location= São Paulo?x=1 ", false);
        assert_eq!(
            encode_location(&settings.location),
            "S%C3%A3o+Paulo%3Fx%3D1"
        );
    }
}
