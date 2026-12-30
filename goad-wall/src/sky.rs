//! What the `pines` wallpaper sees from where we are: where the sun and the moon stand, how
//! much of the moon is lit, and how far into each season it is. The moon uses the low precision
//! formulas of the Astronomical Almanac, good to about a third of a degree.

use std::f64::consts::TAU;

use crate::sun;

/// A body as seen from a place, in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    /// Above the horizon; negative once it has set.
    pub altitude: f32,
    /// Clockwise from north.
    pub azimuth: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moon {
    pub seen: Seen,
    /// 0 at new moon, 1 at full.
    pub lit: f32,
    pub waxing: bool,
}

/// Seasons as amounts from 0 to 1, which change a little every day rather than all at once.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Season {
    pub snow: f32,
    pub spring: f32,
    pub summer: f32,
    pub autumn: f32,
}

// Where something stands for an observer, from the place on earth it is straight above.
fn horizontal(overhead_longitude: f64, declination: f64, latitude: f32, longitude: f32) -> Seen {
    let lat = f64::from(latitude).to_radians();
    let dec = declination.to_radians();
    // the hour angle: positive once it has passed to the west
    let hour = (f64::from(longitude) - overhead_longitude).to_radians();
    let altitude = (lat.sin() * dec.sin() + lat.cos() * dec.cos() * hour.cos())
        .clamp(-1.0, 1.0)
        .asin();
    let azimuth =
        (-dec.cos() * hour.sin()).atan2(lat.cos() * dec.sin() - lat.sin() * dec.cos() * hour.cos());
    Seen {
        altitude: altitude.to_degrees() as f32,
        azimuth: azimuth.to_degrees().rem_euclid(360.0) as f32,
    }
}

/// The sun at `unix` seconds since 1970.
pub fn sun(unix: f64, latitude: f32, longitude: f32) -> Seen {
    let (over_longitude, declination) = sun::overhead(unix);
    horizontal(
        over_longitude.into(),
        declination.into(),
        latitude,
        longitude,
    )
}

pub fn moon(unix: f64, latitude: f32, longitude: f32) -> Moon {
    // days and centuries since noon on 1 January 2000
    let d = unix / 86_400.0 - 10_957.5;
    let t = d / 36_525.0;
    let sine = |at: f64, rate: f64| (at + rate * t).to_radians().sin();

    let along = 218.32 + 481_267.881 * t + 6.29 * sine(135.0, 477_198.87)
        - 1.27 * sine(259.3, -413_335.36)
        + 0.66 * sine(235.7, 890_534.22)
        + 0.21 * sine(269.9, 954_397.74)
        - 0.19 * sine(357.5, 35_999.05)
        - 0.11 * sine(186.5, 966_404.03);
    let above = 5.13 * sine(93.3, 483_202.02) + 0.28 * sine(228.2, 960_400.89)
        - 0.28 * sine(318.3, 6_003.15)
        - 0.17 * sine(217.6, -407_332.21);
    let (l, b) = (along.to_radians(), above.to_radians());

    // ecliptic to equatorial
    let x = b.cos() * l.cos();
    let y = 0.9175 * b.cos() * l.sin() - 0.3978 * b.sin();
    let z = 0.3978 * b.cos() * l.sin() + 0.9175 * b.sin();
    let turned = 280.460_618_37 + 360.985_647_366_29 * d;
    let over = (y.atan2(x).to_degrees() - turned).rem_euclid(360.0);
    let mut seen = horizontal(
        over,
        z.clamp(-1.0, 1.0).asin().to_degrees(),
        latitude,
        longitude,
    );
    // the moon is near enough that standing on the surface and not at the centre lowers it
    seen.altitude -= 0.95 * seen.altitude.to_radians().cos();

    // how far round from the sun it is
    let mean = 280.460 + 0.985_647_4 * d;
    let anomaly = (357.528 + 0.985_600_3 * d).to_radians();
    let sun_along = mean + 1.915 * anomaly.sin() + 0.020 * (2.0 * anomaly).sin();
    let round = (along - sun_along).to_radians().rem_euclid(TAU);
    let apart = b.cos() * round.cos();
    Moon {
        seen,
        lit: ((1.0 - apart) / 2.0) as f32,
        waxing: round < TAU / 2.0,
    }
}

// the day of the year, 0 on 1 January, close enough for seasons
fn day_of_year(unix: f64) -> f64 {
    // 1 January 2001 started a four year cycle
    (unix / 86_400.0 - 11_323.0).rem_euclid(365.2425)
}

