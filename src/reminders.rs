// SPDX-License-Identifier: GPL-3.0-or-later
//! Reminders. Each is saved with the moment it goes off and shown as a desktop
//! notification (through notify-send, so Mako and the notification list pick it
//! up) when that moment comes.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::Duration;

use amane::Service;

use crate::dates;

const CHECK_EVERY: Duration = Duration::from_secs(5);
const MAX_TEXT: usize = 200;

#[derive(Clone, PartialEq)]
struct Reminder {
    // local time as "YYYY-MM-DD HH:MM", see dates
    when: String,
    text: String,
}

pub struct Reminders {
    items: Vec<Reminder>,
    // the local time at the last check, in the same form
    now: String,
}

impl Service for Reminders {
    fn new() -> Self {
        Self {
            items: load(),
            now: local_now(),
        }
    }

    // Fires what is due and keeps the clock current. The date command and the
    // notifications run before any lock is taken: the bar reads this service, and
    // waiting on it there would stutter the animations.
    fn listen() {
        loop {
            thread::sleep(CHECK_EVERY);

            let now = local_now();
            if now.is_empty() {
                continue;
            }
            let (due, clock_moved) = {
                let reminders = Self::read();
                let due: Vec<Reminder> = reminders
                    .items
                    .iter()
                    .filter(|item| item.when <= now)
                    .cloned()
                    .collect();
                (due, reminders.now != now)
            };
            if due.is_empty() && !clock_moved {
                continue;
            }

            for reminder in &due {
                fire(reminder);
            }

            let mut reminders = Self::write();
            reminders.now = now;
            if !due.is_empty() {
                reminders.items.retain(|item| !due.contains(item));
                save(&reminders.items);
            }
        }
    }
}

impl Reminders {
    // the local time as of the last check, "YYYY-MM-DD HH:MM", or nothing if the
    // clock could not be read
    pub fn now(&self) -> &str {
        &self.now
    }

    // `when` comes from dates::plan
    pub fn add(when: &str, text: &str) {
        let mut reminders = Self::write();
        reminders.items.push(Reminder {
            when: when.to_owned(),
            text: clean(text),
        });
        reminders.items.sort_by(|a, b| a.when.cmp(&b.when));
        save(&reminders.items);
    }

    // which days of a month have a reminder, indexed by the day of the month
    pub fn marked_days(&self, year: i32, month: u32) -> [bool; 32] {
        let prefix = format!("{year:04}-{month:02}-");
        let mut marked = [false; 32];
        for item in &self.items {
            let day = item
                .when
                .strip_prefix(prefix.as_str())
                .and_then(|rest| rest.get(..2))
                .and_then(|day| day.parse::<usize>().ok());
            if let Some(day) = day.filter(|day| (1..=31).contains(day)) {
                marked[day] = true;
            }
        }
        marked
    }
}

// One line of plain text: the saved file and the notification both rely on it.
pub fn clean(text: &str) -> String {
    text.chars()
        .map(|letter| if letter.is_control() { ' ' } else { letter })
        .collect::<String>()
        .trim()
        .chars()
        .take(MAX_TEXT)
        .collect()
}

fn local_now() -> String {
    Command::new("date")
        .arg("+%Y-%m-%d %H:%M")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|now| dates::parse_stamp(now).is_some())
        .unwrap_or_default()
}

fn fire(reminder: &Reminder) {
    let body = format!("Set for {}", dates::describe(&reminder.when));
    // no timeout, so a reminder waits until it is dismissed; "--" keeps text that
    // starts with a dash from being read as an option
    let sent = Command::new("notify-send")
        .args([
            "--app-name=Reminder",
            "--urgency=normal",
            "--expire-time=0",
            "--",
        ])
        .arg(&reminder.text)
        .arg(&body)
        .status()
        .is_ok_and(|status| status.success());
    if !sent {
        eprintln!(
            "amane-shell: reminder due at {}: {}",
            reminder.when, reminder.text
        );
    }
}

// one reminder to a line, the moment and the text apart by a tab
fn state_file() -> Option<PathBuf> {
    let state_home = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state"))
        })?;
    Some(state_home.join("amane/reminders"))
}

fn load() -> Vec<Reminder> {
    let Some(contents) = state_file().and_then(|path| fs::read_to_string(path).ok()) else {
        return Vec::new();
    };
    let mut items: Vec<Reminder> = contents
        .lines()
        .filter_map(|line| {
            let (when, text) = line.split_once('\t')?;
            dates::parse_stamp(when)?;
            Some(Reminder {
                when: when.to_owned(),
                text: clean(text),
            })
        })
        .collect();
    items.sort_by(|a, b| a.when.cmp(&b.when));
    items
}

// written beside the file and moved over it, so a crash never leaves half a list
fn save(items: &[Reminder]) {
    let Some(path) = state_file() else {
        return;
    };
    if let Err(error) = path.parent().map_or(Ok(()), fs::create_dir_all) {
        eprintln!("amane-shell: cannot create the state folder: {error}");
        return;
    }
    let contents: String = items
        .iter()
        .map(|item| format!("{}\t{}\n", item.when, item.text))
        .collect();
    let temporary = path.with_extension("tmp");
    if let Err(error) = fs::write(&temporary, contents).and_then(|()| fs::rename(&temporary, &path))
    {
        eprintln!("amane-shell: cannot save reminders: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_cut_down_to_one_line() {
        assert_eq!(clean("  call\tMom\nat noon \r"), "call Mom at noon");
        assert_eq!(clean(""), "");
        assert_eq!(clean(&"é".repeat(300)).chars().count(), MAX_TEXT);
    }

    #[test]
    fn days_with_reminders_are_marked() {
        let reminders = Reminders {
            items: vec![
                Reminder {
                    when: String::from("2026-12-05 09:00"),
                    text: String::from("a"),
                },
                Reminder {
                    when: String::from("2026-12-25 14:30"),
                    text: String::from("b"),
                },
                Reminder {
                    when: String::from("2027-01-05 08:00"),
                    text: String::from("c"),
                },
            ],
            now: String::new(),
        };
        let december = reminders.marked_days(2026, 12);
        assert!(december[5] && december[25]);
        assert_eq!(december.iter().filter(|marked| **marked).count(), 2);
        let january = reminders.marked_days(2027, 1);
        assert!(january[5]);
        assert_eq!(january.iter().filter(|marked| **marked).count(), 1);
        assert!(reminders.marked_days(2026, 11).iter().all(|marked| !marked));
    }
}
