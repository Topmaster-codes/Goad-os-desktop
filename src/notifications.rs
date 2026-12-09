// SPDX-License-Identifier: GPL-3.0-or-later
//! Notification history. The NTF chip in the bar stretches into the list and
//! shrinks back (see morph).

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use amane::{
    Blend, Center, Color, Column, Cursor, End, InputArea, Padding, Parent, Rectangle, Row, Service,
    Size, Stack, Start, TextInput, Widget, request_frame, window_size,
};

use crate::bounce::{self, Entrance, Since, arriving, pressable};
use crate::center_menu::button;
use crate::dates;
use crate::morph::{Morph, Spring, mix, ramp};
use crate::reminders::{self, Reminders};
use crate::theme::{self, Panel};
use crate::{BAR_HEIGHT, PANEL_HEIGHT, accent, label, palette};

// The NTF chip's place in the bar. status_panel leaves a gap exactly there.
pub const CHIP_WIDTH: f32 = 48.0;
pub const CHIP_HEIGHT: f32 = 22.0;
const CHIP_RADIUS: f32 = 5.0;
const CHIP_TOP: f32 = (BAR_HEIGHT - CHIP_HEIGHT) / 2.0;
// from the bar's right edge: the panel's inner edge and the two buttons after it
const CHIP_RIGHT: f32 =
    crate::STATUS_EDGE + crate::POWER_WIDTH + crate::MONITOR_WIDTH + crate::STATUS_GAP * 2.0;

// open, the list hangs flush with the bar's right edge, narrowing on a small
// screen so that it stops short of the clock
const MAX_WIDTH: f32 = 390.0;
const MIN_WIDTH: f32 = 220.0;
const CLOCK_GAP: f32 = 8.0;
const OPEN_TOP: f32 = (BAR_HEIGHT - PANEL_HEIGHT) / 2.0;
const SIDE: f32 = 10.0;
const BOTTOM: f32 = 10.0;
// reaches over the spot the chip was in, so clicking there again closes the list
const HEADER_HEIGHT: f32 = 34.0;
const ROW_HEIGHT: f32 = 32.0;
const ROW_GAP: f32 = 5.0;
const EMPTY_HEIGHT: f32 = 24.0;
const MAX_ENTRIES: usize = 10;

// the new-reminder form, which takes the list's place while it is open
const ACTION_WIDTH: f32 = 72.0;
const FIELD_HEIGHT: f32 = 24.0;
const FIELD_GAP: f32 = 5.0;
const NOTICE_HEIGHT: f32 = 14.0;
const CAPTION_WIDTH: f32 = 30.0;
const FORM_BODY: f32 = FIELD_HEIGHT * 4.0 + NOTICE_HEIGHT + FIELD_GAP * 4.0;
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

pub struct NotificationHistory {
    open: bool,
    entries: Vec<String>,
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
                let entries = read_notification_history();
                let changed = Self::read().entries != entries;
                if changed {
                    Self::write().entries = entries;
                }
            }
        }
    }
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

// The list is as tall as its entries; the form has one fixed height.
fn open_height(entries: usize, form: bool) -> f32 {
    if form {
        return FORM_HEIGHT;
    }
    let body = match entries.min(MAX_ENTRIES) {
        0 => EMPTY_HEIGHT,
        count => count as f32 * ROW_HEIGHT + (count - 1) as f32 * ROW_GAP,
    };
    HEADER_HEIGHT + body + BOTTOM
}

// from the bar's right edge to just short of the clock in the middle
fn room_beside_clock(window_width: f32) -> f32 {
    (window_width - crate::center_menu::CLOSED_WIDTH) / 2.0 - CLOCK_GAP
}

