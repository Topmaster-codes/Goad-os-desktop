// SPDX-License-Identifier: GPL-3.0-or-later
//! What the settings menu changes in Hyprland.
//!
//! The choices are kept in settings.toml like every other setting, and Hyprland gets
//! them as ~/.config/hypr/goad-settings.lua, which is written whole from them and
//! loaded last. A change is shown at once with `hyprctl eval`, then saved once it has
//! been still for a moment: the file is written, Hyprland reloads, and if it
//! complains the previous file is put back.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use amane::Service;
use goad_config::{File, Value};

use super::{jobs, prefs, say, say_error};

// how long a value has to stay still before it is saved
const SETTLE: Duration = Duration::from_millis(700);

pub enum Kind {
    Int(i64, i64),
    Float(f64, f64),
    Bool,
    Choice(&'static [&'static str]),
    // a switch for input.accel_profile, which Hyprland takes as a name
    FlatPointer,
    // the number of blur passes, where 0 turns blur off
    Passes(i64),
}

pub struct Choice {
    // in settings.toml
    pub key: &'static str,
    // for `hyprctl getoption`
    pub option: &'static str,
    // where it goes in the table given to hl.config
    path: &'static [&'static str],
    pub kind: Kind,
}

macro_rules! choice {
    ($key:literal, $option:literal, [$($part:literal),+], $kind:expr) => {
        Choice { key: $key, option: $option, path: &[$($part),+], kind: $kind }
    };
}

pub const CHOICES: &[Choice] = &[
    choice!(
        "hypr.gaps_in",
        "general:gaps_in",
        ["general", "gaps_in"],
        Kind::Int(0, 30)
    ),
    choice!(
        "hypr.gaps_out",
        "general:gaps_out",
        ["general", "gaps_out"],
        Kind::Int(0, 60)
    ),
    choice!(
        "hypr.border",
        "general:border_size",
        ["general", "border_size"],
        Kind::Int(0, 6)
    ),
    choice!(
        "hypr.rounding",
        "decoration:rounding",
        ["decoration", "rounding"],
        Kind::Int(0, 30)
    ),
    choice!(
        "hypr.layout",
        "general:layout",
        ["general", "layout"],
        Kind::Choice(&["dwindle", "master"])
    ),
    choice!(
        "hypr.active_opacity",
        "decoration:active_opacity",
        ["decoration", "active_opacity"],
        Kind::Float(0.5, 1.0)
    ),
    choice!(
        "hypr.inactive_opacity",
        "decoration:inactive_opacity",
        ["decoration", "inactive_opacity"],
        Kind::Float(0.2, 1.0)
    ),
    choice!(
        "hypr.blur_size",
        "decoration:blur:size",
        ["decoration", "blur", "size"],
        Kind::Int(0, 12)
    ),
    choice!(
        "hypr.blur_passes",
        "decoration:blur:passes",
        ["decoration", "blur", "passes"],
        Kind::Passes(4)
    ),
    choice!(
        "hypr.shadow",
        "decoration:shadow:enabled",
        ["decoration", "shadow", "enabled"],
        Kind::Bool
    ),
    choice!(
        "hypr.animations",
        "animations:enabled",
        ["animations", "enabled"],
        Kind::Bool
    ),
    choice!(
        "hypr.kb_layout",
        "input:kb_layout",
        ["input", "kb_layout"],
        Kind::Choice(&["us", "gb", "de", "fr", "es"])
    ),
    choice!(
        "hypr.sensitivity",
        "input:sensitivity",
        ["input", "sensitivity"],
        Kind::Float(-1.0, 1.0)
    ),
    choice!(
        "hypr.flat_pointer",
        "input:accel_profile",
        ["input", "accel_profile"],
        Kind::FlatPointer
    ),
    choice!(
        "hypr.natural_scroll",
        "input:touchpad:natural_scroll",
        ["input", "touchpad", "natural_scroll"],
        Kind::Bool
    ),
];

// the programs the two keybinds can open; nothing else is ever written into a bind
pub const TERMINALS: &[&str] = &["kitty", "alacritty", "foot"];
pub const FILE_MANAGERS: &[&str] = &["hyprfm", "thunar", "dolphin"];
const APPS: &[(&str, &str, &[&str])] = &[
    ("apps.terminal", "SUPER + T", TERMINALS),
    ("apps.files", "SUPER + E", FILE_MANAGERS),
];

pub fn choice(key: &str) -> Option<&'static Choice> {
    CHOICES.iter().find(|choice| choice.key == key)
}

