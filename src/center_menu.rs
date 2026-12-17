// SPDX-License-Identifier: GPL-3.0-or-later
//! The center menu. It is not a popup: the clock pill in the middle of the bar
//! stretches into it and shrinks back (see morph).

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use amane::{
    Align, Audio, Center, Color, Column, Cursor, End, Gradient, InputArea, Media, Padding, Parent,
    Rectangle, Row, Service, Shadow, SpaceBetween, Stack, Start, Weight, Widget, window_size,
};

use crate::bounce::pressable;
use crate::calendar;
use crate::morph::{Morph, mix, ramp};
use crate::settings;
use crate::theme::{self, Panel};
use crate::ui::{self, Icon, Tone};
use crate::visualizer::{self, Visualizer};
use crate::weather::{Reading, Weather};
use crate::weather_app;
use crate::{BAR_HEIGHT, Clock, PANEL_HEIGHT, label, palette};

pub const CLOSED_WIDTH: f32 = 230.0;
const OPEN_WIDTH: f32 = 560.0;
const OPEN_HEIGHT: f32 = 360.0;
// where the pill sits inside the bar: centered in BAR_HEIGHT
pub const PILL_TOP: f32 = (BAR_HEIGHT - PANEL_HEIGHT) / 2.0;
// inside the menu's sides, border and all
const SIDE: f32 = 19.0;
pub const CONTENT_WIDTH: f32 = OPEN_WIDTH - SIDE * 2.0;
// the parts of the open menu from the top; each height counts the space above it
// reaches the top edge, so the spot that opened the menu also closes it
const HEADER_HEIGHT: f32 = 32.0;
const RULE_HEIGHT: f32 = 1.0 + ui::TICKS_HEIGHT;
const WEATHER_HEIGHT: f32 = 12.0 + HEADING_HEIGHT + 8.0 + FORECAST_HEIGHT;
const SOUND_HEIGHT: f32 = 16.0 + OUTPUT_HEIGHT + 10.0 + SLIDER_HEIGHT;
const SPECTRUM_HEIGHT: f32 = 16.0 + BARS_HEIGHT;
const SHORTCUTS_HEIGHT: f32 = 16.0 + SHORTCUT_HEIGHT;

// the open menu is shorter by the visualizer when that is switched off
fn open_height() -> f32 {
    if settings::prefs::current().bar.visualizer || calendar::is_shown() {
        OPEN_HEIGHT
    } else {
        OPEN_HEIGHT - SPECTRUM_HEIGHT
    }
}

const HEADING_HEIGHT: f32 = 24.0;
const FORECAST_HEIGHT: f32 = 71.0;
const NOW_WIDTH: f32 = 210.0;
const NOW_GAP: f32 = 28.0;
const TEMPERATURE_SIZE: f32 = 46.0;
const HOURS: usize = 6;
const HOUR_WIDTH: f32 = 36.0;
const OUTPUT_HEIGHT: f32 = 32.0;
const PLAYER_WIDTH: f32 = 28.0 * 3.0 + 2.0 * 2.0;
const SLIDER_HEIGHT: f32 = 16.0;
const VALUE_WIDTH: f32 = 22.0;
const TRACK_WIDTH: f32 = CONTENT_WIDTH - ui::ICON - VALUE_WIDTH - 20.0;
const BARS_HEIGHT: f32 = 44.0;
const BAR_WIDTH: f32 = 4.0;
const SHORTCUT_HEIGHT: f32 = 34.0;
const SHORTCUT_GAP: f32 = 8.0;

// how often the name of the output is asked for while the menu is open
const DEVICE_POLL: Duration = Duration::from_secs(2);

// how long the pointer may be away before the menu folds back into the bar
const LEAVE_GRACE: Duration = Duration::from_millis(600);
// the pointer may drift this far past the open menu without counting as gone
const INPUT_SLOP: f32 = 8.0;

// set while the pill is open or still moving, which keeps the bar from hiding
static PINS_BAR: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
pub struct CenterMenu {
    open: bool,
}

impl Service for CenterMenu {
    fn new() -> Self {
        Self::default()
    }

