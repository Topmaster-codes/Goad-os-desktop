// SPDX-License-Identifier: GPL-3.0-or-later
//! Notification history. The NTF button in the bar stretches into a list hanging
//! under it and shrinks back (see morph). The newest notification is shown in
//! full, a reminder with buttons to put it off or be done with it.

use std::collections::{HashMap, HashSet};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use amane::{
    Center, Color, Column, Cursor, End, InputArea, Padding, Parent, Rectangle, Row, Service, Stack,
    Start, TextInput, Weight, Widget, request_frame, window_size,
};

use crate::bounce::{self, Entrance, Since, arriving};
use crate::center_menu::button;
use crate::dates;
use crate::morph::{Morph, Spring, mix, ramp};
use crate::reminders::{self, Reminders};
use crate::theme::{self, Panel};
use crate::ui::{self, Tone};
use crate::{BAR_HEIGHT, accent, label, palette};

// the NTF button in the bar
pub const CHIP_WIDTH: f32 = 60.0;
pub const CHIP_HEIGHT: f32 = 24.0;
const CHIP_TOP: f32 = (BAR_HEIGHT - CHIP_HEIGHT) / 2.0;
// from the bar's right edge: the panel's inner edge and the button after it
fn chip_right() -> f32 {
    if crate::settings::prefs::current().bar.chips.power {
        crate::STATUS_EDGE + crate::POWER_WIDTH + crate::STATUS_GAP
    } else {
        crate::STATUS_EDGE
    }
}

// open, the list hangs under the bar, flush with its right edge
const WIDTH: f32 = 340.0;
const OPEN_TOP: f32 = BAR_HEIGHT + 12.0;
const SIDE: f32 = 17.0;
const BOTTOM: f32 = 17.0;
const INNER: f32 = WIDTH - SIDE * 2.0;
// the heading and the tick rule under it
const HEADER_TOP: f32 = 12.0;
const HEADING_HEIGHT: f32 = 22.0;
const RULE_GAP: f32 = 9.0;
const HEADER_HEIGHT: f32 = HEADER_TOP + HEADING_HEIGHT + RULE_GAP + ui::TICKS_HEIGHT + 12.0;
// the list is no taller than this, and says how many it left out
const MAX_HEIGHT: f32 = 540.0;
const MORE_HEIGHT: f32 = 26.0;
const EMPTY_HEIGHT: f32 = 16.0;
const MAX_ENTRIES: usize = 10;

// the newest notification
const NAME_HEIGHT: f32 = 16.0;
const SUMMARY_SIZE: f32 = 13.0;
const SUMMARY_LINE: f32 = 17.0;
const BODY_SIZE: f32 = 12.0;
const BODY_LINE: f32 = 16.0;
const PART_GAP: f32 = 10.0;
const ANSWER_HEIGHT: f32 = 28.0;
// and the rule above each older one
const RULE_SPACE: f32 = 12.0;
// the app whose notifications can be snoozed
const REMINDER_APP: &str = "Reminder";
const SNOOZE: &str = "+10 minutes";

// the new-reminder form, which takes the list's place while it is open
const FIELD_HEIGHT: f32 = 28.0;
const FIELD_GAP: f32 = 8.0;
const FIELD_SIDE: f32 = 10.0;
const NOTICE_HEIGHT: f32 = 16.0;
const SAVE_HEIGHT: f32 = 34.0;
const CAPTION_WIDTH: f32 = 36.0;
const FORM_BODY: f32 = FIELD_HEIGHT * 3.0 + NOTICE_HEIGHT + SAVE_HEIGHT + FIELD_GAP * 4.0;
const FORM_HEIGHT: f32 = HEADER_HEIGHT + FORM_BODY + BOTTOM;
const TEXT_ID: &str = "reminder-text";
const DATE_ID: &str = "reminder-date";
const TIME_ID: &str = "reminder-time";

const LEAVE_GRACE: Duration = Duration::from_millis(600);
const INPUT_SLOP: f32 = 8.0;

// set while the list is open or still moving, which keeps the bar from hiding
static PINS_BAR: AtomicBool = AtomicBool::new(false);

// set when the form opens: its first field takes the keyboard when it is drawn
static FOCUS_TEXT: AtomicBool = AtomicBool::new(false);

// what the form's fields hold, kept up to date as they are typed into
struct Draft {
    text: String,
    date: String,
    time: String,
    // the time is typed on a 12-hour clock, with AM or PM picked beside it
    twelve_hour: bool,
    pm: bool,
}

impl Draft {
    // the AM or PM choice, when there is one to make
    fn meridiem(&self) -> Option<bool> {
        self.twelve_hour.then_some(self.pm)
    }
}

static DRAFT: Mutex<Draft> = Mutex::new(Draft {
    text: String::new(),
    date: String::new(),
    time: String::new(),
    twelve_hour: false,
    pm: false,
});

fn draft() -> MutexGuard<'static, Draft> {
    DRAFT.lock().unwrap_or_else(PoisonError::into_inner)
}

// when the list or the form last came in, and when the form last said no
#[derive(Clone, Copy)]
struct Moments {
    page: Since,
    refused: Since,
}

static MOMENTS: Mutex<Moments> = Mutex::new(Moments {
    page: Since::NEVER,
    refused: Since::NEVER,
});

