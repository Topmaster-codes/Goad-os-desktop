// SPDX-License-Identifier: GPL-3.0-or-later
//! The line icons beside the settings pages' names, on a 16 pixel square.

use amane::{Canvas, Cap, Circle, Color, Path, Shape};

use super::Page;

fn rectangle(x: f32, y: f32, width: f32, height: f32) -> Path {
    Path::new()
        .move_to(x, y)
        .line_to(x + width, y)
        .line_to(x + width, y + height)
        .line_to(x, y + height)
        .close()
}

fn line(from: (f32, f32), to: (f32, f32)) -> Path {
    Path::new().move_to(from.0, from.1).line_to(to.0, to.1)
}

pub fn icon(page: Page, color: Color) -> Canvas {
    const WIDTH: f32 = 1.3;
    let stroke =
        |path: Path| -> Box<dyn Shape> { Box::new(path.stroke(WIDTH, color).cap(Cap::Round)) };
    let dot = |x: f32, y: f32, radius: f32| -> Box<dyn Shape> {
        Box::new(Circle::new().center(x, y).radius(radius).fill(color))
    };
    let shapes: Vec<Box<dyn Shape>> = match page {
        // a palette
        Page::Appearance => vec![
            stroke(
                Path::new()
                    .move_to(14.2, 8.0)
                    .arc(8.0, 8.0, 6.2, 90.0, 359.9),
            ),
            dot(5.2, 6.0, 1.2),
            dot(8.4, 4.7, 1.2),
            dot(11.2, 6.6, 1.2),
            dot(5.6, 10.0, 1.2),
        ],
        // a picture with a wave across it
        Page::Wallpaper => vec![
            stroke(rectangle(1.8, 2.8, 12.4, 10.4)),
            stroke(
                Path::new()
                    .move_to(2.0, 10.0)
                    .line_to(5.6, 6.6)
                    .line_to(9.0, 10.0)
                    .line_to(11.2, 8.0)
                    .line_to(14.0, 10.6),
            ),
            dot(10.8, 5.4, 1.1),
        ],
        // a screen with a bar along its top
        Page::Bar => vec![
            stroke(rectangle(1.8, 2.8, 12.4, 10.4)),
            stroke(line((1.8, 6.0), (14.2, 6.0))),
            dot(4.2, 4.4, 0.8),
        ],
        // tiled windows
        Page::Desktop => vec![
            stroke(rectangle(1.8, 2.2, 5.6, 11.6)),
            stroke(rectangle(9.4, 2.2, 4.8, 4.8)),
            stroke(rectangle(9.4, 9.0, 4.8, 4.8)),
        ],
        // a monitor on its foot
        Page::Displays => vec![
            stroke(rectangle(1.6, 2.4, 12.8, 8.6)),
            stroke(line((8.0, 11.0), (8.0, 13.6))),
            stroke(line((5.0, 13.6), (11.0, 13.6))),
        ],
        // a processor
        Page::System => vec![
            stroke(rectangle(4.0, 4.0, 8.0, 8.0)),
            stroke(line((6.3, 1.4), (6.3, 4.0))),
            stroke(line((9.7, 1.4), (9.7, 4.0))),
            stroke(line((6.3, 12.0), (6.3, 14.6))),
            stroke(line((9.7, 12.0), (9.7, 14.6))),
            stroke(line((1.4, 6.3), (4.0, 6.3))),
            stroke(line((1.4, 9.7), (4.0, 9.7))),
            stroke(line((12.0, 6.3), (14.6, 6.3))),
            stroke(line((12.0, 9.7), (14.6, 9.7))),
        ],
    };
    Canvas::new().width(16.0).height(16.0).shapes(shapes)
}
