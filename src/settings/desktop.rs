// SPDX-License-Identifier: GPL-3.0-or-later
//! Desktop: how Hyprland draws and tiles windows, the keyboard and pointer, and the
//! programs behind Super+T and Super+E. A setting that has not been changed here
//! shows whatever Hyprland says it is now.

use std::collections::HashMap;

use amane::{Column, Rectangle, Row, Service, Widget};
use goad_config::Value;

use super::hypr::{self, Kind};
use super::{controls, jobs, open_picker, say_error};
use crate::{label, palette};

#[derive(Default)]
struct Desk {
    // what Hyprland reports, by settings key
    current: HashMap<&'static str, Value>,
    terminals: Vec<&'static str>,
    file_managers: Vec<&'static str>,
}

impl Service for Desk {
    fn new() -> Self {
        Self::default()
    }

    fn listen() {}
}

pub fn entered() {
    jobs::run(|| {
        let terminals = found(hypr::TERMINALS);
        let file_managers = found(hypr::FILE_MANAGERS);
        {
            let mut desk = Desk::write();
            desk.terminals = terminals;
            desk.file_managers = file_managers;
        }
        read_current();
    });
}

fn found(programs: &'static [&'static str]) -> Vec<&'static str> {
    programs
        .iter()
        .copied()
        .filter(|program| jobs::installed(program))
        .collect()
}

// getoption's answer, whichever of its shapes the option has; gaps come as "5 5 5 5"
const ANSWER: &str = "if has(\"int\") then .int elif has(\"float\") then .float \
    elif has(\"bool\") then .bool elif has(\"str\") then .str \
    elif has(\"css\") then (.css | split(\" \") | .[0]) \
    elif has(\"custom\") then (.custom | split(\" \") | .[0]) else empty end";

pub fn read_current() {
    if !jobs::installed("hyprctl") {
        return;
    }
    let ask = |option: &str| -> Option<String> {
        let json = jobs::output("hyprctl", &["-j", "getoption", option]).ok()?;
        let text = hypr::jq(&json, ANSWER).ok()?;
        Some(text.trim().to_owned())
    };
    let mut current = HashMap::new();
    for choice in hypr::CHOICES {
        let Some(text) = ask(choice.option) else {
            continue;
        };
        let flag = || matches!(text.as_str(), "true" | "1");
        let value = match &choice.kind {
            Kind::Int(..) => text.parse().ok().map(Value::Int),
            Kind::Float(..) => text.parse().ok().map(Value::Float),
            Kind::Bool => Some(Value::Bool(flag())),
            Kind::Choice(_) => Some(Value::Text(text.clone())),
            Kind::FlatPointer => Some(Value::Bool(text == "flat")),
            Kind::Passes(_) => {
                let off = ask("decoration:blur:enabled")
                    .is_some_and(|on| matches!(on.as_str(), "false" | "0"));
                if off {
                    Some(Value::Int(0))
                } else {
                    text.parse().ok().map(Value::Int)
                }
            }
        };
        if let Some(value) = value {
            current.insert(choice.key, value);
        }
    }
    let same = Desk::read().current == current;
    if !same {
        Desk::write().current = current;
    }
}

pub fn reset() {
    jobs::run(|| {
        let result = hypr::commit(|file| {
            let keys: Vec<String> = file
                .under("hypr.")
                .chain(file.under("apps."))
                .map(|(key, _)| key.to_owned())
                .collect();
            for key in keys {
                file.reset(&key);
            }
        });
        if let Err(error) = result {
            say_error(error);
        }
        read_current();
    });
}

fn shown(key: &'static str, desk: &HashMap<&'static str, Value>) -> Option<Value> {
    hypr::value(key).or_else(|| desk.get(key).cloned())
}

fn reset_for(key: &'static str) -> Option<controls::Reset> {
    controls::Reset::new((key, 99), hypr::value(key).is_some(), move || {
        hypr::set(key, None);
    })
}

fn number(value: Option<Value>, otherwise: f64) -> f64 {
    match value {
        Some(Value::Int(n)) => n as f64,
        Some(Value::Float(f)) => f,
        _ => otherwise,
    }
}

fn whole(
    width: f32,
    name: &str,
    key: &'static str,
    range: (i64, i64),
    value: f64,
) -> Box<dyn Widget> {
    controls::row(
        width,
        name,
        "",
        false,
        controls::stepper(key, value.round() as i64, range, move |n| {
            hypr::set(key, Some(Value::Int(n)));
        }),
        reset_for(key),
    )
}

fn part(
    width: f32,
    name: &str,
    key: &'static str,
    range: (f64, f64, f64),
    value: f64,
) -> Box<dyn Widget> {
    controls::row(
        width,
        name,
        "",
        false,
        controls::slider(78.0, value, range, format!("{value:.2}"), move |to| {
            hypr::set(key, Some(Value::Float(to)));
        }),
        reset_for(key),
    )
}

fn switch(width: f32, name: &str, key: &'static str, value: bool) -> Box<dyn Widget> {
    controls::row(
        width,
        name,
        "",
        false,
        controls::toggle((key, 0), value, move || {
            hypr::set(key, Some(Value::Bool(!value)));
        }),
        reset_for(key),
    )
}

