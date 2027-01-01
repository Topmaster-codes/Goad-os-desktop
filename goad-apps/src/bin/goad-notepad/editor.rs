// SPDX-License-Identifier: GPL-3.0-or-later
//! The text area: egui's editor (which does selection, the clipboard and undo)
//! with line numbers, found words lit, and jumping to a place.

use std::ops::Range;
use std::sync::Arc;

use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::text_edit::TextEditState;
use egui::{
    Align, Align2, Color32, Context, Event, FontId, Frame, Galley, Id, Key, Modifiers, ScrollArea,
    TextBuffer, TextEdit, Ui, pos2, vec2,
};
use goad_apps::Palette;

use crate::Find;
use crate::search;

const FONT_SIZE: f32 = 14.0;
// lighting more matches than this would only slow the editor
const LIT: usize = 2000;

pub fn id(number: u64) -> Id {
    Id::unique(("editor", number))
}

// the caret and selection, as character positions: (where it started, where it is)
fn caret(ctx: &Context, number: u64) -> (usize, usize) {
    TextEditState::load(ctx, id(number))
        .and_then(|state| state.cursor.char_range())
        .map_or((0, 0), |range| {
            (range.secondary.index.0, range.primary.index.0)
        })
}

fn byte_at(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map_or(text.len(), |(byte, _)| byte)
}

fn chars_before(text: &str, byte: usize) -> usize {
    text[..byte].chars().count()
}

pub fn selected<'a>(ctx: &Context, number: u64, text: &'a str) -> Option<&'a str> {
    let (a, b) = caret(ctx, number);
    (a != b).then(|| &text[byte_at(text, a.min(b))..byte_at(text, a.max(b))])
}

/// The caret's line and column, counted from 1, and how much is selected.
pub fn position(ctx: &Context, number: u64, text: &str) -> (usize, usize, usize) {
    let (start, at) = caret(ctx, number);
    let before = &text[..byte_at(text, at)];
    let line = before.matches('\n').count() + 1;
    let column = before.chars().rev().take_while(|&c| c != '\n').count() + 1;
    (line, column, start.abs_diff(at))
}

fn select(ctx: &Context, number: u64, from: usize, to: usize) {
    let mut state = TextEditState::load(ctx, id(number)).unwrap_or_default();
    let range = CCursorRange::two(CCursor::new(from), CCursor::new(to));
    state.cursor.set_char_range(Some(range));
    state.store(ctx, id(number));
}

// lets Undo take back a change the editor did not make itself
fn remember(ctx: &Context, number: u64, before: &str) {
    let mut state = TextEditState::load(ctx, id(number)).unwrap_or_default();
    let range = state.cursor.char_range().unwrap_or_default();
    let mut undoer = state.undoer();
    undoer.add_undo(&(range, before.to_owned()));
    state.set_undoer(undoer);
    state.store(ctx, id(number));
}

// the matches of the last search, so that they are not looked for every frame
#[derive(Default)]
struct Found {
    number: u64,
    query: String,
    match_case: bool,
    text: String,
    ranges: Vec<Range<usize>>,
}

pub struct Editor {
    pub wrap: bool,
    pub numbers: bool,
    /// take the keyboard on the next frame
    pub focus: bool,
    // Undo or Redo pressed on the toolbar, as the keys that do it
    history: Option<Modifiers>,
    // scroll to this character position on the next frame
    jump: Option<usize>,
    found: Found,
}

impl Editor {
    pub fn new() -> Self {
        Self {
            wrap: true,
            numbers: true,
            focus: true,
            history: None,
            jump: None,
            found: Found::default(),
        }
    }

    fn matches(&mut self, number: u64, text: &str, find: &Find) -> &[Range<usize>] {
        let found = &mut self.found;
        if found.number != number
            || found.query != find.query
            || found.match_case != find.match_case
            || found.text != text
        {
            found.ranges = search::find(text, &find.query, find.match_case);
            found.number = number;
            found.query.clone_from(&find.query);
            found.match_case = find.match_case;
            text.clone_into(&mut found.text);
        }
        &found.ranges
    }

    // which match the selection is on
    fn current(ctx: &Context, number: u64, text: &str, ranges: &[Range<usize>]) -> Option<usize> {
        let (a, b) = caret(ctx, number);
        let chosen = byte_at(text, a.min(b))..byte_at(text, a.max(b));
        ranges
            .binary_search_by_key(&chosen.start, |r| r.start)
            .ok()
            .filter(|&index| ranges[index].end == chosen.end)
    }

