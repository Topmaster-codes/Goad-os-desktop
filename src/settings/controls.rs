// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings menu's controls: rows with a label and a reset, segmented choices,
//! switches, sliders, steppers and the button that opens a list.

use std::rc::Rc;

use amane::{
    Canvas, Cap, Center, Color, Column, Cursor, End, Gradient, Padding, Path, Rectangle, Row,
    Shadow, Shape, Stack, Start, Weight, Widget,
};

use crate::bounce::{self, Id, pressable};
use crate::ui;
use crate::{accent, label, palette};

pub const ROW_HEIGHT: f32 = 34.0;
pub const HINTED_ROW_HEIGHT: f32 = 40.0;
const RESET_WIDTH: f32 = 18.0;
const GAP: f32 = 10.0;

// the colors the controls share
pub fn line() -> Color {
    accent(140)
}

pub fn fill() -> Color {
    accent(71)
}

pub fn fill_hovered() -> Color {
    accent(112)
}

pub fn on() -> Color {
    accent(217)
}

pub fn well() -> Color {
    let deep = palette().deep;
    Color::rgba(deep.red(), deep.green(), deep.blue(), 140)
}

// text cut to what fits in `width`
pub fn fitted(text: &str, size: f32, width: f32) -> String {
    let room = (width / (size * ui::ADVANCE)).floor().max(1.0) as usize;
    if text.chars().count() <= room {
        return text.to_owned();
    }
    let mut short: String = text.chars().take(room.saturating_sub(1)).collect();
    short.push('…');
    short
}

// a part of the page: a small heading over its rows
pub fn caption(text: &str) -> Box<dyn Widget> {
    Box::new(
        Rectangle::new()
            .width(ui::caption_width(text))
            .height(24.0)
            .padding(Padding {
                top: 8.0,
                right: 0.0,
                bottom: 2.0,
                left: 0.0,
            })
            .align_child(Start, Center)
            .child(ui::caption(text, palette().muted)),
    )
}

pub struct Reset {
    pub id: Id,
    pub changed: bool,
    pub act: Rc<dyn Fn()>,
}

impl Reset {
    pub fn new(id: Id, changed: bool, act: impl Fn() + 'static) -> Option<Self> {
        Some(Self {
            id,
            changed,
            act: Rc::new(act),
        })
    }
}

// One setting: its name (and a line about it) on the left, its control on the right,
// and the arrow that puts its default back.
pub fn row(
    width: f32,
    name: &str,
    hint: &str,
    locked: bool,
    (control_width, control): (f32, Rectangle),
    reset: Option<Reset>,
) -> Box<dyn Widget> {
    let height = if hint.is_empty() {
        ROW_HEIGHT
    } else {
        HINTED_ROW_HEIGHT
    };
    let trailing = if reset.is_some() {
        RESET_WIDTH + GAP
    } else {
        0.0
    };
    let room = width - control_width - GAP - trailing;
    let lock_width = if locked { 17.0 } else { 0.0 };
    let mut title: Vec<Box<dyn Widget>> = vec![Box::new(label(
        fitted(name, 12.0, room - lock_width),
        12.0,
        palette().ink,
    ))];
    if locked {
        title.push(Box::new(lock(palette().muted)));
    }
    let mut lines: Vec<Box<dyn Widget>> = vec![Box::new(Row::new(title).gap(6.0).align(Center))];
    if !hint.is_empty() {
        lines.push(Box::new(label(
            fitted(hint, 10.0, room),
            10.0,
            palette().muted,
        )));
    }
    let words = Rectangle::new()
        .width(room)
        .height(height)
        .align_child(Start, Center)
        .clip()
        .child(Column::new(lines).gap(2.0));
    let control = Rectangle::new()
        .width(control_width)
        .height(height)
        .align_child(End, Center)
        .child(control);
    let mut parts: Vec<Box<dyn Widget>> = vec![Box::new(words), Box::new(control)];
    if let Some(reset) = reset {
        parts.push(Box::new(reset_button(reset)));
    }
    Box::new(
        Rectangle::new()
            .width(width)
            .height(height)
            .align_child(Start, Center)
            .child(Row::new(parts).gap(GAP).align(Center)),
    )
}

fn reset_button(reset: Reset) -> Rectangle {
    let alpha = if reset.changed { 1.0 } else { 0.25 };
    let color = ui::bright(alpha);
    let arrow = Path::new()
        .move_to(3.6, 5.2)
        .arc(8.0, 8.0, 5.2, 302.0, 288.0);
    let head = Path::new()
        .move_to(2.6, 1.9)
        .line_to(3.2, 5.6)
        .line_to(6.9, 5.1);
    let icon = Canvas::new().width(14.0).height(14.0).shapes(vec![
        Box::new(arrow.stroke(1.3, color).cap(Cap::Round)),
        Box::new(head.stroke(1.3, color).cap(Cap::Round)),
    ]);
    let body = Rectangle::new()
        .width(RESET_WIDTH)
        .height(22.0)
        .radius(ui::ROUND)
        .align_child(Center, Center)
        .child(icon);
    if !reset.changed {
        return body;
    }
    let body = if bounce::is_hovered(reset.id) {
        body.fill(fill())
    } else {
        body
    };
    let act = reset.act;
    pressable(body, reset.id, 0.15, move || act())
}

