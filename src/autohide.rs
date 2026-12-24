// SPDX-License-Identifier: GPL-3.0-or-later
//! What the bar's auto-hide asks Hyprland: is the pointer at the top edge of the bar's own
//! monitor, is a window fullscreen there, does one sit where the bar would be.
//!
//! This used to be a shell script run every 160ms, which started seven programs each time
//! (`sh`, `hyprctl` three times, `jq`, `id` and `pgrep`). The questions go over Hyprland's
//! request socket now and nothing is started. Everything is judged on the monitor the bar is
//! on: Hyprland reports the pointer and the windows in one layout shared by all monitors, so
//! comparing them with the top of the screen only held for a monitor at 0,0.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde_json::Value;

// the layer namespace of the bar's window, in `main.rs`
const NAMESPACE: &str = "amane-bar";

// A slow Hyprland must not hold the bar up for long: the service's thread waits on these.
const TIMEOUT: Duration = Duration::from_millis(400);

// where the bar was last seen, since a hidden bar is not in Hyprland's list of layers
static BAR_MONITOR: Mutex<Option<String>> = Mutex::new(None);

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Decision {
    Show,
    Hide,
}

struct Hypr {
    dir: PathBuf,
}

impl Hypr {
    // The session's instance: the one named in the environment, else the newest one with a
    // socket, which is what `hyprctl` does too.
    fn find() -> Option<Self> {
        let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("hypr");
        if let Some(signature) = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE") {
            let dir = runtime.join(signature);
            if dir.join(".socket.sock").exists() {
                return Some(Self { dir });
            }
        }
        fs::read_dir(&runtime)
            .ok()?
            .flatten()
            .filter(|entry| entry.path().join(".socket.sock").exists())
            .max_by_key(|entry| entry.metadata().and_then(|meta| meta.modified()).ok())
            .map(|entry| Self { dir: entry.path() })
    }

    fn request(&self, command: &str) -> io::Result<String> {
        let mut stream = UnixStream::connect(self.dir.join(".socket.sock"))?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        stream.write_all(command.as_bytes())?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        Ok(answer)
    }
}

/// Whether the bar should be showing. When Hyprland cannot be asked, or answers with
/// something that makes no sense, it should: a bar that stays is better than one that is lost.
///
/// `reveal` is the height of the strip at a monitor's top edge that brings the bar back, and
/// `bottom` the bottom edge of the bar, both in pixels from the top of its monitor.
pub fn should_show(reveal: i32, bottom: i32) -> bool {
    let Some(hypr) = Hypr::find() else {
        return true;
    };
    // menus are layer surfaces and not in the client list; one being open keeps the bar
    // available, over a fullscreen window too, so that its menus can be reached from there
    if rofi_open() {
        return true;
    }
    let (Ok(monitors), Ok(clients), Ok(cursor)) = (
        hypr.request("j/monitors"),
        hypr.request("j/clients"),
        hypr.request("j/cursorpos"),
    ) else {
        return true;
    };
    // layers only say which monitor the bar is on, which matters with more than one
    let layers = if monitors.matches("\"name\"").count() > 1 {
        hypr.request("j/layers").ok()
    } else {
        None
    };
    let mut remembered = BAR_MONITOR.lock().unwrap_or_else(PoisonError::into_inner);
    let decision = decide(
        &monitors,
        &clients,
        &cursor,
        layers.as_deref(),
        &mut remembered,
        reveal,
        bottom,
    );
    decision != Some(Decision::Hide)
}

