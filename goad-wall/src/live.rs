//! Turns the readings of `feed.rs` into the numbers the `towers`, `wind`, `earth`, `pines` and
//! `shattered` shaders take each frame, and keeps what moves between frames: how far the wind has carried
//! things, where the camera over the globe is and how the weather is changing over the pines.

use std::f32::consts::TAU;
use std::time::Instant;

use crate::design::{Design, Params};
use crate::feed::{Feed, Readings, Weather, Wind};
use crate::scenery::{self, Sky};
use crate::sun;

/// The data one tower stands for.
const PER_TOWER: f32 = 16e9;
pub const TOWERS: usize = 64;
const PLOTS_ACROSS: usize = 8;

// a breeze to draw while the weather is not known yet
const BREEZE: Wind = Wind {
    kmh: 8.0,
    degrees: 270.0,
};
// travel wraps here, which is seamless because every particle's pace is a multiple of 1/64
const TRAVEL_WRAP: f32 = 64.0;

pub struct World {
    feed: Feed,
    last: Option<Instant>,
    wind: Option<Wind>,
    travel: [f32; 2],
    phase: f32,
    // latitude, longitude, and 0 to 1 of the way in from far out
    camera: Option<(f32, f32, f32)>,
    // what the pines stand under
    sky: Option<Sky>,
    unix: f64,
}

/// The height of each plot of the tower field, row by row. Towers fill the field in a loose ring
/// first, one for every 16 GB stored (at least six, so an empty disk still has a city), the
/// newest one still growing, and all of them stand taller the more there is.
pub fn towers(stored: u64) -> [f32; TOWERS] {
    let stored = stored as f32;
    let filled = (stored / PER_TOWER).clamp(6.0, TOWERS as f32);
    // 50 GB is one step up, 4 TB is a full height
    let tall = (1.0 + stored / 50e9).log2() / (1.0 + 4e12_f32 / 50e9).log2();
    let tall = 0.8 + 3.4 * tall.min(1.2);

    let mut order: Vec<usize> = (0..TOWERS).collect();
    let score = |plot: usize| {
        let at = |n: usize| n as f32 - (PLOTS_ACROSS as f32 - 1.0) / 2.0;
        let (x, z) = (at(plot % PLOTS_ACROSS), at(plot / PLOTS_ACROSS));
        // the first towers stand in a loose ring, so the middle of the screen is left to the fog
        let out = x.hypot(z) / 3.5;
        (out - 0.75).abs() + 0.45 * scatter(plot, 1)
    };
    order.sort_by(|&a, &b| score(a).total_cmp(&score(b)));

    let mut out = [0.0; TOWERS];
    for (rank, &plot) in order.iter().enumerate() {
        // whole towers, then the part of one that the rest of the data makes up
        let part = (filled - rank as f32).clamp(0.0, 1.0);
        if part > 0.0 {
            out[plot] = tall * (0.45 + 0.55 * scatter(plot, 2)) * (0.35 + 0.65 * part);
        }
    }
    out
}

// a number from 0 to 1 that is always the same for a plot
fn scatter(plot: usize, salt: u32) -> f32 {
    let mut x = (plot as u32).wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    x = (x ^ (x >> 16)).wrapping_mul(0x7FEB_352D);
    x = (x ^ (x >> 15)).wrapping_mul(0x846C_A68B);
    ((x ^ (x >> 16)) >> 8) as f32 / (1u32 << 24) as f32
}

/// The unit vector of the screen direction things blow towards, x right and y down, for a wind
/// coming from `degrees` clockwise of north.
pub fn blows_towards(degrees: f32) -> [f32; 2] {
    let from = degrees.to_radians();
    [-from.sin(), from.cos()]
}

// how much of the screen's width things cross in a second
fn pace(kmh: f32) -> f32 {
    0.004 + 0.0022 * kmh.clamp(0.0, 90.0)
}

/// A point on the unit sphere: x towards 0° E on the equator, z towards the north pole.
pub fn on_globe(latitude: f32, longitude: f32) -> [f32; 3] {
    let (lat, lon) = (latitude.to_radians(), longitude.to_radians());
    [lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin()]
}

// the right, up and towards-the-viewer directions of a camera above a place
fn camera_axes(latitude: f32, longitude: f32) -> [[f32; 3]; 3] {
    let (lat, lon) = (latitude.to_radians(), longitude.to_radians());
    [
        [-lon.sin(), lon.cos(), 0.0],
        [-lat.sin() * lon.cos(), -lat.sin() * lon.sin(), lat.cos()],
        on_globe(latitude, longitude),
    ]
}

impl World {
    pub fn new(feed: Feed) -> Self {
        Self {
            feed,
            last: None,
            wind: None,
            travel: [0.0, 0.0],
            phase: 0.0,
            camera: None,
            sky: None,
            unix: 0.0,
        }
    }

    /// Passes on that weather.conf may have changed.
    pub fn check_location(&mut self) {
        self.feed.check_location();
    }

