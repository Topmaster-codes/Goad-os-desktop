// SPDX-License-Identifier: GPL-3.0-or-later
//! Goad-OS Notepad: a plain text editor with tabs, find and replace, and line
//! numbers.

mod browser;
mod document;
mod editor;
mod search;

use std::path::{Path, PathBuf};

use egui::{
    CentralPanel, Context, Frame, Id, Key, Margin, Modal, Modifiers, Panel, RichText, ScrollArea,
    TextEdit, Ui, UserAttentionType, ViewportCommand,
};
use goad_apps::{Look, Palette, Tone, caption, dialog_frame, shortcut, toolbar_button};

use browser::{Browser, Outcome, Purpose};
use document::Document;
use editor::Editor;

fn main() -> eframe::Result {
    let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    goad_apps::run(
        "goad-notepad",
        "Goad-OS Notepad",
        [820.0, 600.0],
        [360.0, 280.0],
        move |cc| Notepad::new(&cc.egui_ctx, &files),
    )
}

struct Tab {
    // names the editor's cursor, scroll position and undo history
    number: u64,
    document: Document,
}

enum Dialog {
    Browse(Browser, u64),
    // the tab is being closed and has changes
    Unsaved(u64),
    // the file was written by something else
    Conflict(u64),
    GoTo(String),
}

#[derive(Default)]
struct Find {
    query: String,
    with: String,
    match_case: bool,
    replacing: bool,
    // put the keyboard in the search field
    focus: bool,
}

struct Notepad {
    look: Look,
    tabs: Vec<Tab>,
    active: usize,
    next_number: u64,
    dialog: Option<Dialog>,
    find: Option<Find>,
    editor: Editor,
    // something that went wrong, shown until dismissed
    errors: Vec<String>,
    // close this tab once it has been saved
    closing: Option<u64>,
    quitting: bool,
    title: String,
}

impl Notepad {
    fn new(ctx: &Context, files: &[PathBuf]) -> Self {
        let mut notepad = Self::with_look(Look::new(ctx));
        for file in files {
            notepad.open(file);
        }
        notepad.keep_a_tab();
        notepad.active = 0;
        notepad
    }

    fn with_look(look: Look) -> Self {
        Self {
            look,
            tabs: Vec::new(),
            active: 0,
            next_number: 0,
            dialog: None,
            find: None,
            editor: Editor::new(),
            errors: Vec::new(),
            closing: None,
            quitting: false,
            title: String::new(),
        }
    }

    fn add(&mut self, document: Document) {
        self.tabs.push(Tab {
            number: self.next_number,
            document,
        });
        self.next_number += 1;
        self.show_tab(self.tabs.len() - 1);
    }

    fn show_tab(&mut self, index: usize) {
        self.active = index.min(self.tabs.len().saturating_sub(1));
        self.editor.focus = true;
    }

    fn keep_a_tab(&mut self) {
        if self.tabs.is_empty() {
            self.add(Document::default());
        }
    }