// a string as Lua source
fn quoted(text: &str) -> String {
    let mut out = String::from('"');
    for byte in text.bytes() {
        match byte {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            0x20..=0x7e => out.push(char::from(byte)),
            // three digits, so a digit that follows is not read as part of the escape
            other => out.push_str(&format!("\\{other:03}")),
        }
    }
    out.push('"');
    out
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Int(n) => Some(*n as f64),
        Value::Float(f) if f.is_finite() => Some(*f),
        _ => None,
    }
}

fn nested(path: &[&str], value: &str) -> String {
    let mut out = format!("{} = {value}", path[path.len() - 1]);
    for name in path[..path.len() - 1].iter().rev() {
        out = format!("{name} = {{ {out} }}");
    }
    out
}

// The line of Lua for one choice, or nothing if the saved value is not one it takes.
fn line(choice: &Choice, value: &Value) -> Option<String> {
    let text = match (&choice.kind, value) {
        (Kind::Int(least, most), value) => (number(value)?.round() as i64)
            .clamp(*least, *most)
            .to_string(),
        (Kind::Float(least, most), value) => {
            format!(
                "{}",
                (number(value)?.clamp(*least, *most) * 100.0).round() / 100.0
            )
        }
        (Kind::Bool, Value::Bool(flag)) => flag.to_string(),
        (Kind::Choice(allowed), Value::Text(text)) => {
            quoted(allowed.iter().find(|option| **option == text)?)
        }
        (Kind::FlatPointer, Value::Bool(flat)) => quoted(if *flat { "flat" } else { "adaptive" }),
        (Kind::Passes(most), value) => {
            let passes = (number(value)?.round() as i64).clamp(0, *most);
            return Some(if passes == 0 {
                "hl.config({ decoration = { blur = { enabled = false } } })".to_owned()
            } else {
                format!(
                    "hl.config({{ decoration = {{ blur = {{ enabled = true, passes = {passes} }} }} }})"
                )
            });
        }
        _ => return None,
    };
    Some(format!("hl.config({{ {} }})", nested(choice.path, &text)))
}

pub fn valid_output(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
}

fn valid_mode(mode: &str) -> bool {
    let (size, rate) = match mode.split_once('@') {
        Some((size, rate)) => (size, Some(rate)),
        None => (mode, None),
    };
    let Some((width, height)) = size.split_once('x') else {
        return false;
    };
    width.parse::<u32>().is_ok()
        && height.parse::<u32>().is_ok()
        && rate.is_none_or(|rate| rate.parse::<f64>().is_ok_and(f64::is_finite))
}

fn valid_position(position: &str) -> bool {
    position
        .split_once('x')
        .is_some_and(|(x, y)| x.parse::<i32>().is_ok() && y.parse::<i32>().is_ok())
}

// hl.monitor for one output, from the keys under display.<name>
pub fn monitor_rule(file: &File, name: &str) -> Option<String> {
    if !valid_output(name) {
        return None;
    }
    let key = |field: &str| file.get(&format!("display.{name}.{field}"));
    let mut fields = Vec::new();
    if let Some(Value::Text(mode)) = key("mode")
        && valid_mode(mode)
    {
        fields.push(format!("mode = {}", quoted(mode)));
    }
    if let Some(Value::Text(position)) = key("position")
        && valid_position(position)
    {
        fields.push(format!("position = {}", quoted(position)));
    }
    if let Some(scale) = key("scale").and_then(number)
        && (0.25..=4.0).contains(&scale)
    {
        fields.push(format!("scale = {scale}"));
    }
    if let Some(Value::Int(vrr @ 0..=3)) = key("vrr") {
        fields.push(format!("vrr = {vrr}"));
    }
    if fields.is_empty() {
        return None;
    }
    Some(format!(
        "hl.monitor({{ output = {}, {} }})",
        quoted(name),
        fields.join(", ")
    ))
}

