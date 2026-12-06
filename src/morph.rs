// SPDX-License-Identifier: GPL-3.0-or-later
//! The stretch shared by the bar's menus: a chip in the bar grows into a panel
//! and shrinks back. Width and height ride separate springs, so it widens first
//! and then pours downward.

use std::time::Instant;

use amane::request_frame;

// A damped spring that is simulated rather than timed, so reversing it halfway
// keeps its speed and never jumps.
#[derive(Default)]
pub struct Spring {
    pub value: f32,
    velocity: f32,
    last_step: Option<Instant>,
}

impl Spring {
    pub const fn new() -> Self {
        Self {
            value: 0.0,
            velocity: 0.0,
            last_step: None,
        }
    }

    // a shove: it sets off at this speed and springs back to its target
    pub fn kick(&mut self, velocity: f32) {
        self.velocity += velocity;
    }

    // returns whether it is still moving
    fn step(&mut self, target: f32, stiffness: f32, damping: f32, elapsed: f32) -> bool {
        const SLICE: f32 = 1.0 / 240.0;
        let mut remaining = elapsed;
        while remaining > 0.0 {
            let slice = remaining.min(SLICE);
            let force = stiffness * (target - self.value) - damping * self.velocity;
            self.velocity += force * slice;
            self.value += self.velocity * slice;
            remaining -= slice;
        }
        if (target - self.value).abs() < 0.001 && self.velocity.abs() < 0.01 {
            self.value = target;
            self.velocity = 0.0;
            return false;
        }
        true
    }

    pub fn advance(&mut self, target: f32, stiffness: f32, damping: f32, now: Instant) -> bool {
        // a spring at rest has no previous step, so its first step moves nothing
        let elapsed = self
            .last_step
            .map_or(0.0, |last| now.duration_since(last).as_secs_f32())
            .min(0.05);
        let moving = self.step(target, stiffness, damping, elapsed);
        self.last_step = moving.then_some(now);
        moving
    }
}

#[derive(Default)]
pub struct Morph {
    width: Spring,
    height: Spring,
}

// How far the width and the height have come, where 0 is the chip in the bar and
// 1 the open panel (a spring may briefly pass either end).
pub struct Stretch {
    pub across: f32,
    pub down: f32,
    pub moving: bool,
}

impl Morph {
    // one step of the animation, asking for another frame while it still moves
    pub fn advance(&mut self, open: bool) -> Stretch {
        let target = if open { 1.0 } else { 0.0 };
        // (stiffness, damping). Opening bounces a little with the width leading;
        // closing is firmer with the height leading, so the chip never collapses.
        let (width, height) = if open {
            ((380.0, 28.0), (230.0, 20.0))
        } else {
            ((300.0, 31.0), (420.0, 38.0))
        };
        let now = Instant::now();
        let width_moving = self.width.advance(target, width.0, width.1, now);
        let height_moving = self.height.advance(target, height.0, height.1, now);

        let moving = width_moving || height_moving;
        if moving {
            request_frame();
        }
        Stretch {
            across: self.width.value,
            down: self.height.value,
            moving,
        }
    }
}

pub fn mix(from: f32, to: f32, amount: f32) -> f32 {
    from + (to - from) * amount
}

// 0 before start, 1 after end, eased in between
pub fn ramp(value: f32, start: f32, end: f32) -> f32 {
    let amount = ((value - start) / (end - start)).clamp(0.0, 1.0);
    amount * amount * (3.0 - 2.0 * amount)
}

#[cfg(test)]
mod tests {
    use super::*;

    // runs a spring from one end to the other at 60 frames a second
    fn travel(from: f32, to: f32, stiffness: f32, damping: f32) -> (f32, f32, usize) {
        let mut spring = Spring {
            value: from,
            ..Spring::default()
        };
        let (mut low, mut high) = (from, from);
        for frame in 1..=240 {
            let moving = spring.step(to, stiffness, damping, 1.0 / 60.0);
            low = low.min(spring.value);
            high = high.max(spring.value);
            if !moving {
                return (low, high, frame);
            }
        }
        panic!("the spring never came to rest");
    }

    #[test]
    fn opening_overshoots_a_little_and_settles() {
        for (stiffness, damping) in [(380.0, 28.0), (230.0, 20.0)] {
            let (_, high, frames) = travel(0.0, 1.0, stiffness, damping);
            assert!(high > 1.0 && high < 1.07, "overshoot {high}");
            assert!(frames < 75, "took {frames} frames");
        }
    }

    #[test]
    fn closing_barely_passes_the_bar_pill() {
        for (stiffness, damping) in [(300.0, 31.0), (420.0, 38.0)] {
            let (low, _, frames) = travel(1.0, 0.0, stiffness, damping);
            assert!(low > -0.01, "undershoot {low}");
            assert!(frames < 60, "took {frames} frames");
        }
    }
}
