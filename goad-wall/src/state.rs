//! What the user chose, read from the files the Goad-OS scripts write (see `wallpaper-lib`):
//! `theme`, `wallpaper` and `wallpapers-by-monitor/<monitor>` in the Amane state directory. A
//! live wallpaper is saved as `live:<design>`, where an image or video would be a path.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use inotify::{Inotify, WatchMask};

use crate::design::Design;

pub fn state_dir() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("amane")
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub theme: String,
    global: String,
    monitors: HashMap<String, String>,
    forced: Option<Design>,
}

fn first_line(path: &Path) -> String {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| text.lines().next().map(|l| l.trim().to_string()))
        .unwrap_or_default()
}

// the scripts accept only these as monitor names
fn valid_monitor(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.:-".contains(c))
}

impl Selection {
    pub fn read(dir: &Path) -> Self {
        let mut monitors = HashMap::new();
        if let Ok(entries) = std::fs::read_dir(dir.join("wallpapers-by-monitor")) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if valid_monitor(&name) && entry.path().is_file() {
                    monitors.insert(name, first_line(&entry.path()));
                }
            }
        }
        Self {
            theme: first_line(&dir.join("theme")),
            global: first_line(&dir.join("wallpaper")),
            monitors,
            forced: None,
        }
    }

    /// Every output shows this design, whatever is saved (`--design`).
    pub fn forced(design: Design, theme: &str) -> Self {
        Self {
            theme: theme.to_string(),
            forced: Some(design),
            ..Self::default()
        }
    }

    /// The live wallpaper an output should show, if it has one. A saved choice for the monitor
    /// wins over the global one, as everywhere else, and a path means someone else draws it.
    pub fn design_for(&self, output: &str) -> Option<Design> {
        if let Some(design) = self.forced {
            return Some(design);
        }
        let saved = self.monitors.get(output).unwrap_or(&self.global);
        Design::from_name(saved.strip_prefix("live:")?)
    }

    /// Whether this output has a saved choice of its own, over the global one.
    pub fn has_own(&self, output: &str) -> bool {
        self.monitors.contains_key(output)
    }

    /// Whether any output at all, known or not, could be asked to show one.
    pub fn wants_any(&self) -> bool {
        self.forced.is_some()
            || self.global.starts_with("live:")
            || self.monitors.values().any(|v| v.starts_with("live:"))
    }
}

/// Watches the state directory, the per-monitor one inside it once it exists, and the config
/// directory that holds settings.toml and weather.conf.
pub fn watch(dir: &Path, config: Option<&Path>) -> Option<Inotify> {
    let inotify = Inotify::init().ok()?;
    add_watches(&inotify, dir, config);
    Some(inotify)
}

pub fn add_watches(inotify: &Inotify, dir: &Path, config: Option<&Path>) {
    let mask = WatchMask::CLOSE_WRITE
        | WatchMask::MOVED_TO
        | WatchMask::MOVED_FROM
        | WatchMask::CREATE
        | WatchMask::DELETE;
    let _ = inotify.watches().add(dir, mask);
    let _ = inotify
        .watches()
        .add(dir.join("wallpapers-by-monitor"), mask);
    if let Some(config) = config {
        let _ = inotify.watches().add(config, mask);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("goad-wall-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join("wallpapers-by-monitor")).unwrap();
        dir
    }

    #[test]
    fn a_saved_live_wallpaper_is_found_for_every_output() {
        let dir = scratch("global");
        std::fs::write(dir.join("wallpaper"), "live:sonar\n").unwrap();
        std::fs::write(dir.join("theme"), "ragebait-red\n").unwrap();
        let selection = Selection::read(&dir);
        assert_eq!(selection.theme, "ragebait-red");
        assert_eq!(selection.design_for("DP-1"), Some(Design::Sonar));
        assert!(selection.wants_any());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_monitor_can_have_its_own_or_none() {
        let dir = scratch("monitor");
        std::fs::write(dir.join("wallpaper"), "live:emblem\n").unwrap();
        std::fs::write(
            dir.join("wallpapers-by-monitor/DP-2"),
            "/home/me/Pictures/wallpapers/a.webp\n",
        )
        .unwrap();
        std::fs::write(dir.join("wallpapers-by-monitor/HDMI-A-1"), "live:swell\n").unwrap();
        let selection = Selection::read(&dir);
        assert_eq!(selection.design_for("DP-1"), Some(Design::Emblem));
        assert_eq!(selection.design_for("DP-2"), None);
        assert_eq!(selection.design_for("HDMI-A-1"), Some(Design::Swell));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn images_videos_and_nothing_at_all_are_left_to_others() {
        let dir = scratch("others");
        assert!(!Selection::read(&dir).wants_any());
        std::fs::write(dir.join("wallpaper"), "/x/loop.mp4\n").unwrap();
        let selection = Selection::read(&dir);
        assert_eq!(selection.design_for("DP-1"), None);
        assert!(!selection.wants_any());
        std::fs::write(dir.join("wallpaper"), "live:nonsense\n").unwrap();
        assert_eq!(Selection::read(&dir).design_for("DP-1"), None);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn odd_monitor_names_are_ignored() {
        assert!(valid_monitor("DP-1"));
        assert!(valid_monitor("HDMI-A-1"));
        assert!(!valid_monitor("a b"));
        assert!(!valid_monitor("../x"));
        assert!(!valid_monitor(""));
    }

    #[test]
    fn a_forced_design_beats_the_files() {
        let selection = Selection::forced(Design::Rings, "default-blue");
        assert_eq!(selection.design_for("anything"), Some(Design::Rings));
    }
}
