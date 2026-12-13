// SPDX-License-Identifier: GPL-3.0-or-later
//! The bounce of the bar and its menus: parts that pop in past their place and
//! settle back, and buttons that swell under the pointer and dip when clicked.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use amane::{Cursor, Rectangle, Widget, request_frame};

use crate::morph::Spring;

// how fast the swing of an arrival dies down, and how fast it swings
const DECAY: f32 = 10.0;
const SWING: f32 = 17.0;
// by now an arrival or a shake is too small to see
const SETTLED: f32 = 0.6;
const FADE: f32 = 0.14;
// the spring under a button: loose enough to wobble a couple of times
const STIFFNESS: f32 = 420.0;
const DAMPING: f32 = 18.0;
const DIP: f32 = -22.0;

// How far something has arrived: 0 as it sets off, a little past 1 on the way,
// then resting on 1.
pub fn pop(elapsed: f32) -> f32 {
    if elapsed <= 0.0 {
        0.0
    } else if elapsed >= SETTLED {
        1.0
    } else {
        1.0 - (-DECAY * elapsed).exp() * (SWING * elapsed).cos()
    }
}

// a head shake: side to side and back to the middle, within -1 to 1
fn shake(elapsed: f32) -> f32 {
    if elapsed <= 0.0 || elapsed >= SETTLED {
        0.0
    } else {
        (-8.0 * elapsed).exp() * (40.0 * elapsed).sin()
    }
}

// The moment something set off. One that never did has long since arrived.
#[derive(Clone, Copy)]
pub struct Since(Option<Instant>);

impl Since {
    pub const NEVER: Self = Self(None);

    pub fn now() -> Self {
        Self(Some(Instant::now()))
    }

    // seconds under way for a part that sets off `delay` later, asking for
    // another frame until it has settled
    fn elapsed(self, delay: f32) -> f32 {
        let Some(start) = self.0 else {
            return SETTLED;
        };
        let elapsed = start.elapsed().as_secs_f32() - delay;
        if elapsed < SETTLED {
            request_frame();
        }
        elapsed
    }

    pub fn pop(self, delay: f32) -> f32 {
        pop(self.elapsed(delay))
    }

    // 0 until it sets off and 1 from then on: for a crowd of small parts, since
    // each half-faded one costs the GPU a layer of its own
    pub fn shown(self, delay: f32) -> f32 {
        if self.elapsed(delay) > 0.0 { 1.0 } else { 0.0 }
    }

    // from unseen to solid, quicker than the bounce
    pub fn fade(self, delay: f32) -> f32 {
        (self.elapsed(delay) / FADE).clamp(0.0, 1.0)
    }

    pub fn shake(self) -> f32 {
        shake(self.elapsed(0.0))
    }
}

// How a part comes in: from this far away, and this much smaller.
#[derive(Clone, Copy)]
pub struct Entrance {
    pub x: f32,
    pub y: f32,
    pub shrink: f32,
}

// a box of the part's own size that carries it in
pub fn arriving(
    width: f32,
    height: f32,
    since: Since,
    delay: f32,
    from: Entrance,
    child: impl Widget + 'static,
) -> Rectangle {
    let away = 1.0 - since.pop(delay);
    Rectangle::new()
        .width(width)
        .height(height)
        .opacity(since.fade(delay))
        .translate(from.x * away, from.y * away)
        .scale(1.0 - from.shrink * away)
        .child(child)
}

// a button's name, which stays the same from one redraw to the next
pub type Id = (&'static str, u32);

#[derive(Default)]
struct Buttons {
    hovered: Option<Id>,
    springs: HashMap<Id, Spring>,
}

static BUTTONS: LazyLock<Mutex<Buttons>> = LazyLock::new(Mutex::default);

fn buttons() -> MutexGuard<'static, Buttons> {
    BUTTONS.lock().unwrap_or_else(PoisonError::into_inner)
}

// Forgets every button, for when a page is swapped for another: a button that is
// gone would never hear that the pointer left it.
pub fn let_go() {
    *buttons() = Buttons::default();
}

// Nothing is under the pointer any more, so whatever was swollen eases back. For
// when a leave may have been missed: the pointer left the bar, or its buttons moved.
pub fn unhover() {
    buttons().hovered = None;
}

pub fn is_hovered(id: Id) -> bool {
    buttons().hovered == Some(id)
}

fn hover(id: Id, inside: bool) {
    let mut buttons = buttons();
    if inside {
        buttons.hovered = Some(id);
    } else if buttons.hovered == Some(id) {
        buttons.hovered = None;
    }
}

fn dip(id: Id) {
    buttons().springs.entry(id).or_default().kick(DIP);
}

// where the button's spring stands: 0 at rest, 1 under the pointer
fn lift(id: Id) -> f32 {
    let mut buttons = buttons();
    let hovered = buttons.hovered == Some(id);
    if !hovered && !buttons.springs.contains_key(&id) {
        return 0.0;
    }
    let spring = buttons.springs.entry(id).or_default();
    let target = if hovered { 1.0 } else { 0.0 };
    if spring.advance(target, STIFFNESS, DAMPING, Instant::now()) {
        request_frame();
    }
    spring.value
}

// How lit a button is under the pointer, 0 at rest to 1 on it: for the quiet
// buttons, which have no outline and take a fill from the accent instead.
pub fn lit(id: Id) -> f32 {
    lift(id).clamp(0.0, 1.0)
}

// Makes a rectangle a bouncy button: it grows by `growth` (0.1 is a tenth) under
// the pointer, and dips and springs back when clicked.
pub fn pressable(
    rectangle: Rectangle,
    id: Id,
    growth: f32,
    on_click: impl Fn() + 'static,
) -> Rectangle {
    rectangle
        .scale(1.0 + growth * lift(id))
        .cursor(Cursor::Pointer)
        .on_hover(move |inside| hover(id, inside))
        .on_click(move |_| {
            dip(id);
            on_click();
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arrival_overshoots_and_settles() {
        assert_eq!(pop(-1.0), 0.0);
        assert_eq!(pop(0.0), 0.0);
        assert_eq!(pop(SETTLED), 1.0);
        assert_eq!(pop(5.0), 1.0);
        let frames = (0..600).map(|step| pop(step as f32 / 1000.0));
        let highest = frames.fold(0.0, f32::max);
        assert!(highest > 1.1 && highest < 1.25, "overshoot {highest}");
        // no visible jump when it is cut off
        assert!((pop(SETTLED - 0.001) - 1.0).abs() < 0.01);
    }

    #[test]
    fn a_shake_goes_both_ways_and_ends_in_the_middle() {
        let frames: Vec<f32> = (0..600).map(|step| shake(step as f32 / 1000.0)).collect();
        assert!(frames.iter().any(|&at| at > 0.5));
        assert!(frames.iter().any(|&at| at < -0.3));
        assert!(frames.iter().all(|at| at.abs() <= 1.0));
        assert_eq!(shake(SETTLED), 0.0);
        assert!(shake(SETTLED - 0.001).abs() < 0.01);
    }
}