    // folds the menu once the pointer has left the bar and the menu
    fn listen() {
        let mut outside_since: Option<Instant> = None;
        loop {
            thread::sleep(Duration::from_millis(100));
            // the settings menu stays until it is closed: it is worked in for a while,
            // and can be opened from the keyboard with the pointer elsewhere
            if !is_open() || crate::bar_hovered() || settings::is_shown() {
                outside_since = None;
                continue;
            }
            if outside_since.get_or_insert_with(Instant::now).elapsed() >= LEAVE_GRACE {
                outside_since = None;
                close();
            }
        }
    }
}

pub fn is_open() -> bool {
    CenterMenu::read().open
}

pub fn pins_bar() -> bool {
    PINS_BAR.load(Ordering::Relaxed)
}

// Super+I and `goad-os settings`: opens the menu on its settings, or folds it away.
pub fn toggle_settings() {
    if is_open() && settings::is_shown() {
        close();
        return;
    }
    crate::dismiss_rofi();
    if is_open() {
        weather_app::reset(false);
    } else {
        open();
    }
    settings::show();
}

fn open() {
    weather_app::reset(!pins_bar());
    settings::reset(!pins_bar());
    PINS_BAR.store(true, Ordering::Relaxed);
    crate::notifications::close();
    // every opening starts on the player, not on a page left from last time
    crate::calendar::reset();
    CenterMenu::write().open = true;
}

// the read ends before the write begins, and a closed menu causes no redraw
pub fn close() {
    if is_open() {
        CenterMenu::write().open = false;
    }
}

// one step of the animation, as (width progress, height progress)
fn advance_morph(open: bool) -> (f32, f32) {
    static MORPH: OnceLock<Mutex<Morph>> = OnceLock::new();
    let stretch = MORPH
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .advance(open);
    PINS_BAR.store(open || stretch.moving, Ordering::Relaxed);
    (stretch.across, stretch.down)
}

// What takes the pointer: the bar strip always, and the open menu while it is
// open. Everything else in the tall window clicks through to the apps below.
pub fn input_region(open: bool) -> Vec<InputArea> {
    let (window_width, _) = window_size();
    // the compositor trims the strip to the window, so any generous width will do
    let mut areas = vec![InputArea {
        x: 0,
        y: 0,
        width: i32::from(u16::MAX),
        height: BAR_HEIGHT as i32,
    }];
    if open {
        let (wide, tall) = if settings::is_shown() {
            settings::size(window_width)
        } else if weather_app::is_shown() {
            weather_app::resting_size(window_width)
        } else {
            (OPEN_WIDTH, open_height())
        };
        let width = wide + INPUT_SLOP * 2.0;
        areas.push(InputArea {
            x: ((window_width - width) / 2.0).floor() as i32,
            y: 0,
            width: width.ceil() as i32,
            height: (PILL_TOP + tall + INPUT_SLOP).ceil() as i32,
        });
    }
    areas
}

