// SPDX-License-Identifier: GPL-3.0-or-later
//! The pointer over the weather page, as its particle shader reads it: where it
//! is, how fast it moves and where it last clicked. Plain std on purpose, so it
//! is tested without the UI.

use std::time::Instant;

// faster than this is a jump, not a sweep
const FASTEST: f32 = 4000.0;
// the age of a click that never happened
const LONG_AGO: f32 = 100.0;

#[derive(Default)]
pub struct Pointer {
    // none while it is off the page
    at: Option<(f32, f32)>,
    // where it was at the last frame, kept after it leaves
    last: (f32, f32),
    speed: (f32, f32),
    // how much it counts: eases in as it arrives and out as it leaves
    counts: f32,
    clicked: Option<(Instant, (f32, f32))>,
    framed: Option<Instant>,
}

impl Pointer {
    pub const fn new() -> Self {
        Self {
            at: None,
            last: (0.0, 0.0),
            speed: (0.0, 0.0),
            counts: 0.0,
            clicked: None,
            framed: None,
        }
    }

    pub fn moved(&mut self, x: f32, y: f32) {
        if self.at.is_none() {
            // arriving is not a sweep from wherever it left
            self.last = (x, y);
            self.speed = (0.0, 0.0);
        }
        self.at = Some((x, y));
    }

    pub fn left(&mut self) {
        self.at = None;
    }

    pub fn click(&mut self, now: Instant) {
        if let Some(at) = self.at {
            self.clicked = Some((now, at));
        }
    }

    // moves one frame on and gives the shader's two rows: x, y and the speed
    // along each; how much it counts, the click's x and y and its age
    pub fn frame(&mut self, now: Instant) -> [[f32; 4]; 2] {
        let passed = self
            .framed
            .replace(now)
            .map_or(1.0 / 60.0, |before| {
                now.saturating_duration_since(before).as_secs_f32()
            })
            .clamp(1.0 / 240.0, 0.1);
        let toward = |rate: f32| 1.0 - (-passed * rate).exp();

        let target = if self.at.is_some() { 1.0 } else { 0.0 };
        self.counts += (target - self.counts) * toward(12.0);

        let moving = self.at.map_or((0.0, 0.0), |(x, y)| {
            let moving = ((x - self.last.0) / passed, (y - self.last.1) / passed);
            self.last = (x, y);
            moving
        });
        let fast = moving.0.hypot(moving.1);
        let held = if fast > FASTEST { FASTEST / fast } else { 1.0 };
        self.speed.0 += (moving.0 * held - self.speed.0) * toward(20.0);
        self.speed.1 += (moving.1 * held - self.speed.1) * toward(20.0);

        let (age, (click_x, click_y)) =
            self.clicked.map_or((LONG_AGO, (0.0, 0.0)), |(when, at)| {
                let age = now.saturating_duration_since(when).as_secs_f32();
                (age.min(LONG_AGO), at)
            });

        [
            [self.last.0, self.last.1, self.speed.0, self.speed.1],
            [self.counts, click_x, click_y, age],
        ]
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const FRAME: Duration = Duration::from_millis(16);

    #[test]
    fn a_sweep_has_a_speed_and_arriving_does_not() {
        let start = Instant::now();
        let mut pointer = Pointer::new();
        pointer.moved(500.0, 100.0);
        let [first, _] = pointer.frame(start);
        assert_eq!(first, [500.0, 100.0, 0.0, 0.0]);
        pointer.moved(516.0, 100.0);
        let [swept, _] = pointer.frame(start + FRAME);
        assert!(swept[2] > 100.0 && swept[3] == 0.0, "{swept:?}");
    }

    #[test]
    fn it_fades_out_where_it_left() {
        let start = Instant::now();
        let mut pointer = Pointer::new();
        pointer.moved(40.0, 50.0);
        let mut now = start;
        for _ in 0..60 {
            now += FRAME;
            pointer.frame(now);
        }
        pointer.left();
        let [at, [counts, ..]] = pointer.frame(now + FRAME);
        assert_eq!((at[0], at[1]), (40.0, 50.0));
        assert!(counts > 0.5 && counts < 1.0, "{counts}");
        for _ in 0..60 {
            now += FRAME;
            pointer.frame(now);
        }
        let [_, [counts, ..]] = pointer.frame(now + FRAME);
        assert!(counts < 0.01, "{counts}");
    }

    #[test]
    fn a_click_ages_from_where_it_happened() {
        let start = Instant::now();
        let mut pointer = Pointer::new();
        // off the page there is nothing to click
        pointer.click(start);
        let [_, none] = pointer.frame(start);
        assert_eq!(none[3], LONG_AGO);
        pointer.moved(7.0, 8.0);
        pointer.click(start);
        let [_, [_, x, y, age]] = pointer.frame(start + Duration::from_millis(100));
        assert_eq!((x, y), (7.0, 8.0));
        assert!((age - 0.1).abs() < 0.001, "{age}");
    }
}