fn open_width(window_width: f32) -> f32 {
    room_beside_clock(window_width).clamp(MIN_WIDTH, MAX_WIDTH)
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

impl Frame {
    // whether the list is open, or opening, over the status panel
    pub fn is_open(self) -> bool {
        self.open
    }

    // The status panel gives way as the list stretches over it.
    pub fn status_opacity(self) -> f32 {
        1.0 - ramp(self.across.max(self.down), 0.0, 0.45)
    }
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
            open_height(history.entries.len(), history.open && history.form),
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
    reset_notification_ticker(open);
    Frame {
        open,
        across: stretch.across,
        down: stretch.down,
        height: animation.height.value,
    }
}

// the part of the open list that takes the pointer
pub fn input_area() -> Option<InputArea> {
    let (open, entries, form) = {
        let history = NotificationHistory::read();
        (history.open, history.entries.len(), history.form)
    };
    let (window_width, _) = window_size();
    let width = open_width(window_width);
    open.then(|| InputArea {
        x: (window_width - width - INPUT_SLOP).floor() as i32,
        y: 0,
        width: (width + INPUT_SLOP).ceil() as i32,
        height: (OPEN_TOP + open_height(entries, form) + INPUT_SLOP).ceil() as i32,
    })
}

// The full-window layer holding the chip, pinned to the top right.
pub fn view(frame: Frame) -> Rectangle {
    let (window_width, _) = window_size();
    let list_width = open_width(window_width);
    // the right edge slides from the chip's place to the bar's edge
    let right = mix(CHIP_RIGHT, 0.0, frame.across.clamp(0.0, 1.0));
    // the bounce must not carry the left edge into the clock either
    let limit = room_beside_clock(window_width).max(MIN_WIDTH) - right;
    let width = mix(CHIP_WIDTH, list_width, frame.across)
        .min(limit)
        .max(CHIP_WIDTH);
    let height = mix(CHIP_HEIGHT, frame.height, frame.down).max(CHIP_HEIGHT - 4.0);
    let shape = frame.down.clamp(0.0, 1.0);
    let reveal = shape;
    let (entries, form, notice) = {
        let history = NotificationHistory::read();
        (
            history.entries.clone(),
            history.form,
            history.notice.clone(),
        )
    };

    let mut faces: Vec<Box<dyn Widget>> = Vec::new();
    // also keeps the stack as wide as the list, so both faces stay put
    let chip_opacity = 1.0 - ramp(reveal, 0.0, 0.2);
    faces.push(Box::new(chip_face(entries.len(), list_width, chip_opacity)));
    if frame.open || reveal > 0.001 {
        let face = if form {
            form_face(&notice, frame, list_width, reveal)
        } else {
            list_face(entries, &notice, frame, list_width, reveal)
        };
        faces.push(Box::new(face));
    }

    let chip = Rectangle::new()
        .width(width)
        .height(height)
        .align_child(End, Start)
        .clip()
        .child(Stack::new(faces));
    // nothing at rest and the accent under the pointer, until it grows into a panel
    let resting = Color::blend(
        accent(0),
        accent(95),
        bounce::lit(("notifications-chip", 0)),
    );
    let base = Color::blend(resting, palette().panel, shape);
    // a button like the others while it sits in the bar, a panel once it grows
    let chip = if shape > 0.01 {
        let corners = (
            mix(CHIP_RADIUS, theme::MENU_ROUND, shape),
            mix(CHIP_RADIUS, theme::MENU_SHARP, shape),
        );
        let tint = mix(theme::BAR_TINT, theme::MENU_TINT, shape);
        theme::dressed(chip, Panel::Notices, corners, base, tint, 0.0)
    } else {
        chip.fill(base).radius(CHIP_RADIUS)
    };
    // Open, it swallows clicks so they don't reach the buttons hidden under it;
    // only the header closes it.
    let chip = if frame.open {
        chip.on_click(|_| crate::dismiss_rofi())
    } else {
        // the swell fades in as a closing list gets back down to the chip's size
        pressable(
            chip,
            ("notifications-chip", 0),
            0.12 * (1.0 - shape),
            || {
                crate::dismiss_rofi();
                open();
            },
        )
    };

    Rectangle::new()
        .width(Parent)
        .height(Parent)
        .padding(Padding {
            top: mix(CHIP_TOP, OPEN_TOP, shape),
            right,
            bottom: 0.0,
            left: 0.0,
        })
        .align_child(End, Start)
        // around the chip, whose own hover is the bouncy button's
        .child(theme::lights_up(
            Rectangle::new().width(width).height(height).child(chip),
            Panel::Notices,
        ))
}

// the chip exactly as it sits in the bar
fn chip_face(count: usize, list_width: f32, opacity: f32) -> Rectangle {
    let chip = Rectangle::new()
        .width(CHIP_WIDTH)
        .height(CHIP_HEIGHT)
        .align_child(Center, Center)
        .child(label(format!("NTF {count:02}"), 8.0, palette().ink));
    Rectangle::new()
        .width(list_width)
        .height(CHIP_HEIGHT)
        .align_child(End, Start)
        .opacity(opacity)
        .child(chip)
}

// fades and drops a part of the list into place as it is uncovered
fn revealed(part: Rectangle, reveal: f32, start: f32) -> Rectangle {
    let amount = ramp(reveal, start, start + 0.4);
    part.opacity(amount).translate(0.0, -8.0 * (1.0 - amount))
}

// The title on the left and one button on the right. Anywhere else on it, a click
// closes the whole list.
fn header(
    frame: Frame,
    width: f32,
    title: &str,
    size: f32,
    action: &'static str,
    on_action: fn(),
) -> Rectangle {
    let inner = width - SIDE * 2.0;
    let title = Rectangle::new()
        .width(inner - ACTION_WIDTH)
        .height(HEADER_HEIGHT)
        .align_child(Start, Center)
        .clip()
        .child(label(title, size, palette().ink));
    let action = button(ACTION_WIDTH, 22.0, action, 8.5, false);
    let action = if frame.open {
        pressable(action, ("notifications-action", 0), 0.1, on_action)
    } else {
        action
    };

    let header = Rectangle::new()
        .width(width)
        .height(HEADER_HEIGHT)
        .padding(Padding {
            top: 0.0,
            right: SIDE,
            bottom: 0.0,
            left: SIDE,
        })
        .align_child(Start, Center)
        .child(Row::new(vec![Box::new(title), Box::new(action)]).align(Center));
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

// one field of the form: a rounded box around its text input
fn field_box(width: f32, child: impl Widget + 'static) -> Rectangle {
    Rectangle::new()
        .width(width)
        .height(FIELD_HEIGHT)
        .fill(palette().panel_soft)
        .radius(5.0)
        .border(1.0, accent(70))
        .padding(Padding {
            top: 0.0,
            right: 6.0,
            bottom: 0.0,
            left: 6.0,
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
        .size(9.0)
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
        .child(label(caption, 8.0, palette().muted));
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
    let choice = button(width, FIELD_HEIGHT, text, 8.5, chosen);
    if live {
        pressable(choice, (text, 0), 0.08, on_click)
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
    let inside = |box_width: f32| box_width - 12.0;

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
        "Date: YYYY-MM-DD or tomorrow · Time: 2:30, then AM or PM"
    } else {
        "Date: YYYY-MM-DD or tomorrow · Time: 14:30 or 2:30 pm"
    };
    let notice = Rectangle::new()
        .width(inner)
        .height(NOTICE_HEIGHT)
        .align_child(Start, Center)
        .clip()
        .child(label(hint, 8.5, palette().muted));

    let notice = Rectangle::new()
        .width(inner)
        .height(NOTICE_HEIGHT)
        .translate(moments().refused.shake() * 12.0, 0.0)
        .child(notice);

    let save = button(inner, FIELD_HEIGHT, "Set reminder", 9.0, true);
    let save = if frame.open {
        // it is wide, so a little growth goes a long way
        pressable(save, ("reminder-save", 0), 0.03, save_reminder)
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
                Box::new(bouncing_field(inner, FIELD_HEIGHT, 4, save)),
            ])
            .width(inner)
            .gap(FIELD_GAP),
        );

    Rectangle::new()
        .width(width)
        .height(frame.height)
        .child(Column::new(vec![
            Box::new(revealed(
                bouncing_header(
                    header(frame, width, "New reminder", 10.0, "Cancel", close_form),
                    width,
                ),
                reveal,
                0.12,
            )),
            Box::new(revealed(body, reveal, 0.2)),
        ]))
}

// laid out at its final size, so nothing reflows while the chip stretches
fn list_face(
    entries: Vec<String>,
    notice: &str,
    frame: Frame,
    width: f32,
    reveal: f32,
) -> Rectangle {
    let inner = width - SIDE * 2.0;
    // after a reminder is saved the title says so, until the list is opened again
    let header = if notice.is_empty() {
        header(
            frame,
            width,
            "Recent notifications",
            10.0,
            "+ Reminder",
            open_form,
        )
    } else {
        header(frame, width, notice, 9.0, "+ Reminder", open_form)
    };

    let since = moments().page;
    let slide_in = Entrance {
        x: 44.0,
        y: 0.0,
        shrink: 0.08,
    };
    let mut rows: Vec<Box<dyn Widget>> = Vec::new();
    if entries.is_empty() {
        let empty = Rectangle::new()
            .width(inner)
            .height(EMPTY_HEIGHT)
            .align_child(Start, Center)
            .child(label("No recent notifications", 9.0, palette().muted));
        let empty = revealed(empty, reveal, 0.2);
        rows.push(Box::new(arriving(
            inner,
            EMPTY_HEIGHT,
            since,
            0.08,
            slide_in,
            empty,
        )));
    } else {
        for (index, entry) in entries.into_iter().take(MAX_ENTRIES).enumerate() {
            let row = notification_row(entry, index, inner, frame.open);
            let start = 0.15 + index as f32 * 0.04;
            let delay = 0.06 + index as f32 * 0.04;
            rows.push(Box::new(arriving(
                inner,
                ROW_HEIGHT,
                since,
                delay,
                slide_in,
                revealed(row, reveal, start),
            )));
        }
    }
    let list = Rectangle::new()
        .width(width)
        .height((frame.height - HEADER_HEIGHT).max(0.0))
        .align_child(Center, Start)
        .child(Column::new(rows).width(inner).gap(ROW_GAP));

    Rectangle::new()
        .width(width)
        .height(frame.height)
        .child(Column::new(vec![
            Box::new(revealed(bouncing_header(header, width), reveal, 0.12)),
            Box::new(list),
        ]))
}

fn notification_ticker_state() -> &'static Mutex<Option<Instant>> {
    static TICKER_STARTED: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
    TICKER_STARTED.get_or_init(|| Mutex::new(None))
}

fn notification_text_offset(index: usize, overflow: f32, open: bool) -> f32 {
    if !open || overflow <= 0.5 {
        return 0.0;
    }
    let elapsed = {
        let mut started = notification_ticker_state()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let instant = started.get_or_insert_with(Instant::now);
        instant.elapsed().as_secs_f32() + index as f32 * 0.37
    };
    request_frame();

    let phase = elapsed % 8.0;
    let progress = if phase < 1.0 {
        0.0
    } else if phase < 4.0 {
        let value = (phase - 1.0) / 3.0;
        value * value * (3.0 - 2.0 * value)
    } else if phase < 5.0 {
        1.0
    } else {
        let value = 1.0 - (phase - 5.0) / 3.0;
        value * value * (3.0 - 2.0 * value)
    };
    overflow * progress
}

fn reset_notification_ticker(open: bool) {
    let mut started = notification_ticker_state()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if open {
        started.get_or_insert_with(Instant::now);
    } else {
        *started = None;
    }
}

fn notification_row(entry: String, index: usize, row_width: f32, open: bool) -> Rectangle {
    // the row less its side padding
    let viewport = row_width - 12.0;
    let text = label(entry, 8.0, palette().ink);
    let text_width = match text.width() {
        Size::Fixed(width) => width.max(1.0),
        Size::Parent => viewport,
    };
    let offset = notification_text_offset(index, text_width - viewport, open);
    let scrolling_text = Rectangle::new()
        .width(text_width)
        .height(22.0)
        .align_child(Start, Center)
        .translate(-offset, 0.0)
        .child(text);

    Rectangle::new()
        .width(Parent)
        .height(ROW_HEIGHT)
        .fill(palette().panel_soft)
        .radius(5.0)
        .padding(Padding {
            top: 2.0,
            right: 6.0,
            bottom: 2.0,
            left: 6.0,
        })
        .align_child(Start, Center)
        .clip()
        .child(scrolling_text)
}

fn read_notification_history() -> Vec<String> {
    const SCRIPT: &str = r#"
if ! command -v makoctl >/dev/null 2>&1 || ! command -v jq >/dev/null 2>&1; then
    exit 0
fi
active="$(makoctl list -j 2>/dev/null || printf '[]')"
history="$(makoctl history -j 2>/dev/null || printf '[]')"
jq -nr --argjson active "$active" --argjson history "$history" '
    ($active + $history) | unique_by(.id) | sort_by(.id) | reverse | .[:10][] |
    ((.app_name // "Notification") + "  ·  " + (.summary // "Notification") +
      (if (.body // "") == "" then "" else "  —  " + (.body | gsub("[\\r\\n\\t]+"; " ")) end))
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
                .take(MAX_ENTRIES)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_stops_short_of_the_clock() {
        for window_width in [700.0, 900.0, 1000.0, 1330.0, 1884.0] {
            let list_left = window_width - open_width(window_width);
            let clock_right = (window_width + crate::center_menu::CLOSED_WIDTH) / 2.0;
            assert!(list_left >= clock_right, "overlap at {window_width}");
        }
        assert_eq!(open_width(1884.0), MAX_WIDTH);
    }

    #[test]
    fn the_open_height_fits_the_entries() {
        assert_eq!(open_height(0, false), 68.0);
        assert_eq!(open_height(1, false), 76.0);
        assert_eq!(open_height(10, false), 409.0);
        assert_eq!(open_height(25, false), open_height(10, false));
    }

    #[test]
    fn the_form_has_one_height_whatever_the_list_holds() {
        assert_eq!(FORM_HEIGHT, 174.0);
        assert_eq!(open_height(0, true), FORM_HEIGHT);
        assert_eq!(open_height(10, true), FORM_HEIGHT);
    }

    #[test]
    fn the_tallest_list_fits_the_bar_window_with_room_to_bounce() {
        assert!(OPEN_TOP + open_height(MAX_ENTRIES, false) * 1.07 < crate::BAR_WINDOW_HEIGHT);
    }
}