// the whole of goad-settings.lua for these settings
pub fn render(file: &File) -> String {
    let mut out = String::from(
        "-- Written by the Goad-OS settings menu (Super+I), from ~/.config/amane/settings.toml.\n\
         -- It is replaced whole whenever a setting changes. Only changed values are here.\n",
    );
    for choice in CHOICES {
        if let Some(line) = file.get(choice.key).and_then(|value| line(choice, value)) {
            out.push_str(&line);
            out.push('\n');
        }
    }
    if let Some(Value::Int(size @ 8..=128)) = file.get("cursor.size") {
        out.push_str(&format!(
            "hl.env(\"XCURSOR_SIZE\", \"{size}\")\nhl.env(\"HYPRCURSOR_SIZE\", \"{size}\")\n"
        ));
    }
    for (key, keys, allowed) in APPS {
        if let Some(Value::Text(app)) = file.get(key)
            && allowed.contains(&app.as_str())
        {
            out.push_str(&format!(
                "hl.unbind({0})\nhl.bind({0}, hl.dsp.exec_cmd({1}))\n",
                quoted(keys),
                quoted(app)
            ));
        }
    }
    let mut outputs: Vec<&str> = file
        .under("display.")
        .filter_map(|(key, _)| Some(key.strip_prefix("display.")?.rsplit_once('.')?.0))
        .collect();
    outputs.dedup();
    for name in outputs {
        if let Some(rule) = monitor_rule(file, name) {
            out.push_str(&rule);
            out.push('\n');
        }
    }
    out
}

pub fn jq(json: &str, filter: &str) -> Result<String, String> {
    let mut child = Command::new("jq")
        .args(["-r", filter])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("jq did not start: {error}"))?;
    let mut stdin = child.stdin.take();
    let text = json.to_owned();
    let writer = thread::spawn(move || {
        if let Some(stdin) = stdin.as_mut() {
            let _ = stdin.write_all(text.as_bytes());
        }
    });
    let output = child
        .wait_with_output()
        .map_err(|error| format!("jq failed: {error}"))?;
    let _ = writer.join();
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

pub fn eval(lua: &str) -> Result<(), String> {
    let printed = jobs::output("hyprctl", &["eval", lua])?;
    let printed = printed.trim();
    if printed.is_empty() || printed == "ok" {
        Ok(())
    } else {
        Err(printed.to_owned())
    }
}

fn config_errors() -> Result<Vec<String>, String> {
    let json = jobs::output("hyprctl", &["-j", "configerrors"])?;
    let text = jq(&json, ".[]")?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect())
}

pub fn reload() -> Result<(), String> {
    jobs::output("hyprctl", &["reload"]).map(|_| ())
}

fn hypr_dir() -> Option<PathBuf> {
    Some(goad_config::dir()?.parent()?.join("hypr"))
}

// one save at a time, whether it is a slider settling or a display being kept
static SAVING: Mutex<()> = Mutex::new(());

// Saves a change to the settings Hyprland reads. For background threads.
pub fn commit(change: impl Fn(&mut File)) -> Result<(), String> {
    let _one = SAVING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut wanted = File::load();
    change(&mut wanted);
    let dir = hypr_dir().ok_or("HOME is not set")?;
    let path = dir.join("goad-settings.lua");
    let previous = fs::read_to_string(&path).ok();
    let text = render(&wanted);

    if !jobs::installed("hyprctl") {
        return Err("hyprctl was not found. These settings need Hyprland.".to_owned());
    }
    let before = config_errors()?;
    goad_config::write_atomically(&path, &text)
        .map_err(|error| format!("Could not write goad-settings.lua: {error}"))?;
    let checked = reload().and_then(|()| config_errors());
    let problem = match checked {
        Ok(after) => after.into_iter().find(|error| !before.contains(error)),
        Err(error) => Some(error),
    };
    if let Some(problem) = problem {
        let restored = match &previous {
            Some(old) => goad_config::write_atomically(&path, old),
            None => fs::remove_file(&path),
        };
        let _ = reload();
        return Err(match restored {
            Ok(()) => format!("Not saved, Hyprland said: {problem}"),
            Err(error) => {
                format!("Hyprland said: {problem}, and the old file could not be put back: {error}")
            }
        });
    }

    prefs::edit(change);
    let loaded = fs::read_to_string(dir.join("hyprland.lua"))
        .is_ok_and(|config| config.contains("goad-settings"));
    if !loaded {
        return Err(
            "Saved, but hyprland.lua does not load goad-settings. Run install.sh again.".to_owned(),
        );
    }
    Ok(())
}

type Change = (String, Option<Value>);

// changes that are showing but not saved yet
#[derive(Default)]
pub struct Unsaved {
    values: BTreeMap<String, Option<Value>>,
}

impl Service for Unsaved {
    fn new() -> Self {
        Self::default()
    }

    fn listen() {}
}

// What the menu shows for a key: the unsaved change if there is one, else what is saved.
pub fn value(key: &str) -> Option<Value> {
    if let Some(value) = Unsaved::read().values.get(key) {
        return value.clone();
    }
    prefs::file().get(key).cloned()
}