/// The decision itself. None means the answers could not be read, which fails open.
fn decide(
    monitors: &str,
    clients: &str,
    cursor: &str,
    layers: Option<&str>,
    remembered: &mut Option<String>,
    reveal: i32,
    bottom: i32,
) -> Option<Decision> {
    let monitors: Vec<Value> = serde_json::from_str(monitors).ok()?;
    let clients: Vec<Value> = serde_json::from_str(clients).ok()?;
    let cursor: Value = serde_json::from_str(cursor).ok()?;
    let (pointer_x, pointer_y) = (cursor["x"].as_f64()?, cursor["y"].as_f64()?);

    if let Some(name) = layers.and_then(bar_monitor_in) {
        *remembered = Some(name);
    }
    let monitor = remembered
        .as_deref()
        .and_then(|name| monitors.iter().find(|m| m["name"].as_str() == Some(name)))
        // not seen yet: the bar opens on the monitor in focus
        .or_else(|| {
            monitors
                .iter()
                .find(|m| m["focused"].as_bool() == Some(true))
        })
        .or_else(|| monitors.first())?;
    let (x, y, width, _) = rect(monitor)?;
    let shown = monitor["activeWorkspace"]["id"].as_i64()?;

    let on_workspace = |client: &&Value| {
        client["mapped"].as_bool() == Some(true)
            && client["hidden"].as_bool() != Some(true)
            && client["workspace"]["id"].as_i64() == Some(shown)
    };
    let fullscreen = clients.iter().filter(on_workspace).any(|client| {
        // a flag in older Hyprland, a mode (2 is fullscreen, 3 with the window maximized) in newer
        client["fullscreen"].as_bool() == Some(true)
            || matches!(client["fullscreen"].as_i64(), Some(2 | 3))
    });
    // A fullscreen window takes the trigger away: a game must not open the bar when the
    // pointer touches the top.
    if fullscreen {
        return Some(Decision::Hide);
    }

    let from_top = pointer_y - y;
    let in_strip = pointer_x >= x
        && pointer_x < x + width
        && from_top >= 0.0
        && from_top.floor() <= f64::from(reveal);
    if in_strip {
        return Some(Decision::Show);
    }

    let (reveal, bottom) = (f64::from(reveal), f64::from(bottom));
    let overlaps = clients.iter().filter(on_workspace).any(|client| {
        let top = client["at"][1].as_f64().unwrap_or(f64::MAX) - y;
        let height = client["size"][1].as_f64().unwrap_or(0.0);
        top < bottom && top + height > reveal
    });
    Some(if overlaps {
        Decision::Hide
    } else {
        Decision::Show
    })
}

// x, y, width and height of a monitor in the layout's units: its mode divided by its scale,
// with the sides swapped when it is turned
fn rect(monitor: &Value) -> Option<(f64, f64, f64, f64)> {
    let scale = monitor["scale"]
        .as_f64()
        .filter(|scale| *scale > 0.0)
        .unwrap_or(1.0);
    let (mut width, mut height) = (monitor["width"].as_f64()?, monitor["height"].as_f64()?);
    if monitor["transform"].as_i64().unwrap_or(0) % 2 == 1 {
        std::mem::swap(&mut width, &mut height);
    }
    Some((
        monitor["x"].as_f64()?,
        monitor["y"].as_f64()?,
        (width / scale).round(),
        (height / scale).round(),
    ))
}

// `j/layers` is `{"DP-1": {"levels": {"0": [{"namespace": ...}, ...], ...}}, ...}`
fn bar_monitor_in(layers: &str) -> Option<String> {
    let layers: HashMap<String, Value> = serde_json::from_str(layers).ok()?;
    layers.into_iter().find_map(|(monitor, layers)| {
        layers["levels"]
            .as_object()?
            .values()
            .filter_map(Value::as_array)
            .flatten()
            .any(|layer| layer["namespace"].as_str() == Some(NAMESPACE))
            .then_some(monitor)
    })
}

// rofi-single keeps its lock open in the rofi it starts, so a menu is open while something
// holds that lock. /proc/locks lists the locks by inode, which needs no process to be started.
fn rofi_open() -> bool {
    let Some(lock) = rofi_lock() else {
        return false;
    };
    let Ok(meta) = fs::metadata(&lock) else {
        // no lock file, so no menu has ever been opened
        return false;
    };
    match fs::read_to_string("/proc/locks") {
        Ok(locks) => holds_lock(&locks, meta.ino()),
        // without /proc/locks look for the program, which costs a read per process
        Err(_) => rofi_running(),
    }
}

fn rofi_lock() -> Option<PathBuf> {
    let base = match std::env::var_os("XDG_RUNTIME_DIR").filter(|dir| !dir.is_empty()) {
        Some(runtime) => PathBuf::from(runtime),
        None => std::env::var_os("XDG_CACHE_HOME")
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cache")))?,
    };
    Some(base.join("deep-current/rofi.lock"))
}

// A line of /proc/locks: `1: FLOCK  ADVISORY  WRITE 4321 00:1a:2345 0 EOF`, where the last
// part of the third-last word is the inode.
fn holds_lock(locks: &str, inode: u64) -> bool {
    locks.lines().any(|line| {
        let words: Vec<&str> = line.split_whitespace().collect();
        words.get(1) == Some(&"FLOCK")
            && words
                .iter()
                .filter_map(|word| word.rsplit_once(':'))
                .any(|(device, number)| device.contains(':') && number.parse() == Ok(inode))
    })
}

