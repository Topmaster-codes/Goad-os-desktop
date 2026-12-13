//! Frame pacing. The compositor says when a frame may be drawn (frame callbacks) and this says
//! how often that is allowed to be, so the wallpaper never takes more than its share.

use std::time::{Duration, Instant};

pub struct Limiter {
    interval: Duration,
    last: Option<Instant>,
}

impl Limiter {
    pub fn new(fps: f32) -> Self {
        Self {
            interval: Duration::from_secs_f64(1.0 / f64::from(fps.clamp(1.0, 1000.0))),
            last: None,
        }
    }

    pub fn set_fps(&mut self, fps: f32) {
        self.interval = Self::new(fps).interval;
    }

    /// How long until the next frame may start; zero when it may start now.
    pub fn wait(&self, now: Instant) -> Duration {
        match self.last {
            Some(last) => (last + self.interval).saturating_duration_since(now),
            None => Duration::ZERO,
        }
    }

    pub fn started(&mut self, now: Instant) {
        self.last = Some(now);
    }

    /// Forget the last frame, so the first one after a pause is not held back.
    pub fn reset(&mut self) {
        self.last = None;
    }
}

/// The most frames an output of this refresh rate (in millihertz, as Wayland reports it) is
/// allowed. The compositor's frame callbacks already pace drawing to the refresh rate, so this
/// is a little above it: a limit exactly at the rate would skip a refresh whenever a callback
/// came a hair early. Outputs that report no rate (virtual ones) count as 60 Hz.
pub fn refresh_cap(millihertz: i32) -> f32 {
    let hz = if millihertz > 0 {
        millihertz as f32 / 1000.0
    } else {
        60.0
    };
    hz * 1.1
}

/// Seconds into the animation, always below 600: every period in the shaders divides 600.
pub fn loop_time(since_start: Duration) -> f32 {
    (since_start.as_secs_f64() % 600.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_frame_is_never_held_back() {
        assert_eq!(Limiter::new(30.0).wait(Instant::now()), Duration::ZERO);
    }

    #[test]
    fn frames_keep_their_distance() {
        let mut limiter = Limiter::new(20.0);
        let start = Instant::now();
        limiter.started(start);
        assert_eq!(limiter.wait(start), Duration::from_millis(50));
        assert_eq!(
            limiter.wait(start + Duration::from_millis(30)),
            Duration::from_millis(20)
        );
        assert_eq!(
            limiter.wait(start + Duration::from_millis(80)),
            Duration::ZERO
        );
        limiter.reset();
        assert_eq!(limiter.wait(start), Duration::ZERO);
    }

    #[test]
    fn silly_rates_are_clamped() {
        assert_eq!(Limiter::new(0.0).interval, Duration::from_secs(1));
        assert_eq!(Limiter::new(100_000.0).interval, Duration::from_millis(1));
    }

    #[test]
    fn the_cap_follows_the_refresh_rate() {
        assert!((refresh_cap(143_981) - 158.4).abs() < 0.1);
        assert!((refresh_cap(60_000) - 66.0).abs() < 0.01);
        // a virtual output with no rate
        assert!((refresh_cap(0) - 66.0).abs() < 0.01);
        assert!((refresh_cap(-1) - 66.0).abs() < 0.01);
    }

    #[test]
    fn the_rate_can_change_later() {
        let mut limiter = Limiter::new(20.0);
        limiter.set_fps(100.0);
        let now = Instant::now();
        limiter.started(now);
        assert_eq!(limiter.wait(now), Duration::from_millis(10));
    }

    #[test]
    fn the_loop_wraps_at_ten_minutes() {
        assert_eq!(loop_time(Duration::from_secs(0)), 0.0);
        assert!((loop_time(Duration::from_secs_f64(601.5)) - 1.5).abs() < 1e-3);
        assert!(loop_time(Duration::from_secs(86_400 * 30)) < 600.0);
    }
}