fn moments() -> Moments {
    *MOMENTS.lock().unwrap_or_else(PoisonError::into_inner)
}

// a page comes in afresh, and whatever was being shaken or hovered is gone
fn turn_page() {
    *MOMENTS.lock().unwrap_or_else(PoisonError::into_inner) = Moments {
        page: Since::now(),
        refused: Since::NEVER,
    };
    bounce::let_go();
}

#[derive(Clone, PartialEq)]
struct Entry {
    id: u64,
    app: String,
    summary: String,
    body: String,
    // still on screen, as far as mako knows
    active: bool,
    // when it came in, for those that did while the shell was running
    at: Option<String>,
}

impl Entry {
    // ids start over when mako does, so one is only itself with its summary
    fn key(&self) -> (u64, String) {
        (self.id, self.summary.clone())
    }

    fn is_reminder(&self) -> bool {
        self.app == REMINDER_APP
    }

    // an older notification's summary and body as one sentence or two
    fn sentence(&self) -> String {
        let summary = self.summary.trim_end();
        if self.body.is_empty() || self.is_reminder() {
            return summary.to_owned();
        }
        let stop = if summary.ends_with(['.', '!', '?', ':', '\u{2026}']) {
            ""
        } else {
            "."
        };
        format!("{summary}{stop} {}", self.body)
    }
}

pub struct NotificationHistory {
    open: bool,
    entries: Vec<Entry>,
    // those marked done here, which mako still has in its history
    hidden: HashSet<(u64, String)>,
    // the new-reminder form is showing instead of the list
    form: bool,
    // a line for the person: what is wrong with the form, or that a reminder was set
    notice: String,
}

impl Service for NotificationHistory {
    fn new() -> Self {
        Self {
            open: false,
            entries: read_notification_history(),
            hidden: HashSet::new(),
            form: false,
            notice: String::new(),
        }
    }

    // Folds the list once the pointer has left, and refreshes the entries.
    // makoctl runs before the lock is taken: the bar reads this service, and
    // waiting on it there would stutter the animations.
    fn listen() {
        let mut outside_since: Option<Instant> = None;
        let mut last_refresh = Instant::now();
        // what was there already, and when each later one came
        let mut known: HashSet<(u64, String)> =
            Self::read().entries.iter().map(Entry::key).collect();
        let mut arrived: HashMap<(u64, String), String> = HashMap::new();
        loop {
            thread::sleep(Duration::from_millis(100));

            let (open, form) = {
                let history = Self::read();
                (history.open, history.form)
            };
            // a form being typed into stays up however the pointer wanders; Escape,
            // Cancel or the header close it
            if !open || form || crate::bar_hovered() {
                outside_since = None;
            } else if outside_since.get_or_insert_with(Instant::now).elapsed() >= LEAVE_GRACE {
                outside_since = None;
                close();
            }

            if last_refresh.elapsed() >= Duration::from_secs(1) {
                last_refresh = Instant::now();
                let mut entries = read_notification_history();
                for entry in &mut entries {
                    let key = entry.key();
                    if known.insert(key.clone()) {
                        arrived.insert(key.clone(), time_now());
                    }
                    entry.at = arrived.get(&key).cloned();
                }
                let changed = {
                    let history = Self::read();
                    entries.retain(|entry| !history.hidden.contains(&entry.key()));
                    history.entries != entries
                };
                if changed {
                    Self::write().entries = entries;
                }
            }
        }
    }
}

// the time on the clock chosen for reminders
fn time_now() -> String {
    let now = Reminders::read().now().to_owned();
    match dates::parse_stamp(&now) {
        Some((_, time)) if reminders::uses_twelve_hour() => dates::clock(time),
        _ => now
            .split_once(' ')
            .map_or_else(String::new, |(_, time)| time.to_owned()),
    }
}

// takes a notification off the list, and off the screen if it is still there
fn done(entry: &Entry) {
    {
        let key = entry.key();
        let mut history = NotificationHistory::write();
        history.entries.retain(|other| other.key() != key);
        history.hidden.insert(key);
    }
    bounce::let_go();
    if entry.active {
        let id = entry.id.to_string();
        thread::spawn(move || {
            let _ = Command::new("makoctl")
                .args(["dismiss", "-n", &id])
                .status();
        });
    }
}

// sets the reminder again a little later
fn snooze(entry: &Entry) {
    let text = reminders::clean(&entry.summary);
    done(entry);
    thread::spawn(move || {
        let when = Command::new("date")
            .args(["-d", SNOOZE, "+%Y-%m-%d %H:%M"])
            .output()
            .ok()
            .filter(|output| output.status.success());
        if let Some(output) = when {
            Reminders::add(String::from_utf8_lossy(&output.stdout).trim(), &text);
        }
    });
}

pub fn is_open() -> bool {
    NotificationHistory::read().open
}

pub fn pins_bar() -> bool {
    PINS_BAR.load(Ordering::Relaxed)
}

fn open() {
    PINS_BAR.store(true, Ordering::Relaxed);
    crate::center_menu::close();
    turn_page();
    let mut history = NotificationHistory::write();
    history.open = true;
    // every opening starts on the list
    history.form = false;
    history.notice.clear();
}

