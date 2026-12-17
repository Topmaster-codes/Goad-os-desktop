// SPDX-License-Identifier: GPL-3.0-or-later
//! Displays: resolution, refresh rate, scale, VRR and position of each monitor. A
//! change is tried with `hyprctl eval` first and only saved once it is confirmed; if
//! nobody confirms it within a few seconds the saved config is loaded again, so a
//! mode the screen cannot show fixes itself.

use std::collections::HashMap;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use amane::{Center, Color, Column, End, Padding, Rectangle, Row, Service, Stack, Start, Widget};
use goad_config::{File, Value};

use super::{controls, hypr, jobs, open_picker, say, say_error};
use crate::bounce::{self, pressable};
use crate::ui;
use crate::{label, palette};

const PATIENCE: Duration = Duration::from_secs(15);
// the separate process that reverts if the bar itself is gone by then
const WATCHDOG_SECONDS: u64 = 20;

#[derive(Clone, PartialEq, Debug)]
struct Monitor {
    name: String,
    width: u32,
    height: u32,
    rate: f64,
    x: i32,
    y: i32,
    scale: f64,
    vrr: bool,
    // turned a quarter turn, so it is as wide as it is tall
    sideways: bool,
    modes: Vec<(u32, u32, f64)>,
}

impl Monitor {
    fn size_on_the_desk(&self) -> (i32, i32) {
        let (width, height) = if self.sideways {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        };
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        (
            (f64::from(width) / scale).round() as i32,
            (f64::from(height) / scale).round() as i32,
        )
    }
}

struct Trial {
    token: PathBuf,
    deadline: Instant,
    drafts: HashMap<String, Monitor>,
}

#[derive(Default)]
struct Screens {
    monitors: Vec<Monitor>,
    selected: String,
    main: String,
    // monitors as they would be, where that differs from how they are
    drafts: HashMap<String, Monitor>,
    trial: Option<Trial>,
}

impl Service for Screens {
    fn new() -> Self {
        Self::default()
    }

    fn listen() {}
}

pub fn entered() {
    jobs::run(read_monitors);
}

const FIELDS: &str = ".[] | [.name, .width, .height, .refreshRate, .x, .y, .scale, \
    (.vrr | tostring), .transform, (.availableModes // [] | join(\",\"))] | @tsv";

fn parse(table: &str) -> Vec<Monitor> {
    table
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            let [
                name,
                width,
                height,
                rate,
                x,
                y,
                scale,
                vrr,
                transform,
                modes,
            ] = fields[..]
            else {
                return None;
            };
            if !hypr::valid_output(name) {
                return None;
            }
            let mut modes: Vec<(u32, u32, f64)> = modes
                .split(',')
                .filter_map(|mode| {
                    let (size, rate) = mode.trim_end_matches("Hz").split_once('@')?;
                    let (width, height) = size.split_once('x')?;
                    Some((
                        width.parse().ok()?,
                        height.parse().ok()?,
                        rate.parse().ok()?,
                    ))
                })
                .collect();
            modes.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)).then(b.2.total_cmp(&a.2)));
            modes.dedup();
            Some(Monitor {
                name: name.to_owned(),
                width: width.parse().ok()?,
                height: height.parse().ok()?,
                rate: rate.parse().ok()?,
                x: x.parse().ok()?,
                y: y.parse().ok()?,
                scale: scale.parse().ok()?,
                vrr: vrr == "true",
                sideways: transform.parse::<u32>().is_ok_and(|t| t % 2 == 1),
                modes,
            })
        })
        .collect()
}

fn read_monitors() {
    let listed =
        jobs::output("hyprctl", &["-j", "monitors"]).and_then(|json| hypr::jq(&json, FIELDS));
    let monitors = match listed {
        Ok(table) => parse(&table),
        Err(error) => {
            say_error(error);
            return;
        }
    };
    let main = main_state()
        .and_then(|path| fs::read_to_string(path).ok())
        .map(|text| text.trim().to_owned())
        .unwrap_or_default();
    let mut screens = Screens::write();
    if !monitors.iter().any(|m| m.name == screens.selected) {
        screens.selected = monitors.first().map(|m| m.name.clone()).unwrap_or_default();
    }
    screens
        .drafts
        .retain(|name, _| monitors.iter().any(|m| m.name == *name));
    screens.monitors = monitors;
    screens.main = main;
}

