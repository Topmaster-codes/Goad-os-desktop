// SPDX-License-Identifier: GPL-3.0-or-later
//! Goad-OS Calculator: a scientific calculator with a history, and a graph of
//! functions of x.

mod expr;
mod graph;

use std::collections::HashMap;

use egui::text::{CCursor, CCursorRange};
use egui::text_edit::TextEditState;
use egui::{
    Align, CentralPanel, Context, FontId, Frame, Id, Key, Layout, Margin, Modifiers, Panel,
    RichText, ScrollArea, TextEdit, Ui, Vec2,
};
use goad_apps::{Look, Palette, Tone, button, caption, panel, shortcut, toolbar_button};

use expr::{Angle, Env};
use graph::Graph;

// older entries are dropped from the history
const HISTORY: usize = 200;
// wide enough to put the keys beside the history
const WIDE: f32 = 660.0;
const KEY_ROWS: f32 = 8.0;
const KEY_GAP: f32 = 5.0;

fn main() -> eframe::Result {
    let graph = std::env::args().any(|arg| arg == "--graph");
    goad_apps::run(
        "goad-calc",
        "Goad-OS Calculator",
        [880.0, 660.0],
        [360.0, 560.0],
        move |cc| Calculator::new(&cc.egui_ctx, graph),
    )
}

#[derive(Clone, Copy, PartialEq)]
enum View {
    Keys,
    Graph,
}

struct Entry {
    input: String,
    // "25", or "r = 5" when a variable was set
    shown: String,
    value: f64,
}

/// What a key does.
#[derive(Clone, Copy)]
enum Press {
    Type(&'static str),
    Erase,
    Clear,
    Equals,
    MemoryClear,
    MemoryRecall,
    MemoryAdd,
    MemorySubtract,
    Second,
    Hyperbolic,
}

struct Sheet {
    input: String,
    error: Option<String>,
    history: Vec<Entry>,
    // which entry the Up and Down keys have brought back
    recalled: Option<usize>,
    answer: f64,
    memory: f64,
    variables: HashMap<String, f64>,
    angle: Angle,
}

impl Sheet {
    fn new() -> Self {
        Self {
            input: String::new(),
            error: None,
            history: Vec::new(),
            recalled: None,
            answer: 0.0,
            memory: 0.0,
            variables: HashMap::new(),
            angle: Angle::Deg,
        }
    }

    fn value_of(&self, source: &str) -> Result<f64, String> {
        let env = Env {
            angle: self.angle,
            variables: &self.variables,
            answer: self.answer,
            x: None,
        };
        expr::evaluate(&expr::parse(source)?, &env)
    }

    // "name = expression" sets a variable
    fn assignment(source: &str) -> Option<(&str, &str)> {
        let (name, rest) = source.split_once('=')?;
        let name = name.trim();
        let mut chars = name.chars();
        let starts = chars.next().is_some_and(char::is_alphabetic);
        let goes_on = chars.all(|c| c.is_alphanumeric() || c == '_');
        (starts && goes_on).then_some((name, rest))
    }

