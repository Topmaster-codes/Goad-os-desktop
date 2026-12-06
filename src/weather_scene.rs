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

// How long a strike's effects last: the flash and shake, then the lights stuttering,
// going out and, piece by piece, coming back.
const STRIKE_LASTS: f32 = 2.8;
// Strikes are rolled for in slots this long: each may have one, and some a second
// close behind it.
const SLOT: f32 = 2.3;

// What the lightning is doing at one moment.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Strike {
    // how bright the flash is, 0 to 1
    pub flash: f32,
    // whether the bolt itself shows
    pub bolt: bool,
    // where it comes down, as a part of the width
    pub across: f32,
    // shapes the bolt, and differs from one strike to the next
    pub seed: f32,
    // how far the thunder jolts the menu, in pixels across and down
    pub shake: (f32, f32),
    // which strike this is and how long ago it came, for `lights`
    key: u32,
    age: f32,
}

impl Strike {
    pub const NONE: Self = Self {
        flash: 0.0,
        bolt: false,
        across: 0.5,
        seed: 0.0,
        shake: (0.0, 0.0),
        key: 0,
        age: f32::INFINITY,
    };

    // How lit one piece of text is: 1 untouched, 0 the lights are out. Every piece
    // has its own number and its own turn, so they don't all come back together.
    pub fn lights(&self, part: u32) -> f32 {
        if self.age >= STRIKE_LASTS {
            return 1.0;
        }
        lights(self.key, self.age, part)
    }
}

fn mix_bits(mut bits: u32) -> u32 {
    bits ^= bits >> 16;
    bits = bits.wrapping_mul(0x7feb_352d);
    bits ^= bits >> 15;
    bits = bits.wrapping_mul(0x846c_a68b);
    bits ^ (bits >> 16)
}

// a number from 0 up to, not including, 1 that belongs to these two numbers alone
fn unit(first: u32, second: u32) -> f32 {
    let bits =
        mix_bits(first.wrapping_mul(0x9e37_79b1) ^ mix_bits(second.wrapping_add(0x85eb_ca6b)));
    (bits >> 8) as f32 / 16_777_216.0
}

// When strike `which` of a slot starts, in seconds from the page opening, if the
// slot has it. The first strike comes soon after the page opens.
fn strike_start(slot: u32, which: u32, thunder: f32) -> Option<f32> {
    if slot != 0 && unit(slot, 1) >= 0.12 + 0.3 * thunder {
        return None;
    }
    let first = if slot == 0 {
        0.8
    } else {
        slot as f32 * SLOT + unit(slot, 2) * (SLOT - 0.2)
    };
    match which {
        0 => Some(first),
        // some come as a pair
        _ => (unit(slot, 3) < 0.3).then(|| first + 0.45 + 0.4 * unit(slot, 4)),
    }
}

// One step of a stutter: the lights are on, dim or out, by turns and at random.
fn stutter(key: u32, salt: u32, age: f32) -> f32 {
    let step = (age / 0.04) as u32;
    let roll = unit(key, salt + step);
    if roll < 0.4 {
        1.0
    } else if roll < 0.75 {
        0.35 + 0.3 * unit(key, salt + 5000 + step)
    } else {
        0.05
    }
}

// How lit one piece of text is `age` seconds after a strike, like a TV with a
// flickering power supply: it stutters, usually goes out for a moment, and comes
// back with a stutter of its own, each piece at a time of its own.
fn lights(key: u32, age: f32, part: u32) -> f32 {
    if age < 0.04 {
        return 1.0;
    }
    let own = |which: u32| unit(key, 40_000 + part * 16 + which);
    let salt = 1000 + part * 100;
    if unit(key, 20) >= 0.8 {
        // only a stutter
        return if age < 0.5 + 0.2 * own(0) {
            stutter(key, salt, age)
        } else {
            1.0
        };
    }
    let out_at = 0.5 + 0.25 * unit(key, 21) + 0.12 * own(1);
    // some pieces are back quickly and a few lag behind the rest
    let back_at = out_at + 0.25 + 0.4 * unit(key, 22) + 0.9 * own(2) * own(2);
    if age < out_at {
        stutter(key, salt, age)
    } else if age < back_at {
        0.0
    } else if age < back_at + 0.3 {
        // coming back on, it catches and drops out again before it holds
        if unit(key, 60_000 + part * 64 + ((age - back_at) / 0.04) as u32) < 0.5 {
            0.0
        } else {
            1.0
        }
    } else {
        1.0
    }
}

