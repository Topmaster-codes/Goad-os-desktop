// SPDX-License-Identifier: GPL-3.0-or-later
//! What the weather window should look like: how hard it rains, how much cloud,
//! where the sun or moon stands. Plain std on purpose, so it is tested without
//! the UI.

use std::f32::consts::PI;

// every amount runs from 0, none, to 1
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Conditions {
    pub rain: f32,
    pub snow: f32,
    pub thunder: f32,
    pub cloud: f32,
    pub fog: f32,
    // -1 blows hard to the left of the window, 1 hard to the right
    pub wind: f32,
}

const fn of(rain: f32, snow: f32, thunder: f32, cloud: f32, fog: f32) -> Conditions {
    Conditions {
        rain,
        snow,
        thunder,
        cloud,
        fog,
        wind: 0.0,
    }
}

// how hard it rains and snows for the World Weather Online codes wttr.in uses
fn precipitation(code: u16) -> (f32, f32) {
    match code {
        // patchy rain and drizzle
        176 | 263 | 266 => (0.18, 0.0),
        185 | 281 => (0.22, 0.0),
        284 => (0.3, 0.0),
        // light rain
        293 | 296 | 311 | 353 => (0.35, 0.0),
        // moderate rain
        299 | 302 | 314 => (0.6, 0.0),
        356 => (0.72, 0.0),
        // heavy and torrential rain
        305 | 308 => (0.88, 0.0),
        359 => (1.0, 0.0),
        // rain with thunder
        200 => (0.2, 0.0),
        386 => (0.45, 0.0),
        389 => (0.85, 0.0),
        // sleet and ice pellets
        182 | 317 | 350 | 362 | 374 => (0.25, 0.25),
        320 | 365 | 377 => (0.45, 0.45),
        // snow
        179 | 323 | 326 | 368 => (0.0, 0.3),
        227 | 329 | 332 => (0.0, 0.6),
        230 | 335 | 338 | 371 => (0.0, 0.95),
        392 => (0.0, 0.4),
        395 => (0.0, 0.8),
        _ => (0.0, 0.0),
    }
}

pub fn conditions(
    code: u16,
    cloud_percent: u8,
    precipitation_mm: f32,
    wind_kmph: f32,
    wind_degrees: f32,
) -> Conditions {
    let (mut rain, snow) = precipitation(code);
    // the measured amount tells a hard shower from a soft one with the same name
    if rain > 0.0 {
        rain = (rain + (precipitation_mm / 8.0).clamp(0.0, 1.0) * 0.2).min(1.0);
    }
    let thunder = match code {
        200 => 0.45,
        386 | 392 => 0.65,
        389 | 395 => 1.0,
        _ => 0.0,
    };
    let fog = match code {
        143 => 0.6,
        248 | 260 => 0.95,
        _ => 0.0,
    };
    let mut cloud = f32::from(cloud_percent.min(100)) / 100.0;
    // whatever the cover says, rain has to fall from something
    if rain > 0.0 || snow > 0.0 {
        cloud = cloud.max(0.55 + 0.4 * rain.max(snow));
    }
    cloud = match code {
        116 => cloud.max(0.35),
        119 => cloud.max(0.65),
        122 => cloud.max(0.9),
        _ => cloud,
    };
    // the wind is named for where it comes from: a west wind blows to the right
    let across = -wind_degrees.to_radians().sin();
    Conditions {
        rain,
        snow,
        thunder,
        cloud,
        fog,
        wind: across * (wind_kmph / 45.0).clamp(0.0, 1.0),
    }
}

// the weather the window can be switched to, to look at its effects
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Preview {
    #[default]
    Live,
    Clear,
    Cloudy,
    Drizzle,
    Rain,
    Downpour,
    Storm,
    Snow,
    Fog,
}

