// SPDX-License-Identifier: GPL-3.0-or-later
//! Live wallpaper: how goad-wall draws, which it picks up from settings.toml by
//! itself, and where the weather is read for, which lives in weather.conf.

use std::cell::Cell;
use std::fs;

use amane::{Center, Padding, Rectangle, Service, Start, TextInput, Widget};
use goad_config::Value;

use super::{controls, jobs, prefs, say, say_error};
use crate::palette;

const CAPS: [Option<u32>; 4] = [None, Some(144), Some(60), Some(30)];
const LOCATION: &str = "settings-location";

#[derive(Default)]
struct Page {
    // the sample counts this GPU draws with; empty until goad-wall has said
    levels: Vec<u32>,
    location: String,
    fahrenheit: bool,
    // goes up each time weather.conf is read, so the view knows to fill the field
    read: u64,
}

impl Service for Page {
    fn new() -> Self {
        Self::default()
    }

    fn listen() {}
}

pub fn entered() {
    jobs::run(|| {
        let text = read_conf();
        let (location, units) = parse_conf(&text);
        {
            let mut page = Page::write();
            page.location = location;
            page.fahrenheit = units.unwrap_or_else(crate::weather::locale_uses_fahrenheit);
            page.read += 1;
        }
        if Page::read().levels.is_empty()
            && let Some(binary) = jobs::goad_wall()
        {
            let mut command = std::process::Command::new(binary);
            command.arg("--list-msaa");
            if let Ok(printed) = jobs::finish(&mut command, "goad-wall") {
                let levels = printed
                    .split_whitespace()
                    .filter_map(|word| word.parse().ok())
                    .collect();
                Page::write().levels = levels;
            }
        }
    });
}

fn read_conf() -> String {
    crate::amane_config_dir()
        .and_then(|dir| fs::read_to_string(dir.join("weather.conf")).ok())
        .unwrap_or_default()
}

// the location, and Some(true) or Some(false) when units are set to F or C
fn parse_conf(text: &str) -> (String, Option<bool>) {
    let mut location = String::new();
    let mut fahrenheit = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "location" => location = value.trim().to_owned(),
            "units" => match value.trim() {
                "F" | "f" => fahrenheit = Some(true),
                "C" | "c" => fahrenheit = Some(false),
                _ => {}
            },
            _ => {}
        }
    }
    (location, fahrenheit)
}

// weather.conf with `key` set to `value`, or taken out, and every other line as it was
fn with_line(text: &str, key: &str, value: Option<&str>) -> String {
    let mut lines: Vec<String> = text
        .lines()
        .filter(|line| {
            line.split_once('=')
                .is_none_or(|(name, _)| name.trim() != key)
        })
        .map(str::to_owned)
        .collect();
    if let Some(value) = value {
        lines.push(format!("{key}={value}"));
    }
    let mut out = lines.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

fn save_conf(key: &'static str, value: Option<String>, done: &'static str) {
    jobs::run(move || {
        let Some(path) = crate::amane_config_dir().map(|dir| dir.join("weather.conf")) else {
            return;
        };
        let text = with_line(&read_conf(), key, value.as_deref());
        match goad_config::write_atomically(&path, &text) {
            Ok(()) => {
                crate::weather::refetch();
                say(done);
            }
            Err(error) => say_error(format!("Could not save weather.conf: {error}")),
        }
    });
}

fn set_location(typed: &str) {
    let place: String = typed.chars().filter(|c| !c.is_control()).collect();
    let place = place.trim().to_owned();
    Page::write().location = place.clone();
    let value = (!place.is_empty()).then_some(place);
    save_conf("location", value, "Location saved.");
}

pub fn reset() {
    prefs::edit(|file| {
        file.reset("wallpaper.msaa");
        file.reset("wallpaper.fps");
        file.reset("wallpaper.scale");
    });
}

fn msaa_hint(samples: u32) -> &'static str {
    match samples {
        1 => "No extra video memory",
        2 => "About 16 MB extra per 1080p monitor",
        4 => "About 33 MB extra per 1080p monitor",
        _ => "About 66 MB extra per 1080p monitor",
    }
}

fn location_field(value: &str, read: u64) -> (f32, Rectangle) {
    thread_local! {
        // a text input's text belongs to the drawing thread, so it is filled from here
        static FILLED: Cell<u64> = const { Cell::new(0) };
    }
    if FILLED.get() != read {
        FILLED.set(read);
        TextInput::set_text(LOCATION, value);
    }
    let width = 230.0;
    let input = TextInput::new(LOCATION)
        .width(width - 20.0)
        .size(11.0)
        .color(palette().ink)
        .placeholder("Automatic")
        .on_submit(|typed| set_location(&typed));
    let body = Rectangle::new()
        .width(width)
        .height(26.0)
        .radius(crate::ui::ROUND)
        .fill(controls::well())
        .border(1.0, controls::line())
        .padding(Padding {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 10.0,
        })
        .align_child(Start, Center)
        .child(input);
    (width, body)
}

