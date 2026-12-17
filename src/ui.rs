// SPDX-License-Identifier: GPL-3.0-or-later
//! The small parts of the look: line icons, spaced captions, the tick rule, the
//! lit dot, count badges and the borderless buttons.

use amane::{
    Canvas, Cap, Center, Circle, Color, Path, Rectangle, Row, Shadow, Shape, Weight, Widget,
};

use crate::bounce::{self, Id, pressable};
use crate::{accent, label, palette};

// the corners of a button
pub const ROUND: f32 = 6.0;
// JetBrains Mono's advance, as a share of the text size
pub const ADVANCE: f32 = 0.6;
pub const TICKS_HEIGHT: f32 = 8.0;
pub const DOT: f32 = 6.0;
pub const ICON: f32 = 16.0;
// the space between a caption's letters
const SPACING: f32 = 1.6;
const CAPTION_SIZE: f32 = 10.0;

// the theme's light color, as solid as `alpha` (0 to 1)
pub fn bright(alpha: f32) -> Color {
    let color = palette().bright;
    let alpha = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::rgba(color.red(), color.green(), color.blue(), alpha)
}

pub fn text_width(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * size * ADVANCE
}

// text with `gap` between its letters, which Text cannot do by itself
pub fn spaced(text: &str, size: f32, color: Color, gap: f32) -> Row {
    let letters: Vec<Box<dyn Widget>> = text
        .chars()
        .map(|letter| {
            if letter == ' ' {
                Box::new(Rectangle::new().width(size * ADVANCE).height(0.0)) as Box<dyn Widget>
            } else {
                Box::new(label(letter.to_string(), size, color)) as Box<dyn Widget>
            }
        })
        .collect();
    Row::new(letters).gap(gap).align(Center)
}

// a small heading in capitals
pub fn caption(text: &str, color: Color) -> Row {
    spaced(&text.to_uppercase(), CAPTION_SIZE, color, SPACING)
}

pub fn caption_width(text: &str) -> f32 {
    let letters = text.chars().count();
    text_width(text, CAPTION_SIZE) + letters.saturating_sub(1) as f32 * SPACING
}

// the rule under a panel's heading: a long tick every fifth one
pub fn ticks(width: f32) -> Canvas {
    let mut long = Path::new();
    let mut short = Path::new();
    for index in 0..(width / 8.0).ceil() as u32 {
        let x = index as f32 * 8.0 + 0.5;
        if index % 5 == 0 {
            long = long.move_to(x, 0.0).line_to(x, TICKS_HEIGHT);
        } else {
            short = short
                .move_to(x, TICKS_HEIGHT / 2.0)
                .line_to(x, TICKS_HEIGHT);
        }
    }
    Canvas::new().width(width).height(TICKS_HEIGHT).shapes(vec![
        Box::new(long.stroke(1.0, bright(0.55))),
        Box::new(short.stroke(1.0, bright(0.28))),
    ])
}

// the small lit dot in front of a heading
pub fn dot() -> Rectangle {
    Rectangle::new()
        .width(DOT)
        .height(DOT)
        .radius(DOT / 2.0)
        .fill(palette().bright)
        .shadow(Shadow::drop(palette().bright).blur(8.0).opacity(0.9))
}

pub fn badge_width(text: &str) -> f32 {
    (text_width(text, 10.0) + 8.0).max(16.0)
}

// a count on the theme's light color
pub fn badge(text: String) -> Rectangle {
    Rectangle::new()
        .width(badge_width(&text))
        .height(16.0)
        .radius(4.0)
        .fill(palette().bright)
        .align_child(Center, Center)
        .child(label(text, 10.0, palette().deep).weight(Weight::SemiBold))
}

pub const DIVIDER_WIDTH: f32 = 9.0;

// the upright line between two groups in the bar
pub fn divider() -> Rectangle {
    Rectangle::new()
        .width(DIVIDER_WIDTH)
        .height(14.0)
        .align_child(Center, Center)
        .child(Rectangle::new().width(1.0).height(14.0).fill(bright(0.18)))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    // nothing behind it until the pointer is on it
    Bare,
    // a faint tile that is always there
    Fill,
    // chosen
    On,
}

