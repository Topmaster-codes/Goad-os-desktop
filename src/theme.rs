// SPDX-License-Identifier: GPL-3.0-or-later
//! The look the bar and its menus share: dark glass that lifts a little toward
//! the bottom, a thin accent line, and a fine glowing bracket at the lit corners,
//! all brighter under the pointer. The left panel is round at the top left and
//! bottom right and the right one mirrors it; the middle is a plain rounded
//! rectangle.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use amane::{Color, Gradient, Rectangle, request_frame};

use crate::morph::Spring;
use crate::{accent, palette};

// the corners of a panel in the bar, and of the menu it grows into
pub const PILL_ROUND: f32 = 8.0;
pub const PILL_OPEN_ROUND: f32 = 18.0;
pub const BAR_ROUND: f32 = 12.0;
pub const BAR_SHARP: f32 = 3.0;
pub const MENU_ROUND: f32 = 18.0;
pub const MENU_SHARP: f32 = 4.0;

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

impl Panel {
    // its corner radii, clockwise from the top left
    fn radii(self, round: f32, sharp: f32) -> [f32; 4] {
        match self {
            Self::Workspaces => [round, sharp, round, sharp],
            Self::Status | Self::Notices => [sharp, round, sharp, round],
            Self::Menu => [round; 4],
        }
    }

    // which of its corners have a bracket
    fn lights(self) -> [f32; 4] {
        match self {
            Self::Workspaces => [1.0, 0.0, 1.0, 0.0],
            Self::Status | Self::Notices => [0.0, 1.0, 0.0, 1.0],
            Self::Menu => [1.0; 4],
        }
    }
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
    if easing {
        request_frame();
    }
    glow.spring.value.clamp(0.0, 1.0)
}

// radii clockwise from the top left
fn cornered(
    rectangle: Rectangle,
    [top_left, top_right, bottom_right, bottom_left]: [f32; 4],
) -> Rectangle {
    rectangle
        .radius_top_left(top_left)
        .radius_top_right(top_right)
        .radius_bottom_right(bottom_right)
        .radius_bottom_left(bottom_left)
}

// round at the top left and bottom right, cut close at the others
pub fn angled(rectangle: Rectangle, round: f32, sharp: f32) -> Rectangle {
    cornered(rectangle, Panel::Workspaces.radii(round, sharp))
}

// dark glass, lifted toward the bottom
fn glass() -> Gradient {
    let base = palette().panel;
    Gradient::linear(0.0, [(0.0, palette().lo), (0.55, base), (1.0, base)])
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

// as shaders/edge.glsl lists them
fn edge_values(panel: Panel, radii: [f32; 4], glow: f32, slim: f32) -> Vec<[f32; 4]> {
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
        radii,
        panel.lights(),
        [glow, slim, 0.0, 0.0],
        rgb(palette().accent),
        rgb(palette().bright),
    ]
}

// the border round a body that already has these corners
fn edged(body: Rectangle, panel: Panel, radii: [f32; 4], slim: f32) -> Rectangle {
    match edge_shader() {
        Some(shader) => {
            body.shader(shader)
                .shader_values(edge_values(panel, radii, glow(panel), slim))
        }
        None => body.border(1.0, accent(115)),
    }
}

// Gives a rectangle a panel's corners, glass and border. The border lights only
// where `lights_up` has been put, and draws in as `slim` goes from 0 to 1.
pub fn dressed(
    rectangle: Rectangle,
    panel: Panel,
    (round, sharp): (f32, f32),
    slim: f32,
) -> Rectangle {
    let radii = panel.radii(round, sharp);
    let body = cornered(rectangle.fill(glass()), radii);
    edged(body, panel, radii, slim)
}
