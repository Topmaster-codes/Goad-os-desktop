// SPDX-License-Identifier: GPL-3.0-or-later
//! Appearance: the theme, the wallpaper on each monitor and the size of the cursor.
//! Themes and wallpapers are changed by the same scripts the Rofi pickers use.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use amane::{
    Canvas, Center, Color, Column, End, Image, Padding, Path as Outline, Rectangle, Row, Service,
    Shape, Start, Weight, Widget,
};
use goad_config::Value;

use super::{controls, jobs, prefs, say, say_error};
use crate::bounce::{self, pressable};
use crate::ui;
use crate::{BLUE_PALETTE, Palette, RED_PALETTE, label, palette};

// the live designs, in the order the grid shows them
const DESIGNS: [&str; 10] = [
    "towers", "current", "emblem", "trench", "sonar", "swell", "rings", "wind", "earth", "pines",
];
// the moment the tiles are drawn at: an autumn sunset, so `pines` is not a picture of the night
// whenever the thumbnails happen to be made
const THUMB_DATE: &str = "1791671400";
const THEMES: [(&str, &str); 2] = [
    ("default-blue", "Default Blue"),
    ("ragebait-red", "Ragebait Red"),
];
const SIZES: [u32; 3] = [16, 24, 32];
const THUMB: (u32, u32) = (288, 160);

#[derive(Default)]
struct Look {
    monitors: Vec<String>,
    // None: every monitor
    target: Option<String>,
    // what is saved for every monitor, and for single ones
    everywhere: String,
    single: HashMap<String, String>,
    // the pictures of the designs that are ready, in the theme they were asked for in
    thumbs: HashMap<(bool, &'static str), PathBuf>,
}

impl Service for Look {
    fn new() -> Self {
        Self::default()
    }

    fn listen() {}
}

static DRAWING: AtomicBool = AtomicBool::new(false);

pub fn entered() {
    jobs::run(|| {
        read_choices();
        let names = monitor_names();
        {
            let mut look = Look::write();
            if look.target.as_ref().is_some_and(|t| !names.contains(t)) {
                look.target = None;
            }
            look.monitors = names;
        }
        draw_thumbs();
    });
}

fn state_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/state")))?;
    Some(base.join("amane"))
}

fn first_line(path: &Path) -> String {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| text.lines().next().map(str::to_owned))
        .unwrap_or_default()
}

fn read_choices() {
    let Some(dir) = state_dir() else {
        return;
    };
    let everywhere = first_line(&dir.join("wallpaper"));
    let mut single = HashMap::new();
    if let Ok(entries) = fs::read_dir(dir.join("wallpapers-by-monitor")) {
        for entry in entries.flatten() {
            let value = first_line(&entry.path());
            if !value.is_empty() {
                single.insert(entry.file_name().to_string_lossy().into_owned(), value);
            }
        }
    }
    let mut look = Look::write();
    look.everywhere = everywhere;
    look.single = single;
}

fn monitor_names() -> Vec<String> {
    let Ok(json) = jobs::output("hyprctl", &["-j", "monitors"]) else {
        return Vec::new();
    };
    super::hypr::jq(&json, ".[].name")
        .map(|text| text.lines().map(str::to_owned).collect())
        .unwrap_or_default()
}

// Draws the wallpaper tiles' pictures a while after the bar starts, so that the first
// opening of the settings menu finds them in the cache: drawing them is a goad-wall
// start per design, which used to happen in the middle of the menu's opening.
pub fn prepare() {
    jobs::run(|| {
        std::thread::sleep(std::time::Duration::from_secs(10));
        draw_thumbs();
    });
}

