// SPDX-License-Identifier: GPL-3.0-or-later
//! The month calendar. It takes the place of the player, visualizer, volume and
//! device rows inside the open center menu, and days that have a reminder carry
//! a small dot. The Sync button brings Google Calendar in and sends it the
//! reminders made here; it works only when pressed.

use std::process::Stdio;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;

use amane::{Center, Color, Column, Rectangle, Row, Service, Widget, request_frame};

use crate::center_menu::{CONTENT_WIDTH, button};
use crate::dates;
use crate::reminders::{self, Reminders};
use crate::{label, palette};

// as tall as the four rows it replaces (34 + 36 + 24 + 24 and three gaps of 8),
// so the menu keeps its size
pub const HEIGHT: f32 = 142.0;

const NAV_HEIGHT: f32 = 22.0;
const NAV_BUTTON: f32 = 28.0;
const SYNC_BUTTON: f32 = 64.0;
const BACK_BUTTON: f32 = 54.0;
const NAV_GAP: f32 = 6.0;
const WEEKDAY_HEIGHT: f32 = 12.0;
const WEEK_HEIGHT: f32 = 16.0;
const CELL_WIDTH: f32 = CONTENT_WIDTH / 7.0;
const WEEKS: usize = 6;
const WEEKDAYS: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];

struct View {
    shown: bool,
    // the month on show; today's month until the arrows move it
    month: Option<(i32, u32)>,
}

static VIEW: Mutex<View> = Mutex::new(View {
    shown: false,
    month: None,
});

fn view() -> MutexGuard<'static, View> {
    VIEW.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn is_shown() -> bool {
    view().shown
}

pub fn show() {
    *view() = View {
        shown: true,
        month: None,
    };
    request_frame();
}

pub fn hide() {
    view().shown = false;
    request_frame();
}

// Back to the player controls without a redraw of its own, for the moment the
// menu opens and redraws anyway.
pub fn reset() {
    view().shown = false;
    // the Sync button forgets how the last sync went; one still running is kept
    let state = CalendarSync::read().state;
    if matches!(state, SyncState::Done | SyncState::Failed) {
        CalendarSync::write().state = SyncState::Idle;
    }
}

#[derive(Clone, Copy, PartialEq)]
enum SyncState {
    Idle,
    Running,
    Done,
    Failed,
}

// A service only so that a change made from the sync's thread redraws the button;
// it never polls, since nothing syncs unless the button is pressed.
pub struct CalendarSync {
    state: SyncState,
}

impl Service for CalendarSync {
    fn new() -> Self {
        Self {
            state: SyncState::Idle,
        }
    }

    fn listen() {}
}

// Runs google-calendar-sync once, on its own thread: it may wait for the person to
// sign in to Google, and no process runs inside the view or under a service's lock.
fn sync() {
    {
        let mut service = CalendarSync::write();
        if service.state == SyncState::Running {
            return;
        }
        service.state = SyncState::Running;
    }
    thread::spawn(|| {
        let succeeded = run_sync();
        CalendarSync::write().state = if succeeded {
            SyncState::Done
        } else {
            SyncState::Failed
        };
    });
}

fn run_sync() -> bool {
    let Some(mut script) = crate::amane_script("google-calendar-sync") else {
        return false;
    };
    let output = script
        .arg("sync")
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output();
    let output = match output {
        Ok(output) => output,
        Err(error) => {
            eprintln!("amane-shell: cannot run google-calendar-sync: {error}");
            return false;
        }
    };
    // what a sync did before a failure still counts
    Reminders::apply(&reminders::parse_changes(&String::from_utf8_lossy(
        &output.stdout,
    )));
    output.status.success()
}

fn today() -> Option<dates::Date> {
    dates::parse_stamp(Reminders::read().now()).map(|(date, _)| date)
}

fn shown_month() -> (i32, u32) {
    let chosen = view().month;
    chosen
        .or_else(|| today().map(|(year, month, _)| (year, month)))
        .unwrap_or((1970, 1))
}

fn shift_month(by: i32) {
    let (year, month) = shown_month();
    let months = year * 12 + month as i32 - 1 + by;
    view().month = Some((months.div_euclid(12), months.rem_euclid(12) as u32 + 1));
    request_frame();
}

