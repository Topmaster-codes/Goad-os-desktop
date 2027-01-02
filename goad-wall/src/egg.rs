//! Not documented on purpose. Under Lambda Orange the GOAD-OS lettering signed on `earth` takes
//! clicks; pressing G, O, D, O, S in that order unlocks the `shattered` wallpaper. Nothing on
//! screen may give it away: no hover effect and the same cursor as the rest of the desktop.

use std::path::Path;

use crate::design::{self, Design};

/// The theme that has to be selected.
pub const THEME: &str = "lambda-orange";

// G, O, D, O, S: places in "GOAD-OS"
const CODE: [usize; 5] = [0, 1, 3, 5, 6];

// where `signature` in common.wgsl pins the words to the corner of the screen
const SIGNED: [f32; 2] = [1856.0, 1024.0];

/// A letter's place on a surface, in the surface's own coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    fn holds(&self, x: f32, y: f32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    /// x, y, width and height in whole units, for a wayland region.
    pub fn whole(&self) -> [i32; 4] {
        let (x, y) = (self.left.floor() as i32, self.top.floor() as i32);
        [
            x,
            y,
            self.right.ceil() as i32 - x,
            self.bottom.ceil() as i32 - y,
        ]
    }
}

/// Where the seven characters of "GOAD-OS" are drawn on a surface of this size. It follows
/// `signature` in common.wgsl, which moves the words to the corner of what each screen shows.
pub fn letters(width: f32, height: f32) -> Vec<Rect> {
    // the design covers the surface
    let k = (width / 1920.0).max(height / 1080.0);
    let seen = [width / k, height / k];
    let size = (seen[0].min(seen[1]) / 1080.0).clamp(0.55, 1.0);
    let corner = [
        960.0 + seen[0] * 0.5 - 64.0 * size,
        540.0 + seen[1] * 0.5 - 56.0 * size,
    ];
    let across = |x: f32| (corner[0] + (x - SIGNED[0]) * size - 960.0) * k + width * 0.5;
    let down = |y: f32| (corner[1] + (y - SIGNED[1]) * size - 540.0) * k + height * 0.5;
    design::signature()[0]
        .cells()
        .map(|[left, top, right, bottom]| Rect {
            left: across(left),
            top: down(top),
            right: across(right),
            bottom: down(bottom),
        })
        .collect()
}

/// Which character of "GOAD-OS" is under this point.
pub fn letter_at(width: f32, height: f32, x: f32, y: f32) -> Option<usize> {
    letters(width, height).iter().position(|r| r.holds(x, y))
}

/// Whether an output showing this design under this theme should listen.
pub fn listens(design: Design, theme: &str, unlocked: bool) -> bool {
    !unlocked && design == Design::Earth && theme.trim() == THEME
}

/// How far into the code the clicks have got.
#[derive(Debug, Default)]
pub struct Combo {
    next: usize,
}

impl Combo {
    /// Takes the next letter clicked; true when it completes the code.
    pub fn press(&mut self, letter: usize) -> bool {
        if letter == CODE[self.next] {
            self.next += 1;
        } else {
            // a wrong letter starts over, and may itself be the first one
            self.next = usize::from(letter == CODE[0]);
        }
        let done = self.next == CODE.len();
        if done {
            self.next = 0;
        }
        done
    }
}

fn found(state_dir: &Path) -> String {
    std::fs::read_to_string(state_dir.join("unlocked")).unwrap_or_default()
}

pub fn unlocked(state_dir: &Path) -> bool {
    found(state_dir)
        .lines()
        .any(|line| line.trim() == Design::Shattered.name())
}

/// Remembers it for good; `wallpaper-lib` and the settings menu read the same file.
pub fn unlock(state_dir: &Path) -> std::io::Result<()> {
    if unlocked(state_dir) {
        return Ok(());
    }
    let mut text = found(state_dir);
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(Design::Shattered.name());
    text.push('\n');
    goad_config::write_atomically(&state_dir.join("unlocked"), &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(combo: &mut Combo, letters: &[usize]) -> bool {
        letters.iter().fold(false, |_, &l| combo.press(l))
    }

    #[test]
    fn only_god_os_in_order_unlocks() {
        assert!(press(&mut Combo::default(), &CODE));
        // the A is not part of it
        assert!(!press(&mut Combo::default(), &[0, 1, 2, 3, 5, 6]));
        assert!(!press(&mut Combo::default(), &[6, 5, 3, 1, 0]));
        // a slip starts over, and a G counts as the new start
        assert!(press(&mut Combo::default(), &[0, 1, 0, 1, 3, 5, 6]));
    }

    #[test]
    fn the_letters_sit_in_the_bottom_right_corner_in_order() {
        for (w, h) in [(1920.0, 1080.0), (3440.0, 1440.0), (1080.0, 1920.0)] {
            let rects = letters(w, h);
            assert_eq!(rects.len(), 7);
            for pair in rects.windows(2) {
                assert!((pair[0].right - pair[1].left).abs() < 0.01);
            }
            for r in &rects {
                assert!(r.left > w * 0.5 && r.right <= w, "{r:?} on {w}x{h}");
                assert!(r.top > h * 0.75 && r.bottom <= h, "{r:?} on {w}x{h}");
                let (x, y) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
                assert!(letter_at(w, h, x, y).is_some());
            }
            assert_eq!(letter_at(w, h, 10.0, 10.0), None);
        }
    }

    #[test]
    fn it_listens_only_on_earth_under_lambda_orange_until_found() {
        assert!(listens(Design::Earth, "lambda-orange\n", false));
        assert!(!listens(Design::Earth, "default-blue", false));
        assert!(!listens(Design::Sonar, "lambda-orange", false));
        assert!(!listens(Design::Earth, "lambda-orange", true));
    }

    #[test]
    fn unlocking_is_remembered() {
        let dir = std::env::temp_dir().join(format!("goad-wall-egg-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!unlocked(&dir));
        unlock(&dir).unwrap();
        unlock(&dir).unwrap();
        assert!(unlocked(&dir));
        assert_eq!(found(&dir), "shattered\n");
        std::fs::remove_dir_all(dir).ok();
    }
}
