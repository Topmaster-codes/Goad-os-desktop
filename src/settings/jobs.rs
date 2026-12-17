// SPDX-License-Identifier: GPL-3.0-or-later
//! Programs the settings menu runs. They always run on a thread of their own, never
//! while a frame is drawn or a service is locked.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use amane::{Service, request_frame};

static ASKING: AtomicUsize = AtomicUsize::new(0);

// Counts the jobs that may put up a password prompt. It is a service only so that
// a change redraws the bar, which is what hands the keyboard over and back.
#[derive(Default)]
pub struct Prompts;

impl Service for Prompts {
    fn new() -> Self {
        Self
    }

    fn listen() {}
}

pub fn asking() -> bool {
    drop(Prompts::read());
    ASKING.load(Ordering::Relaxed) > 0
}

pub fn run(job: impl FnOnce() + Send + 'static) {
    thread::spawn(job);
}

// A job that may ask for a password.
pub fn run_asking(job: impl FnOnce() + Send + 'static) {
    ASKING.fetch_add(1, Ordering::Relaxed);
    drop(Prompts::write());
    request_frame();
    thread::spawn(move || {
        struct Done;
        impl Drop for Done {
            fn drop(&mut self) {
                ASKING.fetch_sub(1, Ordering::Relaxed);
                drop(Prompts::write());
            }
        }
        let _done = Done;
        // a moment for the keyboard to be let go before the prompt appears
        thread::sleep(Duration::from_millis(120));
        job();
    });
}

pub fn installed(program: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| is_executable(&dir.join(program)))
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

// what a program printed, or why it did not work
pub fn output(program: &str, arguments: &[&str]) -> Result<String, String> {
    finish(Command::new(program).args(arguments), program)
}

pub fn finish(command: &mut Command, name: &str) -> Result<String, String> {
    let output = command
        .output()
        .map_err(|error| format!("{name} did not start: {error}"))?;
    let printed = String::from_utf8_lossy(&output.stdout).into_owned();
    if output.status.success() {
        return Ok(printed);
    }
    let complaint = String::from_utf8_lossy(&output.stderr);
    let line = complaint
        .lines()
        .chain(printed.lines())
        .map(str::trim)
        .find(|line| !line.is_empty());
    Err(match line {
        Some(line) => line.to_owned(),
        None => format!("{name} failed ({})", output.status),
    })
}

// one of the scripts installed in ~/.config/amane/scripts
pub fn script(name: &str) -> Result<PathBuf, String> {
    crate::amane_config_dir()
        .map(|dir| dir.join("scripts").join(name))
        .filter(|path| path.is_file())
        .ok_or_else(|| format!("{name} is not installed. Run install.sh again."))
}

// goad-wall: next to this program, in ~/.local/bin, or on the PATH
pub fn goad_wall() -> Option<PathBuf> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("goad-wall")));
    let home =
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/bin/goad-wall"));
    beside
        .into_iter()
        .chain(home)
        .find(|path| is_executable(path))
        .or_else(|| installed("goad-wall").then(|| PathBuf::from("goad-wall")))
}