static WORKER: LazyLock<Sender<Change>> = LazyLock::new(|| {
    let (sender, receiver) = mpsc::channel::<Change>();
    thread::spawn(move || {
        let mut pending: BTreeMap<String, Option<Value>> = BTreeMap::new();
        loop {
            let first = if pending.is_empty() {
                receiver.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                receiver.recv_timeout(SETTLE)
            };
            match first {
                Ok(change) => {
                    // only the newest value of each key is worth previewing
                    let mut fresh = BTreeMap::from([change]);
                    fresh.extend(receiver.try_iter());
                    for (key, value) in &fresh {
                        if let Some(line) =
                            value.as_ref().and_then(|value| line(choice(key)?, value))
                            && let Err(error) = eval(&line)
                        {
                            say_error(error);
                        }
                    }
                    pending.extend(fresh);
                }
                Err(RecvTimeoutError::Timeout) => {
                    let saving = std::mem::take(&mut pending);
                    let result = commit(|file| {
                        for (key, value) in &saving {
                            match value {
                                Some(value) => file.set(key, value.clone()),
                                None => file.reset(key),
                            }
                        }
                    });
                    match result {
                        Ok(()) => say("Saved."),
                        Err(error) => say_error(error),
                    }
                    {
                        // a newer change to the same key stays on show
                        let mut unsaved = Unsaved::write();
                        unsaved
                            .values
                            .retain(|key, value| saving.get(key) != Some(value));
                    }
                    super::desktop::read_current();
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    sender
});

// Shows and, shortly, saves a new value; None puts the default back. For input handlers.
pub fn set(key: &str, value: Option<Value>) {
    if self::value(key) == value {
        return;
    }
    Unsaved::write()
        .values
        .insert(key.to_owned(), value.clone());
    if WORKER.send((key.to_owned(), value)).is_err() {
        say_error("The settings worker stopped.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(text: &str) -> File {
        File::parse(text)
    }

    fn body(text: &str) -> String {
        render(&file(text))
            .lines()
            .skip(2)
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn nothing_changed_means_nothing_written() {
        assert_eq!(body(""), "");
    }

    #[test]
    fn choices_become_config_calls() {
        assert_eq!(
            body("[hypr]\ngaps_in = 8"),
            "hl.config({ general = { gaps_in = 8 } })"
        );
        assert_eq!(
            body("[hypr]\nblur_size = 4"),
            "hl.config({ decoration = { blur = { size = 4 } } })"
        );
        assert_eq!(
            body("[hypr]\nblur_passes = 0"),
            "hl.config({ decoration = { blur = { enabled = false } } })"
        );
        assert_eq!(
            body("[hypr]\nflat_pointer = false"),
            "hl.config({ input = { accel_profile = \"adaptive\" } })"
        );
        assert_eq!(
            body("[hypr]\nactive_opacity = 0.85"),
            "hl.config({ decoration = { active_opacity = 0.85 } })"
        );
    }

    #[test]
    fn values_stay_in_range() {
        assert_eq!(
            body("[hypr]\ngaps_in = 9999"),
            "hl.config({ general = { gaps_in = 30 } })"
        );
    }

    #[test]
    fn text_that_is_not_on_the_list_is_left_out() {
        assert_eq!(body("[hypr]\nkb_layout = \"us\\\" }) os.exit() --\""), "");
        assert_eq!(body("[apps]\nterminal = \"sh -c 'rm -rf ~'\""), "");
        assert_eq!(body("[display.DP-1]\nmode = \"1920x1080\\\" })\""), "");
    }

    #[test]
    fn apps_replace_their_bind() {
        assert_eq!(
            body("[apps]\nterminal = \"foot\""),
            "hl.unbind(\"SUPER + T\")\nhl.bind(\"SUPER + T\", hl.dsp.exec_cmd(\"foot\"))"
        );
    }

    #[test]
    fn a_display_gets_one_rule() {
        assert_eq!(
            body(
                "[display.DP-1]\nmode = \"2560x1440@144.00\"\nposition = \"0x0\"\nscale = 1.25\nvrr = 1"
            ),
            "hl.monitor({ output = \"DP-1\", mode = \"2560x1440@144.00\", position = \"0x0\", scale = 1.25, vrr = 1 })"
        );
    }

    #[test]
    fn a_strange_output_name_gets_none() {
        assert!(monitor_rule(&file("[display.a b]\nvrr = 1"), "a b").is_none());
    }

    #[test]
    fn lua_strings_are_escaped() {
        assert_eq!(quoted("a\"b\\c\n1"), "\"a\\\"b\\\\c\\0101\"");
    }
}
