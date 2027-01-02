// SPDX-License-Identifier: GPL-3.0-or-later
//! Graphs of y = f(x): drag to move, scroll to zoom, point to read values.

use std::collections::HashMap;

use egui::{
    Align2, CentralPanel, Color32, FontId, Frame, Margin, Panel, Pos2, Rect, RichText, ScrollArea,
    Sense, Shape, Stroke, TextEdit, Ui, pos2, vec2,
};
use goad_apps::{Palette, Tone, button, caption, panel, toolbar_button};

use crate::expr::{self, Angle, Env, Expr};

const MAX_FUNCTIONS: usize = 6;
// pixels per unit; far enough in either direction, and still safe arithmetic
const SCALES: std::ops::RangeInclusive<f64> = 1e-6..=1e9;
const START_SCALE: f64 = 50.0;
// wide enough to list the functions beside the plot
const WIDE: f32 = 620.0;

/// Which part of the plane is on screen.
#[derive(Clone, Copy)]
struct View {
    centre: (f64, f64),
    scale: f64,
}

impl View {
    const START: Self = Self {
        centre: (0.0, 0.0),
        scale: START_SCALE,
    };

    fn x(&self, rect: Rect, screen: f32) -> f64 {
        self.centre.0 + f64::from(screen - rect.center().x) / self.scale
    }

    fn y(&self, rect: Rect, screen: f32) -> f64 {
        self.centre.1 - f64::from(screen - rect.center().y) / self.scale
    }

    fn screen(&self, rect: Rect, x: f64, y: f64) -> Pos2 {
        // far off the plot is as good as just off it, and stays finite for the GPU
        let limit = |value: f64| value.clamp(-1e5, 1e5) as f32;
        pos2(
            rect.center().x + limit((x - self.centre.0) * self.scale),
            rect.center().y - limit((y - self.centre.1) * self.scale),
        )
    }

    // zooms so that the point under `at` stays under it
    fn zoom(&mut self, rect: Rect, at: Pos2, factor: f64) {
        let before = (self.x(rect, at.x), self.y(rect, at.y));
        self.scale = (self.scale * factor).clamp(*SCALES.start(), *SCALES.end());
        self.centre.0 += before.0 - self.x(rect, at.x);
        self.centre.1 += before.1 - self.y(rect, at.y);
    }
}

// a round step of 1, 2 or 5 times a power of ten, at least `smallest`
fn step(smallest: f64) -> f64 {
    let magnitude = 10f64.powf(smallest.log10().floor());
    let steps = [1.0, 2.0, 5.0, 10.0];
    let fits = steps.into_iter().find(|step| step * magnitude >= smallest);
    fits.unwrap_or(10.0) * magnitude
}

// whether a curve breaks between two samples rather than being steep there:
// halving the gap shrinks the rise of a continuous function, but not a jump
fn breaks(f: &impl Fn(f64) -> Option<f64>, mut a: (f64, f64), mut b: (f64, f64)) -> bool {
    let first = (b.1 - a.1).abs();
    for _ in 0..24 {
        let middle = (a.0 + b.0) / 2.0;
        let Some(y) = f(middle) else { return true };
        if (y - a.1).abs() > (b.1 - y).abs() {
            b = (middle, y);
        } else {
            a = (middle, y);
        }
        if (b.1 - a.1).abs() < first * 0.25 {
            return false;
        }
    }
    true
}

/// The curve of `f` as unbroken runs of screen points, one sample per pixel.
fn trace(view: View, rect: Rect, f: &impl Fn(f64) -> Option<f64>) -> Vec<Vec<Pos2>> {
    let mut runs: Vec<Vec<Pos2>> = vec![Vec::new()];
    let mut last: Option<(f64, f64)> = None;
    for pixel in 0..=rect.width().ceil() as u32 {
        let x = view.x(rect, rect.left() + pixel as f32);
        let y = f(x);
        let Some(y) = y else {
            runs.push(Vec::new());
            last = None;
            continue;
        };
        if let Some(before) = last {
            // only a rise of more than a few pixels can be a jump worth checking
            if ((y - before.1) * view.scale).abs() > 8.0 && breaks(f, before, (x, y)) {
                runs.push(Vec::new());
            }
        }
        if let Some(run) = runs.last_mut() {
            run.push(view.screen(rect, x, y));
        }
        last = Some((x, y));
    }
    runs.retain(|run| run.len() > 1);
    runs
}

