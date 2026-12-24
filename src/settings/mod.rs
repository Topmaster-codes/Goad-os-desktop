// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings menu. Like the weather page it is not a window of its own: the center
//! menu stretches into it (center_menu draws the panel around it), from the Settings
//! button there, from Super+I or from `goad-os settings`.
//!
//! Views only read; anything that runs a program goes through `jobs`.

mod appearance;
mod bar_page;
mod controls;
mod desktop;
mod displays;
mod hypr;
mod icons;
mod jobs;
pub mod prefs;
mod system;
mod wallpaper;

use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use amane::{
    Center, Color, Column, Cursor, End, Padding, Rectangle, Row, ScrollArea, Service, Start,
    Weight, Widget, request_frame,
};

use crate::bounce::{self, Since, pressable};
use crate::morph::{Morph, ramp};
use crate::ui;
use crate::{Clock, label, palette};

// the size the page is laid out at; narrower screens get it scaled down
pub const WIDTH: f32 = 940.0;
pub const HEIGHT: f32 = 564.0;

const SIDE: f32 = 19.0;
const TOP: f32 = 4.0;
const BOTTOM: f32 = 14.0;
const HEADER: f32 = 38.0;
const RULE: f32 = 9.0;
const INNER: f32 = WIDTH - SIDE * 2.0;
const BODY: f32 = HEIGHT - TOP - HEADER - RULE - BOTTOM - 8.0;
const NAV: f32 = 170.0;
const NAV_BUTTON: f32 = NAV - 14.0;
const CONTENT: f32 = INNER - NAV - 16.0;
const TITLE: f32 = 26.0;
const PAGE: f32 = BODY - TITLE;

// how long a message about what just happened stays up
const MESSAGE: Duration = Duration::from_secs(6);

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Page {
    #[default]
    Appearance,
    Wallpaper,
    Bar,
    Desktop,
    Displays,
    System,
}

impl Page {
    const ALL: [Self; 6] = [
        Self::Appearance,
        Self::Wallpaper,
        Self::Bar,
        Self::Desktop,
        Self::Displays,
        Self::System,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Wallpaper => "Live wallpaper",
            Self::Bar => "Bar",
            Self::Desktop => "Desktop",
            Self::Displays => "Displays",
            Self::System => "System",
        }
    }

    fn applies(self) -> &'static str {
        match self {
            Self::Appearance | Self::Wallpaper | Self::Bar => "applies live",
            Self::Desktop => "previews live · saved to goad-settings.lua",
            Self::Displays => "reverts unless you keep it",
            Self::System => "CachyOS tools",
        }
    }

    fn scroll_id(self) -> &'static str {
        match self {
            Self::Appearance => "settings-appearance",
            Self::Wallpaper => "settings-wallpaper",
            Self::Bar => "settings-bar",
            Self::Desktop => "settings-desktop",
            Self::Displays => "settings-displays",
            Self::System => "settings-system",
        }
    }

    // reads what the page shows from outside the shell, in the background
    fn entered(self) {
        match self {
            Self::Appearance => appearance::entered(),
            Self::Wallpaper => wallpaper::entered(),
            Self::Bar => {}
            Self::Desktop => desktop::entered(),
            Self::Displays => displays::entered(),
            Self::System => system::entered(),
        }
    }

    fn body(self) -> Vec<Box<dyn Widget>> {
        match self {
            Self::Appearance => appearance::body(CONTENT),
            Self::Wallpaper => wallpaper::body(CONTENT),
            Self::Bar => bar_page::body(CONTENT),
            Self::Desktop => desktop::body(CONTENT),
            Self::Displays => displays::body(CONTENT),
            Self::System => system::body(CONTENT),
        }
    }

    // puts every setting on the page back to its default, where the page has defaults
    fn reset(self) -> Option<fn()> {
        match self {
            Self::Appearance => Some(appearance::reset),
            Self::Wallpaper => Some(wallpaper::reset),
            Self::Bar => Some(bar_page::reset),
            Self::Desktop => Some(desktop::reset),
            Self::Displays => Some(displays::reset),
            Self::System => None,
        }
    }
}

type Pick = Arc<dyn Fn(usize) + Send + Sync>;

// a list to choose from, which takes the page's place until something is picked
#[derive(Clone)]
struct Picker {
    title: String,
    options: Vec<String>,
    chosen: Option<usize>,
    pick: Pick,
}

struct Message {
    text: String,
    error: bool,
    at: Instant,
}

pub struct SettingsUi {
    shown: bool,
    arrived: Since,
    page: Page,
    picker: Option<Picker>,
    message: Option<Message>,
}

impl Service for SettingsUi {
    fn new() -> Self {
        Self {
            shown: false,
            arrived: Since::NEVER,
            page: Page::default(),
            picker: None,
            message: None,
        }
    }