// 1 on `day`, falling to 0 `reach` days either side of it
fn around(today: f64, day: f64, reach: f64) -> f32 {
    let off = (today - day + 182.6).rem_euclid(365.2425) - 182.6;
    let x = (1.0 - off.abs() / reach).clamp(0.0, 1.0);
    (x * x * (3.0 - 2.0 * x)) as f32
}

/// The season at a latitude: south of the equator it is half a year on, and the nearer the
/// equator the less snow winter brings.
pub fn season(unix: f64, latitude: f32) -> Season {
    let mut today = day_of_year(unix);
    if latitude < 0.0 {
        today = (today + 182.6) % 365.2425;
    }
    let cold = (latitude.abs() / 30.0).clamp(0.0, 1.0);
    Season {
        // deepest in the middle of January, gone by April
        snow: (around(today, 15.0, 105.0) * 1.35).min(1.0) * cold,
        spring: around(today, 120.0, 75.0),
        summer: around(today, 201.0, 85.0),
        autumn: around(today, 293.0, 70.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // seconds since 1970 of a UTC time in 2026, given the day of the year
    fn in_2026(day: u32, hour: u32, minute: u32) -> f64 {
        f64::from(1_767_225_600 + (day - 1) * 86_400 + hour * 3600 + minute * 60)
    }

    const CHICAGO: (f32, f32) = (41.88, -87.63);

    #[test]
    fn the_sun_rises_in_the_east_and_sets_in_the_west() {
        // Christmas in Chicago: up about 7:16 and down about 16:25, Central Standard Time
        let at = |hour, minute| sun(in_2026(359, hour, minute), CHICAGO.0, CHICAGO.1);
        let (before, after) = (at(13, 5), at(13, 25));
        assert!(before.altitude < -0.8 && after.altitude > -0.8);
        assert!((115.0..125.0).contains(&after.azimuth), "{}", after.azimuth);
        let (before, after) = (at(22, 15), at(22, 35));
        assert!(before.altitude > -0.8 && after.altitude < -0.8);
        assert!((235.0..245.0).contains(&after.azimuth), "{}", after.azimuth);
        // at noon it is due south and low
        let noon = at(17, 50);
        assert!((noon.azimuth - 180.0).abs() < 3.0, "{}", noon.azimuth);
        assert!((noon.altitude - 24.7).abs() < 0.5, "{}", noon.altitude);
    }

    #[test]
    fn the_moon_has_its_phases() {
        // a total lunar eclipse, 3 March 11:34, can only be at full moon
        assert!(moon(in_2026(62, 11, 34), 0.0, 0.0).lit > 0.999);
        // and the total solar eclipse of 12 August 17:46 only at new moon
        let new = moon(in_2026(224, 17, 46), 0.0, 0.0);
        assert!(new.lit < 0.001, "{}", new.lit);
        // a week later it is half lit and growing, a week earlier half lit and shrinking
        let grown = moon(in_2026(232, 6, 0), 0.0, 0.0);
        assert!(grown.waxing && (0.35..0.65).contains(&grown.lit));
        let shrunk = moon(in_2026(217, 6, 0), 0.0, 0.0);
        assert!(!shrunk.waxing && (0.35..0.65).contains(&shrunk.lit));
    }

    #[test]
    fn at_new_moon_it_stands_by_the_sun() {
        // where the 2026 total eclipse was greatest, west of Iceland
        let when = in_2026(224, 17, 46);
        let (sun, moon) = (sun(when, 65.2, -25.2), moon(when, 65.2, -25.2).seen);
        assert!((sun.altitude - moon.altitude).abs() < 1.5);
        assert!((sun.azimuth - moon.azimuth).abs() < 2.0);
    }

    #[test]
    fn a_full_moon_rises_as_the_sun_sets() {
        let when = in_2026(62, 11, 34);
        for longitude in [-150.0, -30.0, 90.0] {
            let sun = sun(when, 0.0, longitude);
            let moon = moon(when, 0.0, longitude).seen;
            assert!((sun.altitude + moon.altitude).abs() < 3.0, "{longitude}");
        }
    }

    #[test]
    fn seasons_follow_the_hemisphere() {
        let january = season(in_2026(15, 12, 0), 45.0);
        assert!(january.snow > 0.99 && january.summer == 0.0);
        let july = season(in_2026(200, 12, 0), 45.0);
        assert!(july.summer > 0.95 && july.snow == 0.0);
        let october = season(in_2026(293, 12, 0), 45.0);
        assert!(october.autumn > 0.95);
        let april = season(in_2026(120, 12, 0), 45.0);
        assert!(april.spring > 0.95);
        // Sydney's July is winter, Singapore never has snow
        assert!(season(in_2026(200, 12, 0), -34.0).snow > 0.9);
        assert!(season(in_2026(15, 12, 0), 1.3).snow < 0.1);
    }
}