struct Function {
    text: String,
    // the text parsed, and what is wrong with it if it cannot be
    parsed: Option<Result<Expr, String>>,
    colour: usize,
}

impl Function {
    fn new(text: &str, colour: usize) -> Self {
        let mut function = Self {
            text: text.to_owned(),
            parsed: None,
            colour,
        };
        function.read();
        function
    }

    fn read(&mut self) {
        let mut source = self.text.trim();
        // "y = x^2" and "f(x) = x^2" mean the same as "x^2"
        for prefix in ["y", "f(x)"] {
            if let Some(rest) = source.strip_prefix(prefix)
                && let Some(rest) = rest.trim_start().strip_prefix('=')
            {
                source = rest;
            }
        }
        self.parsed = (!source.trim().is_empty()).then(|| expr::parse(source));
    }
}

pub struct Graph {
    functions: Vec<Function>,
    view: View,
    pub angle: Angle,
    // a function just added, whose field should take the keyboard
    focus: Option<usize>,
}

fn colour(p: Palette, index: usize) -> Color32 {
    // the theme's own light color first, then colors that stand apart from it
    [
        p.bright,
        Color32::from_rgb(0xe6, 0xc9, 0x8b),
        Color32::from_rgb(0x9a, 0xd9, 0xbd),
        Color32::from_rgb(0xb0, 0xbe, 0xe8),
        Color32::from_rgb(0xed, 0x89, 0x90),
        p.ink,
    ][index % MAX_FUNCTIONS]
}

impl Graph {
    pub fn new() -> Self {
        Self {
            functions: vec![Function::new("sin(x)", 0)],
            view: View::START,
            angle: Angle::Rad,
            focus: None,
        }
    }

