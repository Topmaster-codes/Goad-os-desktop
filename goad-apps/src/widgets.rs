// SPDX-License-Identifier: GPL-3.0-or-later
//! The panel, caption and buttons of the Goad-OS look.

use egui::{
    Align2, Color32, Event, FontId, Frame, Key, Margin, Modifiers, Rect, Response, Role, Sense,
    Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};

use crate::Palette;

const ROUND: f32 = 12.0;
const BRACKET: f32 = 16.0;

/// A glass panel with a lit bracket at its top left and bottom right corners,
/// brighter while the pointer is over it. Fills the width it is given.
pub fn panel<R>(ui: &mut Ui, p: Palette, contents: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = Frame::new()
        .fill(p.base)
        .corner_radius(ROUND)
        .inner_margin(Margin::same(10));
    let shown = frame.show(ui, contents);
    let rect = shown.response.rect;
    let lit = ui.rect_contains_pointer(rect);
    brackets(ui, rect, p, lit);
    shown.inner
}

fn brackets(ui: &Ui, rect: Rect, p: Palette, lit: bool) {
    let painter = ui.painter();
    let line = p.accent.gamma_multiply(if lit { 0.8 } else { 0.45 });
    painter.rect_stroke(rect, ROUND, Stroke::new(1.0, line), StrokeKind::Inside);

    let glow = if lit {
        p.bright
    } else {
        p.bright.gamma_multiply(0.6)
    };
    let stroke = Stroke::new(2.0, glow);
    // each bracket follows the rounded corner for a short way along both sides
    for (corner, start) in [(rect.left_top(), 180.0_f32), (rect.right_bottom(), 0.0)] {
        let inward = if start == 180.0 { 1.0 } else { -1.0 };
        let centre = corner + Vec2::splat(inward * ROUND);
        let mut points = vec![egui::pos2(corner.x + inward, corner.y + inward * BRACKET)];
        points.extend((0..=8).map(|step| {
            let angle = (start + step as f32 * 90.0 / 8.0).to_radians();
            centre + (ROUND - 1.0) * Vec2::new(angle.cos(), angle.sin())
        }));
        points.push(egui::pos2(corner.x + inward * BRACKET, corner.y + inward));
        painter.add(egui::Shape::line(points, stroke));
    }
}

/// The frame of a dialog.
pub fn dialog_frame(p: Palette) -> Frame {
    Frame::new()
        .fill(p.base)
        .corner_radius(ROUND)
        .stroke(Stroke::new(1.0, p.accent))
        .inner_margin(Margin::same(16))
}

/// A small spaced heading in capitals.
pub fn caption(ui: &mut Ui, p: Palette, text: &str) {
    let spaced: String = text
        .to_uppercase()
        .chars()
        .flat_map(|letter| [letter, '\u{2009}'])
        .collect();
    ui.label(egui::RichText::new(spaced).size(10.0).color(p.muted));
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// nothing behind it until the pointer is on it
    Bare,
    /// a faint tile that is always there
    Fill,
    /// chosen, or the main button
    On,
}

fn fill(p: Palette, tone: Tone, hovered: bool) -> Color32 {
    let alpha = match (tone, hovered) {
        (Tone::On, false) => 0.62,
        (Tone::On, true) => 0.85,
        (Tone::Fill, false) => 0.18,
        (Tone::Fill, true) => 0.38,
        (Tone::Bare, false) => 0.0,
        (Tone::Bare, true) => 0.3,
    };
    p.accent.gamma_multiply(alpha)
}

/// A borderless button of an exact size, which dips a little when pressed.
/// It never takes the keyboard, so typing goes on where it was.
pub fn button(
    ui: &mut Ui,
    p: Palette,
    text: &str,
    size: Vec2,
    text_size: f32,
    tone: Tone,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::CLICK);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), text));
    let pressed = response.is_pointer_button_down_on();
    let body = if pressed { rect.shrink(1.5) } else { rect };
    let painter = ui.painter();
    painter.rect_filled(body, 6.0, fill(p, tone, response.hovered()));
    let color = if ui.is_enabled() {
        p.ink
    } else {
        p.muted.gamma_multiply(0.5)
    };
    painter.text(
        body.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(text_size),
        color,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A button as wide as its words, for toolbars and dialogs.
pub fn toolbar_button(ui: &mut Ui, p: Palette, text: &str, tone: Tone) -> Response {
    let font = FontId::proportional(12.0);
    let words = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, p.ink)
        .size()
        .x;
    button(ui, p, text, egui::vec2(words + 18.0, 26.0), 12.0, tone)
}

/// Whether this key was pressed with exactly these modifiers, taking the press
/// so that nothing drawn later acts on it.
pub fn shortcut(ui: &Ui, modifiers: Modifiers, key: Key) -> bool {
    ui.input_mut(|input| take_press(&mut input.events, modifiers, key))
}

// Each press carries its own modifiers: after a slow frame, Ctrl may already be
// up again. Exact, so that Ctrl+S is not also Ctrl+Shift+S.
fn take_press(events: &mut Vec<Event>, modifiers: Modifiers, key: Key) -> bool {
    let mut pressed_it = false;
    events.retain(|event| {
        let this = matches!(
            event,
            Event::Key { key: k, pressed: true, modifiers: held, .. }
                if *k == key && held.matches_exact(modifiers)
        );
        pressed_it |= this;
        !this
    });
    pressed_it
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_goes_by_the_modifiers_of_its_own_press() {
        // Ctrl+W, with Ctrl let go again before the frame ran
        let mut events = vec![Event::Key {
            key: Key::W,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL | Modifiers::COMMAND,
        }];
        let shifted = Modifiers::CTRL | Modifiers::SHIFT;
        assert!(!take_press(&mut events, shifted, Key::W));
        assert!(!take_press(&mut events, Modifiers::NONE, Key::W));
        assert!(take_press(&mut events, Modifiers::CTRL, Key::W));
        assert!(events.is_empty());
    }
}