fn rofi_running() -> bool {
    let Ok(entries) = fs::read_dir(Path::new("/proc")) else {
        return false;
    };
    let me = fs::metadata("/proc/self").map(|meta| meta.uid()).ok();
    entries.flatten().any(|entry| {
        let name = entry.file_name();
        let numeric = name
            .to_str()
            .is_some_and(|name| name.bytes().all(|b| b.is_ascii_digit()));
        numeric
            && entry.metadata().map(|meta| meta.uid()).ok() == me
            && fs::read_to_string(entry.path().join("comm"))
                .is_ok_and(|comm| matches!(comm.trim_end(), "rofi" | "rofi-wayland"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const REVEAL: i32 = 4;
    const BOTTOM: i32 = 36;

    // two 2560x1440 monitors side by side; the second one is higher up in the layout
    const TWO: &str = r#"[
        {"name":"DP-1","focused":true,"x":0,"y":0,"width":2560,"height":1440,"scale":1.0,"transform":0,"activeWorkspace":{"id":1}},
        {"name":"DP-2","focused":false,"x":2560,"y":-300,"width":2560,"height":1440,"scale":1.0,"transform":0,"activeWorkspace":{"id":2}}
    ]"#;
    const ONE: &str = r#"[
        {"name":"eDP-1","focused":true,"x":0,"y":0,"width":2880,"height":1800,"scale":2.0,"transform":0,"activeWorkspace":{"id":1}}
    ]"#;

    fn window(workspace: i64, top: i64, left: i64, height: i64, fullscreen: i64) -> String {
        format!(
            r#"{{"mapped":true,"hidden":false,"at":[{left},{top}],"size":[1000,{height}],"workspace":{{"id":{workspace}}},"fullscreen":{fullscreen}}}"#
        )
    }

    fn cursor(x: f64, y: f64) -> String {
        format!(r#"{{"x":{x},"y":{y}}}"#)
    }

    fn layers_with_bar_on(monitor: &str) -> String {
        format!(
            r#"{{"DP-1":{{"levels":{{"0":[{{"namespace":"hyprpaper"}}],"1":[],"2":[],"3":[]}}}},
                "{monitor}":{{"levels":{{"0":[],"1":[],"2":[{{"namespace":"amane-bar"}}],"3":[]}}}}}}"#
        )
    }

    fn run(
        monitors: &str,
        clients: &[String],
        pointer: (f64, f64),
        layers: Option<&str>,
        remembered: &mut Option<String>,
    ) -> Option<Decision> {
        let clients = format!("[{}]", clients.join(","));
        decide(
            monitors,
            &clients,
            &cursor(pointer.0, pointer.1),
            layers,
            remembered,
            REVEAL,
            BOTTOM,
        )
    }

    #[test]
    fn a_window_under_the_bar_hides_it_until_the_pointer_reaches_the_top() {
        let under = [window(1, 0, 0, 800, 0)];
        let mut none = None;
        assert_eq!(
            run(ONE, &under, (500.0, 400.0), None, &mut none),
            Some(Decision::Hide)
        );
        assert_eq!(
            run(ONE, &under, (500.0, 2.0), None, &mut none),
            Some(Decision::Show)
        );
        // clear of the bar's area, nothing to hide it
        let low = [window(1, 100, 0, 800, 0)];
        assert_eq!(
            run(ONE, &low, (500.0, 400.0), None, &mut none),
            Some(Decision::Show)
        );
    }

    #[test]
    fn fullscreen_takes_the_edge_trigger_away() {
        let mut none = None;
        for mode in [2, 3] {
            let game = [window(1, 0, 0, 1440, mode)];
            assert_eq!(
                run(ONE, &game, (500.0, 0.0), None, &mut none),
                Some(Decision::Hide)
            );
        }
    }

    #[test]
    fn the_pointer_at_the_top_of_another_monitor_does_not_open_the_bar() {
        // the bar is on DP-2, which starts at y = -300; DP-1's top edge is at y 0
        let layers = layers_with_bar_on("DP-2");
        let under = [window(2, -300, 2560, 800, 0)];
        let mut remembered = None;
        // at DP-1's top, which is in the middle of DP-2's height
        assert_eq!(
            run(TWO, &under, (100.0, 0.0), Some(&layers), &mut remembered),
            Some(Decision::Hide)
        );
        assert_eq!(remembered.as_deref(), Some("DP-2"));
        // at DP-2's own top edge
        assert_eq!(
            run(
                TWO,
                &under,
                (3000.0, -299.0),
                Some(&layers),
                &mut remembered
            ),
            Some(Decision::Show)
        );
    }

    #[test]
    fn a_monitor_that_is_not_at_the_origin_measures_from_its_own_top() {
        let layers = layers_with_bar_on("DP-2");
        let mut remembered = None;
        // a window at the top of DP-2 overlaps the bar though its y is negative or large
        let at_top = [window(2, -300, 2560, 800, 0)];
        assert_eq!(
            run(
                TWO,
                &at_top,
                (3000.0, 500.0),
                Some(&layers),
                &mut remembered
            ),
            Some(Decision::Hide)
        );
        // a window 300px down DP-2 does not
        let lower = [window(2, 0, 2560, 800, 0)];
        assert_eq!(
            run(TWO, &lower, (3000.0, 500.0), Some(&layers), &mut remembered),
            Some(Decision::Show)
        );
    }

    #[test]
    fn only_the_bars_workspace_counts() {
        let layers = layers_with_bar_on("DP-2");
        let mut remembered = None;
        // workspace 1 is on the other monitor
        let elsewhere = [window(1, -300, 2560, 1440, 3)];
        assert_eq!(
            run(
                TWO,
                &elsewhere,
                (3000.0, 500.0),
                Some(&layers),
                &mut remembered
            ),
            Some(Decision::Show)
        );
    }

    #[test]
    fn a_hidden_bar_is_remembered_until_it_is_seen_again() {
        let mut remembered = Some("DP-2".to_string());
        let under = [window(2, -300, 2560, 800, 0)];
        // no layers any more: the bar is unmapped
        assert_eq!(
            run(TWO, &under, (3000.0, -299.0), None, &mut remembered),
            Some(Decision::Show)
        );
        // never seen: the monitor in focus
        let mut unknown = None;
        let on_first = [window(1, 0, 0, 800, 0)];
        assert_eq!(
            run(TWO, &on_first, (100.0, 1.0), None, &mut unknown),
            Some(Decision::Show)
        );
    }

    #[test]
    fn unreadable_answers_fail_open() {
        let mut none = None;
        assert_eq!(decide("nope", "[]", "{}", None, &mut none, 4, 36), None);
        assert_eq!(decide(ONE, "[]", "not json", None, &mut none, 4, 36), None);
        // a monitor without a workspace has nothing to judge by
        let bare = r#"[{"name":"A","x":0,"y":0,"width":100,"height":100}]"#;
        assert_eq!(
            decide(bare, "[]", &cursor(1.0, 1.0), None, &mut none, 4, 36),
            None
        );
    }

    #[test]
    fn scale_and_turns_change_the_monitors_width() {
        let monitor: Value = serde_json::from_str(
            r#"{"x":0,"y":0,"width":2880,"height":1800,"scale":2.0,"transform":1}"#,
        )
        .unwrap();
        assert_eq!(rect(&monitor), Some((0.0, 0.0, 900.0, 1440.0)));
    }

    #[test]
    fn the_bars_monitor_is_found_by_its_namespace() {
        assert_eq!(
            bar_monitor_in(&layers_with_bar_on("DP-2")).as_deref(),
            Some("DP-2")
        );
        assert_eq!(
            bar_monitor_in(r#"{"DP-1":{"levels":{"0":[],"2":[{"namespace":"rofi"}]}}}"#),
            None
        );
        assert_eq!(bar_monitor_in("nope"), None);
    }

    #[test]
    fn a_lock_is_found_by_its_inode_in_the_list_of_locks() {
        let locks = "1: POSIX  ADVISORY  WRITE 812 00:19:7721 0 EOF\n\
                     2: FLOCK  ADVISORY  WRITE 4321 00:1a:2345 0 EOF\n";
        assert!(holds_lock(locks, 2345));
        // the inode of a POSIX lock on something else is not it
        assert!(!holds_lock(locks, 7721));
        assert!(!holds_lock(locks, 99));
        assert!(!holds_lock("", 2345));
    }
}