    pub fn show(&mut self, ui: &mut Ui, p: Palette, variables: &HashMap<String, f64>, answer: f64) {
        let frame = Frame::new().inner_margin(Margin::same(8));
        if ui.available_width() >= WIDE {
            Panel::left("functions")
                .exact_size(250.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(frame)
                .show(ui, |ui| self.list(ui, p, variables, answer));
        } else {
            Panel::top("functions-above")
                .exact_size((ui.available_height() * 0.34).min(240.0))
                .resizable(false)
                .show_separator_line(false)
                .frame(frame)
                .show(ui, |ui| self.list(ui, p, variables, answer));
        }
        CentralPanel::default()
            .frame(frame)
            .show(ui, |ui| self.plot(ui, p, variables, answer));
    }

    fn list(&mut self, ui: &mut Ui, p: Palette, variables: &HashMap<String, f64>, answer: f64) {
        ScrollArea::vertical().show(ui, |ui| {
            panel(ui, p, |ui| {
                ui.set_width(ui.available_width());
                caption(ui, p, "Functions of x");
                let mut removed = None;
                for (index, function) in self.functions.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        let (dot, _) = ui.allocate_exact_size(vec2(10.0, 24.0), Sense::hover());
                        ui.painter()
                            .circle_filled(dot.center(), 4.0, colour(p, function.colour));
                        ui.label(RichText::new("y =").color(p.muted));
                        let width = (ui.available_width() - 30.0).max(40.0);
                        let edit = TextEdit::singleline(&mut function.text)
                            .id_salt(("function", function.colour))
                            .char_limit(expr::MAX_LENGTH)
                            .desired_width(width);
                        let response = ui.add(edit);
                        if response.changed() {
                            function.read();
                        }
                        if self.focus == Some(function.colour) {
                            response.request_focus();
                            self.focus = None;
                        }
                        if button(ui, p, "×", vec2(22.0, 22.0), 14.0, Tone::Bare)
                            .on_hover_text("Remove")
                            .clicked()
                        {
                            removed = Some(index);
                        }
                    });
                    // try it at a few places, to report names that mean nothing
                    let wrong = match &function.parsed {
                        Some(Err(error)) => Some(error.clone()),
                        Some(Ok(parsed)) => [0.5, -0.5, 2.0, -2.0, 0.0]
                            .iter()
                            .map(|&x| {
                                let env = Env {
                                    angle: self.angle,
                                    variables,
                                    answer,
                                    x: Some(x),
                                };
                                expr::evaluate(parsed, &env)
                            })
                            .find_map(Result::err)
                            .filter(|error| error.starts_with("I don't know")),
                        None => None,
                    };
                    if let Some(error) = wrong {
                        ui.label(RichText::new(error).size(11.0).color(p.bright));
                    }
                }
                if let Some(index) = removed {
                    self.functions.remove(index);
                }
                ui.horizontal(|ui| {
                    let room = self.functions.len() < MAX_FUNCTIONS;
                    if room && toolbar_button(ui, p, "+ Function", Tone::Fill).clicked() {
                        let free = (0..MAX_FUNCTIONS)
                            .find(|index| self.functions.iter().all(|f| f.colour != *index));
                        self.functions.push(Function::new("", free.unwrap_or(0)));
                        self.focus = free;
                    }
                    if toolbar_button(ui, p, "Reset view", Tone::Bare).clicked() {
                        self.view = View::START;
                    }
                });
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Drag to move, scroll to zoom, double click to reset.\n\
                     Variables set on the calculator work here.",
                )
                .size(11.0)
                .color(p.muted),
            );
        });
    }

    fn plot(&mut self, ui: &mut Ui, p: Palette, variables: &HashMap<String, f64>, answer: f64) {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        if response.dragged() {
            let delta = response.drag_delta();
            self.view.centre.0 -= f64::from(delta.x) / self.view.scale;
            self.view.centre.1 += f64::from(delta.y) / self.view.scale;
        }
        if response.double_clicked() {
            self.view = View::START;
        }
        let pointer = response.hover_pos();
        if let Some(at) = pointer {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            let factor = f64::from((scroll / 200.0).exp() * pinch);
            if factor != 1.0 {
                self.view.zoom(rect, at, factor);
            }
        }

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 12.0, p.base);
        self.grid(&painter, p, rect);

        let view = self.view;
        let angle = self.angle;
        let mut readout = Vec::new();
        for function in &self.functions {
            let Some(Ok(parsed)) = &function.parsed else {
                continue;
            };
            let f = |x: f64| {
                let env = Env {
                    angle,
                    variables,
                    answer,
                    x: Some(x),
                };
                expr::evaluate(parsed, &env).ok()
            };
            let color = colour(p, function.colour);
            for run in trace(view, rect, &f) {
                painter.add(Shape::line(run, Stroke::new(2.0, color)));
            }
            if let Some(at) = pointer
                && let Some(y) = f(view.x(rect, at.x))
            {
                painter.circle_filled(view.screen(rect, view.x(rect, at.x), y), 4.0, color);
                readout.push((color, format!("y = {}", short(y))));
            }
        }

        if let Some(at) = pointer {
            painter.vline(
                at.x,
                rect.y_range(),
                Stroke::new(1.0, p.muted.gamma_multiply(0.4)),
            );
            let mut line = rect.left_top() + vec2(10.0, 8.0);
            let head = (p.ink, format!("x = {}", short(view.x(rect, at.x))));
            for (color, text) in std::iter::once(head).chain(readout) {
                let galley = painter.layout_no_wrap(text, FontId::monospace(13.0), color);
                let behind = Rect::from_min_size(line, galley.size()).expand(3.0);
                painter.rect_filled(behind, 4.0, p.deep.gamma_multiply(0.9));
                let height = galley.size().y;
                painter.galley(line, galley, color);
                line.y += height + 6.0;
            }
        }
        painter.rect_stroke(
            rect,
            12.0,
            Stroke::new(1.0, p.accent.gamma_multiply(0.6)),
            egui::StrokeKind::Inside,
        );
    }

    fn grid(&self, painter: &egui::Painter, p: Palette, rect: Rect) {
        let view = self.view;
        let step = step(70.0 / view.scale);
        let faint = Stroke::new(1.0, p.accent.gamma_multiply(0.22));
        let axis = Stroke::new(1.0, p.muted.gamma_multiply(0.8));
        let origin = view.screen(rect, 0.0, 0.0);
        // labels sit by their axis, or at the edge when it is off screen
        let label_y = (origin.y + 3.0).clamp(rect.top() + 3.0, rect.bottom() - 16.0);
        let label_x = (origin.x - 4.0).clamp(rect.left() + 34.0, rect.right() - 4.0);

        // the lines are counted, as adding a small step to a large number may not move it
        let lines = |low: f64, high: f64| {
            let first = (low / step).ceil();
            let count = ((high / step).floor() - first).clamp(0.0, 200.0) as u32;
            (0..=count).map(move |index| (first + f64::from(index)) * step)
        };
        for x in lines(view.x(rect, rect.left()), view.x(rect, rect.right())) {
            let at = view.screen(rect, x, 0.0).x;
            let zero = x.abs() < step / 2.0;
            painter.vline(at, rect.y_range(), if zero { axis } else { faint });
            if !zero {
                painter.text(
                    pos2(at, label_y),
                    Align2::CENTER_TOP,
                    short(x),
                    FontId::monospace(10.0),
                    p.muted,
                );
            }
        }
        for y in lines(view.y(rect, rect.bottom()), view.y(rect, rect.top())) {
            let at = view.screen(rect, 0.0, y).y;
            let zero = y.abs() < step / 2.0;
            painter.hline(rect.x_range(), at, if zero { axis } else { faint });
            if !zero {
                painter.text(
                    pos2(label_x, at),
                    Align2::RIGHT_CENTER,
                    short(y),
                    FontId::monospace(10.0),
                    p.muted,
                );
            }
        }
    }
}

