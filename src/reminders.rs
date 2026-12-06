// SPDX-License-Identifier: GPL-3.0-or-later
//! Reminders. Each is saved with the moment it goes off and shown as a desktop
//! notification (through notify-send, so Mako and the notification list pick it
//! up) when that moment comes.

use std::fs;
use std::path::{Path, PathBuf};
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
    // the Google Calendar event this reminder is tied to, once it has been synced
    google_id: Option<String>,
}

// What a Google Calendar sync found to change, as the google-calendar-sync script
// reports it: one change to a line, the fields apart by tabs.
#[derive(Debug, PartialEq)]
pub enum Change {
    // a reminder made here now has an event in Google Calendar
    Link {
        when: String,
        text: String,
        id: String,
    },
    // an event in Google Calendar: added here, or updated if it is already known
    Put {
        id: String,
        when: String,
        text: String,
    },
    // an event that is gone from Google Calendar
    Drop {
        id: String,
    },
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
            google_id: None,
        });
        reminders.items.sort_by(|a, b| a.when.cmp(&b.when));
        save(&reminders.items);
    }

    // Takes in what a sync reported. The shell is the only writer of the reminders
    // file, so a reminder typed in while the sync waited on Google is never lost.
    pub fn apply(changes: &[Change]) {
        if changes.is_empty() {
            return;
        }
        let mut reminders = Self::write();
        apply_changes(&mut reminders.items, changes);
        save(&reminders.items);
    }

    // how many reminders each day of a month has, indexed by the day of the month
    pub fn day_counts(&self, year: i32, month: u32) -> [usize; 32] {
        let prefix = format!("{year:04}-{month:02}-");
        let mut counts = [0; 32];
        for item in &self.items {
            let day = item
                .when
                .strip_prefix(prefix.as_str())
                .and_then(|rest| rest.get(..2))
                .and_then(|day| day.parse::<usize>().ok());
            if let Some(day) = day.filter(|day| (1..=31).contains(day)) {
                counts[day] += 1;
            }
        }
        counts
    }

    // the moment and the text of every reminder on a day, earliest first
    pub fn on_day(&self, (year, month, day): dates::Date) -> Vec<(String, String)> {
        let date = format!("{year:04}-{month:02}-{day:02}");
        self.items
            .iter()
            .filter(|item| dates::date_part(&item.when) == date)
            .map(|item| (item.when.clone(), item.text.clone()))
            .collect()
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

// the lines a sync printed, without the ones that make no sense
pub fn parse_changes(output: &str) -> Vec<Change> {
    output.lines().filter_map(parse_change).collect()
}

fn parse_change(line: &str) -> Option<Change> {
    let fields: Vec<&str> = line.split('\t').collect();
    match fields.as_slice() {
        ["link", when, text, id] if valid_when(when) && valid_id(id) => Some(Change::Link {
            when: String::from(*when),
            text: clean(text),
            id: String::from(*id),
        }),
        ["put", id, when, text] if valid_when(when) && valid_id(id) => Some(Change::Put {
            id: String::from(*id),
            when: String::from(*when),
            text: clean(text),
        }),
        ["drop", id] if valid_id(id) => Some(Change::Drop {
            id: String::from(*id),
        }),
        _ => None,
    }
}

fn valid_when(when: &str) -> bool {
    dates::parse_stamp(when).is_some()
}

// Google's event ids are plain letters and digits; the file and the lines above
// keep fields apart by tabs, so nothing else is let through.
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 1024
        && id
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || letter == '_' || letter == '-')
}