    /// "3 matches", for beside the search field
    pub fn count(&mut self, number: u64, text: &str, find: &Find) -> String {
        if find.query.is_empty() {
            return String::new();
        }
        match self.matches(number, text, find).len() {
            0 => "No matches".into(),
            1 => "1 match".into(),
            count => format!("{count} matches"),
        }
    }

    fn jump_to(&mut self, ctx: &Context, number: u64, from: usize, to: usize) {
        select(ctx, number, from, to);
        self.jump = Some(to);
    }

    /// Selects the match after the caret, or before it, going round the ends.
    pub fn step(&mut self, ctx: &Context, number: u64, text: &str, find: &Find, forward: bool) {
        let (a, b) = caret(ctx, number);
        let (from, to) = (byte_at(text, a.min(b)), byte_at(text, a.max(b)));
        let ranges = self.matches(number, text, find);
        let next = if forward {
            ranges.iter().find(|r| r.start >= to).or(ranges.first())
        } else {
            ranges
                .iter()
                .rev()
                .find(|r| r.end <= from)
                .or(ranges.last())
        };
        if let Some(range) = next.cloned() {
            let (from, to) = (
                chars_before(text, range.start),
                chars_before(text, range.end),
            );
            self.jump_to(ctx, number, from, to);
        }
    }

    pub fn replace(
        &mut self,
        ctx: &Context,
        number: u64,
        text: &mut String,
        find: &Find,
        all: bool,
    ) {
        let ranges = self.matches(number, text, find).to_vec();
        if ranges.is_empty() {
            return;
        }
        if all {
            remember(ctx, number, text);
            *text = search::replace(text, &ranges, &find.with);
            let end = text.chars().count().min(caret(ctx, number).1);
            select(ctx, number, end, end);
        } else if let Some(index) = Self::current(ctx, number, text, &ranges) {
            remember(ctx, number, text);
            let range = ranges[index].clone();
            let after = chars_before(text, range.start) + find.with.chars().count();
            text.replace_range(range, &find.with);
            select(ctx, number, after, after);
            self.step(ctx, number, text, find, true);
        } else {
            // nothing is chosen yet: show what would be replaced first
            self.step(ctx, number, text, find, true);
        }
    }

    /// Undoes or redoes on the next frame: the click that asks for it would
    /// take the keyboard from the editor on this one.
    pub fn press_z(&mut self, ctx: &Context, modifiers: Modifiers) {
        self.history = Some(modifiers);
        ctx.request_repaint();
    }

    pub fn go_to_line(&mut self, ctx: &Context, number: u64, text: &str, line: usize) {
        let at: usize = text
            .split_inclusive('\n')
            .take(line.saturating_sub(1))
            .map(|line| line.chars().count())
            .sum();
        self.jump_to(ctx, number, at, at);
        self.focus = true;
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        number: u64,
        text: &mut String,
        find: Option<&Find>,
        may_focus: bool,
    ) {
        let lit: Vec<Range<usize>> = find.map_or_else(Vec::new, |find| {
            let ranges = self.matches(number, text, find);
            ranges.iter().take(LIT).cloned().collect()
        });
        let current = Self::current(ui.ctx(), number, text, &lit);
        let font = FontId::monospace(FONT_SIZE);
        let wrap = self.wrap;

        let mut layouter = |ui: &Ui, buffer: &dyn TextBuffer, width: f32| -> Arc<Galley> {
            let text = buffer.as_str();
            let mut job = highlighted(text, &lit, current, font.clone(), p);
            job.wrap.max_width = if wrap { width } else { f32::INFINITY };
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };

        let lines = text.split('\n').count();
        let digits = lines.to_string().len().max(3);
        let gutter = if self.numbers {
            digits as f32 * FONT_SIZE * 0.6 + 14.0
        } else {
            0.0
        };
        let jump = self.jump.take();
        // the editor does undo and redo itself when it sees the keys
        // (the toolbar is drawn before this, so wait for the frame after the click)
        if !ui.input(|input| input.pointer.any_click())
            && let Some(modifiers) = self.history.take()
        {
            ui.memory_mut(|memory| memory.request_focus(id(number)));
            ui.input_mut(|input| {
                input.events.push(Event::Key {
                    key: Key::Z,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                });
            });
        }
        // a file just opened starts at its top, where egui would put the end
        if TextEditState::load(ui.ctx(), id(number)).is_none() {
            select(ui.ctx(), number, 0, 0);
        }

        ScrollArea::both()
            .id_salt(("editor-scroll", number))
            .auto_shrink(false)
            .show(ui, |ui| {
                let row = ui.fonts_mut(|fonts| fonts.row_height(&font));
                let rows = (ui.available_height() / row).floor() as usize;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    let left = ui.cursor().left();
                    ui.add_space(gutter);
                    let width = if wrap {
                        ui.available_width()
                    } else {
                        f32::INFINITY
                    };
                    let kept = TextEditState::load(ui.ctx(), id(number))
                        .and_then(|state| state.cursor.char_range());
                    let output = TextEdit::multiline(text)
                        .id(id(number))
                        .font(font.clone())
                        .code_editor()
                        .frame(Frame::NONE)
                        .desired_width(width)
                        .desired_rows(rows.max(1))
                        .layouter(&mut layouter)
                        .show(ui);

                    // egui drops the selection of an editor without the
                    // keyboard, which the find bar has while it picks matches
                    let response = &output.response;
                    if let Some(range) = kept
                        && !response.has_focus()
                        && !response.is_pointer_button_down_on()
                        && !response.clicked()
                    {
                        let mut state = output.state.clone();
                        state.cursor.set_char_range(Some(range));
                        state.store(ui.ctx(), id(number));
                    }

                    let nothing_has_it = ui.memory(|memory| memory.focused().is_none());
                    if may_focus && (self.focus || nothing_has_it) {
                        output.response.request_focus();
                        self.focus = false;
                    }
                    if let Some(at) = jump {
                        let caret = output.galley.pos_from_cursor(CCursor::new(at));
                        let caret = caret.translate(output.galley_pos.to_vec2());
                        ui.scroll_to_rect(caret, Some(Align::Center));
                    }

                    if self.numbers {
                        line_numbers(ui, p, &output.galley, output.galley_pos.y, left + gutter);
                    }
                });
            });
    }
}

