// SPDX-License-Identifier: GPL-3.0-or-later
//! The month calendar. It takes the place of everything under the heading inside
//! the open center menu, and days that have a reminder are
//! boxed and badged with how many. Clicking a day lists its reminders. The Sync
//! button brings Google Calendar in and sends it the reminders made here; it
//! works only when pressed.

use std::process::Stdio;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Instant;

use amane::{Center, Color, Column, Rectangle, Row, Scroll, Service, Start, Widget, request_frame};

use crate::bounce::{self, Entrance, Since, arriving, pressable};
use crate::center_menu::{CONTENT_WIDTH, button};
use crate::dates;
use crate::morph::Spring;
use crate::reminders::{self, Reminders};
use crate::ui::{self, Tone};
use crate::{Clock, accent, label, palette};

// as tall as what it replaces, so the menu keeps its size
pub const HEIGHT: f32 = 288.0;

const NAV_HEIGHT: f32 = 28.0;
const NAV_BUTTON: f32 = 32.0;
const SYNC_BUTTON: f32 = 80.0;
const BACK_BUTTON: f32 = 60.0;
const NAV_GAP: f32 = 6.0;
const WEEKDAY_HEIGHT: f32 = 18.0;
const WEEK_HEIGHT: f32 = 39.0;
const CELL_WIDTH: f32 = CONTENT_WIDTH / 7.0;
const WEEKS: usize = 6;
const WEEKDAYS: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];
const PILL_WIDTH: f32 = 52.0;
const PILL_HEIGHT: f32 = 30.0;
const BADGE: f32 = 15.0;

// the list of one day's reminders, which fills the page under its own top row
const LIST_HEIGHT: f32 = HEIGHT - NAV_HEIGHT - 4.0;
const MONTH_BUTTON: f32 = 84.0;
const ENTRY_HEIGHT: f32 = 34.0;
const ENTRY_GAP: f32 = 4.0;
const ENTRY_SIDE: f32 = 8.0;
const STRIPE: f32 = 3.0;
const TIME_WIDTH: f32 = 62.0;
const TEXT_WIDTH: f32 = CONTENT_WIDTH - ENTRY_SIDE * 4.0 - STRIPE - TIME_WIDTH;
// how far one line of scrolling moves the list
const SCROLL_LINE: f32 = 15.0;

struct View {
    shown: bool,
    // the month on show; today's month until the arrows move it
    month: Option<(i32, u32)>,
    // the day of that month whose reminders are listed, instead of the month
    day: Option<u32>,
    // when the page on show came in, and from which side: -1 left, 1 right,
    // 0 popping up in place
    arrived: Since,
    side: f32,
    // how far down the day's list has been scrolled, and the spring that follows
    scroll: f32,
    glide: Spring,
}

impl View {
    const fn closed() -> Self {
        Self {
            shown: false,
            month: None,
            day: None,
            arrived: Since::NEVER,
            side: 0.0,
            scroll: 0.0,
            glide: Spring::new(),
        }
    }

    fn turn_to(&mut self, day: Option<u32>, side: f32) {
        self.day = day;
        self.arrived = Since::now();
        self.side = side;
        self.scroll = 0.0;
        self.glide = Spring::new();
    }
}

static VIEW: Mutex<View> = Mutex::new(View::closed());

fn view() -> MutexGuard<'static, View> {
    VIEW.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn is_shown() -> bool {
    view().shown
}

pub fn show() {
    {
        let mut view = view();
        *view = View::closed();
        view.shown = true;
        view.turn_to(None, 0.0);
    }
    bounce::let_go();
    request_frame();
}

pub fn hide() {
    view().shown = false;
    bounce::let_go();
    request_frame();
}

// Back to the player controls without a redraw of its own, for the moment the
// menu opens and redraws anyway.
pub fn reset() {
    view().shown = false;
    bounce::let_go();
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
    let mut view = view();
    view.month = Some((months.div_euclid(12), months.rem_euclid(12) as u32 + 1));
    view.turn_to(None, by.signum() as f32);
    request_frame();
}

