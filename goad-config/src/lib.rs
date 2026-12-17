//! The settings in `~/.config/amane/settings.toml`, defined once for everything that reads
//! them: the bar, its settings menu and goad-wall. A setting that is left out has its default,
//! so the file only holds what has been changed.
//!
//! Only the small part of TOML these settings need is read: `[tables]`, and `key = value`
//! lines holding a boolean, a number or a quoted string. No dependencies.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
}

/// The bar's own choices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bar {
    pub autohide: bool,
    pub reveal_ms: u32,
    pub hide_ms: u32,
    pub top_margin: i32,
    pub side_margin: i32,
    pub workspaces: u32,
    pub visualizer: bool,
    pub chips: Chips,
}

/// Which readouts and buttons the right side of the bar shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chips {
    pub cpu: bool,
    pub monitor: bool,
    pub network: bool,
    pub volume: bool,
    pub battery: bool,
    pub power_profile: bool,
    pub notifications: bool,
    pub power: bool,
}

/// How goad-wall draws.
#[derive(Debug, Clone, PartialEq)]
pub struct Wallpaper {
    /// Samples per pixel for the towers: 1 (off), 2, 4 or 8.
    pub msaa: u32,
    /// Most frames per second, or `None` for each monitor's refresh rate.
    pub fps: Option<u32>,
    /// Fraction of the monitor's resolution to draw at.
    pub scale: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub bar: Bar,
    pub wallpaper: Wallpaper,
    /// Cursor size in pixels, or `None` to leave it to the Hyprland config.
    pub cursor_size: Option<u32>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            bar: Bar {
                autohide: true,
                reveal_ms: 0,
                hide_ms: 250,
                top_margin: 4,
                side_margin: 10,
                workspaces: 5,
                visualizer: true,
                chips: Chips {
                    cpu: true,
                    monitor: true,
                    network: true,
                    volume: true,
                    battery: true,
                    power_profile: true,
                    notifications: true,
                    power: true,
                },
            },
            wallpaper: Wallpaper {
                msaa: 1,
                fps: None,
                scale: 1.0,
            },
            cursor_size: None,
        }
    }
}

/// What the file says, key by key (`bar.autohide`, `bar.chips.cpu`, ...). Keys this version
/// does not know are kept, so saving from an older menu loses nothing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct File {
    values: BTreeMap<String, Value>,
}

impl File {
    pub fn parse(text: &str) -> Self {
        let mut values = BTreeMap::new();
        let mut table = String::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = line.strip_prefix('[') {
                if let Some((name, _)) = rest.split_once(']') {
                    table = name.trim().to_string();
                }
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            if !is_key(key) {
                continue;
            }
            let Some(value) = parse_value(value.trim()) else {
                continue;
            };
            let full = if table.is_empty() {
                key.to_string()
            } else {
                format!("{table}.{key}")
            };
            values.insert(full, value);
        }
        Self { values }
    }

    /// The saved file, or an empty one if there is none.
    pub fn load() -> Self {
        path()
            .and_then(|path| fs::read_to_string(path).ok())
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }

    pub fn set(&mut self, key: &str, value: Value) {
        self.values.insert(key.to_string(), value);
    }

    pub fn reset(&mut self, key: &str) {
        self.values.remove(key);
    }

    /// Every saved key that starts with `prefix`, with its value.
    pub fn under<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = (&'a str, &'a Value)> {
        self.values
            .iter()
            .filter(move |(key, _)| key.starts_with(prefix))
            .map(|(key, value)| (key.as_str(), value))
    }