// numbers each line once, beside the first row it wraps onto
fn line_numbers(ui: &Ui, p: Palette, galley: &Galley, top: f32, right: f32) {
    let painter = ui.painter();
    let visible = ui.clip_rect().y_range();
    let mut line = 1;
    let mut starts_line = true;
    for row in &galley.rows {
        let y = top + row.rect().center().y;
        if starts_line && visible.expand(20.0).contains(y) {
            painter.text(
                pos2(right - 10.0, y),
                Align2::RIGHT_CENTER,
                line,
                FontId::monospace(FONT_SIZE - 2.0),
                p.muted.gamma_multiply(0.7),
            );
        }
        starts_line = row.ends_with_newline;
        if starts_line {
            line += 1;
        }
    }
}

// the text with a background behind each match, stronger behind the selected one
fn highlighted(
    text: &str,
    lit: &[Range<usize>],
    current: Option<usize>,
    font: FontId,
    p: Palette,
) -> LayoutJob {
    let plain = TextFormat {
        font_id: font,
        color: p.ink,
        ..TextFormat::default()
    };
    let mut job = LayoutJob::default();
    let mut done = 0;
    for (index, range) in lit.iter().enumerate() {
        // the text may have changed since the matches were found, earlier this frame
        if range.end > text.len()
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
        {
            break;
        }
        let background: Color32 = if current == Some(index) {
            p.accent
        } else {
            p.accent.gamma_multiply(0.4)
        };
        job.append(&text[done..range.start], 0.0, plain.clone());
        let found = TextFormat {
            background,
            ..plain.clone()
        };
        job.append(&text[range.clone()], 0.0, found);
        done = range.end;
    }
    job.append(&text[done..], 0.0, plain);
    job
}

#[cfg(test)]
mod tests {
    use goad_apps::Theme;

    use super::*;

    #[test]
    fn a_match_stays_selected_while_the_find_bar_has_the_keyboard() {
        let ctx = Context::default();
        let mut editor = Editor::new();
        let mut text = String::from("cat one cat");
        let find = Find {
            query: "cat".into(),
            with: "dog".into(),
            ..Find::default()
        };
        let frame = |editor: &mut Editor, text: &mut String| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let p = Theme::Blue.palette();
                editor.show(ui, p, 0, text, Some(&find), false);
            });
            output.textures_delta.clear();
        };
        frame(&mut editor, &mut text);
        editor.step(&ctx, 0, &text, &find, true);
        frame(&mut editor, &mut text);
        frame(&mut editor, &mut text);
        assert_eq!(selected(&ctx, 0, &text), Some("cat"));
        // so Replace changes it, where it used to only move on
        editor.replace(&ctx, 0, &mut text, &find, false);
        frame(&mut editor, &mut text);
        assert_eq!(text, "dog one cat");
        assert_eq!(selected(&ctx, 0, &text), Some("cat"));
    }
}