pub fn body(width: f32) -> Vec<Box<dyn Widget>> {
    let values = prefs::current().wallpaper;
    let file = prefs::file();
    let (levels, location, fahrenheit, read) = {
        let page = Page::read();
        (
            page.levels.clone(),
            page.location.clone(),
            page.fahrenheit,
            page.read,
        )
    };

    let mut parts: Vec<Box<dyn Widget>> = vec![controls::caption("Towers")];

    let offered: Vec<u32> = [1, 2, 4, 8]
        .into_iter()
        .filter(|n| *n == 1 || levels.contains(n))
        .collect();
    let names: Vec<&str> = offered
        .iter()
        .map(|n| match n {
            1 => "Off",
            2 => "2×",
            4 => "4×",
            _ => "8×",
        })
        .collect();
    let chosen = offered.iter().position(|n| *n == values.msaa);
    let choices = offered.clone();
    parts.push(controls::row(
        width,
        "Smooth edges (MSAA)",
        msaa_hint(values.msaa),
        false,
        controls::seg("settings-msaa", &names, chosen, move |index| {
            let samples = choices[index];
            prefs::change(
                "wallpaper.msaa",
                (samples != 1).then_some(Value::Int(samples.into())),
            );
        }),
        controls::Reset::new(
            ("settings-msaa-reset", 0),
            file.get("wallpaper.msaa").is_some(),
            || prefs::change("wallpaper.msaa", None),
        ),
    ));

    parts.push(controls::row(
        width,
        "Frame cap",
        "Lower it to save power",
        false,
        controls::seg(
            "settings-fps",
            &["Monitor rate", "144", "60", "30"],
            CAPS.iter().position(|cap| *cap == values.fps),
            |index| {
                prefs::change(
                    "wallpaper.fps",
                    CAPS[index].map(|fps| Value::Int(fps.into())),
                );
            },
        ),
        controls::Reset::new(
            ("settings-fps-reset", 0),
            file.get("wallpaper.fps").is_some(),
            || prefs::change("wallpaper.fps", None),
        ),
    ));

    let scale = f64::from(values.scale);
    parts.push(controls::row(
        width,
        "Render scale",
        "Draw smaller, then stretch",
        false,
        controls::slider(
            190.0,
            scale,
            (0.25, 1.0, 0.05),
            format!("{:.0}%", scale * 100.0),
            |scale| {
                prefs::change(
                    "wallpaper.scale",
                    (scale < 0.999).then_some(Value::Float(scale)),
                );
            },
        ),
        controls::Reset::new(
            ("settings-scale-reset", 0),
            file.get("wallpaper.scale").is_some(),
            || prefs::change("wallpaper.scale", None),
        ),
    ));

    parts.push(controls::caption("Weather"));
    parts.push(controls::row(
        width,
        "Location",
        if location.is_empty() {
            "Empty: guessed from your IP address"
        } else {
            "Press Enter to save"
        },
        false,
        location_field(&location, read),
        controls::Reset::new(("settings-location-reset", 0), !location.is_empty(), || {
            TextInput::set_text(LOCATION, "");
            set_location("");
        }),
    ));
    parts.push(controls::row(
        width,
        "Units",
        "",
        false,
        controls::seg(
            "settings-units",
            &["°F", "°C"],
            Some(usize::from(!fahrenheit)),
            |index| {
                Page::write().fahrenheit = index == 0;
                let units = if index == 0 { "F" } else { "C" };
                save_conf("units", Some(units.to_owned()), "Units saved.");
            },
        ),
        None,
    ));
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_key_of_weather_conf_changes_and_the_rest_stays() {
        let text = "# mine\nlocation=Chicago\nunits=F\n";
        assert_eq!(
            with_line(text, "location", Some("Oslo")),
            "# mine\nunits=F\nlocation=Oslo\n"
        );
        assert_eq!(with_line(text, "location", None), "# mine\nunits=F\n");
        assert_eq!(with_line("", "units", Some("C")), "units=C\n");
    }

    #[test]
    fn weather_conf_is_read() {
        assert_eq!(
            parse_conf("location = New York\nunits=c"),
            ("New York".to_owned(), Some(false))
        );
        assert_eq!(parse_conf(""), (String::new(), None));
    }
}