fn main_state() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/state")))?;
    Some(base.join("amane/main-monitor"))
}

// the settings.toml keys that describe this monitor
fn describe(file: &mut File, monitor: &Monitor) {
    let key = |field: &str| format!("display.{}.{field}", monitor.name);
    file.set(
        &key("mode"),
        Value::Text(format!(
            "{}x{}@{:.2}",
            monitor.width, monitor.height, monitor.rate
        )),
    );
    file.set(
        &key("position"),
        Value::Text(format!("{}x{}", monitor.x, monitor.y)),
    );
    file.set(&key("scale"), Value::Float(monitor.scale));
    file.set(&key("vrr"), Value::Int(i64::from(monitor.vrr)));
}

fn edit_draft(name: &str, change: impl FnOnce(&mut Monitor)) {
    let mut screens = Screens::write();
    if screens.trial.is_some() {
        return;
    }
    let Some(actual) = screens.monitors.iter().find(|m| m.name == name).cloned() else {
        return;
    };
    let mut draft = screens
        .drafts
        .get(name)
        .cloned()
        .unwrap_or_else(|| actual.clone());
    change(&mut draft);
    if draft == actual {
        screens.drafts.remove(name);
    } else {
        screens.drafts.insert(name.to_owned(), draft);
    }
}

fn new_token() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    dir.join(format!("goad-display-trial.{}.{stamp}", std::process::id()))
}

fn start_watchdog(token: &Path) -> Result<(), String> {
    let script = format!(
        "sleep {WATCHDOG_SECONDS}; if [ -e \"$1\" ]; then rm -f -- \"$1\"; hyprctl reload; fi"
    );
    let mut child = Command::new("sh")
        .args(["-c", &script, "sh"])
        .arg(token)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|error| format!("Could not start the safety timer: {error}"))?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn apply() {
    let drafts = {
        let screens = Screens::read();
        if screens.trial.is_some() || screens.drafts.is_empty() {
            return;
        }
        screens.drafts.clone()
    };
    let token = new_token();
    Screens::write().trial = Some(Trial {
        token: token.clone(),
        deadline: Instant::now() + PATIENCE,
        drafts: drafts.clone(),
    });
    jobs::run(move || {
        let started = fs::write(&token, "")
            .map_err(|error| format!("Could not start the safety timer: {error}"))
            .and_then(|()| start_watchdog(&token))
            .and_then(|()| {
                let mut file = File::default();
                for monitor in drafts.values() {
                    describe(&mut file, monitor);
                }
                for name in drafts.keys() {
                    if let Some(rule) = hypr::monitor_rule(&file, name) {
                        hypr::eval(&rule)?;
                    }
                }
                Ok(())
            });
        if let Err(error) = started {
            end_trial(&token, &error, true);
            return;
        }
        countdown(&token);
    });
}

fn is_current(token: &Path) -> bool {
    Screens::read()
        .trial
        .as_ref()
        .is_some_and(|trial| trial.token == token)
}

fn countdown(token: &Path) {
    loop {
        let left = {
            let screens = Screens::read();
            match &screens.trial {
                Some(trial) if trial.token == token => {
                    trial.deadline.saturating_duration_since(Instant::now())
                }
                _ => return,
            }
        };
        if left.is_zero() {
            end_trial(token, "Not confirmed, so the old settings are back.", false);
            return;
        }
        thread::sleep(left.min(Duration::from_millis(250)));
        // the seconds on the button change
        drop(Screens::write());
    }
}