    /// Looks up only what the designs on screen use.
    pub fn want(&mut self, designs: &[Design]) {
        let storage = designs.contains(&Design::Towers);
        let weather = designs
            .iter()
            .any(|d| matches!(d, Design::Wind | Design::Earth | Design::Pines));
        self.feed.want(storage, weather);
    }

    // where the camera wants to be: over home, or over the Atlantic until that is known
    fn home(readings: &Readings) -> (f32, f32) {
        readings.place.unwrap_or((20.0, -40.0))
    }

    /// Moves everything on to `now`. `unix` is the time of day, for the sun.
    pub fn advance(&mut self, now: Instant, unix: f64) {
        let readings = self.feed.readings();
        // a wallpaper that was paused carries on from where it was
        let dt = self
            .last
            .map_or(0.0, |last| {
                now.saturating_duration_since(last).as_secs_f32()
            })
            .min(0.25);
        self.last = Some(now);
        self.unix = unix;

        // the wind turns over a few seconds when a new reading arrives
        let target = readings.wind.unwrap_or(BREEZE);
        let ease = 1.0 - (-dt / 3.0).exp();
        let wind = self.wind.get_or_insert(target);
        wind.kmh += (target.kmh - wind.kmh) * ease;
        let turn = (target.degrees - wind.degrees + 180.0).rem_euclid(360.0) - 180.0;
        wind.degrees = (wind.degrees + turn * ease).rem_euclid(360.0);
        let wind = *wind;
        self.blow(wind, dt);
        let (latitude, _) = scenery::place(&readings);
        let weather = readings.weather.unwrap_or_default();
        self.sky
            .get_or_insert_with(|| Sky::new(weather))
            .advance(weather, wind, latitude, dt);

        // the camera swings round to home, from far off the first time
        let (latitude, longitude) = Self::home(&readings);
        let camera = self.camera.get_or_insert((0.0, longitude - 150.0, 0.0));
        let ease = 1.0 - (-dt / 1.8).exp();
        camera.0 += (latitude - camera.0) * ease;
        camera.1 += ((longitude - camera.1 + 180.0).rem_euclid(360.0) - 180.0) * ease;
        camera.2 += (1.0 - camera.2) * ease;
    }

    fn blow(&mut self, wind: Wind, seconds: f32) {
        let towards = blows_towards(wind.degrees);
        let step = pace(wind.kmh) * seconds;
        // travel is in screen widths across and heights down, so scale the latter
        self.travel[0] = (self.travel[0] + towards[0] * step).rem_euclid(TRAVEL_WRAP);
        self.travel[1] = (self.travel[1] + towards[1] * step * 16.0 / 9.0).rem_euclid(TRAVEL_WRAP);
        // the ribbons roll with the wind, never quite stopping when it blows up or down the screen.
        // Only the rate changes sides, so the shapes never jump.
        let roll = towards[0].abs().max(0.3).copysign(towards[0]);
        self.phase = (self.phase + roll * (0.12 + 0.012 * wind.kmh) * seconds).rem_euclid(TAU);
    }

    /// Puts a camera that has not started yet straight over home, without the way in.
    pub fn arrive(&mut self) {
        if self.camera.is_none() {
            let (latitude, longitude) = Self::home(&self.feed.readings());
            self.camera = Some((latitude, longitude, 1.0));
        }
    }

    /// For a single picture: as if it had all been running for `seconds`.
    pub fn settle(&mut self, seconds: f32, unix: f64) {
        let readings = self.feed.readings();
        let wind = readings.wind.unwrap_or(BREEZE);
        self.wind = Some(wind);
        self.travel = [0.0, 0.0];
        self.phase = 0.0;
        self.blow(wind, seconds);
        let weather = readings.weather.unwrap_or_default();
        let mut sky = Sky::new(weather);
        sky.advance(weather, wind, scenery::place(&readings).0, seconds);
        self.sky = Some(sky);
        let (latitude, longitude) = Self::home(&readings);
        self.camera = Some((latitude, longitude, 1.0));
        self.unix = unix;
    }

