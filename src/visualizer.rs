// SPDX-License-Identifier: GPL-3.0-or-later
//! A light audio visualizer: cava does the analysis and only runs while the
//! center menu is open.

use std::fs;
use std::io::{BufRead, BufReader, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use amane::Service;

pub const BARS: usize = 64;

const IDLE_POLL: Duration = Duration::from_millis(80);

#[derive(Clone, Copy, PartialEq)]
pub enum Status {
    Ready,
    // cava is not installed
    Missing,
    // cava started and then quit, usually because it found no audio server
    Failed,
}

pub struct Visualizer {
    // 0 to 100, low frequencies first
    pub levels: [u8; BARS],
    pub status: Status,
}

impl Service for Visualizer {
    fn new() -> Self {
        Self {
            levels: [0; BARS],
            status: Status::Ready,
        }
    }

    fn listen() {
        loop {
            wait_for_menu(true);
            let status = run_cava();
            publish([0; BARS], status);
            // one attempt per opening, so a broken cava is not restarted in a loop
            wait_for_menu(false);
        }
    }
}

// cava only runs while its bars can be seen
fn wanted() -> bool {
    crate::center_menu::is_open() && crate::settings::prefs::current().bar.visualizer
}

fn wait_for_menu(open: bool) {
    while wanted() != open {
        thread::sleep(IDLE_POLL);
    }
}

// Writes only real changes: every write redraws the bar, and silence should not.
fn publish(levels: [u8; BARS], status: Status) {
    let same = {
        let current = Visualizer::read();
        current.levels == levels && current.status == status
    };
    if !same {
        let mut current = Visualizer::write();
        current.levels = levels;
        current.status = status;
    }
}

fn config_path() -> Option<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache/amane"))
        })?;
    Some(runtime.join("amane-cava.conf"))
}

// No [input] section, so cava picks PipeWire or PulseAudio on its own.
fn config() -> String {
    format!(
        "[general]\nbars = {BARS}\nframerate = 30\n\n\
         [output]\nmethod = raw\nraw_target = /dev/stdout\ndata_format = ascii\n\
         ascii_max_range = 100\nbar_delimiter = 59\nframe_delimiter = 10\n\
         channels = mono\n"
    )
}

fn spawn_cava(path: &Path) -> std::io::Result<Child> {
    Command::new("cava")
        .arg("-p")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
}

// Runs until the menu closes or cava quits.
fn run_cava() -> Status {
    let Some(path) = config_path() else {
        return Status::Failed;
    };
    if let Some(parent) = path.parent()
        && fs::create_dir_all(parent).is_err()
    {
        return Status::Failed;
    }
    if fs::write(&path, config()).is_err() {
        return Status::Failed;
    }

    let mut child = match spawn_cava(&path) {
        Ok(child) => child,
        Err(error) if error.kind() == ErrorKind::NotFound => return Status::Missing,
        Err(_) => return Status::Failed,
    };

    // Read on a second thread, so closing the menu is noticed even if cava stalls.
    let (sender, receiver) = mpsc::channel();
    if let Some(stdout) = child.stdout.take() {
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
    }

    let mut status = Status::Ready;
    while wanted() {
        match receiver.recv_timeout(IDLE_POLL) {
            Ok(line) => {
                if let Some(levels) = parse_frame(&line) {
                    publish(levels, Status::Ready);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                status = Status::Failed;
                break;
            }
        }
    }

    let _ = child.kill();
    let _ = child.wait();
    status
}

fn parse_frame(line: &str) -> Option<[u8; BARS]> {
    let mut levels = [0; BARS];
    let mut values = line.split(';').filter(|value| !value.is_empty());
    for level in &mut levels {
        *level = values.next()?.trim().parse::<u8>().ok()?.min(100);
    }
    Some(levels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_full_frame_and_rejects_a_short_one() {
        let line = "7;".repeat(BARS);
        assert_eq!(parse_frame(&line), Some([7; BARS]));
        assert_eq!(parse_frame("1;2;3;"), None);
        assert_eq!(parse_frame("not a frame"), None);
    }
}