// Goes back to the saved config. Only the first caller for a trial does anything.
fn end_trial(token: &Path, message: &str, error: bool) {
    {
        let mut screens = Screens::write();
        if !screens.trial.as_ref().is_some_and(|t| t.token == token) {
            return;
        }
        screens.trial = None;
        screens.drafts.clear();
    }
    let _ = fs::remove_file(token);
    let reloaded = hypr::reload();
    match reloaded {
        Err(problem) => say_error(problem),
        Ok(()) if error => say_error(message),
        Ok(()) => say(message),
    }
    thread::sleep(Duration::from_millis(400));
    read_monitors();
}

fn revert() {
    let Some(token) = Screens::read().trial.as_ref().map(|t| t.token.clone()) else {
        return;
    };
    jobs::run(move || end_trial(&token, "Reverted.", false));
}

fn keep() {
    let Some((token, drafts)) = Screens::read()
        .trial
        .as_ref()
        .map(|t| (t.token.clone(), t.drafts.clone()))
    else {
        return;
    };
    jobs::run(move || {
        if !is_current(&token) {
            return;
        }
        // the watchdog must not fire while this saves
        let _ = fs::remove_file(&token);
        let result = hypr::commit(|file| {
            for monitor in drafts.values() {
                describe(file, monitor);
            }
        });
        {
            let mut screens = Screens::write();
            screens.trial = None;
            screens.drafts.clear();
        }
        match result {
            Ok(()) => say("Saved."),
            Err(error) => {
                let _ = hypr::reload();
                say_error(error);
            }
        }
        thread::sleep(Duration::from_millis(400));
        read_monitors();
    });
}

pub fn reset() {
    if Screens::read().trial.is_some() {
        return;
    }
    Screens::write().drafts.clear();
    jobs::run(|| {
        let result = hypr::commit(|file| {
            let keys: Vec<String> = file
                .under("display.")
                .map(|(key, _)| key.to_owned())
                .collect();
            for key in keys {
                file.reset(&key);
            }
        });
        match result {
            Ok(()) => say("Displays are back to your own config."),
            Err(error) => say_error(error),
        }
        thread::sleep(Duration::from_millis(400));
        read_monitors();
    });
}

fn make_main(name: String) {
    jobs::run(move || {
        let result = jobs::script("monitor-manager-menu").and_then(|script| {
            let mut command = Command::new(script);
            command.args(["--set", &name]);
            jobs::finish(&mut command, "monitor-manager-menu")
        });
        match result {
            Ok(_) => say(format!("{name} is the main monitor.")),
            Err(error) => say_error(error),
        }
        read_monitors();
    });
}

