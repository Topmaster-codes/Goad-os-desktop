// SPDX-License-Identifier: GPL-3.0-or-later
//! The Open and Save As dialog. Hyprland has no file chooser of its own, so
//! the notepad brings one.

use std::fs;
use std::path::{Path, PathBuf};

use egui::{Context, Id, Key, Modal, RichText, ScrollArea, TextEdit, Ui};
use goad_apps::{Palette, Tone, caption, dialog_frame, toolbar_button};

#[derive(Clone, Copy, PartialEq)]
pub enum Purpose {
    Open,
    Save,
}

pub enum Outcome {
    Pending,
    Cancelled,
    Chosen(PathBuf),
}

struct Entry {
    name: String,
    folder: bool,
}

pub struct Browser {
    pub purpose: Purpose,
    folder: PathBuf,
    // what is typed: a name here, or a path
    name: String,
    hidden: bool,
    entries: Vec<Entry>,
    error: Option<String>,
    // an existing file that Save As is about to replace
    replace: Option<PathBuf>,
    opened: bool,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

fn list(folder: &Path, hidden: bool) -> std::io::Result<Vec<Entry>> {
    let mut entries: Vec<Entry> = fs::read_dir(folder)?
        .filter_map(Result::ok)
        .map(|entry| Entry {
            name: entry.file_name().to_string_lossy().into_owned(),
            // follows links, so a link to a folder opens like one
            folder: entry.path().is_dir(),
        })
        .filter(|entry| hidden || !entry.name.starts_with('.'))
        .collect();
    entries.sort_by_cached_key(|entry| (!entry.folder, entry.name.to_lowercase()));
    Ok(entries)
}

/// The path that typed text means, seen from `folder`.
fn resolve(folder: &Path, typed: &str) -> PathBuf {
    if typed == "~" {
        home()
    } else if let Some(rest) = typed.strip_prefix("~/") {
        home().join(rest)
    } else {
        folder.join(typed)
    }
}

impl Browser {
    /// Starts beside `near`, the file being edited, or in the home folder.
    pub fn new(purpose: Purpose, near: Option<&Path>) -> Self {
        let folder = near
            .and_then(|path| std::path::absolute(path).ok())
            .and_then(|path| path.parent().map(Path::to_owned))
            .filter(|folder| folder.is_dir())
            .unwrap_or_else(home);
        let name = match purpose {
            Purpose::Save => near
                .and_then(Path::file_name)
                .map_or_else(|| "untitled.txt".into(), |n| n.to_string_lossy().into()),
            Purpose::Open => String::new(),
        };
        let mut browser = Self {
            purpose,
            folder: PathBuf::new(),
            name,
            hidden: false,
            entries: Vec::new(),
            error: None,
            replace: None,
            opened: false,
        };
        browser.enter(folder);
        browser
    }

    fn enter(&mut self, folder: PathBuf) {
        match list(&folder, self.hidden) {
            Ok(entries) => {
                self.entries = entries;
                self.folder = folder;
                self.error = None;
            }
            Err(error) => self.error = Some(format!("{}: {error}", folder.display())),
        }
    }

    // a folder is opened, a file is chosen
    fn accept(&mut self, typed: &str) -> Outcome {
        if typed.is_empty() {
            return Outcome::Pending;
        }
        let path = resolve(&self.folder, typed);
        if path.is_dir() {
            self.name.clear();
            self.enter(path);
            return Outcome::Pending;
        }
        match self.purpose {
            Purpose::Open if !path.exists() => {
                self.error = Some(format!("{} does not exist", path.display()));
                Outcome::Pending
            }
            Purpose::Save if path.exists() => {
                self.replace = Some(path);
                Outcome::Pending
            }
            _ => Outcome::Chosen(path),
        }
    }

    pub fn show(&mut self, ctx: &Context, p: Palette) -> Outcome {
        let response = Modal::new(Id::unique("file-browser"))
            .frame(dialog_frame(p))
            .show(ctx, |ui| self.contents(ui, p));
        if response.should_close() {
            return Outcome::Cancelled;
        }
        response.inner
    }

