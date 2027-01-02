// SPDX-License-Identifier: GPL-3.0-or-later
//! The Goad-OS palettes, read from the theme picker's state file and
//! followed while an app is open.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Color32, FontData, FontDefinitions, FontFamily, Stroke};
use inotify::{Inotify, WatchMask};

const FONT: &str = "JetBrainsMono Nerd Font";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Theme {
    Blue,
    Red,
    Orange,
    Purple,
}

#[derive(Clone, Copy)]
pub struct Palette {
    /// the darkest, behind everything
    pub deep: Color32,
    pub base: Color32,
    pub mantle: Color32,
    pub surface: Color32,
    pub accent: Color32,
    pub bright: Color32,
    pub ink: Color32,
    pub muted: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

impl Theme {
    /// the same rule as the bar: an id it doesn't know is blue
    pub fn from_id(id: &str) -> Self {
        match id.trim() {
            "ragebait-red" => Self::Red,
            "lambda-orange" => Self::Orange,
            "purple-nebula" => Self::Purple,
            _ => Self::Blue,
        }
    }

    pub const fn palette(self) -> Palette {
        match self {
            Self::Blue => Palette {
                deep: rgb(0x071c23),
                base: rgb(0x0a2832),
                mantle: rgb(0x103c48),
                surface: rgb(0x164c58),
                accent: rgb(0x1e7a98),
                bright: rgb(0x62b7c9),
                ink: rgb(0xd8edf1),
                muted: rgb(0x84b1bc),
            },
            Self::Red => Palette {
                deep: rgb(0x1a070a),
                base: rgb(0x260b0f),
                mantle: rgb(0x481520),
                surface: rgb(0x581a28),
                accent: rgb(0xc42345),
                bright: rgb(0xff8094),
                ink: rgb(0xf5e1e4),
                muted: rgb(0xd9909c),
            },
            Self::Orange => Palette {
                deep: rgb(0x0c0e0f),
                base: rgb(0x15181a),
                mantle: rgb(0x202426),
                surface: rgb(0x2c3134),
                accent: rgb(0xd96b27),
                bright: rgb(0xf08a36),
                ink: rgb(0xf5e9df),
                muted: rgb(0xbda998),
            },
            Self::Purple => Palette {
                deep: rgb(0x050509),
                base: rgb(0x190b2d),
                mantle: rgb(0x2a1150),
                surface: rgb(0x431078),
                accent: rgb(0x7928ca),
                bright: rgb(0xb44cff),
                ink: rgb(0xefe4ff),
                muted: rgb(0xb39bd6),
            },
        }
    }
}

fn state_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/state")))?;
    Some(base.join("amane"))
}

fn saved_theme(dir: &Path) -> Theme {
    Theme::from_id(&std::fs::read_to_string(dir.join("theme")).unwrap_or_default())
}

/// The look of an app's window. Create it once, and call `follow` every frame.
pub struct Look {
    theme: Theme,
    changed: Arc<AtomicBool>,
    dir: Option<PathBuf>,
}

impl Look {
    pub fn new(ctx: &egui::Context) -> Self {
        install_fonts(ctx);
        let dir = state_dir();
        let theme = dir.as_deref().map_or(Theme::Blue, saved_theme);
        apply(ctx, theme.palette());
        let changed = Arc::new(AtomicBool::new(false));
        if let Some(dir) = &dir {
            watch(dir.clone(), ctx.clone(), changed.clone());
        }
        Self {
            theme,
            changed,
            dir,
        }
    }

    pub fn palette(&self) -> Palette {
        self.theme.palette()
    }

    /// recolors the app if the theme picker has been used
    pub fn follow(&mut self, ctx: &egui::Context) {
        if !self.changed.swap(false, Ordering::Relaxed) {
            return;
        }
        let Some(dir) = &self.dir else { return };
        let theme = saved_theme(dir);
        if theme != self.theme {
            self.theme = theme;
            apply(ctx, theme.palette());
        }
    }
}

// sleeps until the picker replaces the state file, so an idle app stays idle
fn watch(dir: PathBuf, ctx: egui::Context, changed: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let _ = std::fs::create_dir_all(&dir);
        let Ok(mut inotify) = Inotify::init() else {
            return;
        };
        let mask = WatchMask::CLOSE_WRITE | WatchMask::MOVED_TO;
        if inotify.watches().add(&dir, mask).is_err() {
            return;
        }
        let mut buffer = [0; 1024];
        loop {
            let Ok(events) = inotify.read_events_blocking(&mut buffer) else {
                return;
            };
            if events
                .into_iter()
                .any(|event| event.name.is_some_and(|name| name == "theme"))
            {
                changed.store(true, Ordering::Relaxed);
                ctx.request_repaint();
            }
        }
    });
}

