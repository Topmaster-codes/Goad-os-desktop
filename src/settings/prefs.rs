// SPDX-License-Identifier: GPL-3.0-or-later
//! The saved settings as the bar and the settings menu see them. They are read from
//! ~/.config/amane/settings.toml once, and again whenever that file changes, so an
//! edit by hand shows up as quickly as one made in the menu.

use std::fs;

use amane::{Service, watch_file};
use goad_config::{File, Settings, Value};

pub struct Prefs {
    file: File,
    values: Settings,
}

impl Service for Prefs {
    fn new() -> Self {
        let file = File::load();
        let values = file.settings();
        Self { file, values }
    }

    fn listen() {
        let Some(path) = goad_config::path() else {
            return;
        };
        // the folder is what is watched, so it has to be there
        if path
            .parent()
            .is_none_or(|dir| fs::create_dir_all(dir).is_err())
        {
            return;
        }
        let Some(name) = path.to_str() else {
            return;
        };
        for () in watch_file(name) {
            let file = File::load();
            let same = Self::read().file == file;
            if !same {
                let mut prefs = Self::write();
                prefs.values = file.settings();
                prefs.file = file;
            }
        }
    }
}

pub fn current() -> Settings {
    Prefs::read().values.clone()
}

pub fn file() -> File {
    Prefs::read().file.clone()
}

// Saves one value, or removes it when `value` is None, which puts the default back.
// For input handlers: it takes the write lock.
pub fn change(key: &str, value: Option<Value>) {
    edit(|file| match value {
        Some(value) => file.set(key, value),
        None => file.reset(key),
    });
}

pub fn edit(change: impl FnOnce(&mut File)) {
    let mut file = file();
    let before = file.clone();
    change(&mut file);
    if file == before {
        return;
    }
    if let Err(error) = file.save() {
        eprintln!("amane-shell: could not save the settings: {error}");
        super::say_error(format!("Could not save: {error}"));
        return;
    }
    let mut prefs = Prefs::write();
    prefs.values = file.settings();
    prefs.file = file;
}
