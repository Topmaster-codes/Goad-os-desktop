// SPDX-License-Identifier: GPL-3.0-or-later
//! Current weather for the center menu, from wttr.in.

use std::fs;
use std::process::Command;
use std::thread;
use std::time::{Duration, SystemTime};

use amane::Service;

const REFRESH: Duration = Duration::from_secs(15 * 60);
const RETRY: Duration = Duration::from_secs(45);
// Checked against the wall clock in short steps: a single long sleep does not
// advance while the machine is suspended.
const TICK: Duration = Duration::from_secs(15);

#[derive(Clone, PartialEq)]
pub struct Reading {
    pub place: String,
    pub condition: String,
    pub code: u16,
    pub temperature: String,
    pub feels_like: String,
    pub high: String,
    pub low: String,
}

pub enum Weather {
    Loading,
    Unavailable,
    Ready(Reading),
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
                    let same = matches!(&*Self::read(), Self::Ready(old) if *old == reading);
                    if !same {
                        *Self::write() = Self::Ready(reading);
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

fn locale_uses_fahrenheit() -> bool {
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
    // One field per line, in the order parse_reading expects.
    const SCRIPT: &str = r#"
curl -fsS --globoff --max-time 10 "$1" 2>/dev/null | jq -r '
    .current_condition[0] as $now | .weather[0] as $today |
    [
        (.nearest_area[0].areaName[0].value // ""),
        $now.weatherDesc[0].value, $now.weatherCode,
        $now.temp_C, $now.temp_F,
        $now.FeelsLikeC, $now.FeelsLikeF,
        $today.maxtempC, $today.maxtempF,
        $today.mintempC, $today.mintempF
    ] | .[] | tostring | gsub("[\\r\\n]+"; " ")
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

fn parse_reading(text: &str, settings: &Settings) -> Option<Reading> {
    let fields: Vec<&str> = text.lines().map(str::trim).collect();
    let [
        area,
        condition,
        code,
        temperature_c,
        temperature_f,
        feels_c,
        feels_f,
        high_c,
        high_f,
        low_c,
        low_f,
    ] = fields[..]
    else {
        return None;
    };

    let degrees = |celsius: &str, fahrenheit: &str| {
        let value = if settings.fahrenheit {
            fahrenheit
        } else {
            celsius
        };
        value.parse::<i32>().ok().map(|value| format!("{value}°"))
    };
    // a named location reads better than the weather station wttr.in picked
    let place = if settings.location.is_empty() {
        area
    } else {
        &settings.location
    };

    Some(Reading {
        place: place.to_owned(),
        condition: condition.to_owned(),
        code: code.parse().ok()?,
        temperature: degrees(temperature_c, temperature_f)?,
        feels_like: degrees(feels_c, feels_f)?,
        high: degrees(high_c, high_f)?,
        low: degrees(low_c, low_f)?,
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

    const SAMPLE: &str = "Austin\nPartly cloudy\n116\n8\n46\n5\n41\n12\n54\n4\n39\n";

    #[test]
    fn reads_both_units() {
        let imperial = parse_reading(SAMPLE, &Settings::parse("", true)).unwrap();
        assert_eq!(imperial.temperature, "46°");
        assert_eq!(imperial.low, "39°");
        assert_eq!(imperial.place, "Austin");

        let metric = parse_reading(SAMPLE, &Settings::parse("units = C", true)).unwrap();
        assert_eq!(metric.temperature, "8°");
        assert_eq!(metric.high, "12°");
    }

    #[test]
    fn rejects_empty_or_partial_answers() {
        let settings = Settings::default();
        assert!(parse_reading("", &settings).is_none());
        assert!(parse_reading("Austin\nSunny\n113\n", &settings).is_none());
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