// The lightning `clock` seconds after the page opened, in a storm of this strength.
// Nothing is kept: the same clock always gives the same answer, so the shaders
// and the text agree.
pub fn strike(clock: f32, thunder: f32) -> Strike {
    if thunder <= 0.0 || clock < 0.0 {
        return Strike::NONE;
    }
    let now = (clock / SLOT) as u32;
    // the latest one that has started and is still going
    let mut latest: Option<(f32, u32)> = None;
    for slot in now.saturating_sub(2)..=now {
        for which in 0..2 {
            let Some(start) = strike_start(slot, which, thunder) else {
                continue;
            };
            let age = clock - start;
            if (0.0..STRIKE_LASTS).contains(&age) && latest.is_none_or(|(before, _)| start > before)
            {
                latest = Some((start, slot * 2 + which));
            }
        }
    }
    let Some((start, key)) = latest else {
        return Strike::NONE;
    };
    let age = clock - start;
    let power = 0.75 + 0.25 * unit(key, 10);
    // two flickers, the second a little weaker, then it dies away
    let gap = 0.12 + 0.18 * unit(key, 11);
    let second = if age > gap {
        (-(age - gap) * 7.0).exp()
    } else {
        0.0
    };
    let flash = 1.3 * (-age * 10.0).exp() + 0.9 * second;
    // the thunder jolts the menu, hardest at the first flicker
    let kick = power * (7.0 * (-age * 8.0).exp() + 4.0 * second);
    let turn = std::f32::consts::TAU;
    let (phase_x, phase_y) = (turn * unit(key, 14), turn * unit(key, 15));
    Strike {
        flash: (flash * power).min(1.0),
        bolt: age < 0.16 || (age > gap && age < gap + 0.22),
        across: 0.08 + 0.84 * unit(key, 12),
        seed: (key + 11) as f32,
        shake: (
            kick * (age * 91.0 + phase_x).sin(),
            0.7 * kick * (age * 117.0 + phase_y).sin(),
        ),
        key,
        age,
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
    fn there_is_no_lightning_without_thunder() {
        for clock in [0.0, 0.85, 3.0, 40.0] {
            assert_eq!(strike(clock, 0.0), Strike::NONE);
        }
    }

    #[test]
    fn the_first_strike_comes_soon_and_the_same_clock_gives_the_same_strike() {
        assert!(strike(0.85, 1.0).flash > 0.2);
        assert_eq!(strike(0.85, 1.0), strike(0.85, 1.0));
        assert_eq!(strike(0.2, 1.0), Strike::NONE);
    }

    #[test]
    fn strikes_come_at_uneven_times_and_the_text_flickers_out_and_back_piece_by_piece() {
        let starts: Vec<f32> = (0..300)
            .flat_map(|slot| (0..2).filter_map(move |which| strike_start(slot, which, 1.0)))
            .collect();
        let mut sorted = starts.clone();
        sorted.sort_by(f32::total_cmp);
        let gaps: Vec<f32> = sorted.windows(2).map(|pair| pair[1] - pair[0]).collect();
        let shortest = gaps.iter().copied().fold(f32::MAX, f32::min);
        let longest = gaps.iter().copied().fold(0.0, f32::max);
        assert!(shortest < 1.0 && longest > 5.0, "{shortest} to {longest}");

        let (mut dark, mut dim, mut steady, mut uneven, mut shaken) =
            (false, false, false, false, 0.0_f32);
        for step in 0..40_000 {
            let seen = strike(step as f32 / 60.0, 1.0);
            assert!((0.0..=1.0).contains(&seen.flash), "{seen:?}");
            let lit: Vec<f32> = (0..64).map(|part| seen.lights(part)).collect();
            assert!(lit.iter().all(|amount| (0.0..=1.0).contains(amount)));
            dark |= lit.contains(&0.0);
            dim |= lit.iter().any(|&amount| amount > 0.0 && amount < 0.9);
            steady |= seen.flash == 0.0 && lit.iter().all(|&amount| amount == 1.0);
            // some are back while others are still out
            uneven |= lit.contains(&0.0) && lit.contains(&1.0);
            shaken = shaken.max(seen.shake.0.abs());
            assert!(
                seen.shake.0.abs() < 12.0 && seen.shake.1.abs() < 12.0,
                "{seen:?}"
            );
        }
        assert!(dark && dim && steady && uneven);
        assert!(shaken > 3.0, "{shaken}");
        assert_eq!(Strike::NONE.shake, (0.0, 0.0));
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