    /// Works out the input, adding it to the history, or says what is wrong.
    fn enter(&mut self) {
        // a trailing = is how a pocket calculator is asked for the result
        let source = self.input.trim().trim_end_matches('=').trim().to_owned();
        if source.is_empty() {
            return;
        }
        let result = match Self::assignment(&source) {
            Some((name, _)) if expr::is_reserved(name) => {
                Err(format!("\"{name}\" already means something"))
            }
            Some((name, rest)) => self.value_of(rest).map(|value| {
                self.variables.insert(name.to_owned(), value);
                (format!("{name} = {}", expr::format(value)), value)
            }),
            None => self
                .value_of(&source)
                .map(|value| (expr::format(value), value)),
        };
        match result {
            Ok((shown, value)) => {
                self.answer = value;
                self.history.push(Entry {
                    input: source,
                    shown,
                    value,
                });
                if self.history.len() > HISTORY {
                    self.history.remove(0);
                }
                self.input.clear();
                self.error = None;
                self.recalled = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    // the result so far, shown faintly while typing
    fn preview(&self) -> Option<String> {
        let source = self.input.trim().trim_end_matches('=');
        let source = Self::assignment(source).map_or(source, |(_, rest)| rest);
        // nothing to add to a number on its own
        if source.trim().parse::<f64>().is_ok() {
            return None;
        }
        self.value_of(source).ok().map(expr::format)
    }

    fn recall(&mut self, older: bool) -> bool {
        let last = match self.history.len().checked_sub(1) {
            Some(last) => last,
            None => return false,
        };
        self.recalled = match (self.recalled, older) {
            (None, true) => Some(last),
            (None, false) => return false,
            (Some(at), true) => Some(at.saturating_sub(1)),
            (Some(at), false) if at < last => Some(at + 1),
            (Some(_), false) => None,
        };
        self.input = self
            .recalled
            .map_or_else(String::new, |at| self.history[at].input.clone());
        true
    }
}

struct Calculator {
    look: Look,
    view: View,
    sheet: Sheet,
    second: bool,
    hyperbolic: bool,
    graph: Graph,
}

fn input_id() -> Id {
    Id::unique("calculator-input")
}

// where the caret is, as a range of characters; the end when it has none yet
fn selection(ctx: &Context, text: &str) -> (usize, usize) {
    let end = text.chars().count();
    TextEditState::load(ctx, input_id())
        .and_then(|state| state.cursor.char_range())
        .map_or((end, end), |range| {
            let range = range.as_sorted_char_range();
            (range.start.0.min(end), range.end.0.min(end))
        })
}

fn place_caret(ctx: &Context, at: usize) {
    let mut state = TextEditState::load(ctx, input_id()).unwrap_or_default();
    state
        .cursor
        .set_char_range(Some(CCursorRange::one(CCursor::new(at))));
    state.store(ctx, input_id());
}

fn byte_at(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map_or(text.len(), |(byte, _)| byte)
}

impl Calculator {
    fn new(ctx: &Context, graph: bool) -> Self {
        Self {
            look: Look::new(ctx),
            view: if graph { View::Graph } else { View::Keys },
            sheet: Sheet::new(),
            second: false,
            hyperbolic: false,
            graph: Graph::new(),
        }
    }

    // puts text where the caret is, replacing any selection
    fn type_text(&mut self, ctx: &Context, text: &str) {
        let (start, end) = selection(ctx, &self.sheet.input);
        // an operator on an empty line carries on from the last answer
        let carries_on = self.sheet.input.is_empty()
            && !self.sheet.history.is_empty()
            && matches!(
                text,
                "+" | "*" | "/" | "^" | "×" | "÷" | "²" | "!" | "%" | " mod "
            );
        let text = if carries_on {
            format!("ans{text}")
        } else {
            text.to_owned()
        };
        let from = byte_at(&self.sheet.input, start);
        let to = byte_at(&self.sheet.input, end);
        self.sheet.input.replace_range(from..to, &text);
        place_caret(ctx, start + text.chars().count());
        self.sheet.error = None;
    }

    fn erase(&mut self, ctx: &Context) {
        let (mut start, end) = selection(ctx, &self.sheet.input);
        if start == end {
            start = start.saturating_sub(1);
        }
        let from = byte_at(&self.sheet.input, start);
        let to = byte_at(&self.sheet.input, end);
        self.sheet.input.replace_range(from..to, "");
        place_caret(ctx, start);
        self.sheet.error = None;
    }

    fn press(&mut self, ctx: &Context, press: Press) {
        match press {
            Press::Type(text) => self.type_text(ctx, text),
            Press::Erase => self.erase(ctx),
            Press::Clear => {
                self.sheet.input.clear();
                self.sheet.error = None;
                place_caret(ctx, 0);
            }
            Press::Equals => self.sheet.enter(),
            Press::MemoryClear => self.sheet.memory = 0.0,
            Press::MemoryRecall => {
                let value = expr::format(self.sheet.memory);
                let value = if self.sheet.memory < 0.0 {
                    format!("({value})")
                } else {
                    value
                };
                self.type_text(ctx, &value);
            }
            Press::MemoryAdd | Press::MemorySubtract => {
                // what is typed, or failing that the last answer
                let value = if self.sheet.input.trim().is_empty() {
                    Ok(self.sheet.answer)
                } else {
                    self.sheet.value_of(&self.sheet.input)
                };
                match value {
                    Ok(value) if matches!(press, Press::MemoryAdd) => self.sheet.memory += value,
                    Ok(value) => self.sheet.memory -= value,
                    Err(error) => self.sheet.error = Some(error),
                }
            }
            Press::Second => self.second = !self.second,
            Press::Hyperbolic => self.hyperbolic = !self.hyperbolic,
        }
    }

    fn header(&mut self, ui: &mut Ui, p: Palette) {
        ui.horizontal(|ui| {
            for (view, name) in [(View::Keys, "Calculator"), (View::Graph, "Graph")] {
                let tone = if self.view == view {
                    Tone::On
                } else {
                    Tone::Bare
                };
                if toolbar_button(ui, p, name, tone).clicked() {
                    self.view = view;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // the graph starts in radians, where the calculator starts in degrees
                let angle = match self.view {
                    View::Keys => &mut self.sheet.angle,
                    View::Graph => &mut self.graph.angle,
                };
                for (unit, name) in [
                    (Angle::Grad, "GRAD"),
                    (Angle::Rad, "RAD"),
                    (Angle::Deg, "DEG"),
                ] {
                    let tone = if *angle == unit {
                        Tone::Fill
                    } else {
                        Tone::Bare
                    };
                    if toolbar_button(ui, p, name, tone).clicked() {
                        *angle = unit;
                    }
                }
            });
        });
    }

    fn keys(&self) -> [[(&'static str, Press); 5]; KEY_ROWS as usize] {
        use Press::{Clear, Erase, Type};
        let trig: [(&str, Press); 3] = match (self.second, self.hyperbolic) {
            (false, false) => [
                ("sin", Type("sin(")),
                ("cos", Type("cos(")),
                ("tan", Type("tan(")),
            ],
            (true, false) => [
                ("asin", Type("asin(")),
                ("acos", Type("acos(")),
                ("atan", Type("atan(")),
            ],
            (false, true) => [
                ("sinh", Type("sinh(")),
                ("cosh", Type("cosh(")),
                ("tanh", Type("tanh(")),
            ],
            (true, true) => [
                ("asinh", Type("asinh(")),
                ("acosh", Type("acosh(")),
                ("atanh", Type("atanh(")),
            ],
        };
        let powers: [(&str, Press); 4] = if self.second {
            [
                ("eˣ", Type("e^")),
                ("10ˣ", Type("10^")),
                ("∛", Type("cbrt(")),
                ("x³", Type("³")),
            ]
        } else {
            [
                ("ln", Type("ln(")),
                ("log", Type("log(")),
                ("√", Type("√(")),
                ("x²", Type("²")),
            ]
        };
        let [sin, cos, tan] = trig;
        let [ln, log, root, square] = powers;
        let (choose, choose_name) = if self.second {
            (Type("npr("), "nPr")
        } else {
            (Type("ncr("), "nCr")
        };
        [
            [
                ("2nd", Press::Second),
                ("hyp", Press::Hyperbolic),
                sin,
                cos,
                tan,
            ],
            [ln, log, root, square, ("xʸ", Type("^"))],
            [
                ("π", Type("π")),
                ("e", Type("e")),
                ("(", Type("(")),
                (")", Type(")")),
                (",", Type(", ")),
            ],
            [
                ("n!", Type("!")),
                (choose_name, choose),
                ("mod", Type(" mod ")),
                ("|x|", Type("abs(")),
                ("1/x", Type("^-1")),
            ],
            [
                ("MC", Press::MemoryClear),
                ("MR", Press::MemoryRecall),
                ("M+", Press::MemoryAdd),
                ("M−", Press::MemorySubtract),
                ("⌫", Erase),
            ],
            [
                ("7", Type("7")),
                ("8", Type("8")),
                ("9", Type("9")),
                ("÷", Type("÷")),
                ("C", Clear),
            ],
            [
                ("4", Type("4")),
                ("5", Type("5")),
                ("6", Type("6")),
                ("×", Type("×")),
                ("%", Type("%")),
            ],
            [
                ("1", Type("1")),
                ("2", Type("2")),
                ("3", Type("3")),
                ("−", Type("-")),
                ("ans", Type("ans")),
            ],
        ]
    }

    fn keypad(&mut self, ui: &mut Ui, p: Palette) {
        // the digits' last row is below the grid, with a wide equals key
        let width = (ui.available_width() - KEY_GAP * 4.0) / 5.0;
        let height =
            ((ui.available_height() - KEY_GAP * KEY_ROWS) / (KEY_ROWS + 1.0)).clamp(26.0, 64.0);
        ui.spacing_mut().item_spacing = Vec2::splat(KEY_GAP);
        let size = Vec2::new(width, height);
        let mut pressed = None;
        for row in self.keys() {
            ui.horizontal(|ui| {
                for (name, press) in row {
                    let digit = name.len() == 1 && name.as_bytes()[0].is_ascii_digit();
                    let tone = match press {
                        Press::Second if self.second => Tone::On,
                        Press::Hyperbolic if self.hyperbolic => Tone::On,
                        _ if digit => Tone::Fill,
                        _ => Tone::Bare,
                    };
                    let text_size = if digit { 18.0 } else { 14.0 };
                    if button(ui, p, name, size, text_size, tone).clicked() {
                        pressed = Some(press);
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            if button(ui, p, "0", size, 18.0, Tone::Fill).clicked() {
                pressed = Some(Press::Type("0"));
            }
            for (name, text) in [(".", "."), ("EE", "e"), ("+", "+")] {
                let tone = if name == "." { Tone::Fill } else { Tone::Bare };
                if button(ui, p, name, size, 16.0, tone).clicked() {
                    pressed = Some(Press::Type(text));
                }
            }
            if button(ui, p, "=", size, 20.0, Tone::On).clicked() {
                pressed = Some(Press::Equals);
            }
        });
        if let Some(press) = pressed {
            self.press(ui.ctx(), press);
        }
    }

    fn display(&mut self, ui: &mut Ui, p: Palette) {
        panel(ui, p, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                caption(ui, p, "Expression");
                if self.sheet.memory != 0.0 {
                    ui.label(
                        RichText::new(format!("M {}", expr::format(self.sheet.memory)))
                            .size(10.0)
                            .color(p.bright),
                    );
                }
            });

            let was_empty = self.sheet.input.is_empty();
            let response = ui.add(
                TextEdit::singleline(&mut self.sheet.input)
                    .id(input_id())
                    .font(FontId::monospace(24.0))
                    .hint_text(RichText::new("0").size(24.0))
                    .frame(Frame::NONE)
                    .margin(Margin::ZERO)
                    .char_limit(expr::MAX_LENGTH)
                    .desired_width(f32::INFINITY),
            );
            if response.changed() {
                self.sheet.error = None;
                self.sheet.recalled = None;
                // typed operators carry on from the answer, as the keys do
                if was_empty
                    && !self.sheet.history.is_empty()
                    && matches!(self.sheet.input.as_str(), "+" | "*" | "/" | "^" | "!" | "%")
                {
                    self.sheet.input.insert_str(0, "ans");
                    place_caret(ui.ctx(), self.sheet.input.chars().count());
                }
            }
            // the input is where typing goes, unless something else is being clicked
            if ui.memory(|memory| memory.focused().is_none()) {
                response.request_focus();
            }

            let (text, color) = match (&self.sheet.error, self.sheet.preview()) {
                (Some(error), _) => (error.clone(), p.bright),
                (None, Some(preview)) => (format!("= {preview}"), p.muted),
                (None, None) => (" ".to_owned(), p.muted),
            };
            ui.label(RichText::new(text).size(15.0).color(color));
        });
    }

    fn history(&mut self, ui: &mut Ui, p: Palette) {
        ui.horizontal(|ui| {
            caption(ui, p, "History");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !self.sheet.history.is_empty() {
                    if toolbar_button(ui, p, "Clear", Tone::Bare).clicked() {
                        self.sheet.history.clear();
                        self.sheet.recalled = None;
                    }
                    if toolbar_button(ui, p, "Copy result", Tone::Bare).clicked() {
                        ui.ctx().copy_text(expr::format(self.sheet.answer));
                    }
                }
            });
        });

        let mut insert = None;
        ScrollArea::vertical()
            .auto_shrink(false)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                if self.sheet.history.is_empty() {
                    ui.label(
                        RichText::new("Type a sum and press Enter.\nr = 5 sets a variable.")
                            .color(p.muted),
                    );
                }
                for entry in &self.sheet.history {
                    let line = |text: &str, size: f32, color| {
                        egui::Label::new(RichText::new(text).size(size).color(color))
                            .wrap()
                            .sense(egui::Sense::CLICK)
                    };
                    ui.with_layout(Layout::top_down(Align::Max), |ui| {
                        if ui
                            .add(line(&entry.input, 13.0, p.muted))
                            .on_hover_text("Edit this again")
                            .clicked()
                        {
                            insert = Some((entry.input.clone(), true));
                        }
                        if ui
                            .add(line(&entry.shown, 19.0, p.ink))
                            .on_hover_text("Use this result")
                            .clicked()
                        {
                            let value = expr::format(entry.value);
                            let value = if entry.value < 0.0 {
                                format!("({value})")
                            } else {
                                value
                            };
                            insert = Some((value, false));
                        }
                    });
                    ui.add_space(4.0);
                }
            });

        match insert {
            Some((text, true)) => {
                place_caret(ui.ctx(), text.chars().count());
                self.sheet.input = text;
                self.sheet.error = None;
            }
            Some((text, false)) => self.type_text(ui.ctx(), &text),
            None => {}
        }
    }

    // taken before the input sees them
    fn keyboard(&mut self, ui: &Ui) {
        if shortcut(ui, Modifiers::NONE, Key::Enter) {
            self.sheet.enter();
        }
        if shortcut(ui, Modifiers::NONE, Key::Escape) {
            self.press(ui.ctx(), Press::Clear);
        }
        for (key, older) in [(Key::ArrowUp, true), (Key::ArrowDown, false)] {
            if shortcut(ui, Modifiers::NONE, key) && self.sheet.recall(older) {
                place_caret(ui.ctx(), self.sheet.input.chars().count());
            }
        }
    }

    fn calculator(&mut self, ui: &mut Ui, p: Palette) {
        self.keyboard(ui);
        let bare = Frame::new().inner_margin(Margin::same(8));
        if ui.available_width() >= WIDE {
            let keys = (ui.available_width() * 0.52).min(460.0);
            Panel::right("keys")
                .exact_size(keys)
                .resizable(false)
                .show_separator_line(false)
                .frame(bare)
                .show(ui, |ui| self.keypad(ui, p));
            CentralPanel::default().frame(bare).show(ui, |ui| {
                Panel::bottom("display-wide")
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(Frame::NONE)
                    .show(ui, |ui| self.display(ui, p));
                self.history(ui, p);
            });
        } else {
            let keys = (ui.available_height() * 0.62).min(470.0);
            Panel::bottom("keys-below")
                .exact_size(keys)
                .resizable(false)
                .show_separator_line(false)
                .frame(bare)
                .show(ui, |ui| self.keypad(ui, p));
            CentralPanel::default().frame(bare).show(ui, |ui| {
                Panel::bottom("display-narrow")
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(Frame::NONE)
                    .show(ui, |ui| self.display(ui, p));
                self.history(ui, p);
            });
        }
    }
}

impl eframe::App for Calculator {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.look.follow(ui.ctx());
        let p = self.look.palette();