fn open_day(day: u32) {
    let month = shown_month();
    {
        let mut view = view();
        // the month stays put even if today moves on while the day is open
        view.month = Some(month);
        view.turn_to(Some(day), 1.0);
    }
    bounce::let_go();
    request_frame();
}

fn close_day() {
    view().turn_to(None, -1.0);
    bounce::let_go();
    request_frame();
}

// the month, or the reminders of the day that was clicked
pub fn page() -> Column {
    let (year, month) = shown_month();
    let (day, arrived, side) = {
        let view = view();
        (view.day, view.arrived, view.side)
    };
    match day {
        Some(day) => day_page((year, month, day), arrived, side),
        None => month_page(year, month, arrived, side),
    }
}

// the whole month: arrows and the month's name, the weekdays, then six weeks
fn month_page(year: i32, month: u32, arrived: Since, side: f32) -> Column {
    let (today, counts) = {
        let reminders = Reminders::read();
        (
            dates::parse_stamp(reminders.now()).map(|(date, _)| date),
            reminders.day_counts(year, month),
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
                    let count = day.map_or(0, |day| counts[day]);
                    // popping up, the days ripple out from the top left corner
                    let delay = (week + column) as f32 * 0.018;
                    let cell = day_cell(day, is_today, count, arrived, delay);
                    if side == 0.0 {
                        Box::new(popping_up(cell, arrived, delay)) as Box<dyn Widget>
                    } else {
                        Box::new(cell) as Box<dyn Widget>
                    }
                })
                .collect();
            let row = Row::new(cells);
            if side == 0.0 {
                Box::new(row) as Box<dyn Widget>
            } else {
                // turning the page, the weeks swing in one after another
                Box::new(arriving(
                    CONTENT_WIDTH,
                    WEEK_HEIGHT,
                    arrived,
                    week as f32 * 0.025,
                    slide(side * 48.0),
                    row,
                )) as Box<dyn Widget>
            }
        })
        .collect();

    Column::new(vec![
        Box::new(navigation(year, month, arrived, side)),
        Box::new(weekday_row()),
        Box::new(Column::new(weeks)),
    ])
    .width(CONTENT_WIDTH)
    .gap(4.0)
}

// a day growing into its slot
fn popping_up(cell: Rectangle, arrived: Since, delay: f32) -> Rectangle {
    Rectangle::new()
        .width(CELL_WIDTH)
        .height(WEEK_HEIGHT)
        .opacity(arrived.shown(delay))
        .scale(0.4 + 0.6 * arrived.pop(delay))
        .child(cell)
}

fn slide(x: f32) -> Entrance {
    Entrance {
        x,
        y: 0.0,
        shrink: 0.0,
    }
}

fn sync_button() -> Rectangle {
    let state = CalendarSync::read().state;
    let (text, active) = match state {
        SyncState::Idle => ("Sync", false),
        SyncState::Running => ("Syncing\u{2026}", true),
        SyncState::Done => ("Synced", false),
        SyncState::Failed => ("Failed", false),
    };
    let sync_button = button(SYNC_BUTTON, NAV_HEIGHT, text, 12.0, active);
    let tone = if active { Tone::On } else { Tone::Fill };
    ui::press(sync_button, ("calendar-sync", 0), tone, 0.08, sync)
}

// a name in the middle of a page's top row, bouncing in when the page turns
fn title(width: f32, text: String, arrived: Since, side: f32) -> Rectangle {
    let text = Rectangle::new()
        .width(width)
        .height(NAV_HEIGHT)
        .align_child(Center, Center)
        .child(label(text, 13.0, palette().ink));
    let from = Entrance {
        x: side * 24.0,
        y: if side == 0.0 { -10.0 } else { 0.0 },
        shrink: 0.2,
    };
    arriving(width, NAV_HEIGHT, arrived, 0.0, from, text)
}