// the whole page: arrows and the month's name, the weekdays, then six weeks
pub fn page() -> Column {
    let (year, month) = shown_month();
    let (today, marked) = {
        let reminders = Reminders::read();
        (
            dates::parse_stamp(reminders.now()).map(|(date, _)| date),
            reminders.marked_days(year, month),
        )
    };

    let first = dates::weekday(year, month, 1) as usize;
    let days = dates::days_in_month(year, month) as usize;
    let weeks: Vec<Box<dyn Widget>> = (0..WEEKS)
        .map(|week| {
            let cells: Vec<Box<dyn Widget>> = (0..7)
                .map(|column| {
                    let day = (week * 7 + column + 1)
                        .checked_sub(first)
                        .filter(|day| (1..=days).contains(day));
                    let is_today = day.is_some_and(|day| today == Some((year, month, day as u32)));
                    let has_reminder = day.is_some_and(|day| marked[day]);
                    Box::new(day_cell(day, is_today, has_reminder)) as Box<dyn Widget>
                })
                .collect();
            Box::new(Row::new(cells)) as Box<dyn Widget>
        })
        .collect();

    Column::new(vec![
        Box::new(navigation(year, month)),
        Box::new(weekday_row()),
        Box::new(Column::new(weeks)),
    ])
    .width(CONTENT_WIDTH)
    .gap(4.0)
}

fn sync_button() -> Rectangle {
    let state = CalendarSync::read().state;
    let (text, active) = match state {
        SyncState::Idle => ("Sync", false),
        SyncState::Running => ("Syncing\u{2026}", true),
        SyncState::Done => ("Synced", false),
        SyncState::Failed => ("Failed", false),
    };
    button(SYNC_BUTTON, NAV_HEIGHT, text, 9.0, active).on_click(|_| sync())
}

fn navigation(year: i32, month: u32) -> Row {
    let title_width = CONTENT_WIDTH - NAV_BUTTON * 2.0 - SYNC_BUTTON - BACK_BUTTON - NAV_GAP * 4.0;
    let previous = button(NAV_BUTTON, NAV_HEIGHT, "‹", 12.0, false).on_click(|_| shift_month(-1));
    let next = button(NAV_BUTTON, NAV_HEIGHT, "›", 12.0, false).on_click(|_| shift_month(1));
    let back = button(BACK_BUTTON, NAV_HEIGHT, "Back", 9.0, false).on_click(|_| hide());
    let title = Rectangle::new()
        .width(title_width)
        .height(NAV_HEIGHT)
        .align_child(Center, Center)
        .child(label(
            format!("{} {year}", dates::month_name(month)),
            11.0,
            palette().ink,
        ));

    Row::new(vec![
        Box::new(previous),
        Box::new(title),
        Box::new(next),
        Box::new(sync_button()),
        Box::new(back),
    ])
    .gap(NAV_GAP)
    .align(Center)
}

fn weekday_row() -> Row {
    let names: Vec<Box<dyn Widget>> = WEEKDAYS
        .iter()
        .map(|name| {
            Box::new(
                Rectangle::new()
                    .width(CELL_WIDTH)
                    .height(WEEKDAY_HEIGHT)
                    .align_child(Center, Center)
                    .child(label(*name, 8.0, palette().muted)),
            ) as Box<dyn Widget>
        })
        .collect();
    Row::new(names)
}

// today sits on an accent pill, and a dot follows the number of a day with a
// reminder; a slot outside the month is left empty
fn day_cell(day: Option<usize>, is_today: bool, has_reminder: bool) -> Rectangle {
    let cell = Rectangle::new()
        .width(CELL_WIDTH)
        .height(WEEK_HEIGHT)
        .align_child(Center, Center);
    let Some(day) = day else {
        return cell;
    };

    let color = if is_today {
        Color::WHITE
    } else {
        palette().ink
    };
    let mut content: Vec<Box<dyn Widget>> = vec![Box::new(label(day.to_string(), 9.0, color))];
    if has_reminder {
        content.push(Box::new(
            Rectangle::new()
                .width(4.0)
                .height(4.0)
                .fill(color)
                .radius(2.0),
        ));
    }

    let fill = if is_today {
        palette().accent
    } else {
        Color::TRANSPARENT
    };
    cell.child(
        Rectangle::new()
            .width(38.0)
            .height(WEEK_HEIGHT)
            .fill(fill)
            .radius(6.0)
            .align_child(Center, Center)
            .child(Row::new(content).gap(3.0).align(Center)),
    )
}