// the read ends before the write begins, and a closed list causes no redraw
pub fn close() {
    if is_open() {
        NotificationHistory::write().open = false;
    }
}

// the list with the form already up, for the center menu's Reminders button
pub fn new_reminder() {
    open();
    open_form();
}

// Fills the form in with today and the next full hour, and gives its first field
// the keyboard. Runs from a click, which is where the fields' text lives.
fn open_form() {
    let now = Reminders::read().now().to_owned();
    let date = dates::date_part(&now).to_owned();
    let mut time = dates::default_time(&now);
    let twelve_hour = reminders::uses_twelve_hour();
    let mut pm = false;
    if twelve_hour && let Some((short, afternoon)) = dates::as_twelve_hour(&time, None) {
        time = short;
        pm = afternoon;
    }
    {
        let mut draft = draft();
        draft.text.clear();
        draft.date.clone_from(&date);
        draft.time.clone_from(&time);
        draft.twelve_hour = twelve_hour;
        draft.pm = pm;
    }
    TextInput::set_text(TEXT_ID, "");
    TextInput::set_text(DATE_ID, &date);
    TextInput::set_text(TIME_ID, &time);
    FOCUS_TEXT.store(true, Ordering::Relaxed);

    turn_page();
    let mut history = NotificationHistory::write();
    history.form = true;
    history.notice.clear();
}

fn close_form() {
    turn_page();
    let mut history = NotificationHistory::write();
    history.form = false;
    history.notice.clear();
}

// Switches the form between the 12-hour and 24-hour clocks, rewriting the time
// already in the field so that it stays the same moment, and remembers the choice.
fn choose_clock(twelve_hour: bool) {
    let time = {
        let mut draft = draft();
        if draft.twelve_hour == twelve_hour {
            return;
        }
        let rewritten = if twelve_hour {
            dates::as_twelve_hour(&draft.time, None).map(|(time, pm)| {
                draft.pm = pm;
                time
            })
        } else {
            dates::as_twenty_four_hour(&draft.time, draft.meridiem())
        };
        draft.twelve_hour = twelve_hour;
        // half-typed text is left for the person to finish
        if let Some(time) = &rewritten {
            draft.time.clone_from(time);
        }
        rewritten
    };
    if let Some(time) = time {
        TextInput::set_text(TIME_ID, &time);
    }
    reminders::save_twelve_hour(twelve_hour);
}

// Picks AM or PM. An "am" or "pm" typed into the field is taken out of it, so that
// the button has the last word.
fn choose_meridiem(pm: bool) {
    let time = {
        let mut draft = draft();
        let rewritten = dates::as_twelve_hour(&draft.time, draft.meridiem()).map(|(time, _)| time);
        draft.pm = pm;
        if let Some(time) = &rewritten {
            draft.time.clone_from(time);
        }
        rewritten
    };
    if let Some(time) = time {
        TextInput::set_text(TIME_ID, &time);
    }
}

// says what is wrong with the form, with a shake of the line that says it
fn refuse(message: &str) {
    MOMENTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .refused = Since::now();
    NotificationHistory::write().notice = message.to_owned();
}

// Checks the form and, if it is in order, saves the reminder and returns to the
// list; otherwise says what to fix and keeps what was typed.
fn save_reminder() {
    let (text, date, time) = {
        let draft = draft();
        let time = match draft.meridiem() {
            Some(pm) => dates::with_meridiem(&draft.time, pm),
            None => draft.time.clone(),
        };
        (reminders::clean(&draft.text), draft.date.clone(), time)
    };
    if text.is_empty() {
        refuse("Write what to be reminded of");
        return;
    }
    let now = Reminders::read().now().to_owned();
    match dates::plan(&date, &time, &now) {
        Ok(when) => {
            Reminders::add(&when, &text);
            turn_page();
            let mut history = NotificationHistory::write();
            history.form = false;
            history.notice = format!("Reminder set for {}", dates::describe(&when));
        }
        Err(message) => refuse(message),
    }
}

// Breaks text into lines of at most `columns` characters, between words where it
// can, and ends the last of `most` lines with an ellipsis if there is more. The
// font is monospaced, so counting characters is enough, and the list's height is
// known before it is drawn.
fn wrap(text: &str, columns: usize, most: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut length = 0;
    for word in text.split_whitespace() {
        let mut word: Vec<char> = word.chars().collect();
        if length > 0 && length + 1 + word.len() > columns {
            lines.push(std::mem::take(&mut line));
            length = 0;
        }
        // a word longer than a line is cut where the line ends
        while word.len() > columns {
            lines.push(word.drain(..columns).collect());
        }
        if length > 0 {
            line.push(' ');
            length += 1;
        }
        length += word.len();
        line.extend(word);
    }
    if length > 0 {
        lines.push(line);
    }
    if lines.len() > most {
        lines.truncate(most);
        if let Some(last) = lines.last_mut() {
            let kept: String = last.chars().take(columns - 1).collect();
            *last = format!("{}\u{2026}", kept.trim_end());
        }
    }
    lines
}

fn columns(size: f32) -> usize {
    (INNER / (size * ui::ADVANCE)) as usize
}

fn summary_lines(entry: &Entry) -> Vec<String> {
    wrap(&entry.summary, columns(SUMMARY_SIZE), 3)
}