fn navigation(year: i32, month: u32, arrived: Since, side: f32) -> Row {
    let title_width = CONTENT_WIDTH - NAV_BUTTON * 2.0 - SYNC_BUTTON - BACK_BUTTON - NAV_GAP * 4.0;
    let previous = ui::press(
        button(NAV_BUTTON, NAV_HEIGHT, "‹", 15.0, false),
        ("calendar-previous", 0),
        Tone::Fill,
        0.16,
        || shift_month(-1),
    );
    let next = ui::press(
        button(NAV_BUTTON, NAV_HEIGHT, "›", 15.0, false),
        ("calendar-next", 0),
        Tone::Fill,
        0.16,
        || shift_month(1),
    );
    let back = ui::press(
        button(BACK_BUTTON, NAV_HEIGHT, "Back", 12.0, false),
        ("calendar-back", 0),
        Tone::Fill,
        0.08,
        hide,
    );
    let name = format!("{} {year}", dates::month_name(month));

    Row::new(vec![
        Box::new(previous),
        Box::new(title(title_width, name, arrived, side)),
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
                    .child(label(*name, 10.0, palette().muted)),
            ) as Box<dyn Widget>
        })
        .collect();
    Row::new(names)
}

// the count in a dot beside the number of a day with reminders
fn badge(count: usize, is_today: bool, arrived: Since, delay: f32) -> Rectangle {
    let (fill, color) = if is_today {
        (Color::WHITE, palette().accent)
    } else {
        (palette().bright, palette().deep)
    };
    let text = if count > 9 {
        String::from("9+")
    } else {
        count.to_string()
    };
    Rectangle::new()
        .width(BADGE)
        .height(BADGE)
        .fill(fill)
        .radius(BADGE / 2.0)
        .align_child(Center, Center)
        // it lands after its day does
        .opacity(arrived.shown(delay + 0.14))
        .scale(arrived.pop(delay + 0.14).max(0.05))
        .child(label(text, 9.0, color))
}

// Today sits on a lit tile; a day with reminders is tinted and carries their
// count. Clicking a day lists them. A slot outside the month is left empty.
fn day_cell(
    day: Option<usize>,
    is_today: bool,
    count: usize,
    arrived: Since,
    delay: f32,
) -> Rectangle {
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
    let mut content: Vec<Box<dyn Widget>> = vec![Box::new(label(day.to_string(), 12.0, color))];
    if count > 0 {
        content.push(Box::new(badge(count, is_today, arrived, delay)));
    }

    let tone = if is_today {
        Tone::On
    } else if count > 0 {
        Tone::Fill
    } else {
        Tone::Bare
    };
    let day = day as u32;
    let pill = Rectangle::new()
        .width(PILL_WIDTH)
        .height(PILL_HEIGHT)
        .align_child(Center, Center)
        .child(Row::new(content).gap(4.0).align(Center));
    let pill = ui::tile(pill, ("calendar-day", day), tone);
    pressable(cell.child(pill), ("calendar-day", day), 0.22, move || {
        open_day(day);
    })
}

// one reminder of the day: when it goes off, and all of what it says
fn entry(when: &str, text: String) -> (f32, Rectangle) {
    // on the clock the bar shows
    let time = if Clock::read().twelve_hour {
        dates::parse_stamp(when).map_or_else(String::new, |(_, time)| dates::clock(time))
    } else {
        when.split_once(' ')
            .map_or_else(String::new, |(_, time)| time.to_owned())
    };
    let text = label(text, 12.0, palette().ink).wrap();
    // a long one takes as many lines as it needs
    let text_height = text.height_in(TEXT_WIDTH);
    let height = ENTRY_HEIGHT.max(text_height + 10.0);

    let stripe = Rectangle::new()
        .width(STRIPE)
        .height(height - 10.0)
        .fill(palette().bright)
        .radius(STRIPE / 2.0);
    let time = Rectangle::new()
        .width(TIME_WIDTH)
        .height(height)
        .align_child(Start, Center)
        .child(label(time, 11.0, palette().muted));
    let text = Rectangle::new()
        .width(TEXT_WIDTH)
        .height(text_height)
        .child(text);
    let row = Row::new(vec![Box::new(stripe), Box::new(time), Box::new(text)])
        .gap(ENTRY_SIDE)
        .align(Center);

    let card = Rectangle::new()
        .width(CONTENT_WIDTH)
        .height(height)
        .fill(accent(41))
        .radius(8.0)
        .padding(amane::Padding {
            top: 0.0,
            right: ENTRY_SIDE,
            bottom: 0.0,
            left: ENTRY_SIDE,
        })
        .align_child(Start, Center)
        .child(row);
    (height, card)
}