pub fn lock(color: Color) -> Canvas {
    let shackle = Path::new()
        .move_to(3.4, 5.0)
        .line_to(3.4, 3.8)
        .arc(5.5, 3.8, 2.1, 270.0, 180.0)
        .line_to(7.6, 5.0);
    let body = Path::new()
        .move_to(2.0, 5.0)
        .line_to(9.0, 5.0)
        .line_to(9.0, 10.0)
        .line_to(2.0, 10.0)
        .close();
    Canvas::new().width(11.0).height(11.0).shapes(vec![
        Box::new(shackle.stroke(1.1, color)),
        Box::new(body.stroke(1.1, color)),
    ])
}

fn segment_width(text: &str) -> f32 {
    ui::text_width(text, 11.0) + 18.0
}

// A few choices side by side, the chosen one lit.
pub fn seg(
    id: &'static str,
    options: &[&str],
    chosen: Option<usize>,
    pick: impl Fn(usize) + 'static,
) -> (f32, Rectangle) {
    let pick = Rc::new(pick);
    let mut width = 4.0 + options.len().saturating_sub(1) as f32 * 2.0;
    let mut cells: Vec<Box<dyn Widget>> = Vec::new();
    for (index, text) in options.iter().enumerate() {
        let cell_width = segment_width(text);
        width += cell_width;
        let is_on = chosen == Some(index);
        let color = if is_on { Color::WHITE } else { palette().muted };
        let mut words = label(*text, 11.0, color);
        if is_on {
            words = words.weight(Weight::SemiBold);
        }
        let key = (id, index as u32);
        let background = if is_on {
            on()
        } else if bounce::is_hovered(key) {
            fill()
        } else {
            Color::TRANSPARENT
        };
        let cell = Rectangle::new()
            .width(cell_width)
            .height(22.0)
            .radius(5.0)
            .fill(background)
            .align_child(Center, Center)
            .child(words);
        let pick = Rc::clone(&pick);
        cells.push(Box::new(pressable(cell, key, 0.06, move || pick(index))));
    }
    let body = Rectangle::new()
        .width(width)
        .height(26.0)
        .radius(7.0)
        .border(1.0, line())
        .align_child(Center, Center)
        .child(Row::new(cells).gap(2.0).align(Center));
    (width, body)
}

pub fn toggle(id: Id, value: bool, flip: impl Fn() + 'static) -> (f32, Rectangle) {
    let knob = if value {
        Rectangle::new()
            .width(12.0)
            .height(12.0)
            .radius(6.0)
            .fill(Color::WHITE)
            .shadow(Shadow::drop(palette().bright).blur(8.0).opacity(0.7))
    } else {
        Rectangle::new()
            .width(12.0)
            .height(12.0)
            .radius(6.0)
            .fill(palette().muted)
    };
    let knob = Rectangle::new()
        .width(12.0)
        .height(12.0)
        .translate(if value { 19.0 } else { 3.0 }, 0.0)
        .child(knob);
    let body = Rectangle::new()
        .width(34.0)
        .height(18.0)
        .radius(9.0)
        .fill(if value { on() } else { ui::bright(0.2) })
        .align_child(Start, Center)
        .child(knob);
    (34.0, pressable(body, id, 0.1, flip))
}

// A track with a knob, and the value in figures after it. `change` hears the new
// value, already rounded to `step`, while the knob is dragged.
pub fn slider(
    width: f32,
    value: f64,
    (least, most, step): (f64, f64, f64),
    shown: String,
    change: impl Fn(f64) + 'static,
) -> (f32, Rectangle) {
    const TRACK: f32 = 3.0;
    const KNOB: f32 = 11.0;
    const FIGURES: f32 = 44.0;

    let share = ((value - least) / (most - least)).clamp(0.0, 1.0) as f32;
    let filled = width * share;
    let level = Rectangle::new()
        .width(filled)
        .height(TRACK)
        .radius(TRACK / 2.0)
        .fill(Gradient::linear(
            90.0,
            [(0.0, palette().accent), (1.0, palette().bright)],
        ));
    let track = Rectangle::new()
        .width(width)
        .height(TRACK)
        .radius(TRACK / 2.0)
        .fill(ui::bright(0.2))
        .child(level);
    let line = Rectangle::new()
        .width(width)
        .height(22.0)
        .align_child(Start, Center)
        .child(track);
    let knob = Rectangle::new()
        .width(KNOB)
        .height(KNOB)
        .radius(KNOB / 2.0)
        .fill(palette().bright)
        .shadow(Shadow::drop(palette().bright).blur(10.0).opacity(0.8));
    let handle = Rectangle::new()
        .width(width)
        .height(22.0)
        .align_child(Start, Center)
        .child(
            Rectangle::new()
                .width(KNOB)
                .height(KNOB)
                .translate(filled - KNOB / 2.0, 0.0)
                .child(knob),
        );
    let grip = Rectangle::new()
        .width(width)
        .height(22.0)
        .cursor(Cursor::Pointer)
        .child(Stack::new(vec![Box::new(line), Box::new(handle)]))
        .on_drag(move |point| {
            let share = f64::from((point.x / width).clamp(0.0, 1.0));
            change(snapped(least + share * (most - least), least, most, step));
        });
    let figures = Rectangle::new()
        .width(FIGURES)
        .height(22.0)
        .align_child(End, Center)
        .child(label(shown, 11.0, palette().ink));
    let total = width + 8.0 + FIGURES;
    let body = Rectangle::new()
        .width(total)
        .height(22.0)
        .child(Row::new(vec![Box::new(grip), Box::new(figures)]).gap(8.0));
    (total, body)
}

