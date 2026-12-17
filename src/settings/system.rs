// SPDX-License-Identifier: GPL-3.0-or-later
//! System: the CachyOS tools. Switches are only offered for things that are safe to
//! flip and have a program that does it; the rest opens in an app or a terminal.
//! Anything that needs root asks through polkit or sudo, never through us.

use std::fs;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;

use amane::{Column, Padding, Rectangle, Row, Service, Start, Widget};
use goad_config::Value;

use super::{controls, hypr, jobs, say, say_error};
use crate::bounce::{self, pressable};
use crate::ui;
use crate::{label, palette};

const PROFILES: [(&str, &str); 3] = [
    ("power-saver", "saver"),
    ("balanced", "balanced"),
    ("performance", "performance"),
];
const SCHEDULERS: [&str; 3] = ["bpfland", "lavd", "rusty"];
const SCX_CONFIG: &str = "/etc/scx_loader/config.toml";

#[derive(Default)]
struct Machine {
    // None where the tool is not installed
    profiles: Option<(Vec<String>, String)>,
    // the sched-ext scheduler running now, empty for the kernel's own
    scheduler: Option<String>,
    at_boot: String,
    bluetooth: Option<bool>,
    greeter: Option<bool>,
    cards: Vec<usize>,
    about: String,
}

impl Service for Machine {
    fn new() -> Self {
        Self::default()
    }

    fn listen() {}
}

pub fn entered() {
    jobs::run(refresh);
}

fn refresh() {
    let profiles = jobs::installed("powerprofilesctl")
        .then(|| {
            let current = jobs::output("powerprofilesctl", &["get"]).ok()?;
            let listed = jobs::output("powerprofilesctl", &["list"]).ok()?;
            Some((profile_names(&listed), current.trim().to_owned()))
        })
        .flatten();
    let scheduler = jobs::installed("scxctl").then(|| {
        jobs::output("scxctl", &["get"])
            .map(|printed| running(&printed))
            .unwrap_or_default()
    });
    let at_boot = fs::read_to_string(SCX_CONFIG)
        .map(|text| boot_scheduler(&text))
        .unwrap_or_default();
    let bluetooth = has_unit("bluetooth.service")
        .then(|| jobs::output("systemctl", &["is-active", "--quiet", "bluetooth.service"]).is_ok());
    let greeter = has_unit("greetd.service")
        .then(|| jobs::output("systemctl", &["is-enabled", "--quiet", "greetd.service"]).is_ok());
    let cards = (0..CARDS.len())
        .filter(|&index| CARDS[index].needs.iter().all(|tool| jobs::installed(tool)))
        .collect();
    let about = about(scheduler.as_deref());

    let mut machine = Machine::write();
    *machine = Machine {
        profiles,
        scheduler,
        at_boot,
        bluetooth,
        greeter,
        cards,
        about,
    };
}

fn has_unit(name: &str) -> bool {
    jobs::output("systemctl", &["cat", name]).is_ok()
}

// the profiles `powerprofilesctl list` offers: lines like "* balanced:"
fn profile_names(listed: &str) -> Vec<String> {
    listed
        .lines()
        .filter_map(|line| {
            let name = line.trim_start_matches(['*', ' ']).strip_suffix(':')?;
            PROFILES
                .iter()
                .any(|(id, _)| *id == name)
                .then(|| name.to_owned())
        })
        .collect()
}

// which of our schedulers `scxctl get` says is running
fn running(printed: &str) -> String {
    let said = printed.to_lowercase();
    if said.contains("no scx") || said.contains("not running") {
        return String::new();
    }
    SCHEDULERS
        .iter()
        .find(|name| said.contains(**name))
        .map(|name| (*name).to_owned())
        .unwrap_or_default()
}

// the scheduler scx_loader's config starts at boot
fn boot_scheduler(config: &str) -> String {
    config
        .lines()
        .take_while(|line| !line.trim_start().starts_with('['))
        .find_map(|line| {
            let (key, value) = line.split_once('=')?;
            if key.trim() != "default_sched" {
                return None;
            }
            let value = value.split('#').next()?.trim().trim_matches(['"', '\'']);
            Some(value.trim_start_matches("scx_").to_owned())
        })
        .unwrap_or_default()
}