// what a reminder says besides its text is when it was set for, which its buttons
// make beside the point
fn body_lines(entry: &Entry) -> Vec<String> {
    if entry.is_reminder() {
        return Vec::new();
    }
    wrap(&entry.body, columns(BODY_SIZE), 3)
}

fn latest_height(entry: &Entry) -> f32 {
    let mut height = NAME_HEIGHT + PART_GAP + summary_lines(entry).len() as f32 * SUMMARY_LINE;
    let body = body_lines(entry).len();
    if body > 0 {
        height += PART_GAP / 2.0 + body as f32 * BODY_LINE;
    }
    if entry.is_reminder() {
        height += PART_GAP + ANSWER_HEIGHT;
    }
    height
}

fn older_lines(entry: &Entry) -> Vec<String> {
    wrap(&entry.sentence(), columns(BODY_SIZE), 2)
}

// the rule above it and its lines
fn older_height(entry: &Entry) -> f32 {
    RULE_SPACE * 2.0 + 1.0 + older_lines(entry).len() as f32 * BODY_LINE
}

// how many entries fit in the tallest the list may be, and how tall they are
fn fitting(entries: &[Entry]) -> (usize, f32) {
    let Some(latest) = entries.first() else {
        return (0, EMPTY_HEIGHT);
    };
    let mut height = latest_height(latest);
    let mut shown = 1;
    for entry in entries.iter().take(MAX_ENTRIES).skip(1) {
        let next = height + older_height(entry);
        if HEADER_HEIGHT + next + MORE_HEIGHT + BOTTOM > MAX_HEIGHT {
            break;
        }
        height = next;
        shown += 1;
    }
    (shown, height)
}

// The list is as tall as its entries; the form has one fixed height.
fn open_height(entries: &[Entry], form: bool) -> f32 {
    if form {
        return FORM_HEIGHT;
    }
    let (shown, height) = fitting(entries);
    let more = if shown < entries.len() {
        MORE_HEIGHT
    } else {
        0.0
    };
    HEADER_HEIGHT + height + more + BOTTOM
}

fn open_width(window_width: f32) -> f32 {
    WIDTH.min(window_width)
}

// where the animation stands in this frame
#[derive(Clone, Copy)]
pub struct Frame {
    open: bool,
    across: f32,
    down: f32,
    // the open height, easing toward its new value when entries come and go
    height: f32,
}

#[derive(Default)]
struct Animation {
    morph: Morph,
    height: Spring,
}

// one step of the animation; call once for every frame of the bar
pub fn advance() -> Frame {
    static ANIMATION: OnceLock<Mutex<Animation>> = OnceLock::new();
    let (open, target) = {
        let history = NotificationHistory::read();
        (
            history.open,
            open_height(&history.entries, history.open && history.form),
        )
    };

    let mut animation = ANIMATION
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let stretch = animation.morph.advance(open);

    // out of sight there is nothing to ease, so the height is simply set
    if !open && !stretch.moving {
        animation.height.value = target;
    } else if animation
        .height
        .advance(target, 260.0, 22.0, Instant::now())
    {
        request_frame();
    }

    PINS_BAR.store(open || stretch.moving, Ordering::Relaxed);
    Frame {
        open,
        across: stretch.across,
        down: stretch.down,
        height: animation.height.value,
    }
}

// the part of the open list that takes the pointer
pub fn input_area() -> Option<InputArea> {
    let (open, height) = {
        let history = NotificationHistory::read();
        (history.open, open_height(&history.entries, history.form))
    };
    let (window_width, _) = window_size();
    let width = open_width(window_width);
    open.then(|| InputArea {
        x: (window_width - width - INPUT_SLOP).floor() as i32,
        y: 0,
        width: (width + INPUT_SLOP).ceil() as i32,
        height: (OPEN_TOP + height + INPUT_SLOP).ceil() as i32,
    })
}

fn toggle() {
    crate::dismiss_rofi();
    if is_open() {
        close();
    } else {
        open();
    }
}

// the NTF button as it sits in the bar, with how many there are
pub fn chip() -> Rectangle {
    let (open, count) = {
        let history = NotificationHistory::read();
        (history.open, history.entries.len())
    };
    let mut parts: Vec<Box<dyn Widget>> = vec![Box::new(label("NTF", 12.0, palette().ink))];
    if count > 0 {
        parts.push(Box::new(ui::badge(count.to_string())));
    }
    let chip = Rectangle::new()
        .width(CHIP_WIDTH)
        .height(CHIP_HEIGHT)
        .align_child(Center, Center)
        .child(Row::new(parts).gap(6.0).align(Center));
    let tone = if open { Tone::Fill } else { Tone::Bare };
    ui::press(chip, ("notifications-chip", 0), tone, 0.1, toggle)
}