// moves the day's list, no further than its ends
fn scroll_list(by: Scroll, farthest: f32) {
    let mut view = view();
    view.scroll = (view.scroll.min(farthest) + by.y * SCROLL_LINE).clamp(0.0, farthest);
    request_frame();
}

// where the list is drawn this frame: it springs after where it was scrolled to
fn list_offset(farthest: f32) -> f32 {
    let mut view = view();
    let target = view.scroll.min(farthest);
    if view.glide.advance(target, 320.0, 22.0, Instant::now()) {
        request_frame();
    }
    view.glide.value
}

// the day's reminders, which drop in one after another and scroll if need be
fn day_list(entries: Vec<(String, String)>, arrived: Since) -> Rectangle {
    let frame = Rectangle::new().width(CONTENT_WIDTH).height(LIST_HEIGHT);
    if entries.is_empty() {
        let from = Entrance {
            x: 0.0,
            y: 16.0,
            shrink: 0.3,
        };
        let empty = Rectangle::new()
            .width(CONTENT_WIDTH)
            .height(LIST_HEIGHT)
            .align_child(Center, Center)
            .child(label("No reminders on this day", 12.0, palette().muted));
        return frame.child(arriving(
            CONTENT_WIDTH,
            LIST_HEIGHT,
            arrived,
            0.05,
            from,
            empty,
        ));
    }

    let mut content = 0.0;
    let mut rows: Vec<Box<dyn Widget>> = Vec::new();
    for (index, (when, text)) in entries.into_iter().enumerate() {
        let (height, card) = entry(&when, text);
        if index > 0 {
            content += ENTRY_GAP;
        }
        content += height;
        let from = Entrance {
            x: 56.0,
            y: 0.0,
            shrink: 0.08,
        };
        // only the rows first in view wait their turn
        let delay = 0.04 + index.min(5) as f32 * 0.055;
        rows.push(Box::new(arriving(
            CONTENT_WIDTH,
            height,
            arrived,
            delay,
            from,
            card,
        )));
    }

    let farthest = (content - LIST_HEIGHT).max(0.0);
    let list = Rectangle::new()
        .width(CONTENT_WIDTH)
        .height(content)
        .translate(0.0, -list_offset(farthest))
        .child(Column::new(rows).width(CONTENT_WIDTH).gap(ENTRY_GAP));
    frame
        .clip()
        .child(list)
        .on_scroll(move |by| scroll_list(by, farthest))
}

// a way back to the month, the day's name and how many reminders it has, then
// the reminders
fn day_page(date: dates::Date, arrived: Since, side: f32) -> Column {
    let entries = Reminders::read().on_day(date);
    let count = match entries.len() {
        // the list says so itself
        0 => String::new(),
        1 => String::from("1 reminder"),
        count => format!("{count} reminders"),
    };

    let month = ui::press(
        button(MONTH_BUTTON, NAV_HEIGHT, "‹ Month", 12.0, false),
        ("calendar-month", 0),
        Tone::Fill,
        0.08,
        close_day,
    );
    let count = Rectangle::new()
        .width(MONTH_BUTTON)
        .height(NAV_HEIGHT)
        .align_child(amane::End, Center)
        .child(label(count, 11.0, palette().muted));
    let name_width = CONTENT_WIDTH - MONTH_BUTTON * 2.0 - NAV_GAP * 2.0;
    let top = Row::new(vec![
        Box::new(month),
        Box::new(title(name_width, dates::day_title(date), arrived, side)),
        Box::new(count),
    ])
    .gap(NAV_GAP)
    .align(Center);

    Column::new(vec![Box::new(top), Box::new(day_list(entries, arrived))])
        .width(CONTENT_WIDTH)
        .gap(4.0)
}