        for (key, view) in [(Key::Num1, View::Keys), (Key::Num2, View::Graph)] {
            if shortcut(ui, Modifiers::CTRL, key) {
                self.view = view;
            }
        }
        if shortcut(ui, Modifiers::CTRL, Key::Q) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }

        let bar = Frame::new()
            .fill(p.deep)
            .inner_margin(Margin::symmetric(8, 6));
        Panel::top("header")
            .resizable(false)
            .show_separator_line(false)
            .frame(bar)
            .show(ui, |ui| self.header(ui, p));
        CentralPanel::default()
            .frame(Frame::new().fill(p.deep))
            .show(ui, |ui| match self.view {
                View::Keys => self.calculator(ui, p),
                View::Graph => {
                    let sheet = &self.sheet;
                    self.graph.show(ui, p, &sheet.variables, sheet.answer);
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entered(sheet: &mut Sheet, input: &str) -> Option<String> {
        sheet.input = input.into();
        sheet.enter();
        sheet
            .error
            .is_none()
            .then(|| sheet.history.last().unwrap().shown.clone())
    }

    #[test]
    fn answers_and_variables_carry_over() {
        let mut sheet = Sheet::new();
        assert_eq!(entered(&mut sheet, "6*7=").as_deref(), Some("42"));
        assert_eq!(entered(&mut sheet, "ans+1").as_deref(), Some("43"));
        assert_eq!(entered(&mut sheet, "r = 2").as_deref(), Some("r = 2"));
        assert_eq!(
            entered(&mut sheet, "π r^2").as_deref(),
            Some("12.5663706144")
        );
        assert_eq!(sheet.history.len(), 4);
    }

    #[test]
    fn a_mistake_keeps_the_input_and_the_answer() {
        let mut sheet = Sheet::new();
        entered(&mut sheet, "5");
        assert_eq!(entered(&mut sheet, "1/0"), None);
        assert_eq!(sheet.input, "1/0");
        assert_eq!(sheet.answer, 5.0);
        assert_eq!(sheet.history.len(), 1);
        assert_eq!(entered(&mut sheet, "pi = 3"), None);
    }

    #[test]
    fn up_and_down_walk_the_history() {
        let mut sheet = Sheet::new();
        assert!(!sheet.recall(true));
        entered(&mut sheet, "1+1");
        entered(&mut sheet, "2+2");
        sheet.recall(true);
        assert_eq!(sheet.input, "2+2");
        sheet.recall(true);
        sheet.recall(true);
        assert_eq!(sheet.input, "1+1");
        sheet.recall(false);
        assert_eq!(sheet.input, "2+2");
        sheet.recall(false);
        assert_eq!(sheet.input, "");
    }
}