// `value` on the nearest step from `least`, without the dust floats leave behind
pub fn snapped(value: f64, least: f64, most: f64, step: f64) -> f64 {
    let stepped = least + ((value - least) / step).round() * step;
    (stepped.clamp(least, most) * 1000.0).round() / 1000.0
}

fn square(id: Id, text: &'static str, act: impl Fn() + 'static) -> Rectangle {
    let body = Rectangle::new()
        .width(22.0)
        .height(22.0)
        .radius(ui::ROUND)
        .fill(if bounce::is_hovered(id) {
            fill_hovered()
        } else {
            fill()
        })
        .align_child(Center, Center)
        .child(label(text, 13.0, palette().ink));
    pressable(body, id, 0.12, act)
}

// a whole number with a button either side
pub fn stepper(
    id: &'static str,
    value: i64,
    (least, most): (i64, i64),
    change: impl Fn(i64) + 'static,
) -> (f32, Rectangle) {
    let change = Rc::new(change);
    let down = Rc::clone(&change);
    let figures = Rectangle::new()
        .width(40.0)
        .height(22.0)
        .align_child(Center, Center)
        .child(label(value.to_string(), 11.0, palette().ink));
    let parts: Vec<Box<dyn Widget>> = vec![
        Box::new(square((id, 0), "−", move || down((value - 1).max(least)))),
        Box::new(figures),
        Box::new(square((id, 1), "+", move || change((value + 1).min(most)))),
    ];
    let body = Rectangle::new()
        .width(84.0)
        .height(22.0)
        .child(Row::new(parts).align(Center));
    (84.0, body)
}

// the button that stands for a choice from a list, with what is chosen on it
pub fn select(id: Id, width: f32, chosen: &str, open: impl Fn() + 'static) -> (f32, Rectangle) {
    let chevron = Path::new()
        .move_to(1.0, 3.0)
        .line_to(5.0, 7.0)
        .line_to(9.0, 3.0);
    let chevron = Canvas::new().width(10.0).height(10.0).shapes(vec![Box::new(
        chevron.stroke(1.3, palette().muted).cap(Cap::Round),
    )]);
    let words = Rectangle::new()
        .width(width - 18.0 - 16.0)
        .height(24.0)
        .align_child(Start, Center)
        .child(label(
            fitted(chosen, 11.0, width - 34.0),
            11.0,
            palette().ink,
        ));
    let body = Rectangle::new()
        .width(width)
        .height(24.0)
        .radius(ui::ROUND)
        .fill(if bounce::is_hovered(id) {
            fill_hovered()
        } else {
            fill()
        })
        .padding(Padding {
            top: 0.0,
            right: 9.0,
            bottom: 0.0,
            left: 9.0,
        })
        .align_child(Center, Center)
        .child(
            Row::new(vec![Box::new(words), Box::new(chevron)])
                .gap(6.0)
                .align(Center),
        );
    (width, pressable(body, id, 0.04, open))
}

// a plain button with words on it
pub fn button(
    id: Id,
    text: &str,
    size: f32,
    strong: bool,
    act: impl Fn() + 'static,
) -> (f32, Rectangle) {
    let width = ui::text_width(text, size) + 20.0;
    let background = match (strong, bounce::is_hovered(id)) {
        (true, _) => on(),
        (false, true) => fill_hovered(),
        (false, false) => fill(),
    };
    let body = Rectangle::new()
        .width(width)
        .height(size + 12.0)
        .radius(ui::ROUND)
        .fill(background)
        .align_child(Center, Center)
        .child(label(
            text.to_owned(),
            size,
            if strong { Color::WHITE } else { palette().ink },
        ));
    (width, pressable(body, id, 0.06, act))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliders_land_on_their_steps() {
        assert_eq!(snapped(0.73, 0.25, 1.0, 0.05), 0.75);
        assert_eq!(snapped(2.0, 0.25, 1.0, 0.05), 1.0);
        assert_eq!(snapped(-0.04, -1.0, 1.0, 0.1), 0.0);
        assert_eq!(snapped(237.0, 0.0, 1000.0, 50.0), 250.0);
    }

    #[test]
    fn long_names_are_cut_to_fit() {
        assert_eq!(fitted("Gaps", 12.0, 200.0), "Gaps");
        assert_eq!(fitted("abcdefgh", 10.0, 30.0), "abcd…");
    }
}