// The full-window layer holding the list, which is there only while it is open or
// on its way.
pub fn view(frame: Frame) -> Rectangle {
    let layer = Rectangle::new().width(Parent).height(Parent);
    let shape = frame.down.clamp(0.0, 1.0);
    if !frame.open && shape <= 0.001 {
        return layer;
    }

    let (window_width, _) = window_size();
    let list_width = open_width(window_width);
    // it grows out of the button: down from it, and out to the bar's edge
    let right = mix(chip_right(), 0.0, frame.across.clamp(0.0, 1.0));
    let width = mix(CHIP_WIDTH, list_width, frame.across)
        .min(window_width - right)
        .max(CHIP_WIDTH);
    let height = mix(CHIP_HEIGHT, frame.height, frame.down).max(CHIP_HEIGHT - 4.0);
    let (entries, form, notice) = {
        let history = NotificationHistory::read();
        (
            history.entries.clone(),
            history.form,
            history.notice.clone(),
        )
    };

    let face = if form {
        form_face(&notice, frame, list_width, shape)
    } else {
        list_face(entries, &notice, frame, list_width, shape)
    };
    let body = Rectangle::new()
        .width(width)
        .height(height)
        .align_child(End, Start)
        .clip()
        .child(Stack::new(vec![Box::new(face)]));
    let corners = (
        mix(ui::ROUND, theme::MENU_ROUND, shape),
        mix(ui::ROUND, theme::MENU_SHARP, shape),
    );
    let body = theme::dressed(body, Panel::Notices, corners, 0.0)
        // gone by the time it is back at the button, which it would hide
        .opacity(ramp(shape, 0.0, 0.2))
        // it swallows clicks; only the header closes it
        .on_click(|_| crate::dismiss_rofi());

    layer
        .padding(Padding {
            top: mix(CHIP_TOP, OPEN_TOP, shape),
            right,
            bottom: 0.0,
            left: 0.0,
        })
        .align_child(End, Start)
        // around the list, whose buttons have hovers of their own
        .child(theme::lights_up(
            Rectangle::new().width(width).height(height).child(body),
            Panel::Notices,
        ))
}

// fades and drops a part of the list into place as it is uncovered
fn revealed(part: Rectangle, reveal: f32, start: f32) -> Rectangle {
    let amount = ramp(reveal, start, start + 0.4);
    part.opacity(amount).translate(0.0, -8.0 * (1.0 - amount))
}

// a small button of the heading
fn action(text: &'static str, width: f32, live: bool, on_click: impl Fn() + 'static) -> Rectangle {
    let action = button(width, HEADING_HEIGHT - 4.0, text, 11.0, false);
    if live {
        ui::press(
            action,
            ("notifications-action", 0),
            Tone::Fill,
            0.1,
            on_click,
        )
    } else {
        action
    }
}

// The title on the left, one button and the count on the right, and the tick rule
// under them. Anywhere else on it, a click closes the whole list.
fn header(
    frame: Frame,
    width: f32,
    title: Box<dyn Widget>,
    button: Rectangle,
    button_width: f32,
    count: usize,
) -> Rectangle {
    let inner = width - SIDE * 2.0;
    let mut right: Vec<Box<dyn Widget>> = vec![Box::new(button)];
    let mut taken = button_width;
    if count > 0 {
        let count = count.to_string();
        taken += 8.0 + ui::badge_width(&count);
        right.push(Box::new(ui::badge(count)));
    }
    let title = Rectangle::new()
        .width(inner - taken - 8.0)
        .height(HEADING_HEIGHT)
        .align_child(Start, Center)
        .clip()
        .child(Row::new(vec![title]));
    let heading = Row::new(vec![
        Box::new(title),
        Box::new(Row::new(right).gap(8.0).align(Center)),
    ])
    .gap(8.0)
    .align(Center);

    let header = Rectangle::new()
        .width(width)
        .height(HEADER_HEIGHT)
        .padding(Padding {
            top: HEADER_TOP,
            right: SIDE,
            bottom: 0.0,
            left: SIDE,
        })
        .child(Column::new(vec![Box::new(heading), Box::new(ui::ticks(inner))]).gap(RULE_GAP));
    if frame.open {
        header
            .on_click(|_| {
                crate::dismiss_rofi();
                close();
            })
            .cursor(Cursor::Pointer)
    } else {
        header
    }
}

// the header drops in from above when its page comes in
fn bouncing_header(header: Rectangle, width: f32) -> Rectangle {
    let from = Entrance {
        x: 0.0,
        y: -18.0,
        shrink: 0.06,
    };
    arriving(width, HEADER_HEIGHT, moments().page, 0.0, from, header)
}

// one part of the form, bouncing up into place after the ones above it
fn bouncing_field(width: f32, height: f32, order: usize, part: impl Widget + 'static) -> Rectangle {
    let from = Entrance {
        x: 0.0,
        y: 22.0,
        shrink: 0.14,
    };
    let delay = 0.04 + order as f32 * 0.055;
    arriving(width, height, moments().page, delay, from, part)
}

// one field of the form: a tinted tile around its text input
fn field_box(width: f32, child: impl Widget + 'static) -> Rectangle {
    Rectangle::new()
        .width(width)
        .height(FIELD_HEIGHT)
        .fill(accent(36))
        .radius(8.0)
        .padding(Padding {
            top: 0.0,
            right: FIELD_SIDE,
            bottom: 0.0,
            left: FIELD_SIDE,
        })
        .align_child(Start, Center)
        .child(child)
}