// six significant digits are enough to read off a graph
fn short(value: f64) -> String {
    let rounded = format!("{value:.5e}").parse().unwrap_or(value);
    expr::format(rounded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect() -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))
    }

    fn runs(source: &str) -> usize {
        let parsed = expr::parse(source).unwrap();
        let variables = HashMap::new();
        let f = |x: f64| {
            let env = Env {
                angle: Angle::Rad,
                variables: &variables,
                answer: 0.0,
                x: Some(x),
            };
            expr::evaluate(&parsed, &env).ok()
        };
        trace(View::START, rect(), &f).len()
    }

    #[test]
    fn curves_break_only_where_the_function_does() {
        // continuous, however steep
        assert_eq!(runs("sin(x)"), 1);
        assert_eq!(runs("100x"), 1);
        assert_eq!(runs("x^7"), 1);
        // the view is 8 units wide: tan jumps at ±π/2, and 1/x at 0
        assert_eq!(runs("tan(x)"), 3);
        assert_eq!(runs("1/x"), 2);
        assert_eq!(runs("floor(x)"), 8);
        // nothing to draw left of zero
        assert_eq!(runs("sqrt(x)"), 1);
        assert_eq!(runs("sqrt(-1)"), 0);
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let mut view = View::START;
        let at = pos2(300.0, 100.0);
        let before = (view.x(rect(), at.x), view.y(rect(), at.y));
        view.zoom(rect(), at, 3.0);
        assert!((view.x(rect(), at.x) - before.0).abs() < 1e-9);
        assert!((view.y(rect(), at.y) - before.1).abs() < 1e-9);
    }

    #[test]
    fn grid_steps_are_round() {
        assert_eq!(step(1.4), 2.0);
        assert_eq!(step(0.3), 0.5);
        assert_eq!(step(70.0), 100.0);
        assert_eq!(step(1.0), 1.0);
    }

    #[test]
    fn a_leading_y_equals_is_allowed() {
        for text in ["x^2", "y = x^2", "f(x)=x^2"] {
            assert!(
                matches!(Function::new(text, 0).parsed, Some(Ok(_))),
                "{text}"
            );
        }
        assert!(Function::new("  ", 0).parsed.is_none());
    }
}