    fn contents(&mut self, ui: &mut Ui, p: Palette) -> Outcome {
        let screen = ui.ctx().content_rect().size();
        ui.set_width((screen.x - 80.0).clamp(240.0, 520.0));
        let title = match self.purpose {
            Purpose::Open => "Open",
            Purpose::Save => "Save as",
        };
        caption(ui, p, title);

        if let Some(path) = self.replace.clone() {
            ui.label(format!("{} already exists. Replace it?", path.display()));
            return ui
                .horizontal(|ui| {
                    if toolbar_button(ui, p, "Replace", Tone::On).clicked() {
                        return Outcome::Chosen(path);
                    }
                    if toolbar_button(ui, p, "Back", Tone::Fill).clicked() {
                        self.replace = None;
                    }
                    Outcome::Pending
                })
                .inner;
        }

        let mut outcome = Outcome::Pending;
        let mut go = None;
        ui.horizontal(|ui| {
            if toolbar_button(ui, p, "Up", Tone::Fill).clicked() {
                go = self.folder.parent().map(Path::to_owned);
            }
            if toolbar_button(ui, p, "Home", Tone::Fill).clicked() {
                go = Some(home());
            }
            let tone = if self.hidden { Tone::On } else { Tone::Bare };
            if toolbar_button(ui, p, "Hidden files", tone).clicked() {
                self.hidden = !self.hidden;
                go = Some(self.folder.clone());
            }
        });
        ui.label(
            RichText::new(self.folder.display().to_string())
                .size(12.0)
                .color(p.muted),
        );

        let row = 22.0;
        let height = (screen.y - 260.0).clamp(80.0, 320.0);
        let mut picked = None;
        ScrollArea::vertical()
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink(false)
            .show_rows(ui, row, self.entries.len(), |ui, rows| {
                for entry in &self.entries[rows] {
                    let label = if entry.folder {
                        RichText::new(format!("{}/", entry.name)).color(p.bright)
                    } else {
                        RichText::new(&entry.name)
                    };
                    let response = ui.add_sized(
                        [ui.available_width(), row],
                        egui::Button::selectable(!entry.folder && self.name == entry.name, "")
                            .left_text(label),
                    );
                    if response.clicked() || response.double_clicked() {
                        picked =
                            Some((entry.name.clone(), entry.folder, response.double_clicked()));
                    }
                }
            });
        match picked {
            Some((name, true, _)) => go = Some(self.folder.join(name)),
            Some((name, false, twice)) => {
                self.name = name;
                if twice {
                    let typed = self.name.clone();
                    outcome = self.accept(&typed);
                }
            }
            None => {}
        }

        let response = ui.add(
            TextEdit::singleline(&mut self.name)
                .hint_text("File name or path")
                .desired_width(f32::INFINITY),
        );
        if !self.opened {
            response.request_focus();
            self.opened = true;
        }
        let entered = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));

        if let Some(error) = &self.error {
            ui.label(RichText::new(error).color(p.bright));
        }
        ui.horizontal(|ui| {
            let confirm = toolbar_button(ui, p, title, Tone::On).clicked();
            if confirm || entered {
                let typed = self.name.clone();
                outcome = self.accept(&typed);
                response.request_focus();
            }
            if toolbar_button(ui, p, "Cancel", Tone::Fill).clicked() {
                outcome = Outcome::Cancelled;
            }
        });
        if let Some(folder) = go {
            self.enter(folder);
        }
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_paths_are_understood() {
        let folder = Path::new("/srv/notes");
        assert_eq!(resolve(folder, "a.txt"), Path::new("/srv/notes/a.txt"));
        assert_eq!(resolve(folder, "/etc/hosts"), Path::new("/etc/hosts"));
        assert_eq!(resolve(folder, "~/a"), home().join("a"));
    }

    #[test]
    fn saving_over_a_file_asks_first() {
        let mut browser = Browser::new(Purpose::Save, Some(Path::new("/etc/hostname")));
        assert!(matches!(browser.accept("/etc/passwd"), Outcome::Pending));
        assert!(browser.replace.is_some());
        assert!(matches!(
            browser.accept("/nowhere/new.txt"),
            Outcome::Chosen(_)
        ));
    }
}