// What each field does is the same: remember what was typed, and Enter saves.
fn input(
    id: &'static str,
    width: f32,
    placeholder: &str,
    on_change: impl Fn(String) + 'static,
) -> TextInput {
    TextInput::new(id)
        .width(width)
        .size(12.0)
        .color(palette().ink)
        .placeholder(placeholder)
        .on_change(on_change)
        .on_submit(|_| save_reminder())
}

// a caption in front of an input, inside one box: "Date  2026-12-25"
fn captioned(width: f32, caption: &'static str, input: TextInput) -> Rectangle {
    let caption = Rectangle::new()
        .width(CAPTION_WIDTH)
        .height(FIELD_HEIGHT)
        .align_child(Start, Center)
        .child(label(caption, 11.0, palette().muted));
    field_box(
        width,
        Row::new(vec![Box::new(caption), Box::new(input)]).align(Center),
    )
}

// one of a pair of buttons of which the chosen one is lit
fn choice(
    width: f32,
    text: &'static str,
    chosen: bool,
    live: bool,
    on_click: impl Fn() + 'static,
) -> Rectangle {
    let choice = button(width, FIELD_HEIGHT, text, 11.0, chosen);
    if live {
        let tone = if chosen { Tone::On } else { Tone::Fill };
        ui::press(choice, (text, 0), tone, 0.08, on_click)
    } else {
        choice
    }
}

// the 12-hour or 24-hour clock under the date, and AM or PM under a 12-hour time
fn clock_row(half: f32, frame: Frame) -> Row {
    let (twelve_hour, pm) = {
        let draft = draft();
        // an "am", "pm" or "14:30" in the field shows over the button picked before
        let pm =
            dates::as_twelve_hour(&draft.time, draft.meridiem()).map_or(draft.pm, |(_, pm)| pm);
        (draft.twelve_hour, pm)
    };
    let width = (half - FIELD_GAP) / 2.0;
    let pair = |first: Rectangle, second: Rectangle| {
        Row::new(vec![Box::new(first), Box::new(second)]).gap(FIELD_GAP)
    };
    let clocks = pair(
        choice(width, "12-hour", twelve_hour, frame.open, || {
            choose_clock(true)
        }),
        choice(width, "24-hour", !twelve_hour, frame.open, || {
            choose_clock(false)
        }),
    );
    let mut parts: Vec<Box<dyn Widget>> = vec![Box::new(clocks)];
    if twelve_hour {
        parts.push(Box::new(pair(
            choice(width, "AM", !pm, frame.open, || choose_meridiem(false)),
            choice(width, "PM", pm, frame.open, || choose_meridiem(true)),
        )));
    }
    Row::new(parts).gap(FIELD_GAP)
}

// laid out at its final size, so nothing reflows while the chip stretches
fn form_face(notice: &str, frame: Frame, width: f32, reveal: f32) -> Rectangle {
    let inner = width - SIDE * 2.0;
    let half = (inner - FIELD_GAP) / 2.0;
    // the box less its padding on both sides
    let inside = |box_width: f32| box_width - FIELD_SIDE * 2.0;

    let mut what = input(
        TEXT_ID,
        inside(inner),
        "What should I remind you of?",
        |text| {
            draft().text = text;
        },
    );
    // the first field takes the keyboard once; later redraws leave focus where it is
    if FOCUS_TEXT.swap(false, Ordering::Relaxed) {
        what = what.focused();
    }
    let date = input(
        DATE_ID,
        inside(half) - CAPTION_WIDTH,
        "YYYY-MM-DD",
        |text| draft().date = text,
    );
    let twelve_hour = draft().twelve_hour;
    let example = if twelve_hour { "2:30" } else { "14:30" };
    let time = input(TIME_ID, inside(half) - CAPTION_WIDTH, example, |text| {
        draft().time = text
    });
    let when = Row::new(vec![
        Box::new(captioned(half, "Date", date)),
        Box::new(captioned(half, "Time", time)),
    ])
    .gap(FIELD_GAP);

    let hint = if !notice.is_empty() {
        notice
    } else if twelve_hour {
        "YYYY-MM-DD or tomorrow · 2:30, then AM or PM"
    } else {
        "YYYY-MM-DD or tomorrow · 14:30 or 2:30 pm"
    };
    let notice = Rectangle::new()
        .width(inner)
        .height(NOTICE_HEIGHT)
        .align_child(Start, Center)
        .clip()
        .child(label(hint, 10.0, palette().muted));

    let notice = Rectangle::new()
        .width(inner)
        .height(NOTICE_HEIGHT)
        .translate(moments().refused.shake() * 12.0, 0.0)
        .child(notice);

    let save = button(inner, SAVE_HEIGHT, "Set reminder", 12.0, true);
    let save = if frame.open {
        // it is wide, so a little growth goes a long way
        ui::press(save, ("reminder-save", 0), Tone::On, 0.03, save_reminder)
    } else {
        save
    };

    let body = Rectangle::new()
        .width(width)
        .height((frame.height - HEADER_HEIGHT).max(0.0))
        .align_child(Center, Start)
        .child(
            Column::new(vec![
                Box::new(bouncing_field(
                    inner,
                    FIELD_HEIGHT,
                    0,
                    field_box(inner, what),
                )),
                Box::new(bouncing_field(inner, FIELD_HEIGHT, 1, when)),
                Box::new(bouncing_field(
                    inner,
                    FIELD_HEIGHT,
                    2,
                    clock_row(half, frame),
                )),
                Box::new(bouncing_field(inner, NOTICE_HEIGHT, 3, notice)),
                Box::new(bouncing_field(inner, SAVE_HEIGHT, 4, save)),
            ])
            .width(inner)
            .gap(FIELD_GAP),
        );

    let title = Box::new(ui::caption("New reminder", palette().muted));
    let cancel = action("Cancel", 58.0, frame.open, close_form);
    let header = header(frame, width, title, cancel, 58.0, 0);

    Rectangle::new()
        .width(width)
        .height(frame.height)
        .child(Column::new(vec![
            Box::new(revealed(bouncing_header(header, width), reveal, 0.12)),
            Box::new(revealed(body, reveal, 0.2)),
        ]))
}