impl Tone {
    pub fn fill(self, hovered: bool) -> Color {
        match (self, hovered) {
            (Self::On, _) => accent(140),
            (Self::Fill, true) => accent(92),
            (Self::Fill, false) => accent(41),
            (Self::Bare, true) => accent(77),
            (Self::Bare, false) => Color::TRANSPARENT,
        }
    }
}

// a button's tile, lit while the pointer is on the button called `id`
pub fn tile(rectangle: Rectangle, id: Id, tone: Tone) -> Rectangle {
    rectangle
        .fill(tone.fill(bounce::is_hovered(id)))
        .radius(ROUND)
}

// a borderless button that lights and bounces
pub fn press(
    rectangle: Rectangle,
    id: Id,
    tone: Tone,
    growth: f32,
    on_click: impl Fn() + 'static,
) -> Rectangle {
    pressable(tile(rectangle, id, tone), id, growth, on_click)
}

#[derive(Clone, Copy)]
pub enum Icon {
    Wifi,
    Ethernet,
    Speaker,
    SpeakerOff,
    Power,
    Screen,
    Previous,
    Play,
    Pause,
    Next,
    Calendar,
    Bell,
    Mixer,
    Sliders,
}

// a box with rounded corners, as an outline
fn boxed(x: f32, y: f32, width: f32, height: f32, round: f32) -> Path {
    let (right, bottom) = (x + width, y + height);
    Path::new()
        .move_to(x + round, y)
        .line_to(right - round, y)
        .arc(right - round, y + round, round, 0.0, 90.0)
        .line_to(right, bottom - round)
        .arc(right - round, bottom - round, round, 90.0, 90.0)
        .line_to(x + round, bottom)
        .arc(x + round, bottom - round, round, 180.0, 90.0)
        .line_to(x, y + round)
        .arc(x + round, y + round, round, 270.0, 90.0)
        .close()
}

fn speaker_cone() -> Path {
    Path::new()
        .move_to(2.5, 6.2)
        .line_to(5.2, 6.2)
        .line_to(9.0, 3.2)
        .line_to(9.0, 12.8)
        .line_to(5.2, 9.8)
        .line_to(2.5, 9.8)
        .close()
}

