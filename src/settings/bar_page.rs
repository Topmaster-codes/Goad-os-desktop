// SPDX-License-Identifier: GPL-3.0-or-later
//! Bar: how the bar hides, where it sits and what it shows. The bar reads all of
//! it from settings.toml as it draws.

use amane::{Color, Column, Rectangle, Row, Service, Widget};
use goad_config::Value;

use super::{controls, jobs, prefs};
use crate::bounce::{self, pressable};
use crate::ui;
use crate::{Clock, label, palette};

pub fn reset() {
    prefs::edit(|file| {
        let keys: Vec<String> = file.under("bar.").map(|(key, _)| key.to_owned()).collect();
        for key in keys {
            file.reset(&key);
        }
    });
    set_twelve_hour(false);
}

fn set_twelve_hour(twelve: bool) {
    jobs::run(move || {
        crate::reminders::save_twelve_hour(twelve);
        // the clock only looks again every few seconds
        let clock = crate::read_clock();
        *Clock::write() = clock;
    });
}

fn switch(width: f32, name: &str, key: &'static str, value: bool) -> Box<dyn Widget> {
    controls::row(
        width,
        name,
        "",
        false,
        controls::toggle((key, 0), value, move || {
            prefs::change(key, Some(Value::Bool(!value)));
        }),
        reset_for(key),
    )
}

fn reset_for(key: &'static str) -> Option<controls::Reset> {
    controls::Reset::new((key, 99), prefs::file().get(key).is_some(), move || {
        prefs::change(key, None)
    })
}

fn milliseconds(
    width: f32,
    name: &str,
    hint: &str,
    key: &'static str,
    value: u32,
) -> Box<dyn Widget> {
    controls::row(
        width,
        name,
        hint,
        false,
        controls::slider(
            190.0,
            value.min(1000).into(),
            (0.0, 1000.0, 50.0),
            format!("{value}ms"),
            move |ms| prefs::change(key, Some(Value::Int(ms as i64))),
        ),
        reset_for(key),
    )
}

fn chip(index: u32, name: &str, key: &'static str, shown: bool) -> (f32, Rectangle) {
    let width = ui::text_width(name, 11.0) + 24.0;
    let id = ("settings-chip", index);
    let fill = if shown {
        controls::on()
    } else if bounce::is_hovered(id) {
        controls::fill_hovered()
    } else {
        controls::fill()
    };
    let body = Rectangle::new()
        .width(width)
        .height(26.0)
        .radius(ui::ROUND)
        .fill(fill)
        .align_child(amane::Center, amane::Center)
        .child(label(
            name.to_owned(),
            11.0,
            if shown { Color::WHITE } else { palette().muted },
        ));
    (
        width,
        pressable(body, id, 0.05, move || {
            prefs::change(key, shown.then_some(Value::Bool(false)));
        }),
    )
}

pub fn body(width: f32) -> Vec<Box<dyn Widget>> {
    let bar = prefs::current().bar;
    let mut parts: Vec<Box<dyn Widget>> = vec![controls::caption("Behaviour")];
    parts.push(switch(
        width,
        "Hide the bar until the pointer is at the top",
        "bar.autohide",
        bar.autohide,
    ));
    if bar.autohide {
        parts.push(milliseconds(
            width,
            "Reveal after",
            "How long the pointer rests at the top first",
            "bar.reveal_ms",
            bar.reveal_ms,
        ));
        parts.push(milliseconds(
            width,
            "Hide after",
            "How long it stays once the pointer has left",
            "bar.hide_ms",
            bar.hide_ms,
        ));
    }

    parts.push(controls::caption("Layout"));
    parts.push(controls::row(
        width,
        "Top margin",
        "",
        false,
        controls::slider(
            190.0,
            bar.top_margin.into(),
            (0.0, 24.0, 1.0),
            format!("{}px", bar.top_margin),
            |px| prefs::change("bar.top_margin", Some(Value::Int(px as i64))),
        ),
        reset_for("bar.top_margin"),
    ));
    parts.push(controls::row(
        width,
        "Side margin",
        "",
        false,
        controls::slider(
            190.0,
            bar.side_margin.into(),
            (0.0, 40.0, 1.0),
            format!("{}px", bar.side_margin),
            |px| prefs::change("bar.side_margin", Some(Value::Int(px as i64))),
        ),
        reset_for("bar.side_margin"),
    ));
    parts.push(controls::row(
        width,
        "Workspaces shown",
        "",
        false,
        controls::stepper("settings-workspaces", bar.workspaces.into(), (1, 10), |n| {
            prefs::change("bar.workspaces", Some(Value::Int(n)));
        }),
        reset_for("bar.workspaces"),
    ));
    let twelve = crate::reminders::uses_twelve_hour();
    parts.push(controls::row(
        width,
        "Clock",
        "",
        false,
        controls::seg(
            "settings-clock",
            &["24 h", "12 h"],
            Some(usize::from(twelve)),
            |index| set_twelve_hour(index == 1),
        ),
        None,
    ));
    parts.push(switch(
        width,
        "Audio visualizer in the center menu",
        "bar.visualizer",
        bar.visualizer,
    ));

    parts.push(controls::caption("Shown on the bar"));
    let c = &bar.chips;
    let chips = [
        ("CPU / RAM", "bar.chips.cpu", c.cpu),
        ("Monitor", "bar.chips.monitor", c.monitor),
        ("Network", "bar.chips.network", c.network),
        ("Volume", "bar.chips.volume", c.volume),
        ("Battery", "bar.chips.battery", c.battery),
        ("Power profile", "bar.chips.power_profile", c.power_profile),
        ("Notifications", "bar.chips.notifications", c.notifications),
        ("Power", "bar.chips.power", c.power),
    ];
    let mut rows: Vec<Box<dyn Widget>> = Vec::new();
    let mut row: Vec<Box<dyn Widget>> = Vec::new();
    let mut used = 0.0;
    for (index, (name, key, shown)) in chips.into_iter().enumerate() {
        let (chip_width, chip) = chip(index as u32, name, key, shown);
        if !row.is_empty() && used + chip_width > width {
            rows.push(Box::new(Row::new(std::mem::take(&mut row)).gap(6.0)));
            used = 0.0;
        }
        used += chip_width + 6.0;
        row.push(Box::new(chip));
    }
    if !row.is_empty() {
        rows.push(Box::new(Row::new(row).gap(6.0)));
    }
    parts.push(Box::new(Column::new(rows).gap(6.0)));
    parts
}