// lines of one size stacked, each cut off at the list's width
fn text_lines(lines: Vec<String>, size: f32, height: f32, color: Color) -> Column {
    let lines: Vec<Box<dyn Widget>> = lines
        .into_iter()
        .map(|line| {
            Box::new(
                Rectangle::new()
                    .width(INNER)
                    .height(height)
                    .align_child(Start, Center)
                    .clip()
                    .child(label(line, size, color)),
            ) as Box<dyn Widget>
        })
        .collect();
    Column::new(lines)
}

// a button under a reminder
fn answer(text: &'static str, live: bool, entry: &Entry, on_click: fn(&Entry)) -> Rectangle {
    let width = ui::text_width(text, BODY_SIZE) + 28.0;
    let answer = button(width, ANSWER_HEIGHT, text, BODY_SIZE, false);
    if !live {
        return answer;
    }
    let entry = entry.clone();
    ui::press(answer, (text, 1), Tone::Fill, 0.08, move || {
        on_click(&entry)
    })
}

// the newest, in full
fn latest(entry: &Entry, live: bool) -> Rectangle {
    let time = entry.at.clone().unwrap_or_default();
    let time_width = ui::text_width(&time, 11.0);
    // the time follows the name, which gives way to it if it is long
    let room = INNER - ui::DOT - 8.0 - time_width - 8.0;
    let name = Rectangle::new()
        .width(ui::text_width(&entry.app, BODY_SIZE).min(room))
        .height(NAME_HEIGHT)
        .align_child(Start, Center)
        .clip()
        .child(label(entry.app.clone(), BODY_SIZE, palette().ink).weight(Weight::SemiBold));
    let top = Row::new(vec![
        Box::new(ui::dot()),
        Box::new(name),
        Box::new(label(time, 11.0, palette().muted)),
    ])
    .gap(8.0)
    .align(Center);

    let mut parts: Vec<Box<dyn Widget>> = vec![
        Box::new(top),
        Box::new(Rectangle::new().width(INNER).height(PART_GAP)),
        Box::new(text_lines(
            summary_lines(entry),
            SUMMARY_SIZE,
            SUMMARY_LINE,
            palette().ink,
        )),
    ];
    let body = body_lines(entry);
    if !body.is_empty() {
        parts.push(Box::new(
            Rectangle::new().width(INNER).height(PART_GAP / 2.0),
        ));
        parts.push(Box::new(text_lines(
            body,
            BODY_SIZE,
            BODY_LINE,
            palette().muted,
        )));
    }
    if entry.is_reminder() {
        parts.push(Box::new(Rectangle::new().width(INNER).height(PART_GAP)));
        parts.push(Box::new(
            Row::new(vec![
                Box::new(answer("Snooze", live, entry, snooze)),
                Box::new(answer("Done", live, entry, done)),
            ])
            .gap(8.0),
        ));
    }
    Rectangle::new()
        .width(INNER)
        .height(latest_height(entry))
        .child(Column::new(parts))
}

// an older one: a rule, then what it said
fn older(entry: &Entry) -> Rectangle {
    let rule = Rectangle::new()
        .width(INNER)
        .height(1.0)
        .fill(ui::bright(0.14));
    Rectangle::new()
        .width(INNER)
        .height(older_height(entry))
        .padding(Padding {
            top: RULE_SPACE,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        })
        .child(
            Column::new(vec![
                Box::new(rule),
                Box::new(text_lines(
                    older_lines(entry),
                    BODY_SIZE,
                    BODY_LINE,
                    palette().muted,
                )),
            ])
            .gap(RULE_SPACE),
        )
}

