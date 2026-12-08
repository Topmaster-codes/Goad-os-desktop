// SPDX-License-Identifier: GPL-3.0-or-later
//! The look the bar and its menus share with the weather page's boxes: round at
//! the top left and bottom right, tinted glass that takes up the accent toward
//! the bottom, and a glowing edge that brightens under the pointer.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use amane::{Blend, Color, Gradient, Rectangle, request_frame};

use crate::morph::Spring;
use crate::{accent, palette};

// the corners of a panel in the bar, and of the menu it grows into
pub const BAR_ROUND: f32 = 12.0;
pub const BAR_SHARP: f32 = 3.0;
pub const MENU_ROUND: f32 = 22.0;
pub const MENU_SHARP: f32 = 4.0;
// the corners of the buttons and boxes inside them
pub const CHIP_ROUND: f32 = 8.0;
pub const CHIP_SHARP: f32 = 2.0;
// how much accent the bottom takes up: less on a tall menu, behind its content
pub const BAR_TINT: f32 = 0.45;
pub const MENU_TINT: f32 = 0.2;
// how far round a panel the spark gets in a second
const SPARK_SPEED: f32 = 0.11;

const EDGE: &str = include_str!("shaders/edge.glsl");

// the panels with an edge of their own
#[derive(Clone, Copy)]
pub enum Panel {
    Workspaces,
    Status,
    // the clock pill, and the center menu and weather page it grows into
    Menu,
    Notices,
}

struct Glow {
    under_pointer: bool,
    spring: Spring,
}

impl Glow {
    const fn new() -> Self {
        Self {
            under_pointer: false,
            spring: Spring::new(),
        }
    }
}

static GLOWS: Mutex<[Glow; 4]> = Mutex::new([Glow::new(), Glow::new(), Glow::new(), Glow::new()]);

fn glows() -> MutexGuard<'static, [Glow; 4]> {
    GLOWS.lock().unwrap_or_else(PoisonError::into_inner)
}

// Nothing is under the pointer any more, for when it has left the bar.
pub fn unhover() {
    for glow in glows().iter_mut() {
        glow.under_pointer = false;
    }
}

// makes a rectangle the spot that lights a panel's edge
pub fn lights_up(rectangle: Rectangle, panel: Panel) -> Rectangle {
    rectangle.on_hover(move |inside| glows()[panel as usize].under_pointer = inside)
}

// how lit a panel's edge is this frame: 0 at rest, 1 under the pointer
pub fn glow(panel: Panel) -> f32 {
    let mut glows = glows();
    let glow = &mut glows[panel as usize];
    let target = if glow.under_pointer { 1.0 } else { 0.0 };
    let easing = glow.spring.advance(target, 220.0, 30.0, Instant::now());
    // the spark keeps running for as long as the pointer stays
    if easing || glow.under_pointer {
        request_frame();
    }
    glow.spring.value.clamp(0.0, 1.0)
}

// round at the top left and bottom right, cut close at the others
pub fn angled(rectangle: Rectangle, round: f32, sharp: f32) -> Rectangle {
    rectangle
        .radius_top_left(round)
        .radius_top_right(sharp)
        .radius_bottom_right(round)
        .radius_bottom_left(sharp)
}

// the same corners on a button or box, as a step in building it
pub trait ChipCorners {
    fn chip_corners(self) -> Self;
}

impl ChipCorners for Rectangle {
    fn chip_corners(self) -> Self {
        angled(self, CHIP_ROUND, CHIP_SHARP)
    }
}

// glass of the base color that takes up the theme's accent toward the bottom
fn glass(base: Color, tint: f32) -> Gradient {
    let bottom = Color::blend(base, accent(base.alpha()), tint);
    Gradient::linear(0.0, [(0.0, bottom), (0.6, base), (1.0, base)])
}

// where the shaders built into the shell are written out, for Amane to load
pub fn shader_dir() -> Option<PathBuf> {
    let set = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    let base = set("XDG_RUNTIME_DIR")
        .or_else(|| set("XDG_CACHE_HOME"))
        .map(PathBuf::from)
        .or_else(|| set("HOME").map(|home| PathBuf::from(home).join(".cache")))?;
    Some(base.join("amane-shaders"))
}

fn edge_shader() -> Option<&'static Path> {
    static SHADER: OnceLock<Option<PathBuf>> = OnceLock::new();
    SHADER
        .get_or_init(|| {
            let dir = shader_dir()?;
            let path = dir.join("panel-edge.frag");
            let partial = path.with_extension("part");
            let written = fs::create_dir_all(&dir)
                .and_then(|()| fs::write(&partial, EDGE))
                .and_then(|()| fs::rename(&partial, &path));
            match written {
                Ok(()) => Some(path),
                Err(error) => {
                    eprintln!("amane-shell: plain edges, cannot write the shader: {error}");
                    None
                }
            }
        })
        .as_deref()
}

fn edge_values(round: f32, sharp: f32, glow: f32) -> Vec<[f32; 4]> {
    static START: OnceLock<Instant> = OnceLock::new();
    let run = START.get_or_init(Instant::now).elapsed().as_secs_f32();
    let part = |channel: u8| f32::from(channel) / 255.0;
    let rgb = |color: Color| {
        [
            part(color.red()),
            part(color.green()),
            part(color.blue()),
            1.0,
        ]
    };
    vec![
        [round, sharp, glow, (run * SPARK_SPEED).fract()],
        rgb(palette().accent),
        rgb(palette().bright),
    ]
}

// Gives a rectangle a panel's corners, glass and glowing edge. The edge lights
// only where `lights_up` has been put.
pub fn dressed(
    rectangle: Rectangle,
    panel: Panel,
    (round, sharp): (f32, f32),
    base: Color,
    tint: f32,
) -> Rectangle {
    let body = angled(rectangle.fill(glass(base, tint)), round, sharp);
    match edge_shader() {
        Some(shader) => body
            .shader(shader)
            .shader_values(edge_values(round, sharp, glow(panel))),
        None => body.border(1.0, palette().edge),
    }
}