    // takes a message down once it has been up long enough
    fn listen() {
        loop {
            thread::sleep(Duration::from_millis(400));
            let stale = Self::read()
                .message
                .as_ref()
                .is_some_and(|message| message.at.elapsed() >= MESSAGE);
            if stale {
                Self::write().message = None;
            }
        }
    }
}

static MORPH: LazyLock<Mutex<Morph>> = LazyLock::new(Mutex::default);

fn morph() -> MutexGuard<'static, Morph> {
    MORPH.lock().unwrap_or_else(PoisonError::into_inner)
}

// Work the menu would otherwise do while it opens, done when the bar has started.
pub fn prepare() {
    appearance::prepare();
}

pub fn is_shown() -> bool {
    SettingsUi::read().shown
}

// Brings the page up in the center menu, which has to be open.
pub fn show() {
    bounce::let_go();
    let page = {
        let mut ui = SettingsUi::write();
        ui.shown = true;
        ui.arrived = Since::now();
        ui.picker = None;
        ui.message = None;
        ui.page
    };
    page.entered();
}

// The center menu is opening again, which it always does on its first page.
pub fn reset(from_rest: bool) {
    if from_rest {
        *morph() = Morph::default();
    }
    if is_shown() {
        SettingsUi::write().shown = false;
    }
}

// Escape: closes an open list first, and says whether there was one.
pub fn back() -> bool {
    let open = {
        let ui = SettingsUi::read();
        ui.shown && ui.picker.is_some()
    };
    if open {
        close_picker();
    }
    open
}

// True while a program may be asking for a password. The bar lets go of the
// keyboard then, or nothing could be typed into the prompt.
pub fn wants_keyboard_free() -> bool {
    jobs::asking()
}

// `amane-shell settings`: tells the running bar over its socket, and says how it went.
pub fn ask_to_open() -> i32 {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;

    if std::env::var_os("XDG_RUNTIME_DIR").is_none() {
        eprintln!("amane-shell: XDG_RUNTIME_DIR is not set.");
        return 1;
    }
    let answer = UnixStream::connect(amane::ipc_socket()).and_then(|mut stream| {
        stream.set_read_timeout(Some(Duration::from_secs(3)))?;
        amane::IpcCall::new("settings", &[]).write(&mut stream)?;
        stream.shutdown(std::net::Shutdown::Write)?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        stream.flush()?;
        Ok(answer)
    });
    match answer {
        Ok(answer) if answer.trim() == "ok" => 0,
        Ok(answer) => {
            eprintln!("amane-shell: the bar answered: {}", answer.trim());
            1
        }
        Err(error) => {
            eprintln!("amane-shell: could not reach the bar ({error}). Is it running?");
            1
        }
    }
}

fn say(text: impl Into<String>) {
    put_message(text.into(), false);
}

fn say_error(text: impl Into<String>) {
    put_message(text.into(), true);
}

fn put_message(text: String, error: bool) {
    SettingsUi::write().message = Some(Message {
        text,
        error,
        at: Instant::now(),
    });
}

fn go_to(page: Page) {
    bounce::unhover();
    {
        let mut ui = SettingsUi::write();
        ui.page = page;
        ui.picker = None;
        ui.message = None;
    }
    page.entered();
}

fn open_picker(
    title: impl Into<String>,
    options: Vec<String>,
    chosen: Option<usize>,
    pick: impl Fn(usize) + Send + Sync + 'static,
) {
    bounce::unhover();
    SettingsUi::write().picker = Some(Picker {
        title: title.into(),
        options,
        chosen,
        pick: Arc::new(pick),
    });
}

fn close_picker() {
    bounce::unhover();
    SettingsUi::write().picker = None;
}

#[derive(Clone, Copy)]
pub struct Growth {
    // 0 is the center menu and 1 the full page, as width and height progress
    pub across: f32,
    pub down: f32,
}

pub fn advance() -> Growth {
    let shown = is_shown();
    let stretch = morph().advance(shown);
    Growth {
        across: stretch.across,
        down: stretch.down,
    }
}

fn fit(window_width: f32) -> f32 {
    if window_width > 0.0 {
        ((window_width - 8.0) / WIDTH).clamp(0.3, 1.0)
    } else {
        1.0
    }
}

// the size the menu grows to for this page
pub fn size(window_width: f32) -> (f32, f32) {
    let fit = fit(window_width);
    (WIDTH * fit, HEIGHT * fit)
}