    fn open(&mut self, path: &Path) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        // a file that is already open is shown, not opened twice
        if let Some(index) = self.tab_with(&path) {
            self.show_tab(index);
            return;
        }
        match Document::open(&path) {
            Ok(document) => {
                // an empty "Untitled" gives up its place
                if self.tabs.len() == 1 && self.tabs[0].document.untouched() {
                    self.tabs.clear();
                }
                self.add(document);
            }
            Err(error) => self.errors.push(error),
        }
    }

    // the tab that has this file open, however the path to it is written
    fn tab_with(&self, path: &Path) -> Option<usize> {
        let same = |other: &Path| {
            other == path
                || std::fs::canonicalize(other)
                    .is_ok_and(|a| std::fs::canonicalize(path).is_ok_and(|b| a == b))
        };
        self.tabs
            .iter()
            .position(|tab| tab.document.path.as_deref().is_some_and(same))
    }

    fn index_of(&self, number: u64) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.number == number)
    }

    fn remove(&mut self, number: u64) {
        let Some(index) = self.index_of(number) else {
            return;
        };
        self.tabs.remove(index);
        if self.active > index {
            self.active -= 1;
        }
        self.closing = None;
        if !self.quitting {
            self.keep_a_tab();
        }
        self.show_tab(self.active);
    }

    fn close(&mut self, number: u64) {
        let Some(index) = self.index_of(number) else {
            return;
        };
        if self.tabs[index].document.modified() {
            self.show_tab(index);
            self.dialog = Some(Dialog::Unsaved(number));
        } else {
            self.remove(number);
        }
    }

    // stops whatever closing was under way
    fn keep_open(&mut self) {
        self.closing = None;
        self.quitting = false;
    }

    fn save_as(&mut self, number: u64) {
        if let Some(index) = self.index_of(number) {
            let path = self.tabs[index].document.path.clone();
            let browser = Browser::new(Purpose::Save, path.as_deref());
            self.dialog = Some(Dialog::Browse(browser, number));
        }
    }

    fn save(&mut self, number: u64) {
        let Some(index) = self.index_of(number) else {
            return;
        };
        let document = &self.tabs[index].document;
        match document.path.clone() {
            None => self.save_as(number),
            Some(_) if document.changed_on_disk() => {
                self.dialog = Some(Dialog::Conflict(number));
            }
            Some(path) => self.write(number, &path),
        }
    }

    fn write(&mut self, number: u64, path: &Path) {
        let Some(index) = self.index_of(number) else {
            return;
        };
        // two tabs on one file would each undo what the other saved
        let other = self
            .tab_with(path)
            .map(|other| &self.tabs[other])
            .filter(|tab| tab.number != number)
            .map(|tab| (tab.number, tab.document.modified()));
        if let Some((_, true)) = other {
            self.errors.push(format!(
                "{} is open in another tab with unsaved changes. Save or close that tab first.",
                path.display()
            ));
            self.keep_open();
            return;
        }
        match self.tabs[index].document.save(path) {
            Ok(()) => {
                let closing = self.closing == Some(number);
                // the other tab shows what has just been replaced
                if let Some((other, _)) = other {
                    self.remove(other);
                    if let Some(index) = self.index_of(number) {
                        self.show_tab(index);
                    }
                }
                if closing {
                    self.remove(number);
                }
            }
            Err(error) => {
                self.errors.push(error);
                self.keep_open();
            }
        }
    }

    fn reload(&mut self, number: u64) {
        let Some(index) = self.index_of(number) else {
            return;
        };
        let Some(path) = self.tabs[index].document.path.clone() else {
            return;
        };
        match Document::open(&path) {
            Ok(document) => {
                self.tabs[index].document = document;
                // a new number forgets the old text's cursor and undo history
                self.tabs[index].number = self.next_number;
                self.next_number += 1;
                self.editor.focus = true;
            }
            Err(error) => self.errors.push(error),
        }
    }

    fn open_find(&mut self, ctx: &Context, replacing: bool) {
        let selected = self.tabs.get(self.active).and_then(|tab| {
            let selected = editor::selected(ctx, tab.number, &tab.document.text)?;
            (!selected.is_empty() && !selected.contains('\n')).then(|| selected.to_owned())
        });
        let find = self.find.get_or_insert_default();
        find.replacing = replacing;
        find.focus = true;
        if let Some(selected) = selected {
            find.query = selected;
        }
    }

    fn step_find(&mut self, ctx: &Context, forward: bool) {
        let Some(find) = &self.find else { return };
        if let Some(tab) = self.tabs.get(self.active) {
            self.editor
                .step(ctx, tab.number, &tab.document.text, find, forward);
        }
    }

    fn go_to(&mut self, ctx: &Context, line: &str) {
        let Ok(line) = line.trim().parse::<usize>() else {
            return;
        };
        if let Some(tab) = self.tabs.get(self.active) {
            self.editor
                .go_to_line(ctx, tab.number, &tab.document.text, line);
        }
    }

    fn shortcuts(&mut self, ui: &Ui) {
        let ctx = ui.ctx().clone();
        let number = self.tabs[self.active].number;
        let ctrl = Modifiers::CTRL;
        let ctrl_shift = Modifiers::CTRL | Modifiers::SHIFT;

        if shortcut(ui, ctrl, Key::N) || shortcut(ui, ctrl, Key::T) {
            self.add(Document::default());
        }
        if shortcut(ui, ctrl, Key::O) {
            let near = self.tabs[self.active].document.path.clone();
            let browser = Browser::new(Purpose::Open, near.as_deref());
            self.dialog = Some(Dialog::Browse(browser, number));
        }
        if shortcut(ui, ctrl_shift, Key::S) {
            self.save_as(number);
        }
        if shortcut(ui, ctrl, Key::S) {
            self.save(number);
        }
        if shortcut(ui, ctrl, Key::W) {
            self.close(number);
        }
        if shortcut(ui, ctrl, Key::Q) {
            self.quitting = true;
        }
        if shortcut(ui, ctrl, Key::F) {
            self.open_find(&ctx, false);
        }
        if shortcut(ui, ctrl, Key::H) {
            self.open_find(&ctx, true);
        }
        if shortcut(ui, ctrl, Key::G) {
            self.dialog = Some(Dialog::GoTo(String::new()));
        }
        if shortcut(ui, Modifiers::SHIFT, Key::F3) {
            self.step_find(&ctx, false);
        }
        if shortcut(ui, Modifiers::NONE, Key::F3) {
            self.step_find(&ctx, true);
        }
        if shortcut(ui, Modifiers::ALT, Key::Z) {
            self.editor.wrap = !self.editor.wrap;
        }
        let tabs = self.tabs.len();
        if shortcut(ui, ctrl_shift, Key::Tab) {
            self.show_tab((self.active + tabs - 1) % tabs);
        }
        if shortcut(ui, ctrl, Key::Tab) {
            self.show_tab((self.active + 1) % tabs);
        }
        if self.find.is_some() && shortcut(ui, Modifiers::NONE, Key::Escape) {
            self.find = None;
            self.editor.focus = true;
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, p: Palette) {
        let number = self.tabs[self.active].number;
        ui.horizontal_wrapped(|ui| {
            if toolbar_button(ui, p, "New", Tone::Bare).clicked() {
                self.add(Document::default());
            }
            if toolbar_button(ui, p, "Open", Tone::Bare).clicked() {
                let near = self.tabs[self.active].document.path.clone();
                let browser = Browser::new(Purpose::Open, near.as_deref());
                self.dialog = Some(Dialog::Browse(browser, number));
            }
            if toolbar_button(ui, p, "Save", Tone::Bare).clicked() {
                self.save(number);
            }
            if toolbar_button(ui, p, "Save as", Tone::Bare).clicked() {
                self.save_as(number);
            }
            ui.add_space(10.0);
            for (name, modifiers) in [
                ("Undo", Modifiers::COMMAND),
                ("Redo", Modifiers::COMMAND | Modifiers::SHIFT),
            ] {
                if toolbar_button(ui, p, name, Tone::Bare).clicked() {
                    self.editor.press_z(ui.ctx(), modifiers);
                }
            }
            ui.add_space(10.0);
            if toolbar_button(ui, p, "Find", Tone::Bare).clicked() {
                self.open_find(ui.ctx(), false);
            }
            let chosen = |on| if on { Tone::Fill } else { Tone::Bare };
            if toolbar_button(ui, p, "Wrap", chosen(self.editor.wrap)).clicked() {
                self.editor.wrap = !self.editor.wrap;
            }
            if toolbar_button(ui, p, "Line numbers", chosen(self.editor.numbers)).clicked() {
                self.editor.numbers = !self.editor.numbers;
            }
        });
    }

    fn tab_strip(&mut self, ui: &mut Ui, p: Palette) {
        let mut shown = None;
        let mut closed = None;
        ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal(|ui| {
                for (index, tab) in self.tabs.iter().enumerate() {
                    let mark = if tab.document.modified() { "● " } else { "" };
                    let tone = if index == self.active {
                        Tone::On
                    } else {
                        Tone::Fill
                    };
                    let name = format!("{mark}{}", tab.document.name());
                    let mut response = toolbar_button(ui, p, &name, tone);
                    if let Some(path) = &tab.document.path {
                        response = response.on_hover_text(path.display().to_string());
                    }
                    if response.clicked() {
                        shown = Some(index);
                    }
                    let close = toolbar_button(ui, p, "×", Tone::Bare).on_hover_text("Close");
                    if close.clicked() || response.middle_clicked() {
                        closed = Some(tab.number);
                    }
                    ui.add_space(4.0);
                }
            });
        });
        if let Some(index) = shown {
            self.show_tab(index);
        }
        if let Some(number) = closed {
            self.close(number);
        }
    }

    fn find_bar(&mut self, ui: &mut Ui, p: Palette) {
        let Some(find) = &mut self.find else { return };
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let text = &tab.document.text;
        let mut step = None;
        let mut replace = None;
        let mut close = false;
        let mut entered_replacement = false;
        ui.horizontal_wrapped(|ui| {
            let response = ui.add(
                TextEdit::singleline(&mut find.query)
                    .id(Id::unique("find-query"))
                    .hint_text("Find")
                    .desired_width(200.0),
            );
            if find.focus {
                response.request_focus();
                find.focus = false;
            }
            if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                step = Some(!ui.input(|i| i.modifiers.shift));
                response.request_focus();
            }
            let tone = if find.match_case {
                Tone::On
            } else {
                Tone::Bare
            };
            if toolbar_button(ui, p, "Aa", tone)
                .on_hover_text("Match case")
                .clicked()
            {
                find.match_case = !find.match_case;
            }
            if toolbar_button(ui, p, "Previous", Tone::Fill).clicked() {
                step = Some(false);
            }
            if toolbar_button(ui, p, "Next", Tone::Fill).clicked() {
                step = Some(true);
            }
            ui.label(
                RichText::new(self.editor.count(tab.number, text, find))
                    .size(12.0)
                    .color(p.muted),
            );
            if toolbar_button(ui, p, "×", Tone::Bare).clicked() {
                close = true;
            }
        });
        if find.replacing {
            ui.horizontal_wrapped(|ui| {
                let response = ui.add(
                    TextEdit::singleline(&mut find.with)
                        .id(Id::unique("find-replacement"))
                        .hint_text("Replace with")
                        .desired_width(200.0),
                );
                // left alone, the text would take the keyboard and the next Enter
                if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    replace = Some(false);
                    entered_replacement = true;
                    response.request_focus();
                }
                if toolbar_button(ui, p, "Replace", Tone::Fill).clicked() {
                    replace = Some(false);
                }
                if toolbar_button(ui, p, "Replace all", Tone::Fill).clicked() {
                    replace = Some(true);
                }
            });
        }
        // the keyboard stays with the search, so that Enter does not reach the text
        if (step.is_some() || replace.is_some()) && !entered_replacement {
            find.focus = true;
            ui.ctx().request_repaint();
        }
        if let Some(all) = replace {
            self.editor
                .replace(ui.ctx(), tab.number, &mut tab.document.text, find, all);
        }
        if close {
            self.find = None;
            self.editor.focus = true;
        }
        if let Some(forward) = step {
            self.step_find(ui.ctx(), forward);
        }
    }

    fn status(&mut self, ui: &mut Ui, p: Palette) {
        let tab = &self.tabs[self.active];
        let document = &tab.document;
        let (line, column, selected) = editor::position(ui.ctx(), tab.number, &document.text);
        let mut parts = vec![format!("Ln {line}, Col {column}")];
        if selected > 0 {
            parts.push(format!("{selected} selected"));
        }
        let lines = document.text.split('\n').count();
        parts.push(format!("{lines} line{}", if lines == 1 { "" } else { "s" }));
        parts.push(if document.crlf { "CRLF" } else { "LF" }.into());
        parts.push(if document.bom { "UTF-8 BOM" } else { "UTF-8" }.into());
        ui.label(
            RichText::new(parts.join("   ·   "))
                .size(11.0)
                .color(p.muted),
        );
    }

    // whichever dialog is up; it takes its own answer
    fn dialogs(&mut self, ctx: &Context, p: Palette) {
        if let Some(error) = self.errors.first().cloned() {
            let response = ask(ctx, p, "Something went wrong", &error, &["OK"]);
            if response.is_some() {
                self.errors.remove(0);
            }
            return;
        }
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        match dialog {
            Dialog::Browse(mut browser, number) => match browser.show(ctx, p) {
                Outcome::Pending => self.dialog = Some(Dialog::Browse(browser, number)),
                Outcome::Cancelled => {
                    self.keep_open();
                    self.editor.focus = true;
                }
                Outcome::Chosen(path) if browser.purpose == Purpose::Open => self.open(&path),
                Outcome::Chosen(path) => {
                    self.write(number, &path);
                    self.editor.focus = true;
                }
            },
            Dialog::Unsaved(number) => {
                let Some(index) = self.index_of(number) else {
                    return;
                };
                let question = format!("Save the changes to {}?", self.tabs[index].document.name());
                let answers = ["Save", "Discard", "Cancel"];
                match ask(ctx, p, "Unsaved changes", &question, &answers) {
                    None => self.dialog = Some(Dialog::Unsaved(number)),
                    Some(0) => {
                        self.closing = Some(number);
                        self.save(number);
                    }
                    Some(1) => self.remove(number),
                    Some(_) => {
                        self.keep_open();
                        self.editor.focus = true;
                    }
                }
            }
            Dialog::Conflict(number) => {
                let Some(index) = self.index_of(number) else {
                    return;
                };
                let question = format!(
                    "{} has been changed by another program since it was opened.",
                    self.tabs[index].document.name()
                );
                let answers = ["Overwrite it", "Reload and lose my changes", "Cancel"];
                match ask(ctx, p, "Changed on disk", &question, &answers) {
                    None => self.dialog = Some(Dialog::Conflict(number)),
                    Some(0) => {
                        if let Some(path) = self.tabs[index].document.path.clone() {
                            self.write(number, &path);
                        }
                    }
                    Some(1) => {
                        self.keep_open();
                        self.reload(number);
                    }
                    Some(_) => {
                        self.keep_open();
                        self.editor.focus = true;
                    }
                }
            }
            Dialog::GoTo(mut line) => {
                let response =
                    Modal::new(Id::unique("go-to"))
                        .frame(dialog_frame(p))
                        .show(ctx, |ui| {
                            ui.set_width(220.0);
                            caption(ui, p, "Go to line");
                            let field = ui.add(TextEdit::singleline(&mut line));
                            let entered =
                                field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                            if !entered {
                                field.request_focus();
                            }
                            entered
                        });
                if response.inner {
                    self.go_to(ctx, &line);
                } else if response.should_close() {
                    self.editor.focus = true;
                } else {
                    self.dialog = Some(Dialog::GoTo(line));
                }
            }
        }
    }

    // holds the window open while a tab has changes
    fn guard_close(&mut self, ctx: &Context) {
        let close_requested = ctx.input(|i| i.viewport().close_requested());
        if close_requested && self.tabs.iter().any(|tab| tab.document.modified()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            // it may be on another workspace, where the question can't be seen
            ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(
                UserAttentionType::Informational,
            ));
            self.quitting = true;
        }
    }

    // closes the window once every tab with changes has been asked about
    fn quit_when_ready(&mut self, ctx: &Context) {
        let unsaved = self.tabs.iter().position(|tab| tab.document.modified());
        if !self.quitting || self.dialog.is_some() || !self.errors.is_empty() {
            return;
        }
        match unsaved {
            Some(index) => {
                let number = self.tabs[index].number;
                self.close(number);
                // the dialog is drawn on the next frame
                ctx.request_repaint();
            }
            None => ctx.send_viewport_cmd(ViewportCommand::Close),
        }
    }

    fn retitle(&mut self, ctx: &Context) {
        let document = &self.tabs[self.active].document;
        let mark = if document.modified() { "● " } else { "" };
        let title = format!("{mark}{} - Goad-OS Notepad", document.name());
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

// a small dialog with a row of answers; Escape and clicking outside give the last
fn ask(ctx: &Context, p: Palette, title: &str, question: &str, answers: &[&str]) -> Option<usize> {
    let response = Modal::new(Id::unique("question"))
        .frame(dialog_frame(p))
        .show(ctx, |ui| {
            ui.set_width((ui.ctx().content_rect().width() - 80.0).clamp(240.0, 420.0));
            caption(ui, p, title);
            ui.label(question);
            ui.add_space(6.0);
            let mut chosen = None;
            ui.horizontal_wrapped(|ui| {
                for (index, answer) in answers.iter().enumerate() {
                    let tone = if index == 0 { Tone::On } else { Tone::Fill };
                    if toolbar_button(ui, p, answer, tone).clicked() {
                        chosen = Some(index);
                    }
                }
            });
            chosen
        });
    if response.should_close() {
        return Some(answers.len() - 1);
    }
    response.inner
}

impl eframe::App for Notepad {
    // unlike `ui`, this also runs while the window is hidden
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.guard_close(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.look.follow(ui.ctx());
        let p = self.look.palette();
        self.keep_a_tab();
        let busy = self.dialog.is_some() || !self.errors.is_empty();
        if !busy {
            self.shortcuts(ui);
        }

        let bar = Frame::new()
            .fill(p.base)
            .inner_margin(Margin::symmetric(8, 6));
        Panel::top("toolbar")
            .resizable(false)
            .show_separator_line(false)
            .frame(bar)
            .show(ui, |ui| {
                self.toolbar(ui, p);
                self.tab_strip(ui, p);
                self.find_bar(ui, p);
            });
        Panel::bottom("status")
            .resizable(false)
            .show_separator_line(false)
            .frame(bar)
            .show(ui, |ui| self.status(ui, p));
        CentralPanel::default()
            .frame(Frame::new().fill(p.deep).inner_margin(Margin::same(4)))
            .show(ui, |ui| {
                // closing the last tab above may have left nothing to show yet
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    let may_focus = self.dialog.is_none() && self.errors.is_empty();
                    self.editor.show(
                        ui,
                        p,
                        tab.number,
                        &mut tab.document.text,
                        self.find.as_ref(),
                        may_focus,
                    );
                }
            });

        self.dialogs(ui.ctx(), p);
        self.quit_when_ready(ui.ctx());
        if !self.tabs.is_empty() {
            self.retitle(ui.ctx());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notepad() -> Notepad {
        let mut notepad = Notepad::with_look(Look::new(&Context::default()));
        notepad.keep_a_tab();
        notepad
    }

    #[test]
    fn closing_keeps_changes_until_told_otherwise() {
        let mut notepad = notepad();
        notepad.tabs[0].document.text = "draft".into();
        let number = notepad.tabs[0].number;
        notepad.close(number);
        assert!(matches!(notepad.dialog, Some(Dialog::Unsaved(n)) if n == number));
        assert_eq!(notepad.tabs.len(), 1);
        // discarding leaves an empty tab behind
        notepad.remove(number);
        assert_eq!(notepad.tabs.len(), 1);
        assert!(notepad.tabs[0].document.untouched());
    }

    #[test]
    fn a_file_opens_once_and_replaces_an_empty_tab() {
        let mut notepad = notepad();
        notepad.open(Path::new("/etc/hostname"));
        assert_eq!(notepad.tabs.len(), 1);
        assert_eq!(notepad.tabs[0].document.name(), "hostname");
        notepad.open(Path::new("/etc/../etc/hostname"));
        assert_eq!(notepad.tabs.len(), 1);
        notepad.open(Path::new("/dev/zero"));
        assert_eq!((notepad.tabs.len(), notepad.errors.len()), (1, 1));
    }

    #[test]
    fn a_hidden_window_is_not_closed_over_changes() {
        let ctx = Context::default();
        let mut notepad = notepad();
        let mut input = egui::RawInput::default();
        let viewport = input.viewports.entry(input.viewport_id).or_default();
        viewport.events.push(egui::ViewportEvent::Close);
        let cancelled = |notepad: &mut Notepad| {
            ctx.run_logic(&input, |ctx| notepad.guard_close(ctx))
                .viewport_commands
                .values()
                .any(|commands| commands.contains(&ViewportCommand::CancelClose))
        };
        assert!(!cancelled(&mut notepad));
        notepad.tabs[0].document.text = "draft".into();
        assert!(cancelled(&mut notepad));
        assert!(notepad.quitting);
    }

    #[test]
    fn saving_over_a_file_open_in_another_tab() {
        let folder = std::env::temp_dir().join(format!("goad-notepad-tabs-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("a.txt");
        std::fs::write(&path, "old").unwrap();

        let mut notepad = notepad();
        notepad.open(&path);
        notepad.tabs[0].document.text = "their edit".into();
        notepad.add(Document::default());
        let number = notepad.tabs[1].number;
        notepad.tabs[1].document.text = "new".into();

        // refused while the other tab has changes of its own
        notepad.write(number, &path);
        assert_eq!(notepad.errors.len(), 1);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");

        notepad.tabs[0].document.text = "old".into();
        notepad.write(number, &path);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(notepad.tabs.len(), 1);
        assert_eq!(notepad.tabs[0].number, number);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn saving_an_untitled_tab_asks_where() {
        let mut notepad = notepad();
        let number = notepad.tabs[0].number;
        notepad.save(number);
        assert!(matches!(notepad.dialog, Some(Dialog::Browse(_, _))));
    }
}