fn arrangement(width: f32, monitors: &[Monitor], selected: &str, main: &str) -> Box<dyn Widget> {
    const HEIGHT: f32 = 108.0;
    let left = monitors.iter().map(|m| m.x).min().unwrap_or(0);
    let top = monitors.iter().map(|m| m.y).min().unwrap_or(0);
    let right = monitors
        .iter()
        .map(|m| m.x + m.size_on_the_desk().0)
        .max()
        .unwrap_or(1);
    let bottom = monitors
        .iter()
        .map(|m| m.y + m.size_on_the_desk().1)
        .max()
        .unwrap_or(1);
    let (span_x, span_y) = ((right - left).max(1) as f32, (bottom - top).max(1) as f32);
    let scale = ((width - 40.0) / span_x).min((HEIGHT - 20.0) / span_y);
    let offset = (
        (width - span_x * scale) / 2.0,
        (HEIGHT - span_y * scale) / 2.0,
    );

    let mut layers: Vec<Box<dyn Widget>> = Vec::new();
    for (index, monitor) in monitors.iter().enumerate() {
        let (w, h) = monitor.size_on_the_desk();
        let (w, h) = (
            (w as f32 * scale - 4.0).max(20.0),
            (h as f32 * scale - 4.0).max(16.0),
        );
        let id = ("settings-monitor", index as u32);
        let is_on = monitor.name == selected;
        let mut lines: Vec<Box<dyn Widget>> = vec![Box::new(label(
            controls::fitted(&monitor.name, 10.0, w - 6.0),
            10.0,
            if is_on { Color::WHITE } else { palette().ink },
        ))];
        if monitor.name == main && h > 34.0 {
            lines.push(Box::new(label(
                "main",
                9.0,
                if is_on { Color::WHITE } else { palette().muted },
            )));
        }
        let name = monitor.name.clone();
        let body = Rectangle::new()
            .width(w)
            .height(h)
            .radius(ui::ROUND)
            .fill(if is_on {
                controls::on()
            } else if bounce::is_hovered(id) {
                controls::fill_hovered()
            } else {
                controls::fill()
            })
            .border(1.0, controls::line())
            .align_child(Center, Center)
            .child(Column::new(lines).gap(2.0).align(Center));
        let body = pressable(body, id, 0.03, move || {
            bounce::unhover();
            Screens::write().selected = name.clone();
        });
        layers.push(Box::new(
            Rectangle::new()
                .width(width)
                .height(HEIGHT)
                .padding(Padding {
                    top: offset.1 + (monitor.y - top) as f32 * scale + 2.0,
                    right: 0.0,
                    bottom: 0.0,
                    left: offset.0 + (monitor.x - left) as f32 * scale + 2.0,
                })
                .align_child(Start, Start)
                .child(body),
        ));
    }
    Box::new(
        Rectangle::new()
            .width(width)
            .height(HEIGHT)
            .radius(8.0)
            .fill(controls::well())
            .child(Stack::new(layers)),
    )
}

// where `monitor` goes to stand on one side of `other`
fn beside(monitor: &Monitor, other: &Monitor, side: usize) -> (i32, i32) {
    let (w, h) = monitor.size_on_the_desk();
    let (other_w, other_h) = other.size_on_the_desk();
    match side {
        0 => (other.x - w, other.y),
        1 => (other.x + other_w, other.y),
        2 => (other.x, other.y - h),
        _ => (other.x, other.y + other_h),
    }
}

fn position_control(shown: &Monitor, monitors: &[Monitor]) -> (f32, Rectangle) {
    let mut names = Vec::new();
    let mut places = Vec::new();
    for other in monitors.iter().filter(|m| m.name != shown.name) {
        for (side, word) in ["Left of", "Right of", "Above", "Below"]
            .into_iter()
            .enumerate()
        {
            names.push(format!("{word} {}", other.name));
            places.push(beside(shown, other, side));
        }
    }
    let chosen = places.iter().position(|place| *place == (shown.x, shown.y));
    let text = match chosen {
        Some(index) => names[index].clone(),
        None => format!("{}, {}", shown.x, shown.y),
    };
    let name = shown.name.clone();
    controls::select(("settings-position", 0), 210.0, &text, move || {
        let places = places.clone();
        let name = name.clone();
        open_picker("Position", names.clone(), chosen, move |picked| {
            if let Some(&(x, y)) = places.get(picked) {
                edit_draft(&name, |draft| {
                    draft.x = x;
                    draft.y = y;
                });
            }
        });
    })
}