    /// The frame's numbers for a design that lives on readings. `time` is the animation clock.
    pub fn params(&self, design: Design, time: f32) -> Option<Params> {
        let mut params: Params = [[0.0; 4]; 16];
        match design {
            Design::Towers => {
                let heights = towers(self.feed.readings().stored_bytes.unwrap_or(0));
                for (row, four) in params.iter_mut().zip(heights.as_chunks::<4>().0) {
                    *row = *four;
                }
            }
            Design::Wind => {
                let wind = self.wind.unwrap_or(BREEZE);
                let towards = blows_towards(wind.degrees);
                let strength = (wind.kmh / 50.0).clamp(0.0, 1.0);
                params[0] = [self.travel[0], self.travel[1], self.phase, strength];
                params[1] = [towards[0], towards[1], wind.kmh, 0.0];
            }
            Design::Earth => {
                let readings = self.feed.readings();
                let (latitude, longitude, arrived) = self.camera.unwrap_or_else(|| {
                    let (latitude, longitude) = Self::home(&readings);
                    (latitude, longitude, 1.0)
                });
                // it never quite holds still: a slow swing about home
                let turn = TAU * time / 600.0;
                let [right, up, forward] = camera_axes(
                    latitude + 4.0 * (turn * 5.0).sin() * arrived,
                    longitude + 7.0 * (turn * 3.0).sin() * arrived,
                );
                let (sun_longitude, sun_latitude) = sun::overhead(self.unix);
                let sun = on_globe(sun_latitude, sun_longitude);
                let zoom = 0.55 + 0.45 * arrived;
                for (row, v) in params.iter_mut().zip([right, up, forward, sun]) {
                    *row = [v[0], v[1], v[2], 0.0];
                }
                params[0][3] = zoom;
                if let Some((latitude, longitude)) = readings.place {
                    let home = on_globe(latitude, longitude);
                    params[4] = [home[0], home[1], home[2], 1.0];
                }
            }
            Design::Shattered => {
                // a dead world turning once every ten minutes, whatever the time or place
                let axes = camera_axes(16.0, -95.0 + 360.0 * time / 600.0);
                for (row, v) in params.iter_mut().zip(axes) {
                    *row = [v[0], v[1], v[2], 0.0];
                }
                // the debris in place, every crack open and the view where it belongs (intro.rs
                // plays with these)
                params[3] = [1.0, 1.0, 1.0, 0.0];
            }
            Design::Pines => {
                let wind = self.wind.unwrap_or(BREEZE);
                let sky = self.sky.unwrap_or_else(|| Sky::new(Weather::default()));
                params = sky.params(&self.feed.readings(), wind, self.unix);
            }
            _ => return None,
        }
        Some(params)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn standing(heights: &[f32]) -> usize {
        heights.iter().filter(|h| **h > 0.0).count()
    }

    #[test]
    fn more_data_means_more_and_taller_towers() {
        let [small, middling, large] = [30e9, 400e9, 2e12].map(|b| towers(b as u64));
        assert_eq!(standing(&small), 6);
        assert_eq!(standing(&middling), 25);
        assert_eq!(standing(&large), TOWERS);
        let tallest = |h: &[f32]| h.iter().copied().fold(0.0, f32::max);
        assert!(tallest(&small) < tallest(&middling));
        assert!(tallest(&middling) < tallest(&large));
        // past a full field they still grow
        assert!(tallest(&large) < tallest(&towers(4e12 as u64)));
    }

    #[test]
    fn a_tower_stays_put_and_grows_as_data_is_saved() {
        let before = towers(400e9 as u64);
        let after = towers(408e9 as u64);
        for (a, b) in before.iter().zip(after) {
            assert!(*a == 0.0 || b >= *a);
        }
    }

    #[test]
    fn a_west_wind_blows_to_the_right_and_a_north_wind_down() {
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1e-5;
        assert!(near(blows_towards(270.0), [1.0, 0.0]));
        assert!(near(blows_towards(0.0), [0.0, 1.0]));
        assert!(near(blows_towards(90.0), [-1.0, 0.0]));
    }

    fn world(kmh: f32) -> World {
        World::new(Feed::fixed(Readings {
            stored_bytes: Some(1),
            wind: Some(Wind {
                kmh,
                degrees: 270.0,
            }),
            place: Some((41.9, -87.6)),
            weather: None,
        }))
    }

    #[test]
    fn a_stronger_wind_carries_things_further() {
        let (mut calm, mut gale) = (world(3.0), world(60.0));
        calm.settle(10.0, 0.0);
        gale.settle(10.0, 0.0);
        let travel = |w: &World| w.params(Design::Wind, 0.0).unwrap()[0][0];
        assert!(travel(&gale) > 5.0 * travel(&calm));
    }

    #[test]
    fn the_camera_swings_round_to_home() {
        let mut world = world(10.0);
        let mut now = Instant::now();
        for _ in 0..600 {
            world.advance(now, 0.0);
            now += Duration::from_millis(100);
        }
        let (latitude, longitude, arrived) = world.camera.unwrap();
        assert!((latitude - 41.9).abs() < 0.1 && (longitude + 87.6).abs() < 0.1);
        assert!(arrived > 0.99);
        // and home is then in the middle of the view: straight towards the viewer
        let params = world.params(Design::Earth, 0.0).unwrap();
        let dot: f32 = (0..3).map(|i| params[2][i] * params[4][i]).sum();
        assert!(dot > 0.999, "{dot}");
    }

    #[test]
    fn the_camera_axes_are_square() {
        let [right, up, forward] = camera_axes(30.0, 100.0);
        let dot = |a: [f32; 3], b: [f32; 3]| (0..3).map(|i| a[i] * b[i]).sum::<f32>();
        for (a, b) in [(right, up), (up, forward), (forward, right)] {
            assert!(dot(a, b).abs() < 1e-6);
        }
        assert!(up[2] > 0.0);
    }
}