// The pictures on the wallpaper tiles are frames goad-wall draws here, once per
// theme, and keeps in the cache.
fn draw_thumbs() {
    if DRAWING.swap(true, Ordering::AcqRel) {
        return;
    }
    let red = crate::theme_is_red();
    let theme = THEMES[usize::from(red)].0;
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cache")));
    if let (Some(cache), Some(binary)) = (cache, jobs::goad_wall()) {
        let dir = cache.join("amane/thumbs").join(theme);
        let newest = fs::metadata(&binary).and_then(|meta| meta.modified()).ok();
        if fs::create_dir_all(&dir).is_ok() {
            for design in DESIGNS {
                let file = dir.join(format!("{design}.png"));
                let drawn = fs::metadata(&file).and_then(|meta| meta.modified()).ok();
                let fresh = match (drawn, newest) {
                    (Some(drawn), Some(newest)) => drawn >= newest,
                    (Some(_), None) => true,
                    (None, _) => false,
                };
                if !fresh {
                    let temporary = dir.join(format!(".{design}.tmp.png"));
                    let size = format!("{}x{}", THUMB.0, THUMB.1);
                    // at the lowest priority, so the bar keeps its frames while they draw
                    let mut command = if jobs::installed("nice") {
                        let mut nice = Command::new("nice");
                        nice.args(["-n", "19"]).arg(&binary);
                        nice
                    } else {
                        Command::new(&binary)
                    };
                    command
                        .arg("--snapshot")
                        .arg(&temporary)
                        .args(["--design", design, "--theme", theme, "--size", &size])
                        .args(["--time", "40"]);
                    if design == "pines" {
                        command.args(["--date", THUMB_DATE]);
                    }
                    let made = jobs::finish(&mut command, "goad-wall").is_ok()
                        && fs::rename(&temporary, &file).is_ok();
                    if !made {
                        let _ = fs::remove_file(&temporary);
                        continue;
                    }
                }
                Look::write().thumbs.insert((red, design), file);
            }
        }
    }
    DRAWING.store(false, Ordering::Release);
}

fn set_theme(id: &'static str) {
    let size = prefs::current().cursor_size;
    jobs::run(move || {
        let result = jobs::script("set-theme").and_then(|script| {
            let mut command = Command::new(script);
            command.arg(id);
            if let Some(size) = size {
                command.env("HYPRCURSOR_SIZE", size.to_string());
                command.env("XCURSOR_SIZE", size.to_string());
            }
            jobs::finish(&mut command, "set-theme")
        });
        match result {
            Ok(_) => draw_thumbs(),
            Err(error) => say_error(error),
        }
    });
}

fn set_wallpaper(design: &'static str) {
    let target = Look::read().target.clone();
    jobs::run(move || {
        let result = jobs::script("set-wallpaper").and_then(|script| {
            let mut command = Command::new(script);
            if let Some(monitor) = &target {
                command.args(["--monitor", monitor]);
            }
            command.arg(format!("live:{design}"));
            jobs::finish(&mut command, "set-wallpaper")
        });
        if let Err(error) = result {
            say_error(error);
        }
        read_choices();
    });
}

// images and videos are picked in the Rofi menu, which needs the screen to itself
fn browse() {
    let target = Look::read().target.clone();
    crate::center_menu::close();
    jobs::run(move || {
        crate::close_rofi();
        let Ok(script) = jobs::script("wallpaper-menu") else {
            return;
        };
        let mut command = Command::new(script);
        command.arg("--files");
        if let Some(monitor) = &target {
            command.arg(monitor);
        }
        let _ = jobs::finish(&mut command, "wallpaper-menu");
    });
}

fn set_cursor_size(size: Option<u32>) {
    super::hypr::set("cursor.size", size.map(|size| Value::Int(size.into())));
    let Some(size) = size else {
        return;
    };
    jobs::run(move || {
        // apply-theme is what knows the cursor's name, and tells GTK and X too
        let result = jobs::script("apply-theme").and_then(|script| {
            let mut command = Command::new(script);
            command
                .env("HYPRCURSOR_SIZE", size.to_string())
                .env("XCURSOR_SIZE", size.to_string());
            jobs::finish(&mut command, "apply-theme")
        });
        match result {
            Ok(_) => say(format!("Cursor size {size}.")),
            Err(error) => say_error(error),
        }
    });
}

pub fn reset() {
    set_cursor_size(None);
}

