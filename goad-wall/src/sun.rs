//! Where the sun is overhead at a given moment, which is all the `earth` wallpaper needs to
//! shade day and night. The low precision formulas of the Astronomical Almanac, good to a small
//! fraction of a degree this century.

/// Longitude and latitude, in degrees, of the point with the sun straight above it.
/// `unix` is seconds since 1970 in UTC.
pub fn overhead(unix: f64) -> (f32, f32) {
    // days since noon on 1 January 2000
    let d = unix / 86_400.0 - 10_957.5;
    let mean = 280.460 + 0.985_647_4 * d;
    let anomaly = (357.528 + 0.985_600_3 * d).to_radians();
    let ecliptic = (mean + 1.915 * anomaly.sin() + 0.020 * (2.0 * anomaly).sin()).to_radians();
    let tilt = (23.439 - 0.000_000_4 * d).to_radians();
    let latitude = (tilt.sin() * ecliptic.sin()).asin();
    let ascension = (tilt.cos() * ecliptic.sin()).atan2(ecliptic.cos());
    // how far the earth has turned: Greenwich mean sidereal time, as an angle
    let turned = 280.460_618_37 + 360.985_647_366_29 * d;
    let longitude = (ascension.to_degrees() - turned + 180.0).rem_euclid(360.0) - 180.0;
    (longitude as f32, latitude.to_degrees() as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    // seconds since 1970 of a UTC time in 2026, given the day of the year
    fn in_2026(day: u32, hour: u32, minute: u32) -> f64 {
        f64::from(1_767_225_600 + (day - 1) * 86_400 + hour * 3600 + minute * 60)
    }

    #[test]
    fn the_sun_stands_over_the_equator_at_the_equinox() {
        // 20 March 2026, 14:46 UTC
        let (_, latitude) = overhead(in_2026(79, 14, 46));
        assert!(latitude.abs() < 0.1, "{latitude}");
    }

    #[test]
    fn and_over_the_tropics_at_the_solstices() {
        // 21 June 08:24 and 21 December 20:50
        let (_, june) = overhead(in_2026(172, 8, 24));
        let (_, december) = overhead(in_2026(355, 20, 50));
        assert!((june - 23.44).abs() < 0.05, "{june}");
        assert!((december + 23.44).abs() < 0.05, "{december}");
    }

    #[test]
    fn noon_in_greenwich_puts_it_near_the_prime_meridian() {
        // the sundial is within 17 minutes, a little over 4 degrees, of the clock all year
        for day in [1, 45, 105, 200, 307] {
            let (longitude, _) = overhead(in_2026(day, 12, 0));
            assert!(longitude.abs() < 4.3, "day {day}: {longitude}");
        }
        let (midnight, _) = overhead(in_2026(100, 0, 0));
        assert!(midnight.abs() > 175.0, "{midnight}");
        // six hours later it has moved a quarter of the way west
        let (morning, _) = overhead(in_2026(100, 6, 0));
        assert!((morning - 90.0).abs() < 4.3, "{morning}");
    }
}