pub fn face(window_width: f32, growth: Growth, opacity: f32, live: bool) -> Rectangle {
    let (arrived, page, picker, message) = {
        let ui = SettingsUi::read();
        let message = ui
            .message
            .as_ref()
            .map(|message| (message.text.clone(), message.error));
        (ui.arrived, ui.page, ui.picker.clone(), message)
    };
    let enter = arrived.pop(0.05);
    if (1.0 - enter).abs() > 0.001 {
        request_frame();
    }

    let body = Row::new(vec![
        Box::new(nav(page)),
        Box::new(content(page, picker, message)),
    ])
    .gap(16.0);
    let body = Rectangle::new()
        .width(INNER)
        .height(BODY + 8.0)
        .padding(Padding {
            top: 8.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        })
        .translate(0.0, 14.0 * (1.0 - enter))
        .child(body);
    let rule = Rectangle::new()
        .width(INNER)
        .height(RULE)
        .child(ui::ticks(INNER));
    let mut column = Rectangle::new()
        .width(WIDTH)
        .height(HEIGHT)
        .padding(Padding {
            top: TOP,
            right: SIDE,
            bottom: BOTTOM,
            left: SIDE,
        })
        .child(
            Column::new(vec![Box::new(header(live)), Box::new(rule), Box::new(body)]).width(INNER),
        );
    if !live {
        // on its way out it takes no clicks
        column = column.on_click(|_| {});
    }

    let fit = fit(window_width);
    // scaled about its middle, so it is moved back up to stay hung from the top
    Rectangle::new()
        .width(WIDTH)
        .height(HEIGHT)
        .scale(fit)
        .translate(0.0, -HEIGHT * (1.0 - fit) / 2.0)
        .opacity(opacity * ramp(growth.down, 0.15, 0.7))
        .align_child(Center, Start)
        .child(column)
}

// the time and date, as on the center menu; a click folds the menu back
fn header(live: bool) -> Rectangle {
    let (time, date) = {
        let clock = Clock::read();
        (clock.face.clone(), clock.date.to_uppercase())
    };
    let when = Row::new(vec![
        Box::new(ui::dot()),
        Box::new(label(time, 14.0, palette().ink).weight(Weight::SemiBold)),
        Box::new(ui::spaced(&date, 11.0, palette().muted, 0.9)),
    ])
    .gap(10.0)
    .align(Center);
    let escape = Rectangle::new()
        .width(ui::text_width("ESC", 10.0) + 14.0)
        .height(18.0)
        .radius(ui::ROUND)
        .fill(controls::fill())
        .align_child(Center, Center)
        .child(label("ESC", 10.0, palette().ink));
    let name_width = ui::caption_width("Settings");
    let right = Row::new(vec![
        Box::new(ui::caption("Settings", palette().muted)),
        Box::new(escape),
    ])
    .gap(10.0)
    .align(Center);
    let right_width = name_width + 10.0 + ui::text_width("ESC", 10.0) + 14.0;
    let header = Rectangle::new().width(INNER).height(HEADER).child(
        Row::new(vec![
            Box::new(
                Rectangle::new()
                    .width(INNER - right_width)
                    .height(HEADER)
                    .align_child(Start, Center)
                    .child(when),
            ),
            Box::new(
                Rectangle::new()
                    .width(right_width)
                    .height(HEADER)
                    .align_child(End, Center)
                    .child(right),
            ),
        ])
        .align(Center),
    );
    if live {
        header
            .on_click(|_| {
                crate::dismiss_rofi();
                crate::center_menu::close();
            })
            .cursor(Cursor::Pointer)
    } else {
        header
    }
}

fn nav(current: Page) -> Rectangle {
    let mut items: Vec<Box<dyn Widget>> = Vec::new();
    for (index, page) in Page::ALL.into_iter().enumerate() {
        let is_on = page == current;
        let color = if is_on { Color::WHITE } else { palette().ink };
        let id = ("settings-nav", index as u32);
        let background = if is_on {
            controls::on()
        } else if bounce::is_hovered(id) {
            controls::fill()
        } else {
            Color::TRANSPARENT
        };
        let button = Rectangle::new()
            .width(NAV_BUTTON)
            .height(36.0)
            .radius(ui::ROUND)
            .fill(background)
            .padding(Padding {
                top: 0.0,
                right: 10.0,
                bottom: 0.0,
                left: 10.0,
            })
            .align_child(Start, Center)
            .child(
                Row::new(vec![
                    Box::new(icons::icon(page, color)),
                    Box::new(label(page.name(), 12.0, color)),
                ])
                .gap(10.0)
                .align(Center),
            );
        items.push(Box::new(pressable(button, id, 0.03, move || go_to(page))));
    }
    let used = Page::ALL.len() as f32 * 40.0;
    let notes = Column::new(vec![
        Box::new(
            Row::new(vec![
                Box::new(controls::lock(palette().muted)),
                Box::new(label("asks password", 10.0, palette().muted)),
            ])
            .gap(6.0)
            .align(Center),
        ),
        Box::new(label("Super+I opens this", 10.0, palette().muted)),
    ])
    .gap(6.0);
    items.push(Box::new(
        Rectangle::new()
            .width(NAV_BUTTON)
            .height(BODY - used)
            .align_child(Start, End)
            .child(notes),
    ));
    let rule = Rectangle::new()
        .width(1.0)
        .height(BODY)
        .fill(controls::line());
    Rectangle::new()
        .width(NAV)
        .height(BODY)
        .child(Row::new(vec![
            Box::new(
                Rectangle::new()
                    .width(NAV - 1.0)
                    .height(BODY)
                    .child(Column::new(items).gap(4.0)),
            ),
            Box::new(rule),
        ]))
}