// The full-window layer holding the pill, centered and hanging from the top.
pub fn view(open: bool) -> Rectangle {
    let (across, down) = advance_morph(open);
    let growth = weather_app::advance();
    let grown = settings::advance();
    let (window_width, _) = window_size();
    // what the open menu measures: its own size, grown toward the size of the
    // weather page or of the settings, whichever is coming or going
    let (page_width, page_height) = weather_app::size(window_width, growth);
    let (settings_width, settings_height) = settings::size(window_width);
    let full_width = mix(
        mix(OPEN_WIDTH, page_width, growth.across),
        settings_width,
        grown.across,
    );
    let full_height = mix(
        mix(open_height(), page_height, growth.down),
        settings_height,
        grown.down,
    );
    let width = mix(CLOSED_WIDTH, full_width, across);
    let height = mix(PANEL_HEIGHT, full_height, down).max(PANEL_HEIGHT - 4.0);
    let reveal = down.clamp(0.0, 1.0);

    // Every face is laid out at its final size and the growing pill uncovers
    // them, so nothing reflows while it stretches.
    let weather_up = growth.down > 0.001 && (open || reveal > 0.001);
    let settings_up = grown.down > 0.001 && (open || reveal > 0.001);
    // the pages are laid out at their design width, and scaled where that is too wide
    let stage = if weather_up {
        weather_app::WIDTH
    } else if settings_up {
        settings::WIDTH
    } else {
        OPEN_WIDTH
    };
    let mut faces: Vec<Box<dyn Widget>> = Vec::new();
    let compact_opacity = 1.0 - ramp(reveal, 0.0, 0.22);
    if compact_opacity > 0.0 {
        faces.push(centered(stage, compact_face(compact_opacity, reveal)));
    } else {
        // keeps the stack as wide as the menu, so every face stays centered
        faces.push(Box::new(Rectangle::new().width(stage).height(PANEL_HEIGHT)));
    }
    // the first page gives way to the other two as the menu grows
    let giving_way = 1.0 - ramp(growth.down.max(grown.down), 0.0, 0.3);
    if (open || reveal > 0.001) && giving_way > 0.0 {
        let live = open && !weather_app::is_shown() && !settings::is_shown();
        faces.push(centered(stage, menu_face(live, reveal).opacity(giving_way)));
    }
    if weather_up {
        let live = open && weather_app::is_shown();
        let face = weather_app::face(window_width, growth, ramp(reveal, 0.22, 0.7), live);
        faces.push(centered(stage, face));
    }
    if settings_up {
        let live = open && settings::is_shown();
        let face = settings::face(window_width, grown, ramp(reveal, 0.22, 0.7), live);
        faces.push(centered(stage, face));
    }

    // after the weather page has been drawn, which is where the thunder is known
    let shake = weather_app::shake();
    let mut pill = Rectangle::new()
        .width(width)
        .height(height)
        .align_child(Center, Start)
        .clip()
        // the thunder jolts the whole menu
        .translate(shake.0, shake.1)
        .child(Stack::new(faces));
    // every corner is the same
    let round = mix(theme::PILL_ROUND, theme::PILL_OPEN_ROUND, reveal);
    // the border draws in as the weather's boxes arrive with borders of their own
    let slim = (growth.down * (1.0 - grown.down)).clamp(0.0, 1.0) * reveal;
    pill = theme::dressed(pill, Panel::Menu, (round, round), slim);
    pill = theme::lights_up(pill, Panel::Menu);
    // Open, only the header closes it (see header), so a near miss on a control
    // does nothing.
    if !open {
        pill = pill
            .on_click(|_| {
                crate::dismiss_rofi();
                self::open();
            })
            .cursor(Cursor::Pointer);
    }

    Rectangle::new()
        .width(Parent)
        .height(Parent)
        .padding(Padding {
            top: PILL_TOP,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        })
        .align_child(Center, Start)
        .child(pill)
}

// a face in the middle of a stage as wide as the widest one
fn centered(stage: f32, face: Rectangle) -> Box<dyn Widget> {
    Box::new(
        Rectangle::new()
            .width(stage)
            .height(PANEL_HEIGHT)
            .align_child(Center, Start)
            .child(face),
    )
}

// the lit dot, the time and the date, as they head the bar and the menu
fn moment() -> Vec<Box<dyn Widget>> {
    let clock = Clock::read();
    let time = clock.face.clone();
    let date = clock.date.to_uppercase();
    drop(clock);

    vec![
        Box::new(ui::dot()),
        Box::new(label(time, 14.0, palette().ink).weight(Weight::SemiBold)),
        Box::new(ui::spaced(&date, 11.0, palette().muted, 0.9)),
    ]
}

// the clock exactly as it sits in the bar
fn compact_face(opacity: f32, reveal: f32) -> Rectangle {
    // as wide as the menu and as narrow in content as the pill, centered
    Rectangle::new()
        .width(OPEN_WIDTH)
        .height(PANEL_HEIGHT)
        .align_child(Center, Center)
        .opacity(opacity)
        .translate(0.0, reveal * 14.0)
        .child(Row::new(moment()).gap(10.0).align(Center))
}

// one part of the open menu, fading and dropping into place as it is uncovered
fn section(height: f32, amount: f32, child: impl Widget + 'static) -> Rectangle {
    Rectangle::new()
        .width(CONTENT_WIDTH)
        .height(height)
        .align_child(Start, End)
        .opacity(amount)
        .translate(0.0, -10.0 * (1.0 - amount))
        .child(child)
}