    pub fn to_text(&self) -> String {
        let mut tables: BTreeMap<&str, Vec<(&str, &Value)>> = BTreeMap::new();
        for (key, value) in &self.values {
            let (table, name) = key.rsplit_once('.').unwrap_or(("", key));
            tables.entry(table).or_default().push((name, value));
        }
        let mut out = String::from(
            "# Written by the Goad-OS settings menu (Super+I).\n# Only changed values are kept here; anything left out has its default.\n",
        );
        for (table, entries) in tables {
            out.push('\n');
            if !table.is_empty() {
                out.push_str(&format!("[{table}]\n"));
            }
            for (name, value) in entries {
                let value = match value {
                    Value::Bool(b) => b.to_string(),
                    Value::Int(n) => n.to_string(),
                    Value::Float(f) => format!("{f:?}"),
                    Value::Text(t) => quote(t),
                };
                out.push_str(&format!("{name} = {value}\n"));
            }
        }
        out
    }

    /// Writes the file next to the old one and renames it over it, so a reader never sees
    /// half a file.
    pub fn save(&self) -> io::Result<()> {
        let path = path().ok_or_else(|| io::Error::other("HOME is not set"))?;
        write_atomically(&path, &self.to_text())
    }

    /// The settings this file describes. A value of the wrong kind or out of range falls
    /// back to the default or the nearest allowed value.
    pub fn settings(&self) -> Settings {
        let d = Settings::default();
        let flag = |key: &str, default: bool| match self.get(key) {
            Some(Value::Bool(b)) => *b,
            _ => default,
        };
        let int = |key: &str, default: i64, least: i64, most: i64| match self.get(key) {
            Some(Value::Int(n)) => (*n).clamp(least, most),
            Some(Value::Float(f)) if f.is_finite() => (f.round() as i64).clamp(least, most),
            _ => default,
        };
        let b = &d.bar;
        let c = &b.chips;
        Settings {
            bar: Bar {
                autohide: flag("bar.autohide", b.autohide),
                reveal_ms: int("bar.reveal_ms", b.reveal_ms.into(), 0, 5000) as u32,
                hide_ms: int("bar.hide_ms", b.hide_ms.into(), 0, 5000) as u32,
                top_margin: int("bar.top_margin", b.top_margin.into(), 0, 24) as i32,
                side_margin: int("bar.side_margin", b.side_margin.into(), 0, 40) as i32,
                workspaces: int("bar.workspaces", b.workspaces.into(), 1, 10) as u32,
                visualizer: flag("bar.visualizer", b.visualizer),
                chips: Chips {
                    cpu: flag("bar.chips.cpu", c.cpu),
                    monitor: flag("bar.chips.monitor", c.monitor),
                    network: flag("bar.chips.network", c.network),
                    volume: flag("bar.chips.volume", c.volume),
                    battery: flag("bar.chips.battery", c.battery),
                    power_profile: flag("bar.chips.power_profile", c.power_profile),
                    notifications: flag("bar.chips.notifications", c.notifications),
                    power: flag("bar.chips.power", c.power),
                },
            },
            wallpaper: Wallpaper {
                msaa: match self.get("wallpaper.msaa") {
                    Some(Value::Int(n @ (1 | 2 | 4 | 8))) => *n as u32,
                    _ => d.wallpaper.msaa,
                },
                fps: match self.get("wallpaper.fps") {
                    Some(Value::Int(n)) if *n > 0 => Some((*n).clamp(5, 1000) as u32),
                    _ => None,
                },
                scale: match self.get("wallpaper.scale") {
                    Some(Value::Float(f)) if f.is_finite() => (*f as f32).clamp(0.25, 1.0),
                    Some(Value::Int(n)) => (*n as f32).clamp(0.25, 1.0),
                    _ => d.wallpaper.scale,
                },
            },
            cursor_size: match self.get("cursor.size") {
                Some(Value::Int(n)) if (8..=128).contains(n) => Some(*n as u32),
                _ => None,
            },
        }
    }
}

/// The settings as they are saved now.
pub fn load() -> Settings {
    File::load().settings()
}

/// `$XDG_CONFIG_HOME/amane`, or `~/.config/amane`.
pub fn dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    Some(base.join("amane"))
}