// scripts egui's own fonts don't cover; each gets the system's font for it
const FALLBACK_LANGUAGES: [&str; 7] = ["ja", "zh-cn", "ko", "ar", "he", "th", "hi"];

struct FontFile {
    path: PathBuf,
    /// which face of a font collection
    index: u32,
}

// The desktop's own font in front of egui's when it is installed, and behind
// them whatever the system has for other scripts.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut add = |file: FontFile, first: bool| {
        let name = file.path.to_string_lossy().into_owned();
        // one collection often answers for several languages
        if fonts.font_data.contains_key(&name) {
            return;
        }
        let Ok(bytes) = std::fs::read(&file.path) else {
            return;
        };
        let mut data = FontData::from_owned(bytes);
        data.index = file.index;
        fonts.font_data.insert(name.clone(), Arc::new(data));
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            let list = fonts.families.entry(family).or_default();
            list.insert(if first { 0 } else { list.len() }, name.clone());
        }
    };
    // fc-match answers with some other font when the one asked for is missing,
    // so the answer is checked
    if let Some(file) = font_match(FONT, "family", |families| {
        families.split(',').any(|name| name == FONT)
    }) {
        add(file, true);
    }
    for language in FALLBACK_LANGUAGES {
        let pattern = format!(":lang={language}");
        if let Some(file) = font_match(&pattern, "lang", |languages| {
            languages.split('|').any(|name| name == language)
        }) {
            add(file, false);
        }
    }
    ctx.set_fonts(fonts);
}

// the font file fontconfig picks for `pattern`, if its `property` is `wanted`
fn font_match(pattern: &str, property: &str, wanted: impl Fn(&str) -> bool) -> Option<FontFile> {
    let format = format!("%{{{property}}}\n%{{file}}\n%{{index}}");
    let output = Command::new("fc-match")
        .args(["--format", &format, pattern])
        .output()
        .ok()?;
    parse_match(&String::from_utf8(output.stdout).ok()?, wanted)
}

fn parse_match(output: &str, wanted: impl Fn(&str) -> bool) -> Option<FontFile> {
    let mut lines = output.lines();
    if !wanted(lines.next()?) {
        return None;
    }
    let path = PathBuf::from(lines.next()?);
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(extension.as_str(), "ttf" | "otf" | "ttc" | "otc") {
        return None;
    }
    let index = lines.next()?.parse().ok()?;
    Some(FontFile { path, index })
}

fn apply(ctx: &egui::Context, p: Palette) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(6.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
        style.interaction.selectable_labels = false;

        let visuals = &mut style.visuals;
        visuals.override_text_color = Some(p.ink);
        visuals.weak_text_color = Some(p.muted.gamma_multiply(0.8));
        visuals.panel_fill = p.deep;
        visuals.window_fill = p.base;
        visuals.window_stroke = Stroke::new(1.0, p.accent);
        // text fields
        visuals.extreme_bg_color = p.deep;
        visuals.faint_bg_color = p.base;
        visuals.selection.bg_fill = p.accent.gamma_multiply(0.55);
        visuals.selection.stroke = Stroke::new(1.0, p.bright);
        visuals.hyperlink_color = p.bright;
        visuals.text_cursor.stroke = Stroke::new(2.0, p.bright);

        let widgets = &mut visuals.widgets;
        for (widget, fill) in [
            (&mut widgets.noninteractive, p.base),
            (&mut widgets.inactive, p.mantle),
            (&mut widgets.hovered, p.surface),
            (&mut widgets.active, p.accent),
            (&mut widgets.open, p.mantle),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::NONE;
            widget.fg_stroke = Stroke::new(1.0, p.ink);
            widget.corner_radius = 6.into();
            widget.expansion = 0.0;
        }
        widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.accent.gamma_multiply(0.35));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_id_has_its_theme() {
        assert_eq!(Theme::from_id("ragebait-red\n"), Theme::Red);
        assert_eq!(Theme::from_id("default-blue"), Theme::Blue);
        assert_eq!(Theme::from_id("lambda-orange\n"), Theme::Orange);
        assert_eq!(Theme::from_id("purple-nebula"), Theme::Purple);
        assert_eq!(Theme::from_id(""), Theme::Blue);
        assert_eq!(Theme::from_id("something-else"), Theme::Blue);
    }

    #[test]
    fn a_stand_in_font_is_not_taken() {
        let japanese = |languages: &str| languages.split('|').any(|name| name == "ja");
        let file = parse_match("en|ja|zh-cn\n/fonts/cjk.ttc\n2", japanese).unwrap();
        assert_eq!(file.path, Path::new("/fonts/cjk.ttc"));
        assert_eq!(file.index, 2);
        assert!(parse_match("en|fr\n/fonts/other.ttf\n0", japanese).is_none());
        assert!(parse_match("ja\n/fonts/bitmap.pcf.gz\n0", japanese).is_none());
    }
}