fn menu_face(open: bool, reveal: f32) -> Rectangle {
    let mut rows: Vec<Box<dyn Widget>> = vec![
        Box::new(section(
            HEADER_HEIGHT,
            ramp(reveal, 0.22, 0.62),
            header(open),
        )),
        Box::new(section(
            RULE_HEIGHT,
            ramp(reveal, 0.3, 0.65),
            ui::ticks(CONTENT_WIDTH),
        )),
    ];
    if calendar::is_shown() {
        // one block standing in for everything under the rule, so the menu keeps its size
        rows.push(Box::new(section(
            12.0 + calendar::HEIGHT,
            ramp(reveal, 0.4, 0.9),
            calendar::page(),
        )));
    } else {
        rows.push(Box::new(section(
            WEATHER_HEIGHT,
            ramp(reveal, 0.4, 0.75),
            forecast(open),
        )));
        rows.push(Box::new(section(
            SOUND_HEIGHT,
            ramp(reveal, 0.5, 0.85),
            sound(),
        )));
        if settings::prefs::current().bar.visualizer {
            rows.push(Box::new(section(
                SPECTRUM_HEIGHT,
                ramp(reveal, 0.58, 0.92),
                spectrum(),
            )));
        }
        rows.push(Box::new(section(
            SHORTCUTS_HEIGHT,
            ramp(reveal, 0.66, 0.98),
            shortcuts(),
        )));
    }

    Rectangle::new()
        .width(OPEN_WIDTH)
        .height(open_height())
        .align_child(Center, Start)
        .child(Column::new(rows).width(CONTENT_WIDTH))
}

// text cut to a character count, for places where the width has to stay fitted
fn shorten(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut short: String = text.chars().take(limit.saturating_sub(1)).collect();
    short.push('…');
    short
}