pub fn path() -> Option<PathBuf> {
    Some(dir()?.join("settings.toml"))
}

/// Replaces a file in one step. A symlink is followed, so a linked dotfile stays a link.
pub fn write_atomically(path: &Path, text: &str) -> io::Result<()> {
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let folder = target
        .parent()
        .ok_or_else(|| io::Error::other("no folder to write into"))?;
    fs::create_dir_all(folder)?;
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".tmp.{}", std::process::id()));
    let temporary = folder.join(name);
    let result = fs::write(&temporary, text).and_then(|()| fs::rename(&temporary, &target));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn is_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn parse_value(text: &str) -> Option<Value> {
    if let Some(rest) = text.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = rest.chars();
        loop {
            match chars.next()? {
                '"' => return Some(Value::Text(out)),
                '\\' => out.push(match chars.next()? {
                    'n' => '\n',
                    't' => '\t',
                    other => other,
                }),
                c => out.push(c),
            }
        }
    }
    let bare = text.split('#').next()?.trim();
    match bare {
        "true" => Some(Value::Bool(true)),
        "false" => Some(Value::Bool(false)),
        _ => bare.parse::<i64>().map(Value::Int).ok().or_else(|| {
            bare.parse::<f64>()
                .ok()
                .filter(|f| f.is_finite())
                .map(Value::Float)
        }),
    }
}

fn quote(text: &str) -> String {
    let mut out = String::from('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_file_is_all_defaults() {
        assert_eq!(File::parse("").settings(), Settings::default());
    }

    #[test]
    fn reads_what_it_writes() {
        let mut file = File::default();
        file.set("bar.autohide", Value::Bool(false));
        file.set("bar.chips.battery", Value::Bool(false));
        file.set("bar.hide_ms", Value::Int(600));
        file.set("wallpaper.msaa", Value::Int(4));
        file.set("wallpaper.scale", Value::Float(0.75));
        file.set("cursor.size", Value::Int(24));
        file.set("later.name", Value::Text("a \"b\" \\ c\nd".into()));
        let back = File::parse(&file.to_text());
        assert_eq!(back, file);
        let settings = back.settings();
        assert!(!settings.bar.autohide);
        assert!(!settings.bar.chips.battery);
        assert_eq!(settings.bar.hide_ms, 600);
        assert_eq!(settings.wallpaper.msaa, 4);
        assert_eq!(settings.wallpaper.scale, 0.75);
        assert_eq!(settings.cursor_size, Some(24));
    }

    #[test]
    fn reads_hand_written_files() {
        let settings = File::parse(
            "# mine\n[bar]\nworkspaces = 8  # more\ntop_margin=0\n\n[wallpaper]\nfps = 60\nscale = 1\n",
        )
        .settings();
        assert_eq!(settings.bar.workspaces, 8);
        assert_eq!(settings.bar.top_margin, 0);
        assert_eq!(settings.wallpaper.fps, Some(60));
        assert_eq!(settings.wallpaper.scale, 1.0);
    }

    #[test]
    fn bad_values_fall_back() {
        let settings = File::parse(
            "[bar]\nworkspaces = 99\nautohide = 3\nhide_ms = -5\n[wallpaper]\nmsaa = 3\nfps = \"fast\"\nscale = 0.01\n[cursor]\nsize = 9000\n",
        )
        .settings();
        assert_eq!(settings.bar.workspaces, 10);
        assert!(settings.bar.autohide);
        assert_eq!(settings.bar.hide_ms, 0);
        assert_eq!(settings.wallpaper.msaa, 1);
        assert_eq!(settings.wallpaper.fps, None);
        assert_eq!(settings.wallpaper.scale, 0.25);
        assert_eq!(settings.cursor_size, None);
    }

    #[test]
    fn resetting_removes_the_key() {
        let mut file = File::parse("[bar]\nautohide = false\n");
        file.reset("bar.autohide");
        assert!(!file.to_text().contains("autohide"));
    }
}