fn content(page: Page, picker: Option<Picker>, message: Option<(String, bool)>) -> Rectangle {
    let title = match &picker {
        Some(picker) => picker.title.to_uppercase(),
        None => page.name().to_uppercase(),
    };
    let name = Row::new(vec![
        Box::new(ui::dot()),
        Box::new(ui::spaced(&title, 12.0, palette().ink, 1.6)),
    ])
    .gap(10.0)
    .align(Center);
    let name_width = ui::DOT + 10.0 + ui::text_width(&title, 12.0) + title.len() as f32 * 1.6;

    let button = if picker.is_some() {
        Some(controls::button(
            ("settings-back", 0),
            "‹ Back",
            10.0,
            false,
            close_picker,
        ))
    } else {
        page.reset().map(|reset| {
            controls::button(("settings-reset-page", 0), "Reset page", 10.0, false, reset)
        })
    };
    let button_width = button.as_ref().map_or(0.0, |(width, _)| width + 10.0);
    let room = (CONTENT - name_width - 10.0 - button_width).max(0.0);
    let note = match message {
        Some((text, error)) => label(
            controls::fitted(&text, 10.0, room),
            10.0,
            if error {
                palette().bright
            } else {
                palette().ink
            },
        ),
        None if picker.is_some() => label("", 10.0, palette().muted),
        None => label(
            controls::fitted(page.applies(), 10.0, room),
            10.0,
            palette().muted,
        ),
    };
    let mut head: Vec<Box<dyn Widget>> = vec![
        Box::new(
            Rectangle::new()
                .width(CONTENT - room - button_width)
                .height(TITLE)
                .align_child(Start, Center)
                .child(name),
        ),
        Box::new(
            Rectangle::new()
                .width(room)
                .height(TITLE)
                .align_child(End, Center)
                .child(note),
        ),
    ];
    if let Some((width, button)) = button {
        head.push(Box::new(
            Rectangle::new()
                .width(width + 10.0)
                .height(TITLE)
                .align_child(End, Center)
                .child(button),
        ));
    }

    let inside: Box<dyn Widget> = match picker {
        Some(picker) => Box::new(
            ScrollArea::new("settings-picker", list(&picker))
                .width(CONTENT)
                .height(PAGE),
        ),
        None => Box::new(
            ScrollArea::new(page.scroll_id(), Column::new(page.body()).width(CONTENT))
                .width(CONTENT)
                .height(PAGE),
        ),
    };
    Rectangle::new().width(CONTENT).height(BODY).child(
        Column::new(vec![
            Box::new(
                Rectangle::new()
                    .width(CONTENT)
                    .height(TITLE)
                    .child(Row::new(head).align(Center)),
            ),
            inside,
        ])
        .width(CONTENT),
    )
}

fn list(picker: &Picker) -> Column {
    let mut rows: Vec<Box<dyn Widget>> = Vec::new();
    for (index, option) in picker.options.iter().enumerate() {
        let is_on = picker.chosen == Some(index);
        let id = ("settings-option", index as u32);
        let background = if is_on {
            controls::on()
        } else if bounce::is_hovered(id) {
            controls::fill_hovered()
        } else {
            controls::fill()
        };
        let row = Rectangle::new()
            .width(CONTENT)
            .height(28.0)
            .radius(ui::ROUND)
            .fill(background)
            .padding(Padding {
                top: 0.0,
                right: 12.0,
                bottom: 0.0,
                left: 12.0,
            })
            .align_child(Start, Center)
            .child(label(
                controls::fitted(option, 11.0, CONTENT - 24.0),
                11.0,
                if is_on { Color::WHITE } else { palette().ink },
            ));
        let pick = Arc::clone(&picker.pick);
        rows.push(Box::new(pressable(row, id, 0.01, move || {
            close_picker();
            pick(index);
        })));
    }
    Column::new(rows).width(CONTENT).gap(4.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_fits_the_bar_window() {
        let tall = std::hint::black_box(HEIGHT);
        assert!(tall * 1.07 < crate::BAR_WINDOW_HEIGHT);
    }

    #[test]
    fn every_page_has_its_own_scroll_position() {
        let mut ids: Vec<&str> = Page::ALL.iter().map(|page| page.scroll_id()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), Page::ALL.len());
    }
}