fn apply_changes(items: &mut Vec<Reminder>, changes: &[Change]) {
    for change in changes {
        match change {
            Change::Link { when, text, id } => {
                let twin = items.iter_mut().find(|item| {
                    item.google_id.is_none() && item.when == *when && item.text == *text
                });
                if let Some(item) = twin {
                    item.google_id = Some(id.clone());
                }
            }
            Change::Put { id, when, text } => {
                let known = items
                    .iter_mut()
                    .find(|item| item.google_id.as_deref() == Some(id.as_str()));
                if let Some(item) = known {
                    item.when.clone_from(when);
                    item.text.clone_from(text);
                } else {
                    items.push(Reminder {
                        when: when.clone(),
                        text: text.clone(),
                        google_id: Some(id.clone()),
                    });
                }
            }
            Change::Drop { id } => {
                items.retain(|item| item.google_id.as_deref() != Some(id.as_str()));
            }
        }
    }
    items.sort_by(|a, b| a.when.cmp(&b.when));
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

// one reminder to a line, the moment and the text apart by a tab, and after them
// the id of its Google Calendar event once it has one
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
            let mut fields = line.splitn(3, '\t');
            let when = fields.next()?;
            let text = fields.next()?;
            dates::parse_stamp(when)?;
            Some(Reminder {
                when: when.to_owned(),
                text: clean(text),
                google_id: fields.next().filter(|id| valid_id(id)).map(str::to_owned),
            })
        })
        .collect();
    items.sort_by(|a, b| a.when.cmp(&b.when));
    items
}

// the clock the reminder form takes times on, "12" or "24", beside the reminders
fn format_file() -> Option<PathBuf> {
    Some(state_file()?.with_file_name("time-format"))
}

// 24-hour unless the other was chosen
pub fn uses_twelve_hour() -> bool {
    format_file()
        .and_then(|path| fs::read_to_string(path).ok())
        .is_some_and(|format| format.trim() == "12")
}

pub fn save_twelve_hour(twelve_hour: bool) {
    let contents = if twelve_hour { "12\n" } else { "24\n" };
    if let Some(path) = format_file() {
        replace_file(&path, contents);
    }
}

// written beside the file and moved over it, so a crash never leaves half a list
fn save(items: &[Reminder]) {
    let Some(path) = state_file() else {
        return;
    };
    let contents: String = items
        .iter()
        .map(|item| match &item.google_id {
            Some(id) => format!("{}\t{}\t{id}\n", item.when, item.text),
            None => format!("{}\t{}\n", item.when, item.text),
        })
        .collect();
    replace_file(&path, &contents);
}

