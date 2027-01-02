//! The clock of the sequence that leads up to the hidden wallpaper (shaders/intro.wgsl), and the
//! note that asks for it. It plays when the wallpaper is found and each time it is picked again,
//! not at login: `set-wallpaper` leaves the note, a file called `intro` in the state directory
//! naming a monitor, or `*` for all of them.

use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use crate::design::{Design, Params};

/// How long it all takes; from then on the wallpaper is as it always is.
pub const LENGTH: f32 = 17.5;
/// When the earth makes way for the broken one, behind the white flash.
const SWITCH: f32 = 9.5;
// how close the view is to the broken planet when the fire first clears
const CLOSE: f32 = 2.3;
// an older note is left over from a daemon that never read it
const STALE: Duration = Duration::from_secs(15);

/// One output's place in the sequence.
#[derive(Clone, Copy, Debug, Default)]
pub struct Intro {
    at: f32,
    last: Option<Instant>,
}

impl Intro {
    /// Seconds into the sequence as of `now`. It stands still while the output is not drawn, so
    /// none of it is missed behind a fullscreen window.
    pub fn advance(&mut self, now: Instant) -> f32 {
        if let Some(last) = self.last {
            self.at += now.saturating_duration_since(last).as_secs_f32().min(0.25);
        }
        self.last = Some(now);
        self.at
    }
}

/// The wallpaper to draw underneath at `t`.
pub fn design(t: f32) -> Design {
    if t < SWITCH {
        Design::Earth
    } else {
        Design::Shattered
    }
}

// 0 to 1 from `from` to `to`
fn part(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0.0, 1.0)
}

// how much closer than usual the view is, pulling back from the fire to where it stays
fn pull(t: f32) -> f32 {
    let k = part(t, 10.0, 15.2);
    CLOSE.powf(1.0 - k * k * (3.0 - 2.0 * k))
}

/// Adds to the frame's numbers what the shaders need at `t`.
pub fn apply(params: &mut Params, t: f32) {
    params[15] = [t, 1.0, 0.0, 0.0];
    if design(t) == Design::Shattered {
        // the debris is already on its way as the fire clears; the cracks run as the view
        // pulls back, and flare once when they have
        let thrown = 1.0 - (1.0 - part(t, SWITCH, 14.5)).powi(2);
        let cracks = part(t, 11.4, 15.6);
        let surge = if t < 17.0 {
            (-((t - 15.85) / 0.35).powi(2)).exp()
        } else {
            0.0
        };
        params[3] = [thrown, cracks, pull(t), surge];
        params[15][1] = pull(t);
    }
}

/// Which outputs the sequence was asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue(String);

impl Cue {
    /// For one monitor, or for every one.
    pub fn new(monitor: Option<&str>) -> Self {
        Self(monitor.unwrap_or("*").to_string())
    }

    pub fn covers(&self, output: &str) -> bool {
        self.0 == "*" || self.0 == output
    }

    /// Reads the note and removes it, so it is acted on once.
    pub fn take(state_dir: &Path) -> Option<Self> {
        let path = state_dir.join("intro");
        let written = std::fs::metadata(&path).ok()?.modified().ok()?;
        let text = std::fs::read_to_string(&path).ok()?;
        std::fs::remove_file(&path).ok()?;
        let old = SystemTime::now()
            .duration_since(written)
            .is_ok_and(|age| age > STALE);
        let monitor = text.lines().next().unwrap_or_default().trim();
        (!old && !monitor.is_empty()).then(|| Self(monitor.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_waits_while_nothing_is_drawn() {
        let mut intro = Intro::default();
        let start = Instant::now();
        assert_eq!(intro.advance(start), 0.0);
        assert!((intro.advance(start + Duration::from_millis(100)) - 0.1).abs() < 1e-4);
        // a long gap, as behind a game, counts as one slow frame
        assert!((intro.advance(start + Duration::from_secs(600)) - 0.35).abs() < 1e-4);
    }

    #[test]
    fn it_ends_on_the_wallpaper_as_it_always_is() {
        let mut params: Params = [[0.0; 4]; 16];
        apply(&mut params, LENGTH);
        assert_eq!(design(LENGTH), Design::Shattered);
        assert_eq!(params[3], [1.0, 1.0, 1.0, 0.0]);
        // and starts on the earth, whose own numbers are left alone
        params[3] = [0.5; 4];
        apply(&mut params, 0.0);
        assert_eq!(design(0.0), Design::Earth);
        assert_eq!(params[3], [0.5; 4]);
    }

    #[test]
    fn a_note_is_read_once() {
        let dir = std::env::temp_dir().join(format!("goad-wall-intro-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(Cue::take(&dir), None);
        std::fs::write(dir.join("intro"), "DP-2\n").unwrap();
        let cue = Cue::take(&dir).unwrap();
        assert!(cue.covers("DP-2") && !cue.covers("DP-1"));
        assert_eq!(Cue::take(&dir), None);
        std::fs::write(dir.join("intro"), "*\n").unwrap();
        assert!(Cue::take(&dir).unwrap().covers("DP-1"));

        std::fs::write(dir.join("intro"), "*\n").unwrap();
        let hour_ago = SystemTime::now() - Duration::from_secs(3600);
        std::fs::File::options()
            .write(true)
            .open(dir.join("intro"))
            .unwrap()
            .set_modified(hour_ago)
            .unwrap();
        assert_eq!(Cue::take(&dir), None);
        std::fs::remove_dir_all(dir).ok();
    }
}