fn app(
    width: f32,
    name: &str,
    key: &'static str,
    installed: &[&'static str],
    usual: &str,
) -> Box<dyn Widget> {
    let chosen = match hypr::value(key) {
        Some(Value::Text(app)) => app,
        _ => usual.to_owned(),
    };
    let options: Vec<&'static str> = installed.to_vec();
    let title = name.to_owned();
    let index = options.iter().position(|app| **app == chosen);
    let control = controls::select((key, 0), 120.0, &chosen, move || {
        let picks = options.clone();
        open_picker(
            title.clone(),
            options.iter().map(|app| (*app).to_owned()).collect(),
            index,
            move |picked| {
                if let Some(app) = picks.get(picked) {
                    hypr::set(key, Some(Value::Text((*app).to_owned())));
                }
            },
        );
    });
    controls::row(width, name, "", false, control, reset_for(key))
}

pub fn body(width: f32) -> Vec<Box<dyn Widget>> {
    let (current, terminals, file_managers) = {
        let desk = Desk::read();
        (
            desk.current.clone(),
            desk.terminals.clone(),
            desk.file_managers.clone(),
        )
    };
    let at = |key: &'static str, otherwise: f64| number(shown(key, &current), otherwise);
    let flag = |key: &'static str, otherwise: bool| match shown(key, &current) {
        Some(Value::Bool(flag)) => flag,
        _ => otherwise,
    };
    let text = |key: &'static str, otherwise: &str| match shown(key, &current) {
        Some(Value::Text(text)) => text,
        _ => otherwise.to_owned(),
    };

    let gap = 26.0;
    let column = (width - gap) / 2.0;
    let mut left: Vec<Box<dyn Widget>> = vec![controls::caption("Windows")];
    left.push(whole(
        column,
        "Gaps between",
        "hypr.gaps_in",
        (0, 30),
        at("hypr.gaps_in", 5.0),
    ));
    left.push(whole(
        column,
        "Gaps at the edge",
        "hypr.gaps_out",
        (0, 60),
        at("hypr.gaps_out", 13.0),
    ));
    left.push(whole(
        column,
        "Border",
        "hypr.border",
        (0, 6),
        at("hypr.border", 1.0),
    ));
    left.push(whole(
        column,
        "Rounding",
        "hypr.rounding",
        (0, 30),
        at("hypr.rounding", 10.0),
    ));
    let layout = text("hypr.layout", "dwindle");
    let layouts = ["dwindle", "master"];
    left.push(controls::row(
        column,
        "Layout",
        "",
        false,
        controls::seg(
            "settings-layout",
            &layouts,
            layouts.iter().position(|name| *name == layout),
            move |index| {
                hypr::set("hypr.layout", Some(Value::Text(layouts[index].to_owned())));
            },
        ),
        reset_for("hypr.layout"),
    ));

    left.push(controls::caption("Input"));
    let keyboard = text("hypr.kb_layout", "us");
    let layouts_of_keys = ["us", "gb", "de", "fr", "es"];
    let chosen = layouts_of_keys.iter().position(|name| *name == keyboard);
    let control = controls::select(("hypr.kb_layout", 0), 120.0, &keyboard, move || {
        open_picker(
            "Keyboard layout",
            layouts_of_keys
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
            chosen,
            move |picked| {
                if let Some(name) = layouts_of_keys.get(picked) {
                    hypr::set("hypr.kb_layout", Some(Value::Text((*name).to_owned())));
                }
            },
        );
    });
    left.push(controls::row(
        column,
        "Keyboard",
        "",
        false,
        control,
        reset_for("hypr.kb_layout"),
    ));
    left.push(part(
        column,
        "Pointer speed",
        "hypr.sensitivity",
        (-1.0, 1.0, 0.1),
        at("hypr.sensitivity", 0.0),
    ));
    left.push(switch(
        column,
        "Flat mouse acceleration",
        "hypr.flat_pointer",
        flag("hypr.flat_pointer", true),
    ));
    left.push(switch(
        column,
        "Touchpad natural scroll",
        "hypr.natural_scroll",
        flag("hypr.natural_scroll", false),
    ));

    let mut right: Vec<Box<dyn Widget>> = vec![controls::caption("Effects")];
    right.push(part(
        column,
        "Active opacity",
        "hypr.active_opacity",
        (0.5, 1.0, 0.05),
        at("hypr.active_opacity", 0.95),
    ));
    right.push(part(
        column,
        "Inactive opacity",
        "hypr.inactive_opacity",
        (0.2, 1.0, 0.05),
        at("hypr.inactive_opacity", 0.5),
    ));
    right.push(whole(
        column,
        "Blur size",
        "hypr.blur_size",
        (0, 12),
        at("hypr.blur_size", 2.0),
    ));
    right.push(whole(
        column,
        "Blur passes",
        "hypr.blur_passes",
        (0, 4),
        at("hypr.blur_passes", 1.0),
    ));
    right.push(switch(
        column,
        "Shadow",
        "hypr.shadow",
        flag("hypr.shadow", true),
    ));
    right.push(switch(
        column,
        "Animations",
        "hypr.animations",
        flag("hypr.animations", true),
    ));

    right.push(controls::caption("Default apps"));
    right.push(app(
        column,
        "Terminal (Super+T)",
        "apps.terminal",
        &terminals,
        "kitty",
    ));
    right.push(app(
        column,
        "Files (Super+E)",
        "apps.files",
        &file_managers,
        "hyprfm",
    ));
    right.push(controls::caption("Keys"));
    right.push(Box::new(
        Rectangle::new().width(column).height(30.0).child(
            Column::new(vec![
                Box::new(label(
                    "Keybinds are listed read-only",
                    10.0,
                    palette().muted,
                )),
                Box::new(label("in the first version.", 10.0, palette().muted)),
            ])
            .gap(3.0),
        ),
    ));

    vec![Box::new(
        Row::new(vec![
            Box::new(Column::new(left).width(column)),
            Box::new(Column::new(right).width(column)),
        ])
        .gap(gap),
    )]
}