fn replace_file(path: &Path, contents: &str) {
    if let Err(error) = path.parent().map_or(Ok(()), fs::create_dir_all) {
        eprintln!("amane-shell: cannot create the state folder: {error}");
        return;
    }
    let temporary = path.with_extension("tmp");
    if let Err(error) = fs::write(&temporary, contents).and_then(|()| fs::rename(&temporary, path))
    {
        eprintln!("amane-shell: cannot save {}: {error}", path.display());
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
    fn reminders_are_counted_and_listed_by_day() {
        let reminders = Reminders {
            items: vec![
                reminder("2026-12-05 09:00", "a", None),
                reminder("2026-12-05 17:00", "b", Some("ev1")),
                reminder("2026-12-25 14:30", "c", None),
                reminder("2027-01-05 08:00", "d", None),
            ],
            now: String::new(),
        };
        let december = reminders.day_counts(2026, 12);
        assert_eq!((december[5], december[25]), (2, 1));
        assert_eq!(december.iter().sum::<usize>(), 3);
        let january = reminders.day_counts(2027, 1);
        assert_eq!(january[5], 1);
        assert_eq!(january.iter().sum::<usize>(), 1);
        assert!(
            reminders
                .day_counts(2026, 11)
                .iter()
                .all(|&count| count == 0)
        );

        let texts: Vec<String> = reminders
            .on_day((2026, 12, 5))
            .into_iter()
            .map(|(_, text)| text)
            .collect();
        assert_eq!(texts, ["a", "b"]);
        assert!(reminders.on_day((2026, 12, 6)).is_empty());
    }

    fn reminder(when: &str, text: &str, id: Option<&str>) -> Reminder {
        Reminder {
            when: when.to_owned(),
            text: text.to_owned(),
            google_id: id.map(str::to_owned),
        }
    }

    #[test]
    fn the_scripts_lines_become_changes() {
        let output = "link\t2026-12-05 09:00\tcall Mom\tabc123\n\
                      put\tev_1-x\t2026-12-06 14:30\tDentist\n\
                      drop\tabc123\n";
        assert_eq!(
            parse_changes(output),
            vec![
                Change::Link {
                    when: String::from("2026-12-05 09:00"),
                    text: String::from("call Mom"),
                    id: String::from("abc123"),
                },
                Change::Put {
                    id: String::from("ev_1-x"),
                    when: String::from("2026-12-06 14:30"),
                    text: String::from("Dentist"),
                },
                Change::Drop {
                    id: String::from("abc123")
                },
            ]
        );
    }

    #[test]
    fn lines_that_make_no_sense_are_ignored() {
        for line in [
            "",
            "sync done",
            "put\tabc\tnot a time\ttext",
            "put\t\t2026-12-06 14:30\ttext",
            "put\ta b\t2026-12-06 14:30\ttext",
            "put\tabc\t2026-12-06 14:30",
            "put\tabc\t2026-12-06 14:30\ttext\textra",
            "link\t2026-12-05 09:00\ttext",
            "drop",
            "drop\tabc\textra",
            "drop\tab/../c",
        ] {
            assert!(parse_changes(line).is_empty(), "accepted {line:?}");
        }
    }

    #[test]
    fn a_synced_title_is_cut_down_to_one_line() {
        let changes = parse_changes("put\tabc\t2026-12-06 14:30\t  a\u{7}b  ");
        assert_eq!(
            changes,
            vec![Change::Put {
                id: String::from("abc"),
                when: String::from("2026-12-06 14:30"),
                text: String::from("a b"),
            }]
        );
    }

    #[test]
    fn a_link_ties_the_matching_unlinked_reminder_to_its_event() {
        let mut items = vec![
            reminder("2026-12-05 09:00", "call Mom", None),
            reminder("2026-12-05 09:00", "call Mom", Some("other")),
            reminder("2026-12-05 10:00", "call Mom", None),
        ];
        apply_changes(
            &mut items,
            &[Change::Link {
                when: String::from("2026-12-05 09:00"),
                text: String::from("call Mom"),
                id: String::from("abc"),
            }],
        );
        assert_eq!(items[0].google_id.as_deref(), Some("abc"));
        assert_eq!(items[1].google_id.as_deref(), Some("other"));
        assert_eq!(items[2].google_id, None);
    }

    #[test]
    fn an_event_is_added_once_and_then_updated() {
        let mut items = vec![reminder("2026-12-05 09:00", "mine", None)];
        let put = |when: &str, text: &str| Change::Put {
            id: String::from("ev1"),
            when: when.to_owned(),
            text: text.to_owned(),
        };

        apply_changes(&mut items, &[put("2026-12-04 08:00", "Dentist")]);
        assert_eq!(items.len(), 2);
        // kept in order of time
        assert_eq!(items[0].text, "Dentist");
        assert_eq!(items[0].google_id.as_deref(), Some("ev1"));

        apply_changes(&mut items, &[put("2026-12-07 08:00", "Dentist, moved")]);
        assert_eq!(items.len(), 2);
        assert_eq!(items[1].when, "2026-12-07 08:00");
        assert_eq!(items[1].text, "Dentist, moved");
        assert_eq!(items[0].text, "mine");
        assert_eq!(items[0].google_id, None);
    }

    #[test]
    fn a_dropped_event_takes_only_its_own_reminder_with_it() {
        let mut items = vec![
            reminder("2026-12-05 09:00", "mine", None),
            reminder("2026-12-06 09:00", "gone", Some("ev1")),
            reminder("2026-12-07 09:00", "kept", Some("ev2")),
        ];
        apply_changes(
            &mut items,
            &[
                Change::Drop {
                    id: String::from("ev1"),
                },
                Change::Drop {
                    id: String::from("unknown"),
                },
            ],
        );
        let texts: Vec<&str> = items.iter().map(|item| item.text.as_str()).collect();
        assert_eq!(texts, ["mine", "kept"]);
    }
}