// laid out at its final size, so nothing reflows while the list stretches
fn list_face(
    entries: Vec<Entry>,
    notice: &str,
    frame: Frame,
    width: f32,
    reveal: f32,
) -> Rectangle {
    // after a reminder is saved the title says so, until the list is opened again
    let title: Box<dyn Widget> = if notice.is_empty() {
        Box::new(ui::caption("Notifications", palette().muted))
    } else {
        Box::new(label(notice, 10.0, palette().ink))
    };
    let add = action("+", 22.0, frame.open, open_form);
    let header = header(frame, width, title, add, 22.0, entries.len());

    let since = moments().page;
    let slide_in = Entrance {
        x: 44.0,
        y: 0.0,
        shrink: 0.08,
    };
    let come_in = |index: usize, height: f32, row: Rectangle| -> Box<dyn Widget> {
        let start = 0.15 + index as f32 * 0.04;
        let delay = 0.06 + index as f32 * 0.04;
        Box::new(arriving(
            INNER,
            height,
            since,
            delay,
            slide_in,
            revealed(row, reveal, start),
        ))
    };

    let (shown, _) = fitting(&entries);
    let mut rows: Vec<Box<dyn Widget>> = Vec::new();
    for (index, entry) in entries.iter().take(shown).enumerate() {
        let (height, row) = if index == 0 {
            (latest_height(entry), latest(entry, frame.open))
        } else {
            (older_height(entry), older(entry))
        };
        rows.push(come_in(index, height, row));
    }
    let mut note = |text: String, height: f32| {
        let line = Rectangle::new()
            .width(INNER)
            .height(height)
            .align_child(Start, End)
            .child(label(text, 11.0, palette().muted));
        rows.push(come_in(shown, height, line));
    };
    if entries.is_empty() {
        note(String::from("No recent notifications"), EMPTY_HEIGHT);
    } else if shown < entries.len() {
        note(format!("and {} more", entries.len() - shown), MORE_HEIGHT);
    }

    let list = Rectangle::new()
        .width(width)
        .height((frame.height - HEADER_HEIGHT).max(0.0))
        .align_child(Center, Start)
        .child(Column::new(rows).width(INNER));

    Rectangle::new()
        .width(width)
        .height(frame.height)
        .child(Column::new(vec![
            Box::new(revealed(bouncing_header(header, width), reveal, 0.12)),
            Box::new(list),
        ]))
}

fn read_notification_history() -> Vec<Entry> {
    const SCRIPT: &str = r#"
if ! command -v makoctl >/dev/null 2>&1 || ! command -v jq >/dev/null 2>&1; then
    exit 0
fi
active="$(makoctl list -j 2>/dev/null || printf '[]')"
history="$(makoctl history -j 2>/dev/null || printf '[]')"
jq -nr --argjson active "$active" --argjson history "$history" '
    ($active | map(. + {shown: "1"})) + ($history | map(. + {shown: "0"})) |
    unique_by(.id) | sort_by(.id) | reverse | .[:10][] |
    [(.id | tostring), .shown, (.app_name // "Notification"),
     (.summary // "Notification"), (.body // "")] |
    map(gsub("[\\r\\n\\t]+"; " ")) | join("\t")
' 2>/dev/null || true
"#;

    Command::new("sh")
        .arg("-c")
        .arg(SCRIPT)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .filter_map(parse_entry)
                .take(MAX_ENTRIES)
                .collect()
        })
        .unwrap_or_default()
}

fn parse_entry(line: &str) -> Option<Entry> {
    let mut fields = line.split('\t');
    Some(Entry {
        id: fields.next()?.parse().ok()?,
        active: fields.next()? == "1",
        app: fields.next()?.to_owned(),
        summary: fields.next()?.to_owned(),
        body: fields.next()?.to_owned(),
        at: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(app: &str, summary: &str, body: &str) -> Entry {
        parse_entry(&format!("1\t0\t{app}\t{summary}\t{body}")).unwrap()
    }

    #[test]
    fn a_line_of_mako_is_read_into_its_parts() {
        let read = parse_entry("7\t1\tMail\tNew message\tHello there").unwrap();
        assert_eq!((read.id, read.active), (7, true));
        assert_eq!(read.sentence(), "New message. Hello there");
        assert_eq!(entry("Mail", "Done!", "").sentence(), "Done!");
        assert!(parse_entry("no fields").is_none());
    }

    #[test]
    fn text_wraps_between_words_and_says_when_there_is_more() {
        assert_eq!(wrap("one two three", 7, 3), ["one two", "three"]);
        assert_eq!(wrap("abcdefghij", 4, 3), ["abcd", "efgh", "ij"]);
        assert_eq!(
            wrap("one two three four", 7, 2),
            ["one two", "three\u{2026}"]
        );
        assert!(wrap("", 7, 2).is_empty());
    }

    #[test]
    fn the_open_height_fits_the_entries() {
        let reminder = entry("Reminder", "Review the panel theming branch", "Set for now");
        let other = entry("Calendar", "Calendar sync finished", "2 events updated.");
        // as the mockup has it
        assert_eq!(open_height(&[reminder, other], false), 202.0);
        assert_eq!(
            open_height(&[], false),
            HEADER_HEIGHT + EMPTY_HEIGHT + BOTTOM
        );
    }

    #[test]
    fn the_form_has_one_height_whatever_the_list_holds() {
        let full = vec![entry("Mail", "New message", ""); MAX_ENTRIES];
        assert_eq!(open_height(&[], true), FORM_HEIGHT);
        assert_eq!(open_height(&full, true), FORM_HEIGHT);
    }

    #[test]
    fn the_tallest_list_fits_the_bar_window_with_room_to_bounce() {
        let long = "word ".repeat(80);
        let full = vec![entry("Mail", &long, &long); MAX_ENTRIES];
        let height = open_height(&full, false);
        assert!(height <= MAX_HEIGHT, "{height}");
        assert!(OPEN_TOP + height * 1.07 < crate::BAR_WINDOW_HEIGHT);
        assert!(fitting(&full).0 < MAX_ENTRIES);
    }
}