// that config with the boot scheduler set or taken out, and the rest as it was
fn with_boot_scheduler(config: &str, scheduler: Option<&str>) -> String {
    let mut out = String::new();
    if let Some(name) = scheduler {
        out.push_str(&format!("default_sched = \"scx_{name}\"\n"));
    }
    let mut top = true;
    for line in config.lines() {
        if line.trim_start().starts_with('[') {
            top = false;
        }
        let ours = top
            && line
                .split_once('=')
                .is_some_and(|(key, _)| key.trim() == "default_sched");
        if !ours {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn about(scheduler: Option<&str>) -> String {
    let read = |path: &str| fs::read_to_string(path).unwrap_or_default();
    let kernel = read("/proc/sys/kernel/osrelease").trim().to_owned();
    let mut parts = vec![format!("Kernel {kernel}")];
    parts.push(format!(
        "Scheduler {}",
        match scheduler {
            Some("") | None => "default",
            Some(name) => name,
        }
    ));
    if let Ok(bytes @ 1..) = read("/sys/block/zram0/disksize").trim().parse::<u64>() {
        parts.push(format!("zram {:.0} GB", bytes as f64 / 1e9));
    }
    let gpu = fs::read_dir("/sys/class/drm").ok().and_then(|entries| {
        entries.flatten().find_map(|entry| {
            let text = fs::read_to_string(entry.path().join("device/uevent")).ok()?;
            let driver = text.lines().find_map(|line| line.strip_prefix("DRIVER="))?;
            Some(driver.to_owned())
        })
    });
    if let Some(driver) = gpu {
        parts.push(format!("GPU {driver}"));
    }
    parts.join("  ·  ")
}

fn set_profile(id: &'static str) {
    jobs::run(move || {
        if let Err(error) = jobs::output("powerprofilesctl", &["set", id]) {
            say_error(error);
        }
        refresh();
    });
}

fn set_scheduler(name: Option<&'static str>) {
    jobs::run_asking(move || {
        let idle = Machine::read().scheduler.as_deref() == Some("");
        let result = match name {
            None => jobs::output("scxctl", &["stop"]),
            Some(name) if idle => jobs::output("scxctl", &["start", "--sched", name]),
            Some(name) => jobs::output("scxctl", &["switch", "--sched", name]),
        };
        if let Err(error) = result {
            say_error(error);
        }
        refresh();
    });
}

fn set_at_boot(scheduler: Option<String>) {
    jobs::run_asking(move || {
        let current = fs::read_to_string(SCX_CONFIG).unwrap_or_default();
        let text = with_boot_scheduler(&current, scheduler.as_deref());
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let draft = dir.join(format!("goad-scx-config.{}", std::process::id()));
        let result = goad_config::write_atomically(&draft, &text)
            .map_err(|error| format!("Could not prepare the config: {error}"))
            .and_then(|()| {
                let mut command = Command::new("pkexec");
                command
                    .args([
                        "sh",
                        "-c",
                        "install -D -m 644 -- \"$1\" /etc/scx_loader/config.toml && { [ \"$2\" = off ] || systemctl enable scx_loader.service; }",
                        "sh",
                    ])
                    .arg(&draft)
                    .arg(if scheduler.is_some() { "on" } else { "off" });
                jobs::finish(&mut command, "pkexec")
            });
        let _ = fs::remove_file(&draft);
        match result {
            Ok(_) => say("Saved for the next boot."),
            Err(error) => say_error(error),
        }
        refresh();
    });
}

fn systemctl(arguments: &'static [&'static str], done: &'static str) {
    jobs::run_asking(move || {
        match jobs::output("systemctl", arguments) {
            Ok(_) => say(done),
            Err(error) => say_error(error),
        }
        refresh();
    });
}

enum Opens {
    App(&'static str),
    Terminal(&'static str),
    Copy(&'static str),
}

struct Card {
    name: &'static str,
    what: &'static str,
    needs: &'static [&'static str],
    opens: Opens,
}

const CARDS: &[Card] = &[
    Card {
        name: "Kernel Manager",
        what: "opens the CachyOS app",
        needs: &["cachyos-kernel-manager"],
        opens: Opens::App("cachyos-kernel-manager"),
    },
    Card {
        name: "Update system",
        what: "sudo pacman -Syu",
        needs: &["pacman"],
        opens: Opens::Terminal("sudo pacman -Syu"),
    },
    Card {
        name: "Rank mirrors",
        what: "cachyos-rate-mirrors",
        needs: &["cachyos-rate-mirrors"],
        opens: Opens::Terminal("cachyos-rate-mirrors"),
    },
    Card {
        name: "Hardware drivers",
        what: "chwd",
        needs: &["chwd"],
        opens: Opens::Terminal("chwd --list-installed; chwd --list"),
    },
    Card {
        name: "Game launch option",
        what: "game-performance %command%",
        needs: &["game-performance", "wl-copy"],
        opens: Opens::Copy("game-performance %command%"),
    },
];

fn terminal() -> Option<&'static str> {
    let chosen = match prefs_terminal() {
        Some(Value::Text(name)) => hypr::TERMINALS.iter().copied().find(|t| *t == name),
        _ => None,
    };
    chosen
        .into_iter()
        .chain(hypr::TERMINALS.iter().copied())
        .find(|program| jobs::installed(program))
}

fn prefs_terminal() -> Option<Value> {
    goad_config::File::load().get("apps.terminal").cloned()
}

fn launch(mut command: Command, name: &'static str) {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    match command.spawn() {
        Ok(mut child) => {
            thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(error) => say_error(format!("{name} did not start: {error}")),
    }
}

fn open(card: &'static Card) {
    match card.opens {
        Opens::App(program) => {
            crate::center_menu::close();
            jobs::run(move || launch(Command::new(program), program));
        }
        Opens::Terminal(line) => {
            crate::center_menu::close();
            jobs::run(move || {
                let Some(program) = terminal() else {
                    say_error("No terminal was found (kitty, alacritty or foot).");
                    return;
                };
                let script = format!("{line}; printf '\\nPress Enter to close. '; read -r _");
                let mut command = Command::new(program);
                if program != "foot" {
                    command.arg("-e");
                }
                command.args(["sh", "-c", &script]);
                launch(command, program);
            });
        }
        Opens::Copy(text) => jobs::run(move || {
            // wl-copy leaves a process behind to serve the clipboard, so its output
            // is not waited for
            let copied = Command::new("wl-copy")
                .arg(text)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            match copied {
                Ok(status) if status.success() => say("Copied."),
                Ok(status) => say_error(format!("wl-copy failed ({status})")),
                Err(error) => say_error(format!("wl-copy did not start: {error}")),
            }
        }),
    }
}

fn card(width: f32, index: usize) -> Rectangle {
    let card = &CARDS[index];
    let id = ("settings-card", index as u32);
    let body = Rectangle::new()
        .width(width)
        .height(52.0)
        .radius(8.0)
        .fill(if bounce::is_hovered(id) {
            controls::fill_hovered()
        } else {
            controls::fill()
        })
        .padding(Padding {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 12.0,
        })
        .align_child(Start, amane::Center)
        .child(
            Column::new(vec![
                Box::new(label(
                    controls::fitted(card.name, 11.0, width - 22.0),
                    11.0,
                    palette().ink,
                )),
                Box::new(label(
                    controls::fitted(card.what, 9.0, width - 22.0),
                    9.0,
                    palette().muted,
                )),
            ])
            .gap(4.0),
        );
    pressable(body, id, 0.025, move || open(card))
}

pub fn body(width: f32) -> Vec<Box<dyn Widget>> {
    let machine = Machine::read();
    let profiles = machine.profiles.clone();
    let scheduler = machine.scheduler.clone();
    let at_boot = machine.at_boot.clone();
    let (bluetooth, greeter) = (machine.bluetooth, machine.greeter);
    let cards = machine.cards.clone();
    let about = machine.about.clone();
    drop(machine);

    let mut parts: Vec<Box<dyn Widget>> = Vec::new();
    if profiles.is_some() || scheduler.is_some() {
        parts.push(controls::caption("Performance"));
    }
    if let Some((offered, current)) = profiles {
        let choices: Vec<(&'static str, &'static str)> = PROFILES
            .into_iter()
            .filter(|(id, _)| offered.iter().any(|name| name == id))
            .collect();
        let names: Vec<&str> = choices.iter().map(|(_, name)| *name).collect();
        let chosen = choices.iter().position(|(id, _)| *id == current);
        parts.push(controls::row(
            width,
            "Power profile",
            "",
            false,
            controls::seg("settings-profile", &names, chosen, move |index| {
                if let Some(&(id, _)) = choices.get(index) {
                    set_profile(id);
                }
            }),
            None,
        ));
    }
    if let Some(current) = scheduler {
        let mut names = vec!["Default"];
        names.extend(SCHEDULERS);
        let chosen = if current.is_empty() {
            Some(0)
        } else {
            SCHEDULERS.iter().position(|s| *s == current).map(|i| i + 1)
        };
        parts.push(controls::row(
            width,
            "CPU scheduler",
            "sched-ext, through scxctl",
            true,
            controls::seg("settings-scheduler", &names, chosen, |index| {
                set_scheduler(index.checked_sub(1).map(|i| SCHEDULERS[i]));
            }),
            None,
        ));
        let on = !at_boot.is_empty() && at_boot == current;
        let hint = if current.is_empty() && at_boot.is_empty() {
            "Pick a scheduler first".to_owned()
        } else if at_boot.is_empty() {
            "The kernel's own scheduler starts at boot".to_owned()
        } else {
            format!("{at_boot} starts at boot")
        };
        let next = if on || current.is_empty() {
            None
        } else {
            Some(current.clone())
        };
        let can = !current.is_empty() || !at_boot.is_empty();
        parts.push(controls::row(
            width,
            "Use this scheduler at boot",
            &hint,
            true,
            controls::toggle(("settings-scheduler-boot", 0), on, move || {
                if can {
                    set_at_boot(next.clone());
                }
            }),
            None,
        ));
    }
    if bluetooth.is_some() || greeter.is_some() {
        parts.push(controls::caption("Services"));
    }
    if let Some(on) = bluetooth {
        parts.push(controls::row(
            width,
            "Bluetooth",
            "",
            true,
            controls::toggle(("settings-bluetooth", 0), on, move || {
                if on {
                    systemctl(
                        &["disable", "--now", "bluetooth.service"],
                        "Bluetooth is off.",
                    );
                } else {
                    systemctl(
                        &["enable", "--now", "bluetooth.service"],
                        "Bluetooth is on.",
                    );
                }
            }),
            None,
        ));
    }
    if let Some(on) = greeter {
        parts.push(controls::row(
            width,
            "Login screen (greeter)",
            "Takes effect at the next boot",
            true,
            controls::toggle(("settings-greeter", 0), on, move || {
                // never --now: stopping greetd would end this session
                if on {
                    systemctl(
                        &["disable", "greetd.service"],
                        "No login screen from the next boot.",
                    );
                } else {
                    systemctl(
                        &["enable", "greetd.service"],
                        "Login screen from the next boot.",
                    );
                }
            }),
            None,
        ));
    }

    if !cards.is_empty() {
        parts.push(controls::caption("Opens a window or terminal"));
        let card_width = (width - 16.0) / 3.0;
        let mut rows: Vec<Box<dyn Widget>> = Vec::new();
        for group in cards.chunks(3) {
            let row: Vec<Box<dyn Widget>> = group
                .iter()
                .map(|&index| Box::new(card(card_width, index)) as Box<dyn Widget>)
                .collect();
            rows.push(Box::new(Row::new(row).gap(8.0)));
        }
        parts.push(Box::new(Column::new(rows).gap(8.0)));
    }
    if !about.is_empty() {
        parts.push(Box::new(Rectangle::new().width(1.0).height(10.0)));
        parts.push(Box::new(
            Rectangle::new()
                .width(width)
                .height(30.0)
                .radius(ui::ROUND)
                .fill(controls::well())
                .padding(Padding {
                    top: 0.0,
                    right: 10.0,
                    bottom: 0.0,
                    left: 12.0,
                })
                .align_child(Start, amane::Center)
                .child(label(
                    controls::fitted(&about, 10.0, width - 22.0),
                    10.0,
                    palette().muted,
                )),
        ));
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_profiles_are_listed() {
        let listed = "  performance:\n    CpuDriver:\tamd_pstate\n\n* balanced:\n    CpuDriver:\tamd_pstate\n\n  power-saver:\n";
        assert_eq!(
            profile_names(listed),
            ["performance", "balanced", "power-saver"]
        );
    }

    #[test]
    fn the_running_scheduler_is_recognised() {
        assert_eq!(running("running Lavd in Auto mode"), "lavd");
        assert_eq!(running("no scx scheduler running"), "");
    }

    #[test]
    fn the_boot_scheduler_is_set_without_losing_the_rest() {
        let config = "default_sched = \"scx_rusty\"\ndefault_mode = \"Auto\"\n\n[scheds.scx_lavd]\nauto_mode = []\n";
        let changed = with_boot_scheduler(config, Some("lavd"));
        assert_eq!(boot_scheduler(&changed), "lavd");
        assert!(changed.contains("default_mode = \"Auto\"\n"));
        assert!(changed.contains("[scheds.scx_lavd]\n"));
        assert_eq!(boot_scheduler(&with_boot_scheduler(config, None)), "");
    }
}