// the G of the logo, in a theme's own colors
fn emblem(of: Palette) -> Canvas {
    const SCALE: f32 = 34.0 / 940.0;
    let at = |points: &[(f32, f32)]| {
        let mut path = Outline::new();
        for (index, &(x, y)) in points.iter().enumerate() {
            let (x, y) = ((x - 40.0) * SCALE, (y - 90.0) * SCALE);
            path = if index == 0 {
                path.move_to(x, y)
            } else {
                path.line_to(x, y)
            };
        }
        path.close()
    };
    let outer = at(&[
        (356.0, 150.0),
        (936.0, 150.0),
        (756.0, 300.0),
        (396.0, 300.0),
        (288.0, 390.0),
        (244.0, 610.0),
        (316.0, 700.0),
        (610.0, 700.0),
        (430.0, 850.0),
        (216.0, 850.0),
        (64.0, 660.0),
        (128.0, 340.0),
    ]);
    let inner = at(&[
        (583.0, 440.0),
        (848.0, 440.0),
        (802.0, 670.0),
        (586.0, 850.0),
        (486.0, 850.0),
        (618.0, 740.0),
        (651.0, 575.0),
        (421.0, 575.0),
    ]);
    let shapes: Vec<Box<dyn Shape>> = vec![
        Box::new(outer.fill(of.bright)),
        Box::new(inner.fill(of.accent)),
    ];
    Canvas::new().width(34.0).height(29.0).shapes(shapes)
}

fn theme_card(width: f32, index: usize, chosen: bool) -> Rectangle {
    let (id, name) = THEMES[index];
    let of = if index == 1 {
        RED_PALETTE
    } else {
        BLUE_PALETTE
    };
    let swatch = |color: Color| -> Box<dyn Widget> {
        Box::new(
            Rectangle::new()
                .width(12.0)
                .height(12.0)
                .radius(6.0)
                .border(1.0, ui::bright(0.3))
                .fill(color),
        )
    };
    let key = ("settings-theme", index as u32);
    let inside = Row::new(vec![
        Box::new(emblem(of)),
        Box::new(
            Rectangle::new()
                .width(width - 24.0 - 34.0 - 24.0 - 48.0)
                .height(30.0)
                .align_child(Start, Center)
                .child(label(name, 12.0, of.ink).weight(Weight::SemiBold)),
        ),
        Box::new(
            Rectangle::new()
                .width(48.0)
                .height(30.0)
                .align_child(End, Center)
                .child(
                    Row::new(vec![swatch(of.deep), swatch(of.accent), swatch(of.bright)]).gap(6.0),
                ),
        ),
    ])
    .gap(12.0)
    .align(Center);
    let edge = if chosen {
        of.bright
    } else {
        let soft = of.accent;
        let alpha = if bounce::is_hovered(key) { 190 } else { 90 };
        Color::rgba(soft.red(), soft.green(), soft.blue(), alpha)
    };
    let card = Rectangle::new()
        .width(width)
        .height(54.0)
        .radius(8.0)
        .fill(of.panel)
        .border(1.0, edge)
        .padding(Padding {
            top: 0.0,
            right: 12.0,
            bottom: 0.0,
            left: 12.0,
        })
        .align_child(Center, Center)
        .child(inside);
    pressable(card, key, 0.015, move || set_theme(id))
}

fn tile(width: f32, index: usize, chosen: bool, thumb: Option<PathBuf>) -> Rectangle {
    let design = DESIGNS[index];
    let key = ("settings-design", index as u32);
    let name = Rectangle::new()
        .width(width)
        .height(72.0)
        .padding(Padding {
            top: 0.0,
            right: 0.0,
            bottom: 5.0,
            left: 0.0,
        })
        .align_child(Center, End)
        .child(
            Rectangle::new()
                .width(ui::text_width(design, 10.0) + 12.0)
                .height(17.0)
                .radius(5.0)
                .fill(if chosen {
                    controls::on()
                } else {
                    controls::well()
                })
                .align_child(Center, Center)
                .child(label(
                    design,
                    10.0,
                    if chosen { Color::WHITE } else { palette().ink },
                )),
        );
    let mut card = Rectangle::new()
        .width(width)
        .height(72.0)
        .radius(8.0)
        .clip();
    card = match thumb {
        Some(path) => card.fill(Image::cover(path).thumbnail(THUMB.0, THUMB.1)),
        None => card.fill(controls::fill()),
    };
    let edge = if chosen {
        palette().bright
    } else if bounce::is_hovered(key) {
        controls::line()
    } else {
        Color::TRANSPARENT
    };
    let card = card.border(1.0, edge).child(name);
    pressable(card, key, 0.03, move || set_wallpaper(design))
}