// the time and date and the desktop's name; a click on it folds the menu
fn header(open: bool) -> Rectangle {
    const NAME: &str = "Deep Current";
    let name_width = ui::caption_width(NAME);
    let when = Rectangle::new()
        .width(CONTENT_WIDTH - name_width)
        .height(HEADER_HEIGHT)
        .align_child(Start, Center)
        .child(Row::new(moment()).gap(10.0).align(Center));
    let header = Rectangle::new()
        .width(CONTENT_WIDTH)
        .height(HEADER_HEIGHT)
        .child(
            Row::new(vec![
                Box::new(when),
                Box::new(ui::caption(NAME, palette().muted)),
            ])
            .align(Center),
        );
    if open {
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

fn show_weather() {
    crate::dismiss_rofi();
    weather_app::show();
}

// the weather now and over the coming hours, and the way to the weather page
fn forecast(open: bool) -> Column {
    const BUTTON: f32 = 58.0;
    let open_page = Rectangle::new()
        .width(BUTTON)
        .height(HEADING_HEIGHT)
        .align_child(Center, Center)
        .child(
            Row::new(vec![
                Box::new(label("Open", 12.0, palette().ink)),
                Box::new(label("›", 12.0, palette().muted)),
            ])
            .gap(6.0)
            .align(Center),
        );
    let open_page = if open {
        ui::press(
            open_page,
            ("weather-open", 0),
            Tone::Fill,
            0.08,
            show_weather,
        )
    } else {
        ui::tile(open_page, ("weather-open", 0), Tone::Fill)
    };
    let heading = Row::new(vec![
        Box::new(
            Rectangle::new()
                .width(CONTENT_WIDTH - BUTTON)
                .height(HEADING_HEIGHT)
                .align_child(Start, Center)
                .child(ui::caption("Weather", palette().muted)),
        ),
        Box::new(open_page),
    ]);

    let weather = Weather::read();
    let body: Box<dyn Widget> = match &*weather {
        Weather::Ready(reading) => Box::new(
            Row::new(vec![
                Box::new(conditions(reading)),
                Box::new(coming_hours(reading)),
            ])
            .gap(NOW_GAP)
            .align(Align::End),
        ),
        Weather::Loading => Box::new(label("Fetching weather…", 11.0, palette().muted)),
        Weather::Unavailable => Box::new(label("Weather unavailable", 11.0, palette().muted)),
    };
    drop(weather);
    let mut body_box = Rectangle::new()
        .width(CONTENT_WIDTH)
        .height(FORECAST_HEIGHT)
        .align_child(Start, Center)
        .child(Row::new(vec![body]));
    if open {
        body_box = pressable(body_box, ("weather-body", 0), 0.01, show_weather);
    }

    Column::new(vec![Box::new(heading), Box::new(body_box)])
        .width(CONTENT_WIDTH)
        .gap(8.0)
}

// the temperature in large figures, what the sky is doing, and wind and humidity
fn conditions(reading: &Reading) -> Rectangle {
    let temperature_width = ui::text_width(&reading.temperature, TEMPERATURE_SIZE);
    let room = NOW_WIDTH - temperature_width - 12.0;
    let columns = (room / (13.0 * ui::ADVANCE)).max(4.0) as usize;
    let temperature = Rectangle::new()
        .width(temperature_width)
        .height(44.0)
        .align_child(Center, Center)
        .child(
            label(reading.temperature.clone(), TEMPERATURE_SIZE, palette().ink)
                .weight(Weight::Light),
        );
    let words = Column::new(vec![
        Box::new(label(
            shorten(&reading.condition, columns),
            13.0,
            palette().ink,
        )),
        Box::new(label(
            format!("Feels like {}", reading.feels_like),
            11.0,
            palette().muted,
        )),
    ])
    .gap(2.0);
    let now = Row::new(vec![Box::new(temperature), Box::new(words)])
        .gap(12.0)
        .align(Align::End);

    // "14 km/h NW" without the direction, which there is no room for
    let wind: Vec<&str> = reading.wind.split_whitespace().take(2).collect();
    let mut details: Vec<Box<dyn Widget>> = Vec::new();
    for (name, value) in [("WIND", wind.join(" ")), ("HUM", reading.humidity.clone())] {
        if value.is_empty() {
            continue;
        }
        details.push(Box::new(
            Row::new(vec![
                Box::new(label(name, 11.0, palette().bright)),
                Box::new(label(value, 11.0, palette().muted)),
            ])
            .gap(11.0 * ui::ADVANCE),
        ));
    }

    Rectangle::new()
        .width(NOW_WIDTH)
        .height(66.0)
        .align_child(Start, End)
        .child(
            Column::new(vec![
                Box::new(now),
                Box::new(Row::new(details).gap(2.0 * 11.0 * ui::ADVANCE)),
            ])
            .gap(6.0),
        )
}

// how tall each hour's mark is: the coldest shortest and the warmest tallest
fn mark_heights(temperatures: &[f32]) -> Vec<f32> {
    let low = temperatures.iter().copied().fold(f32::MAX, f32::min);
    let high = temperatures.iter().copied().fold(f32::MIN, f32::max);
    temperatures
        .iter()
        .map(|temperature| {
            let share = if high > low {
                (temperature - low) / (high - low)
            } else {
                0.5
            };
            14.0 + 16.0 * share
        })
        .collect()
}

// the next three-hour steps of the forecast: temperature, a mark and the hour
fn coming_hours(reading: &Reading) -> Row {
    let twelve_hour = Clock::read().twelve_hour;
    let hours = weather_app::next_hours(reading, HOURS);
    let temperatures: Vec<f32> = hours
        .iter()
        .map(|hour| {
            hour.temperature
                .trim_end_matches('°')
                .parse()
                .unwrap_or_default()
        })
        .collect();

    let columns: Vec<Box<dyn Widget>> = hours
        .iter()
        .zip(mark_heights(&temperatures))
        .map(|(hour, height)| {
            let name = if twelve_hour {
                weather_app::hour_name(hour.minute)
            } else {
                format!("{:02}", hour.minute / 60)
            };
            let mark =
                Rectangle::new()
                    .width(4.0)
                    .height(height)
                    .radius(2.0)
                    .fill(Gradient::linear(
                        0.0,
                        [(0.0, palette().accent), (1.0, palette().bright)],
                    ));
            let column = Column::new(vec![
                Box::new(label(hour.temperature.clone(), 11.0, palette().ink)),
                Box::new(
                    Rectangle::new()
                        .width(HOUR_WIDTH)
                        .height(36.0)
                        .align_child(Center, End)
                        .child(mark),
                ),
                Box::new(label(name, 10.0, palette().muted)),
            ])
            .gap(4.0)
            .align(Center);
            Box::new(
                Rectangle::new()
                    .width(HOUR_WIDTH)
                    .height(FORECAST_HEIGHT)
                    .align_child(Center, End)
                    .child(column),
            ) as Box<dyn Widget>
        })
        .collect();

    Row::new(columns)
        .width(CONTENT_WIDTH - NOW_WIDTH - NOW_GAP)
        .justify(SpaceBetween)
}

// the shared look of a text button, here and on the calendar and weather pages
pub fn button(
    width: f32,
    height: f32,
    text: impl Into<String>,
    size: f32,
    active: bool,
) -> Rectangle {
    let (tone, color) = if active {
        (Tone::On, Color::WHITE)
    } else {
        (Tone::Fill, palette().ink)
    };
    let mut text = label(text, size, color);
    if active {
        text = text.weight(Weight::SemiBold);
    }
    Rectangle::new()
        .width(width)
        .height(height)
        .fill(tone.fill(false))
        .radius(ui::ROUND)
        .align_child(Center, Center)
        .cursor(Cursor::Pointer)
        .child(text)
}

// The player's state is copied here on its own thread: Amane's Media service
// holds its lock while it waits on D-Bus, which would stall the animation.
#[derive(Default, Clone, PartialEq)]
pub struct NowPlaying {
    present: bool,
    playing: bool,
    title: String,
    artist: String,
}

impl Service for NowPlaying {
    fn new() -> Self {
        Self::default()
    }

    fn listen() {
        loop {
            let next = {
                let media = Media::read();
                let player = media.active();
                Self {
                    present: player.is_some(),
                    playing: media.playing(),
                    title: media.title().to_owned(),
                    artist: player.map_or_else(String::new, |player| {
                        if player.artist().is_empty() {
                            player.identity().to_owned()
                        } else {
                            player.artist().to_owned()
                        }
                    }),
                }
            };
            let changed = *Self::read() != next;
            if changed {
                *Self::write() = next;
            }
            thread::sleep(Duration::from_millis(250));
        }
    }
}

// the name PipeWire gives the default output
#[derive(Default)]
struct OutputDevice {
    name: String,
}

impl Service for OutputDevice {
    // never runs the command: this is on whichever thread reads first
    fn new() -> Self {
        Self::default()
    }

    // asks while the menu is open, without holding the lock
    fn listen() {
        let mut asked: Option<Instant> = None;
        loop {
            if !is_open() {
                asked = None;
            } else if asked.is_none_or(|asked| asked.elapsed() >= DEVICE_POLL) {
                asked = Some(Instant::now());
                let name = read_output_device();
                let changed = Self::read().name != name;
                if changed {
                    Self::write().name = name;
                }
            }
            thread::sleep(Duration::from_millis(150));
        }
    }
}

fn read_output_device() -> String {
    Command::new("wpctl")
        .args(["inspect", "@DEFAULT_AUDIO_SINK@"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| device_name(&String::from_utf8_lossy(&output.stdout)))
        .unwrap_or_default()
}

// the friendliest of the names in what `wpctl inspect` prints
fn device_name(inspect: &str) -> Option<String> {
    ["node.description", "node.nick", "node.name"]
        .iter()
        .find_map(|key| {
            inspect.lines().find_map(|line| {
                let line = line.trim_start().trim_start_matches('*').trim_start();
                let value = line.strip_prefix(key)?.trim_start().strip_prefix('=')?;
                Some(value.trim().trim_matches('"').to_owned())
            })
        })
}

// what is playing, as one line, or nothing at all
fn track_line() -> Option<String> {
    let track = NowPlaying::read().clone();
    if !track.present {
        return None;
    }
    let title = if track.title.is_empty() {
        String::from("Unknown track")
    } else {
        track.title
    };
    Some(if track.artist.is_empty() {
        title
    } else {
        format!("{title} — {}", track.artist)
    })
}

// a square button for the player
fn control(which: Icon, id: &'static str, on_click: fn()) -> Rectangle {
    let control = Rectangle::new()
        .width(28.0)
        .height(28.0)
        .align_child(Center, Center)
        .child(ui::icon(which, palette().ink));
    ui::press(control, (id, 0), Tone::Bare, 0.12, on_click)
}

// the output and what plays on it, the player's buttons, and the volume
fn sound() -> Column {
    let width = CONTENT_WIDTH - PLAYER_WIDTH - 12.0;
    let mut heading: Vec<Box<dyn Widget>> = vec![Box::new(ui::caption("Output", palette().muted))];
    if let Some(track) = track_line() {
        let room = width - ui::caption_width("Output") - 12.0;
        let columns = (room / (10.0 * ui::ADVANCE)) as usize;
        heading.push(Box::new(label(
            shorten(&track, columns),
            10.0,
            palette().muted,
        )));
    }
    let device = OutputDevice::read().name.clone();
    let device = if device.is_empty() {
        String::from("Default output")
    } else {
        shorten(&device, (width / (13.0 * ui::ADVANCE)) as usize)
    };
    let names = Column::new(vec![
        Box::new(Row::new(heading).gap(12.0).align(Center)),
        Box::new(label(device, 13.0, palette().ink)),
    ])
    .gap(2.0);

    let playing = NowPlaying::read().playing;
    let which = if playing { Icon::Pause } else { Icon::Play };
    let controls = Row::new(vec![
        Box::new(control(Icon::Previous, "media-previous", Media::previous)),
        Box::new(control(which, "media-play", Media::play_pause)),
        Box::new(control(Icon::Next, "media-next", Media::next)),
    ])
    .gap(2.0)
    .align(Center);

    let output = Row::new(vec![
        Box::new(
            Rectangle::new()
                .width(CONTENT_WIDTH - PLAYER_WIDTH)
                .height(OUTPUT_HEIGHT)
                .align_child(Start, Center)
                .clip()
                .child(names),
        ),
        Box::new(controls),
    ])
    .align(Center);

    Column::new(vec![Box::new(output), Box::new(volume_row())])
        .width(CONTENT_WIDTH)
        .gap(10.0)
}

fn spectrum() -> Rectangle {
    let visualizer = Visualizer::read();
    let levels = visualizer.levels;
    let status = visualizer.status;
    drop(visualizer);

    let message = match status {
        visualizer::Status::Ready => None,
        visualizer::Status::Missing => Some("Install cava to show the visualizer"),
        visualizer::Status::Failed => Some("Visualizer stopped: see amane-shell.log"),
    };
    let inside: Box<dyn Widget> = if let Some(message) = message {
        Box::new(
            Rectangle::new()
                .width(CONTENT_WIDTH)
                .height(BARS_HEIGHT - 1.0)
                .align_child(Center, Center)
                .child(label(message, 11.0, palette().muted)),
        )
    } else {
        let bars: Vec<Box<dyn Widget>> = levels
            .iter()
            .map(|&level| {
                let amount = f32::from(level) / 100.0;
                Box::new(
                    Rectangle::new()
                        .width(BAR_WIDTH)
                        .height(3.0 + (BARS_HEIGHT - 5.0) * amount)
                        .fill(Gradient::linear(
                            0.0,
                            [(0.0, palette().accent), (1.0, palette().bright)],
                        ))
                        .radius_top_left(2.0)
                        .radius_top_right(2.0),
                ) as Box<dyn Widget>
            })
            .collect();
        let gap = (CONTENT_WIDTH - BAR_WIDTH * bars.len() as f32) / (bars.len() - 1) as f32;
        Box::new(
            Row::new(bars)
                .height(BARS_HEIGHT - 1.0)
                .gap(gap)
                .align(Align::End),
        )
    };
    let floor = Rectangle::new()
        .width(CONTENT_WIDTH)
        .height(1.0)
        .fill(ui::bright(0.18));

    Rectangle::new()
        .width(CONTENT_WIDTH)
        .height(BARS_HEIGHT)
        .child(Column::new(vec![inside, Box::new(floor)]))
}

// drag, click or scroll on the slider to set the volume
fn volume_slider(volume: u8, muted: bool) -> Rectangle {
    const TRACK: f32 = 3.0;
    const KNOB: f32 = 11.0;

    let filled = TRACK_WIDTH * f32::from(volume.min(100)) / 100.0;
    let (from, to) = if muted {
        (ui::bright(0.3), ui::bright(0.45))
    } else {
        (palette().accent, palette().bright)
    };
    let level = Rectangle::new()
        .width(filled)
        .height(TRACK)
        .fill(Gradient::linear(90.0, [(0.0, from), (1.0, to)]))
        .radius(TRACK / 2.0);
    let track = Rectangle::new()
        .width(TRACK_WIDTH)
        .height(TRACK)
        .fill(ui::bright(0.2))
        .radius(TRACK / 2.0)
        .child(level);
    let mut knob = Rectangle::new()
        .width(KNOB)
        .height(KNOB)
        .radius(KNOB / 2.0)
        .fill(to);
    if !muted {
        knob = knob.shadow(Shadow::drop(palette().bright).blur(10.0).opacity(0.8));
    }
    let line = Rectangle::new()
        .width(TRACK_WIDTH)
        .height(SLIDER_HEIGHT)
        .align_child(Start, Center)
        .child(track);
    let handle = Rectangle::new()
        .width(TRACK_WIDTH)
        .height(SLIDER_HEIGHT)
        .align_child(Start, Center)
        .child(
            Rectangle::new()
                .width(KNOB)
                .height(KNOB)
                .translate(filled - KNOB / 2.0, 0.0)
                .child(knob),
        );

    Rectangle::new()
        .width(TRACK_WIDTH)
        .height(SLIDER_HEIGHT)
        .cursor(Cursor::Pointer)
        .child(Stack::new(vec![Box::new(line), Box::new(handle)]))
        .on_drag(|point| {
            let amount = (point.x / TRACK_WIDTH).clamp(0.0, 1.0);
            Audio::set_volume((amount * 100.0).round() as u8);
        })
        .on_scroll(crate::adjust_default_output_volume)
}

fn volume_row() -> Row {
    let audio = Audio::read();
    let volume = audio.volume();
    let muted = audio.muted();
    drop(audio);

    let which = if muted {
        Icon::SpeakerOff
    } else {
        Icon::Speaker
    };
    let mute = pressable(
        Rectangle::new()
            .width(ui::ICON)
            .height(SLIDER_HEIGHT)
            .child(ui::icon(which, palette().muted)),
        ("volume-mute", 0),
        0.2,
        Audio::toggle_mute,
    );
    let percent = Rectangle::new()
        .width(VALUE_WIDTH)
        .height(SLIDER_HEIGHT)
        .align_child(End, Center)
        .child(label(volume.to_string(), 12.0, palette().ink));

    Row::new(vec![
        Box::new(mute),
        Box::new(volume_slider(volume, muted)),
        Box::new(percent),
    ])
    .gap(10.0)
    .align(Center)
}

// one of the four buttons along the bottom
fn shortcut(which: Icon, text: &'static str, id: &'static str, on_click: fn()) -> Box<dyn Widget> {
    let width = (CONTENT_WIDTH - SHORTCUT_GAP * 3.0) / 4.0;
    let shortcut = Rectangle::new()
        .width(width)
        .height(SHORTCUT_HEIGHT)
        .align_child(Center, Center)
        .child(
            Row::new(vec![
                Box::new(ui::icon(which, palette().ink)),
                Box::new(label(text, 12.0, palette().ink)),
            ])
            .gap(6.0)
            .align(Center),
        );
    Box::new(ui::press(shortcut, (id, 0), Tone::Fill, 0.05, on_click))
}

fn shortcuts() -> Row {
    Row::new(vec![
        shortcut(Icon::Calendar, "Calendar", "calendar-open", calendar::show),
        shortcut(Icon::Bell, "Reminders", "reminders-open", || {
            crate::dismiss_rofi();
            crate::notifications::new_reminder();
        }),
        shortcut(Icon::Mixer, "Mixer", "audio-devices", || {
            // Rofi takes over the screen, so the menu folds out of its way
            close();
            crate::launch_audio_device_menu();
        }),
        shortcut(Icon::Sliders, "Settings", "settings-open", || {
            crate::dismiss_rofi();
            settings::show();
        }),
    ])
    .gap(SHORTCUT_GAP)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_open_parts_fit_the_menu() {
        let used = HEADER_HEIGHT
            + RULE_HEIGHT
            + WEATHER_HEIGHT
            + SOUND_HEIGHT
            + SPECTRUM_HEIGHT
            + SHORTCUTS_HEIGHT;
        assert!(used <= OPEN_HEIGHT - 18.0, "{used}");
        let page = std::hint::black_box(calendar::HEIGHT);
        assert!(HEADER_HEIGHT + RULE_HEIGHT + 12.0 + page <= OPEN_HEIGHT - 18.0);
    }

    #[test]
    fn the_output_is_named_by_its_description() {
        let inspect = "id 52, type PipeWire:Interface:Node\n    alsa.card = \"0\"\n  \
                       * node.description = \"Studio headphones\"\n  * node.name = \"alsa_output\"\n";
        assert_eq!(device_name(inspect).as_deref(), Some("Studio headphones"));
        assert_eq!(device_name("nothing here"), None);
    }

    #[test]
    fn the_warmest_hour_has_the_tallest_mark() {
        assert_eq!(mark_heights(&[4.0, 2.0, 3.0]), [30.0, 14.0, 22.0]);
        assert_eq!(mark_heights(&[1.0, 1.0]), [22.0, 22.0]);
        assert!(mark_heights(&[]).is_empty());
    }

    #[test]
    fn long_titles_are_shortened_by_characters() {
        assert_eq!(shorten("Clear", 8), "Clear");
        assert_eq!(shorten("São Paulo state", 6), "São P…");
    }
}