pub fn body(width: f32) -> Vec<Box<dyn Widget>> {
    let (monitors, selected, main, drafts, left) = {
        let screens = Screens::read();
        let left = screens.trial.as_ref().map(|trial| {
            trial
                .deadline
                .saturating_duration_since(Instant::now())
                .as_secs_f32()
                .ceil() as u32
        });
        let drafts = match &screens.trial {
            Some(trial) => trial.drafts.clone(),
            None => screens.drafts.clone(),
        };
        (
            screens.monitors.clone(),
            screens.selected.clone(),
            screens.main.clone(),
            drafts,
            left,
        )
    };
    // as they would be if the drafts were applied
    let planned: Vec<Monitor> = monitors
        .iter()
        .map(|m| drafts.get(&m.name).unwrap_or(m).clone())
        .collect();
    let Some(shown) = planned.iter().find(|m| m.name == selected).cloned() else {
        return vec![Box::new(
            Rectangle::new()
                .width(width)
                .height(40.0)
                .align_child(Start, Center)
                .child(label(
                    "Hyprland has not reported any monitors.",
                    11.0,
                    palette().muted,
                )),
        )];
    };

    let mut parts: Vec<Box<dyn Widget>> = vec![
        controls::caption("Arrangement"),
        arrangement(width, &planned, &selected, &main),
        controls::caption(&shown.name),
    ];

    let mut sizes: Vec<(u32, u32)> = shown.modes.iter().map(|m| (m.0, m.1)).collect();
    sizes.dedup();
    let chosen = sizes.iter().position(|s| *s == (shown.width, shown.height));
    let name = shown.name.clone();
    let modes = shown.modes.clone();
    parts.push(controls::row(
        width,
        "Resolution",
        "",
        false,
        controls::select(
            ("settings-resolution", 0),
            210.0,
            &format!("{} × {}", shown.width, shown.height),
            move || {
                let (sizes, modes, name) = (sizes.clone(), modes.clone(), name.clone());
                open_picker(
                    "Resolution",
                    sizes.iter().map(|(w, h)| format!("{w} × {h}")).collect(),
                    chosen,
                    move |picked| {
                        let Some(&(w, h)) = sizes.get(picked) else {
                            return;
                        };
                        // the fastest rate that size has
                        let rate = modes
                            .iter()
                            .filter(|m| (m.0, m.1) == (w, h))
                            .map(|m| m.2)
                            .fold(0.0, f64::max);
                        edit_draft(&name, |draft| {
                            draft.width = w;
                            draft.height = h;
                            draft.rate = rate;
                        });
                    },
                );
            },
        ),
        None,
    ));

    let rates: Vec<f64> = shown
        .modes
        .iter()
        .filter(|m| (m.0, m.1) == (shown.width, shown.height))
        .map(|m| m.2)
        .collect();
    let chosen = rates.iter().position(|r| (r - shown.rate).abs() < 0.05);
    let name = shown.name.clone();
    parts.push(controls::row(
        width,
        "Refresh rate",
        "",
        false,
        controls::select(
            ("settings-rate", 0),
            210.0,
            &format!("{:.2} Hz", shown.rate),
            move || {
                let (rates, name) = (rates.clone(), name.clone());
                open_picker(
                    "Refresh rate",
                    rates.iter().map(|rate| format!("{rate:.2} Hz")).collect(),
                    chosen,
                    move |picked| {
                        if let Some(&rate) = rates.get(picked) {
                            edit_draft(&name, |draft| draft.rate = rate);
                        }
                    },
                );
            },
        ),
        None,
    ));

    let scales = [1.0, 1.25, 1.5];
    let mut names: Vec<String> = vec!["1×".into(), "1.25×".into(), "1.5×".into()];
    let mut values = scales.to_vec();
    if !scales.iter().any(|s| (s - shown.scale).abs() < 0.01) {
        names.push(format!("{}×", shown.scale));
        values.push(shown.scale);
    }
    let labels: Vec<&str> = names.iter().map(String::as_str).collect();
    let chosen = values.iter().position(|s| (s - shown.scale).abs() < 0.01);
    let name = shown.name.clone();
    parts.push(controls::row(
        width,
        "Scale",
        "",
        false,
        controls::seg("settings-scale", &labels, chosen, move |index| {
            if let Some(&scale) = values.get(index) {
                edit_draft(&name, |draft| draft.scale = scale);
            }
        }),
        None,
    ));

    let is_main = shown.name == main;
    let name = shown.name.clone();
    let main_control = if is_main {
        let width = ui::text_width("This one", 11.0);
        (
            width,
            Rectangle::new()
                .width(width)
                .height(20.0)
                .align_child(End, Center)
                .child(label("This one", 11.0, palette().muted)),
        )
    } else {
        controls::button(
            ("settings-make-main", 0),
            "Make main",
            11.0,
            false,
            move || {
                make_main(name.clone());
            },
        )
    };
    parts.push(controls::row(
        width,
        "Main monitor",
        "",
        false,
        main_control,
        None,
    ));

    let name = shown.name.clone();
    let vrr = shown.vrr;
    parts.push(controls::row(
        width,
        "Variable refresh rate",
        "",
        false,
        controls::toggle(("settings-vrr", 0), vrr, move || {
            edit_draft(&name, |draft| draft.vrr = !vrr);
        }),
        None,
    ));

    if planned.len() > 1 {
        parts.push(controls::row(
            width,
            "Position",
            "",
            false,
            position_control(&shown, &planned),
            None,
        ));
    }

    parts.push(Box::new(Rectangle::new().width(1.0).height(8.0)));
    let buttons: Vec<Box<dyn Widget>>;
    let words;
    let buttons_width;
    match left {
        Some(seconds) => {
            words = format!("Keep these display settings? Reverting in {seconds} s");
            let (a, revert_button) =
                controls::button(("settings-revert", 0), "Revert", 11.0, false, revert);
            let (b, keep_button) = controls::button(("settings-keep", 0), "Keep", 11.0, true, keep);
            buttons_width = a + b + 8.0;
            buttons = vec![Box::new(revert_button), Box::new(keep_button)];
        }
        None if drafts.is_empty() => {
            words = "Nothing to apply.".to_owned();
            buttons_width = 0.0;
            buttons = Vec::new();
        }
        None => {
            words = "You get 15 seconds to keep it.".to_owned();
            let (a, apply_button) =
                controls::button(("settings-apply", 0), "Apply", 11.0, true, apply);
            buttons_width = a;
            buttons = vec![Box::new(apply_button)];
        }
    }
    let room = width - 24.0 - buttons_width;
    parts.push(Box::new(
        Rectangle::new()
            .width(width)
            .height(40.0)
            .radius(8.0)
            .fill(controls::fill())
            .padding(Padding {
                top: 0.0,
                right: 10.0,
                bottom: 0.0,
                left: 14.0,
            })
            .align_child(Start, Center)
            .child(
                Row::new(vec![
                    Box::new(
                        Rectangle::new()
                            .width(room)
                            .height(40.0)
                            .align_child(Start, Center)
                            .child(label(
                                controls::fitted(&words, 11.0, room),
                                11.0,
                                palette().ink,
                            )),
                    ),
                    Box::new(
                        Rectangle::new()
                            .width(buttons_width)
                            .height(40.0)
                            .align_child(End, Center)
                            .child(Row::new(buttons).gap(8.0).align(Center)),
                    ),
                ])
                .align(Center),
            ),
    ));
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = "DP-1\t2560\t1440\t143.998\t0\t0\t1\tfalse\t0\t2560x1440@144.00Hz,2560x1440@60.00Hz,1920x1080@60.00Hz\n";

    #[test]
    fn hyprland_monitors_are_read() {
        let monitors = parse(LINE);
        assert_eq!(monitors.len(), 1);
        assert_eq!(monitors[0].name, "DP-1");
        assert_eq!(monitors[0].modes.len(), 3);
        assert_eq!(monitors[0].modes[0], (2560, 1440, 144.0));
    }

    #[test]
    fn a_kept_monitor_becomes_a_rule() {
        let mut file = File::default();
        describe(&mut file, &parse(LINE)[0]);
        assert_eq!(
            hypr::monitor_rule(&file, "DP-1").unwrap(),
            "hl.monitor({ output = \"DP-1\", mode = \"2560x1440@144.00\", position = \"0x0\", scale = 1, vrr = 0 })"
        );
    }

    #[test]
    fn monitors_stand_beside_each_other_by_their_scaled_size() {
        let mut a = parse(LINE)[0].clone();
        let mut b = a.clone();
        b.scale = 2.0;
        assert_eq!(beside(&a, &b, 1), (1280, 0));
        a.sideways = true;
        assert_eq!(beside(&a, &b, 0), (-1440, 0));
    }
}