fn more_tile(width: f32) -> Rectangle {
    let key = ("settings-design", DESIGNS.len() as u32);
    let words = Column::new(vec![
        Box::new(label("+", 20.0, palette().bright)),
        Box::new(label("images, video", 10.0, palette().muted)),
    ])
    .gap(2.0)
    .align(Center);
    let card = Rectangle::new()
        .width(width)
        .height(72.0)
        .radius(8.0)
        .fill(if bounce::is_hovered(key) {
            controls::fill_hovered()
        } else {
            controls::fill()
        })
        .align_child(Center, Center)
        .child(words);
    pressable(card, key, 0.03, browse)
}

pub fn body(width: f32) -> Vec<Box<dyn Widget>> {
    let red = crate::theme_is_red();
    let (monitors, target, shown, thumbs) = {
        let look = Look::read();
        let shown = match &look.target {
            Some(monitor) => look.single.get(monitor).unwrap_or(&look.everywhere).clone(),
            None if look.single.is_empty() => look.everywhere.clone(),
            None => String::new(),
        };
        let thumbs: Vec<Option<PathBuf>> = DESIGNS
            .iter()
            .map(|design| look.thumbs.get(&(red, *design)).cloned())
            .collect();
        (look.monitors.clone(), look.target.clone(), shown, thumbs)
    };

    let mut parts: Vec<Box<dyn Widget>> = vec![controls::caption("Theme")];
    let card = (width - 10.0) / 2.0;
    parts.push(Box::new(
        Row::new(vec![
            Box::new(theme_card(card, 0, !red)),
            Box::new(theme_card(card, 1, red)),
        ])
        .gap(10.0),
    ));

    parts.push(controls::caption("Wallpaper"));
    if monitors.len() > 1 {
        let mut names: Vec<&str> = vec!["All monitors"];
        names.extend(monitors.iter().map(String::as_str));
        let chosen = match &target {
            None => Some(0),
            Some(name) => monitors.iter().position(|m| m == name).map(|i| i + 1),
        };
        let choices = monitors.clone();
        let (_, seg) = controls::seg("settings-wallpaper-target", &names, chosen, move |index| {
            Look::write().target = index
                .checked_sub(1)
                .and_then(|index| choices.get(index).cloned());
        });
        parts.push(Box::new(seg));
        parts.push(Box::new(Rectangle::new().width(1.0).height(8.0)));
    }
    let tile_width = (width - 4.0 * 8.0) / 5.0;
    let mut tiles: Vec<Box<dyn Widget>> = DESIGNS
        .iter()
        .zip(thumbs)
        .enumerate()
        .map(|(index, (design, thumb))| {
            let chosen = shown == format!("live:{design}");
            Box::new(tile(tile_width, index, chosen, thumb)) as Box<dyn Widget>
        })
        .collect();
    tiles.push(Box::new(more_tile(tile_width)));
    let mut rows: Vec<Box<dyn Widget>> = Vec::new();
    while !tiles.is_empty() {
        let rest = tiles.split_off(tiles.len().min(5));
        rows.push(Box::new(Row::new(tiles).gap(8.0)));
        tiles = rest;
    }
    parts.push(Box::new(Column::new(rows).gap(8.0)));

    parts.push(controls::caption("Cursor"));
    let size = prefs::current().cursor_size;
    let chosen = SIZES.iter().position(|s| Some(*s) == size.or(Some(16)));
    let control = controls::seg("settings-cursor", &["16", "24", "32"], chosen, |index| {
        set_cursor_size(Some(SIZES[index]));
    });
    parts.push(controls::row(
        width,
        "Cursor size",
        "Apps that are already open may keep the old size",
        false,
        control,
        controls::Reset::new(("settings-cursor-reset", 0), size.is_some(), reset),
    ));
    parts
}