impl Preview {
    pub const ALL: [Self; 9] = [
        Self::Live,
        Self::Clear,
        Self::Cloudy,
        Self::Drizzle,
        Self::Rain,
        Self::Downpour,
        Self::Storm,
        Self::Snow,
        Self::Fog,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Live => "Live",
            Self::Clear => "Clear",
            Self::Cloudy => "Cloudy",
            Self::Drizzle => "Drizzle",
            Self::Rain => "Rain",
            Self::Downpour => "Downpour",
            Self::Storm => "Storm",
            Self::Snow => "Snow",
            Self::Fog => "Fog",
        }
    }

    // None for Live, which shows the real weather
    pub fn conditions(self) -> Option<Conditions> {
        let mut conditions = match self {
            Self::Live => return None,
            Self::Clear => of(0.0, 0.0, 0.0, 0.08, 0.0),
            Self::Cloudy => of(0.0, 0.0, 0.0, 0.75, 0.0),
            Self::Drizzle => of(0.2, 0.0, 0.0, 0.7, 0.0),
            Self::Rain => of(0.55, 0.0, 0.0, 0.85, 0.0),
            Self::Downpour => of(1.0, 0.0, 0.0, 0.97, 0.0),
            Self::Storm => of(0.85, 0.0, 1.0, 0.97, 0.0),
            Self::Snow => of(0.0, 0.75, 0.0, 0.85, 0.0),
            Self::Fog => of(0.0, 0.0, 0.0, 0.5, 0.95),
        };
        conditions.wind = 0.3;
        Some(conditions)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sky {
    // 0 is night and 1 is day
    pub daylight: f32,
    // the colors of sunrise and sunset, strongest right at them
    pub twilight: f32,
    pub night: bool,
    // where the sun or moon stands, as parts of the window's width and height
    pub across: f32,
    pub down: f32,
    // 0 is the new moon and 0.5 the full one
    pub moon: f32,
}

// used where wttr.in gives no sunrise or sunset
const SUNRISE: u32 = 7 * 60;
const SUNSET: u32 = 19 * 60;
// half the time the sky takes to turn between night and day
const DUSK: f32 = 45.0;

fn smooth(from: f32, to: f32, value: f32) -> f32 {
    let amount = ((value - from) / (to - from)).clamp(0.0, 1.0);
    amount * amount * (3.0 - 2.0 * amount)
}

// where the moon is in its cycle, from its name and how much of it is lit
fn moon_cycle(name: &str, lit_percent: Option<u8>) -> f32 {
    let named = match name.trim().to_ascii_lowercase().as_str() {
        "new moon" => 0.0,
        "waxing crescent" => 0.125,
        "first quarter" => 0.25,
        "waxing gibbous" => 0.375,
        "waning gibbous" => 0.625,
        "last quarter" | "third quarter" => 0.75,
        "waning crescent" => 0.875,
        // "full moon", and anything unknown
        _ => 0.5,
    };
    let Some(percent) = lit_percent else {
        return named;
    };
    let lit = f32::from(percent.min(100)) / 100.0;
    // the lit part of a moon this far into its cycle is (1 - cos) / 2
    let waxing = (1.0 - 2.0 * lit).clamp(-1.0, 1.0).acos() / (2.0 * PI);
    if named > 0.5 { 1.0 - waxing } else { waxing }
}

pub fn sky(
    minute: u32,
    sunrise: Option<u32>,
    sunset: Option<u32>,
    moon_name: &str,
    moon_lit: Option<u8>,
) -> Sky {
    let rise = sunrise.unwrap_or(SUNRISE) as f32;
    let set = (sunset.unwrap_or(SUNSET) as f32).max(rise + 1.0);
    let now = minute as f32;

    let daylight = smooth(rise - DUSK, rise + DUSK, now) - smooth(set - DUSK, set + DUSK, now);
    let near = |moment: f32| (1.0 - (now - moment).abs() / 75.0).max(0.0);

    let up = now >= rise && now < set;
    let passed = if up {
        (now - rise) / (set - rise)
    } else {
        // the night runs from sunset round to the next sunrise
        (now - set).rem_euclid(1440.0) / (1440.0 - (set - rise)).max(1.0)
    }
    .clamp(0.0, 1.0);

    Sky {
        daylight: daylight.clamp(0.0, 1.0),
        twilight: near(rise).max(near(set)),
        night: !up,
        // an arc over the open part of the window, right of the temperature
        across: 0.52 + 0.36 * passed,
        down: 0.28 - 0.15 * (PI * passed).sin(),
        moon: moon_cycle(moon_name, moon_lit),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rain_grows_with_the_code_and_the_amount() {
        let drizzle = conditions(266, 40, 0.1, 0.0, 0.0);
        let moderate = conditions(302, 40, 0.1, 0.0, 0.0);
        let heavy = conditions(308, 40, 0.1, 0.0, 0.0);
        assert!(drizzle.rain < moderate.rain && moderate.rain < heavy.rain);
        assert!(conditions(302, 40, 6.0, 0.0, 0.0).rain > moderate.rain);
        assert!(conditions(359, 40, 40.0, 0.0, 0.0).rain <= 1.0);
        // rain brings its own cloud
        assert!(drizzle.cloud > 0.55);
        assert_eq!(conditions(113, 5, 3.0, 0.0, 0.0).rain, 0.0);
    }

    #[test]
    fn thunder_snow_and_fog_come_from_the_code() {
        assert!(conditions(389, 90, 5.0, 0.0, 0.0).thunder > 0.9);
        assert_eq!(conditions(308, 90, 5.0, 0.0, 0.0).thunder, 0.0);
        let snow = conditions(338, 90, 2.0, 0.0, 0.0);
        assert!(snow.snow > 0.9 && snow.rain == 0.0);
        assert!(conditions(248, 50, 0.0, 0.0, 0.0).fog > 0.9);
    }

    #[test]
    fn a_west_wind_blows_to_the_right() {
        assert!(conditions(113, 0, 0.0, 45.0, 270.0).wind > 0.99);
        assert!(conditions(113, 0, 0.0, 45.0, 90.0).wind < -0.99);
        assert!(conditions(113, 0, 0.0, 45.0, 0.0).wind.abs() < 0.01);
    }

    #[test]
    fn only_live_has_no_weather_of_its_own() {
        for preview in Preview::ALL {
            assert_eq!(preview.conditions().is_none(), preview == Preview::Live);
        }
    }

    #[test]
    fn the_sun_crosses_by_day_and_the_moon_by_night() {
        let at = |minute| sky(minute, Some(420), Some(1140), "Full Moon", Some(100));
        let noon = at(780);
        assert!(!noon.night && noon.daylight > 0.99 && noon.twilight == 0.0);
        let midnight = at(0);
        assert!(midnight.night && midnight.daylight < 0.01);
        assert!(at(421).twilight > 0.9);
        assert!(at(430).across < noon.across && noon.across < at(1130).across);
        // highest in the middle of the day
        assert!(noon.down < at(430).down);
        // the night's arc carries on over midnight
        assert!(at(1150).across < midnight.across && midnight.across < at(410).across);
    }

    #[test]
    fn the_moon_follows_its_name_and_light() {
        assert!((moon_cycle("Full Moon", Some(100)) - 0.5).abs() < 0.01);
        assert!((moon_cycle("First Quarter", Some(50)) - 0.25).abs() < 0.01);
        assert!((moon_cycle("Last Quarter", Some(50)) - 0.75).abs() < 0.01);
        assert!(moon_cycle("Waning Crescent", Some(20)) > 0.75);
        assert_eq!(moon_cycle("Waxing Gibbous", None), 0.375);
    }
}