// drawn on a 16 pixel square
pub fn icon(which: Icon, color: Color) -> Canvas {
    let line = |path: Path| -> Box<dyn Shape> { Box::new(path.stroke(1.5, color).cap(Cap::Round)) };
    let solid = |path: Path| -> Box<dyn Shape> {
        Box::new(path.fill(color).stroke(1.5, color).cap(Cap::Round))
    };
    let ring = |x: f32, y: f32| -> Box<dyn Shape> {
        Box::new(Circle::new().center(x, y).radius(1.3).stroke(1.5, color))
    };

    let shapes: Vec<Box<dyn Shape>> = match which {
        Icon::Wifi => vec![
            line(Path::new().arc(8.0, 12.02, 8.5, -44.9, 89.8)),
            line(Path::new().arc(8.0, 12.15, 5.2, -45.4, 90.8)),
            Box::new(Circle::new().center(8.0, 11.5).radius(1.0).fill(color)),
        ],
        Icon::Ethernet => vec![
            line(boxed(2.5, 3.0, 11.0, 7.5, 1.5)),
            line(
                Path::new()
                    .move_to(5.8, 10.5)
                    .line_to(5.8, 13.2)
                    .line_to(10.2, 13.2)
                    .line_to(10.2, 10.5),
            ),
            line(
                Path::new()
                    .move_to(5.8, 3.5)
                    .line_to(5.8, 5.8)
                    .move_to(8.0, 3.5)
                    .line_to(8.0, 5.8)
                    .move_to(10.2, 3.5)
                    .line_to(10.2, 5.8),
            ),
        ],
        Icon::Speaker => vec![
            line(speaker_cone()),
            line(Path::new().arc(9.04, 8.0, 3.3, 43.3, 93.4)),
        ],
        Icon::SpeakerOff => vec![
            line(speaker_cone()),
            line(
                Path::new()
                    .move_to(11.2, 6.2)
                    .line_to(14.4, 9.8)
                    .move_to(14.4, 6.2)
                    .line_to(11.2, 9.8),
            ),
        ],
        Icon::Power => vec![
            line(Path::new().move_to(8.0, 2.2).line_to(8.0, 7.2)),
            line(Path::new().arc(8.0, 8.27, 5.0, -42.8, -274.4)),
        ],
        Icon::Screen => vec![
            line(boxed(2.0, 3.0, 12.0, 8.0, 1.5)),
            line(
                Path::new()
                    .move_to(8.0, 11.0)
                    .line_to(8.0, 13.5)
                    .move_to(5.5, 13.5)
                    .line_to(10.5, 13.5),
            ),
        ],
        Icon::Previous => vec![
            solid(
                Path::new()
                    .move_to(12.0, 3.5)
                    .line_to(12.0, 12.5)
                    .line_to(6.5, 8.0)
                    .close(),
            ),
            line(Path::new().move_to(4.0, 3.5).line_to(4.0, 12.5)),
        ],
        Icon::Play => vec![solid(
            Path::new()
                .move_to(5.0, 3.2)
                .line_to(5.0, 12.8)
                .line_to(12.8, 8.0)
                .close(),
        )],
        Icon::Pause => vec![
            solid(boxed(4.5, 3.5, 1.8, 9.0, 0.5)),
            solid(boxed(9.7, 3.5, 1.8, 9.0, 0.5)),
        ],
        Icon::Next => vec![
            solid(
                Path::new()
                    .move_to(4.0, 3.5)
                    .line_to(4.0, 12.5)
                    .line_to(9.5, 8.0)
                    .close(),
            ),
            line(Path::new().move_to(12.0, 3.5).line_to(12.0, 12.5)),
        ],
        Icon::Calendar => vec![
            line(boxed(2.5, 3.5, 11.0, 10.0, 2.0)),
            line(
                Path::new()
                    .move_to(2.5, 6.8)
                    .line_to(13.5, 6.8)
                    .move_to(5.5, 2.0)
                    .line_to(5.5, 5.0)
                    .move_to(10.5, 2.0)
                    .line_to(10.5, 5.0),
            ),
        ],
        Icon::Bell => vec![
            line(
                Path::new()
                    .move_to(4.0, 11.0)
                    .line_to(4.0, 7.5)
                    .arc(8.0, 7.5, 4.0, -90.0, 180.0)
                    .line_to(12.0, 11.0)
                    .line_to(13.0, 12.2)
                    .line_to(3.0, 12.2)
                    .close(),
            ),
            line(Path::new().move_to(6.7, 14.0).line_to(9.3, 14.0)),
        ],
        Icon::Mixer => vec![
            line(
                Path::new()
                    .move_to(3.0, 4.5)
                    .line_to(13.0, 4.5)
                    .move_to(3.0, 8.0)
                    .line_to(13.0, 8.0)
                    .move_to(3.0, 11.5)
                    .line_to(13.0, 11.5),
            ),
            ring(6.0, 4.5),
            ring(10.5, 8.0),
            ring(5.5, 11.5),
        ],
        Icon::Sliders => {
            let mut spokes = Path::new();
            for index in 0..8 {
                let (sin, cos) = (index as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                spokes = spokes
                    .move_to(8.0 + 4.6 * cos, 8.0 + 4.6 * sin)
                    .line_to(8.0 + 6.4 * cos, 8.0 + 6.4 * sin);
            }
            vec![
                line(spokes),
                line(Path::new().arc(8.0, 8.0, 4.4, 0.0, 359.9)),
                Box::new(
                    Circle::new()
                        .center(8.0, 8.0)
                        .radius(1.7)
                        .stroke(1.5, color),
                ),
            ]
        }
    };
    Canvas::new().width(ICON).height(ICON).shapes(shapes)
}
