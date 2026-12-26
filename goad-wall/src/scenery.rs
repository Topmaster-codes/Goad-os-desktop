//! The numbers behind the `pines` wallpaper: where the sun and moon stand in the picture, the
//! season, and the weather eased from one reading to the next so that nothing jumps.
//!
//! The view looks over the lake towards the equator, so the sun and moon rise on one side of
//! the picture, cross it and set on the other: left to right north of the equator, right to
//! left south of it.

use std::f32::consts::TAU;

use crate::design::Params;
use crate::feed::{Place, Readings, Weather, Wind};
use crate::sky::{self, Seen};

/// How many of each the overlay draws; `pines.wgsl` has the same numbers (a test checks them).
pub const TREES: usize = 74;
pub const FALLING: usize = 900;
pub const DRIFTING: usize = 70;

// until the weather says where we are
const SOMEWHERE: Place = (45.0, 0.0);
// everything carried by the wind wraps here: each thing's pace is a multiple of 1/64
const TRAVEL_WRAP: f32 = 64.0;

/// What the sky is doing, every amount from 0, none, to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Conditions {
    pub rain: f32,
    pub snow: f32,
    pub thunder: f32,
    pub cloud: f32,
    pub fog: f32,
}

/// Reads the World Weather Online codes wttr.in uses, as the bar's weather page does.
pub fn conditions(weather: Weather) -> Conditions {
    let code = weather.code;
    let (mut rain, snow): (f32, f32) = match code {
        // patchy rain and drizzle
        176 | 263 | 266 => (0.18, 0.0),
        185 | 281 => (0.22, 0.0),
        284 => (0.3, 0.0),
        // light, moderate and heavy rain
        293 | 296 | 311 | 353 => (0.35, 0.0),
        299 | 302 | 314 => (0.6, 0.0),
        356 => (0.72, 0.0),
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
    };
    // the measured amount tells a hard shower from a soft one with the same name
    if rain > 0.0 {
        rain = (rain + (weather.precipitation_mm / 8.0).clamp(0.0, 1.0) * 0.2).min(1.0);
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
    let mut cloud = f32::from(weather.cloud.min(100)) / 100.0;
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
    Conditions {
        rain,
        snow,
        thunder,
        cloud,
        fog,
    }
}

/// How far the wind carries things to the right of the picture, -1 to 1 of its strength, for a
/// wind coming from `degrees`. North of the equator the view is south, so a west wind (270)
/// blows from the right of the picture to the left.
pub fn across(degrees: f32, latitude: f32) -> f32 {
    let right = degrees.to_radians().sin();
    if latitude >= 0.0 { right } else { -right }
}

pub fn place(readings: &Readings) -> Place {
    readings.place.unwrap_or(SOMEWHERE)
}

#[derive(Clone, Copy, Debug)]
pub struct Sky {
    now: Conditions,
    // how far the wind has carried things sideways, in screen widths
    travel: f32,
    // the phases of the gusts and of the trembling of the branches
    gust: f32,
    flutter: f32,
}

impl Sky {
    pub fn new(weather: Weather) -> Self {
        Self {
            now: conditions(weather),
            travel: 0.0,
            gust: 0.0,
            flutter: 0.0,
        }
    }

    /// Moves on by `seconds` towards the latest reading.
    pub fn advance(&mut self, weather: Weather, wind: Wind, latitude: f32, seconds: f32) {
        let target = conditions(weather);
        let ease = 1.0 - (-seconds / 6.0).exp();
        let towards = |from: &mut f32, to: f32| *from += (to - *from) * ease;
        towards(&mut self.now.rain, target.rain);
        towards(&mut self.now.snow, target.snow);
        towards(&mut self.now.thunder, target.thunder);
        towards(&mut self.now.cloud, target.cloud);
        towards(&mut self.now.fog, target.fog);

        let kmh = wind.kmh.clamp(0.0, 90.0);
        let push = across(wind.degrees, latitude) * (0.003 + 0.0022 * kmh);
        self.travel = (self.travel + push * seconds).rem_euclid(TRAVEL_WRAP);
        // the rates change with the wind but the phases never jump
        self.gust = (self.gust + (0.35 + 0.045 * kmh) * seconds).rem_euclid(TAU);
        self.flutter = (self.flutter + (1.3 + 0.07 * kmh) * seconds).rem_euclid(TAU);
    }

    /// The frame's numbers, in the layout `pines.wgsl` describes.
    pub fn params(&self, readings: &Readings, wind: Wind, unix: f64) -> Params {
        let (latitude, longitude) = place(readings);
        let sun = sky::sun(unix, latitude, longitude);
        let moon = sky::moon(unix, latitude, longitude);
        let season = sky::season(unix, latitude);
        // degrees to the right of straight ahead
        let aside = |seen: Seen| {
            // ahead is south (180) north of the equator, and north (0) south of it
            if latitude >= 0.0 {
                seen.azimuth - 180.0
            } else {
                (seen.azimuth + 180.0).rem_euclid(360.0) - 180.0
            }
        };
        // a waxing moon is lit on the right seen from the north, on the left from the south
        let lit_side = if moon.waxing == (latitude >= 0.0) {
            1.0
        } else {
            -1.0
        };
        let step = |low: f32, high: f32, x: f32| {
            let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let daylight = step(-8.0, 8.0, sun.altitude);
        // the glow of dawn and dusk, strongest with the sun just at the horizon
        let glow = (1.0 - ((sun.altitude - 1.0).abs() / 11.0)).clamp(0.0, 1.0);
        let strength = (wind.kmh / 45.0).clamp(0.0, 1.0);

        let mut params: Params = [[0.0; 4]; 16];
        params[0] = [aside(sun), sun.altitude, daylight, glow];
        params[1] = [aside(moon.seen), moon.seen.altitude, moon.lit, lit_side];
        params[2] = [season.snow, season.spring, season.summer, season.autumn];
        params[3] = [self.now.rain, self.now.snow, self.now.cloud, self.now.fog];
        params[4] = [
            across(wind.degrees, latitude) * strength,
            strength,
            self.gust,
            self.flutter,
        ];
        params[5] = [self.travel, self.now.thunder, 0.0, 0.0];
        params
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEST: Wind = Wind {
        kmh: 30.0,
        degrees: 270.0,
    };

    fn weather(code: u16) -> Weather {
        Weather {
            code,
            cloud: 0,
            precipitation_mm: 0.0,
        }
    }

    #[test]
    fn the_shader_draws_as_many_as_we_ask_for() {
        let shader = include_str!("shaders/pines.wgsl");
        for (name, count) in [
            ("TREES", TREES),
            ("FALLING", FALLING),
            ("DRIFTING", DRIFTING),
        ] {
            assert!(
                shader.contains(&format!("const {name}: u32 = {count}u;")),
                "{name}"
            );
        }
    }

    #[test]
    fn the_codes_say_what_falls() {
        assert_eq!(conditions(weather(113)), Conditions::default());
        let rain = conditions(weather(308));
        assert!(rain.rain > 0.8 && rain.snow == 0.0 && rain.cloud > 0.8);
        let snow = conditions(weather(338));
        assert!(snow.snow > 0.9 && snow.rain == 0.0);
        assert!(conditions(weather(389)).thunder > 0.9);
        assert!(conditions(weather(248)).fog > 0.9);
    }

    #[test]
    fn a_west_wind_blows_left_in_the_north_and_right_in_the_south() {
        assert!(across(270.0, 45.0) < -0.99);
        assert!(across(270.0, -34.0) > 0.99);
        assert!(across(0.0, 45.0).abs() < 1e-6);
    }

    #[test]
    fn the_weather_eases_in_and_the_wind_carries() {
        let mut sky = Sky::new(weather(113));
        sky.advance(weather(308), WEST, 45.0, 0.1);
        assert!(sky.now.rain > 0.0 && sky.now.rain < 0.1);
        for _ in 0..600 {
            sky.advance(weather(308), WEST, 45.0, 0.1);
        }
        assert!(sky.now.rain > 0.85);
        // carried leftwards, which wraps round to the top of the range
        assert!(sky.travel > 32.0);
    }

    #[test]
    fn the_sun_crosses_from_left_to_right() {
        let readings = Readings {
            place: Some((41.88, -87.63)),
            ..Readings::default()
        };
        let sky = Sky::new(weather(113));
        // 25 December 2026, 8:00, noon and 16:00 Central Standard Time
        let [morning, noon, evening] = [14, 18, 22]
            .map(|hour| sky.params(&readings, WEST, 1_798_156_800.0 + 3600.0 * f64::from(hour))[0]);
        assert!(
            morning[0] < -40.0 && evening[0] > 40.0,
            "{morning:?} {evening:?}"
        );
        assert!(noon[1] > morning[1] && noon[1] > evening[1]);
        assert!(morning[3] > 0.5 && noon[3] == 0.0);
        // in Sydney the view is north, so it goes the other way
        let south = Readings {
            place: Some((-33.87, 151.21)),
            ..Readings::default()
        };
        // 8:00 and 17:00 there on the same day
        let [morning, evening] = [-3, 6]
            .map(|hour| sky.params(&south, WEST, 1_798_156_800.0 + 3600.0 * f64::from(hour))[0]);
        assert!(
            morning[0] > 40.0 && evening[0] < -40.0,
            "{morning:?} {evening:?}"
        );
    }
}
