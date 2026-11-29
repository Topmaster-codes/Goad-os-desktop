// SPDX-License-Identifier: GPL-3.0-or-later
//! The center menu. It is not a popup: the clock pill in the middle of the bar
//! stretches into it and shrinks back. Width and height ride separate springs,
//! so it widens first and then pours downward.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use amane::{
    Align, Audio, Center, Color, Column, Cursor, End, InputArea, Media, Padding, Parent, Rectangle,
    Row, Service, Stack, Start, Widget, request_frame, window_size,
};

use crate::visualizer::{self, Visualizer};
use crate::weather::{self, Weather};
use crate::{BAR_HEIGHT, Clock, PANEL_HEIGHT, accent, label, palette};

const CLOSED_WIDTH: f32 = 230.0;
const CLOSED_RADIUS: f32 = 8.0;
const OPEN_WIDTH: f32 = 420.0;
const OPEN_HEIGHT: f32 = 238.0;
const OPEN_RADIUS: f32 = 18.0;
// where the pill sits inside the bar: centered in BAR_HEIGHT
const PILL_TOP: f32 = (BAR_HEIGHT - PANEL_HEIGHT) / 2.0;
const CONTENT_WIDTH: f32 = 388.0;
// reaches the top edge, so the spot that opened the menu also closes it
const HEADER_HEIGHT: f32 = 66.0;
const HEADER_INSET: f32 = 10.0;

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
            if !is_open() || crate::bar_hovered() {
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

fn open() {
    PINS_BAR.store(true, Ordering::Relaxed);
    crate::close_notification_dropdown();
    CenterMenu::write().open = true;
}

// the read ends before the write begins, and a closed menu causes no redraw
pub fn close() {
    if is_open() {
        CenterMenu::write().open = false;
    }
}

// A damped spring that is simulated rather than timed, so reversing it halfway
// keeps its speed and never jumps.
#[derive(Default)]
struct Spring {
    value: f32,
    velocity: f32,
    last_step: Option<Instant>,
}

impl Spring {
    // returns whether it is still moving
    fn step(&mut self, target: f32, stiffness: f32, damping: f32, elapsed: f32) -> bool {
        const SLICE: f32 = 1.0 / 240.0;
        let mut remaining = elapsed;
        while remaining > 0.0 {
            let slice = remaining.min(SLICE);
            let force = stiffness * (target - self.value) - damping * self.velocity;
            self.velocity += force * slice;
            self.value += self.velocity * slice;
            remaining -= slice;
        }
        if (target - self.value).abs() < 0.001 && self.velocity.abs() < 0.01 {
            self.value = target;
            self.velocity = 0.0;
            return false;
        }
        true
    }

    fn advance(&mut self, target: f32, stiffness: f32, damping: f32, now: Instant) -> bool {
        // a spring at rest has no previous step, so its first step moves nothing
        let elapsed = self
            .last_step
            .map_or(0.0, |last| now.duration_since(last).as_secs_f32())
            .min(0.05);
        let moving = self.step(target, stiffness, damping, elapsed);
        self.last_step = moving.then_some(now);
        moving
    }
}

#[derive(Default)]
struct Morph {
    width: Spring,
    height: Spring,
}

// one step of the animation: how far the width and the height have come, where
// 0 is the bar pill and 1 the open menu (a spring may briefly pass either end)
fn advance_morph(open: bool) -> (f32, f32) {
    static MORPH: OnceLock<Mutex<Morph>> = OnceLock::new();
    let mut morph = MORPH
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    let target = if open { 1.0 } else { 0.0 };
    // (stiffness, damping). Opening bounces a little with the width leading;
    // closing is firmer with the height leading, so the pill never collapses.
    let (width, height) = if open {
        ((380.0, 28.0), (230.0, 20.0))
    } else {
        ((300.0, 31.0), (420.0, 38.0))
    };
    let now = Instant::now();
    let width_moving = morph.width.advance(target, width.0, width.1, now);
    let height_moving = morph.height.advance(target, height.0, height.1, now);

    let moving = width_moving || height_moving;
    PINS_BAR.store(open || moving, Ordering::Relaxed);
    if moving {
        request_frame();
    }
    (morph.width.value, morph.height.value)
}

fn mix(from: f32, to: f32, amount: f32) -> f32 {
    from + (to - from) * amount
}

// 0 before start, 1 after end, eased in between
fn ramp(value: f32, start: f32, end: f32) -> f32 {
    let amount = ((value - start) / (end - start)).clamp(0.0, 1.0);
    amount * amount * (3.0 - 2.0 * amount)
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
        let width = OPEN_WIDTH + INPUT_SLOP * 2.0;
        areas.push(InputArea {
            x: ((window_width - width) / 2.0).floor() as i32,
            y: 0,
            width: width.ceil() as i32,
            height: (PILL_TOP + OPEN_HEIGHT + INPUT_SLOP).ceil() as i32,
        });
    }
    areas
}

// The full-window layer holding the pill, centered and hanging from the top.
pub fn view(open: bool) -> Rectangle {
    let (across, down) = advance_morph(open);
    let width = mix(CLOSED_WIDTH, OPEN_WIDTH, across);
    let height = mix(PANEL_HEIGHT, OPEN_HEIGHT, down).max(PANEL_HEIGHT - 4.0);
    let radius = mix(CLOSED_RADIUS, OPEN_RADIUS, down.clamp(0.0, 1.0));
    let reveal = down.clamp(0.0, 1.0);

    // Both faces are laid out at their final size and the growing pill uncovers
    // them, so nothing reflows while it stretches.
    let mut faces: Vec<Box<dyn Widget>> = Vec::new();
    let compact_opacity = 1.0 - ramp(reveal, 0.0, 0.22);
    if compact_opacity > 0.0 {
        faces.push(Box::new(compact_face(compact_opacity, reveal)));
    } else {
        // keeps the stack as wide as the menu, so both faces stay centered
        faces.push(Box::new(
            Rectangle::new().width(OPEN_WIDTH).height(PANEL_HEIGHT),
        ));
    }
    if open || reveal > 0.001 {
        faces.push(Box::new(menu_face(open, reveal)));
    }

    let mut pill = Rectangle::new()
        .width(width)
        .height(height)
        .fill(palette().panel)
        .radius(radius)
        .border(1.0, palette().edge)
        .align_child(Center, Start)
        .clip()
        .child(Stack::new(faces));
    // Open, only the header closes it (see header), so a near miss on a control
    // does nothing.
    if !open {
        pill = pill.on_click(|_| self::open()).cursor(Cursor::Pointer);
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

// the clock exactly as it sits in the bar
fn compact_face(opacity: f32, reveal: f32) -> Rectangle {
    let clock = Clock::read();
    let date = clock.date.clone();
    let time = clock.time.clone();
    drop(clock);

    let row = Row::new(vec![
        Box::new(label(date, 9.0, palette().ink)),
        Box::new(label(time, 10.0, palette().ink)),
    ])
    .width(CLOSED_WIDTH - 10.0)
    .height(PANEL_HEIGHT - 2.0)
    .justify(amane::SpaceEvenly)
    .align(Center);

    // as wide as the menu and as narrow in content as the pill, centered
    Rectangle::new()
        .width(OPEN_WIDTH)
        .height(PANEL_HEIGHT)
        .align_child(Center, Center)
        .opacity(opacity)
        .translate(0.0, reveal * 14.0)
        .child(row)
}

// one row of the open menu, fading and dropping into place as it is uncovered
fn section(height: f32, amount: f32, child: impl Widget + 'static) -> Rectangle {
    Rectangle::new()
        .width(CONTENT_WIDTH)
        .height(height)
        .opacity(amount)
        .translate(0.0, -10.0 * (1.0 - amount))
        .child(child)
}

fn menu_face(open: bool, reveal: f32) -> Rectangle {
    let rows: Vec<Box<dyn Widget>> = vec![
        Box::new(section(
            HEADER_HEIGHT,
            ramp(reveal, 0.22, 0.62),
            header(open),
        )),
        Box::new(section(1.0, ramp(reveal, 0.3, 0.65), divider())),
        Box::new(section(34.0, ramp(reveal, 0.4, 0.75), now_playing())),
        Box::new(section(36.0, ramp(reveal, 0.5, 0.85), spectrum())),
        Box::new(section(24.0, ramp(reveal, 0.58, 0.92), volume_row())),
        Box::new(section(24.0, ramp(reveal, 0.66, 0.98), device_row())),
    ];

    Rectangle::new()
        .width(OPEN_WIDTH)
        .height(OPEN_HEIGHT)
        .padding(Padding {
            top: 0.0,
            right: 16.0,
            bottom: 12.0,
            left: 16.0,
        })
        .align_child(Center, Start)
        .child(Column::new(rows).width(CONTENT_WIDTH).gap(8.0))
}

fn divider() -> Rectangle {
    Rectangle::new()
        .width(CONTENT_WIDTH)
        .height(1.0)
        .fill(accent(90))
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

// time and date on the left, weather on the right; clicking it folds the menu
fn header(open: bool) -> Rectangle {
    let clock = Clock::read();
    let time = clock.time.clone();
    let date = clock.long_date.clone();
    drop(clock);

    let when = Column::new(vec![
        Box::new(label(time, 26.0, palette().ink)),
        Box::new(label(date, 10.0, palette().muted)),
    ])
    .gap(2.0);

    let half_height = HEADER_HEIGHT - HEADER_INSET;
    let row = Row::new(vec![
        Box::new(
            Rectangle::new()
                .width(CONTENT_WIDTH / 2.0)
                .height(half_height)
                .align_child(Start, Center)
                .child(when),
        ),
        Box::new(
            Rectangle::new()
                .width(CONTENT_WIDTH / 2.0)
                .height(half_height)
                .align_child(End, Center)
                .child(weather_summary()),
        ),
    ]);

    let header = Rectangle::new()
        .width(CONTENT_WIDTH)
        .height(HEADER_HEIGHT)
        .padding(Padding {
            top: HEADER_INSET,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        })
        .child(row);
    if open {
        header.on_click(|_| close()).cursor(Cursor::Pointer)
    } else {
        header
    }
}

fn weather_summary() -> Column {
    let weather = Weather::read();
    let rows: Vec<Box<dyn Widget>> = match &*weather {
        Weather::Ready(reading) => vec![
            Box::new(
                Row::new(vec![
                    Box::new(label(weather::icon(reading.code), 20.0, palette().ink)),
                    Box::new(label(reading.temperature.clone(), 20.0, palette().ink)),
                ])
                .gap(8.0)
                .align(Center),
            ),
            Box::new(label(
                format!(
                    "{} · feels {}",
                    shorten(&reading.condition, 18),
                    reading.feels_like
                ),
                9.0,
                palette().ink,
            )),
            Box::new(label(
                format!(
                    "H {} L {} · {}",
                    reading.high,
                    reading.low,
                    shorten(&reading.place, 16)
                ),
                8.5,
                palette().muted,
            )),
        ],
        Weather::Loading => vec![Box::new(label("Fetching weather…", 9.0, palette().muted))],
        Weather::Unavailable => {
            vec![Box::new(label("Weather unavailable", 9.0, palette().muted))]
        }
    };

    Column::new(rows).gap(2.0).align(End)
}

fn button(width: f32, height: f32, text: impl Into<String>, size: f32, active: bool) -> Rectangle {
    let (fill, color) = if active {
        (palette().accent, Color::WHITE)
    } else {
        (palette().panel_soft, palette().ink)
    };
    Rectangle::new()
        .width(width)
        .height(height)
        .fill(fill)
        .radius(7.0)
        .border(1.0, accent(90))
        .align_child(Center, Center)
        .cursor(Cursor::Pointer)
        .child(label(text, size, color))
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

fn now_playing() -> Row {
    let track = NowPlaying::read().clone();
    let (title, artist) = if !track.present {
        (String::from("Nothing playing"), String::new())
    } else if track.title.is_empty() {
        (String::from("Unknown track"), track.artist)
    } else {
        (track.title, track.artist)
    };

    let text = Column::new(vec![
        Box::new(label(title, 10.5, palette().ink).elide()),
        Box::new(label(artist, 8.5, palette().muted).elide()),
    ])
    .width(Parent)
    .gap(3.0);

    let play_icon = if track.playing {
        "\u{f03e4}"
    } else {
        "\u{f040a}"
    };
    let previous = button(30.0, 26.0, "\u{f04ae}", 14.0, false).on_click(|_| Media::previous());
    let play = button(36.0, 26.0, play_icon, 15.0, track.playing).on_click(|_| Media::play_pause());
    let next = button(30.0, 26.0, "\u{f04ad}", 14.0, false).on_click(|_| Media::next());

    Row::new(vec![
        Box::new(
            Rectangle::new()
                .width(CONTENT_WIDTH - 112.0)
                .height(34.0)
                .align_child(Start, Center)
                .clip()
                .child(text),
        ),
        Box::new(previous),
        Box::new(play),
        Box::new(next),
    ])
    .gap(4.0)
    .align(Center)
}

fn spectrum() -> Rectangle {
    const HEIGHT: f32 = 36.0;
    const BAR_WIDTH: f32 = 9.0;

    let visualizer = Visualizer::read();
    let levels = visualizer.levels;
    let status = visualizer.status;
    drop(visualizer);

    let frame = Rectangle::new()
        .width(CONTENT_WIDTH)
        .height(HEIGHT)
        .align_child(Center, End);

    let message = match status {
        visualizer::Status::Ready => None,
        visualizer::Status::Missing => Some("Install cava to show the visualizer"),
        visualizer::Status::Failed => Some("Visualizer stopped: see amane-shell.log"),
    };
    if let Some(message) = message {
        return frame
            .align_child(Center, Center)
            .child(label(message, 9.0, palette().muted));
    }

    let bars: Vec<Box<dyn Widget>> = levels
        .iter()
        .map(|&level| {
            let amount = f32::from(level) / 100.0;
            Box::new(
                Rectangle::new()
                    .width(BAR_WIDTH)
                    .height(3.0 + (HEIGHT - 3.0) * amount)
                    .fill(accent(150 + level))
                    .radius(3.0),
            ) as Box<dyn Widget>
        })
        .collect();

    frame.child(Row::new(bars).height(HEIGHT).gap(3.0).align(Align::End))
}

// drag, click or scroll on the slider to set the volume
fn volume_slider(volume: u8, muted: bool) -> Rectangle {
    const WIDTH: f32 = 302.0;
    const TRACK: f32 = 8.0;

    let filled = WIDTH * f32::from(volume.min(100)) / 100.0;
    let fill = if muted {
        palette().muted
    } else {
        palette().accent
    };
    let level = Rectangle::new()
        .width(filled)
        .height(TRACK)
        .fill(fill)
        .radius(TRACK / 2.0);
    let track = Rectangle::new()
        .width(WIDTH)
        .height(TRACK)
        .fill(palette().panel_soft)
        .radius(TRACK / 2.0)
        .child(level);

    Rectangle::new()
        .width(WIDTH)
        .height(24.0)
        .align_child(Start, Center)
        .cursor(Cursor::Pointer)
        .child(track)
        .on_drag(|point| {
            let amount = (point.x / WIDTH).clamp(0.0, 1.0);
            Audio::set_volume((amount * 100.0).round() as u8);
        })
        .on_scroll(crate::adjust_default_output_volume)
}

fn volume_row() -> Row {
    let audio = Audio::read();
    let volume = audio.volume();
    let muted = audio.muted();
    drop(audio);

    let icon = if muted { "\u{f0581}" } else { "\u{f057e}" };
    let mute = button(34.0, 24.0, icon, 14.0, muted).on_click(|_| Audio::toggle_mute());
    let percent = Rectangle::new()
        .width(36.0)
        .height(24.0)
        .align_child(End, Center)
        .child(label(format!("{volume}%"), 10.0, palette().ink));

    Row::new(vec![
        Box::new(mute),
        Box::new(volume_slider(volume, muted)),
        Box::new(percent),
    ])
    .gap(8.0)
    .align(Center)
}

fn device_row() -> Row {
    let muted = Audio::read().microphone_muted();
    let (icon, text) = if muted {
        ("\u{f036d}", "Mic muted")
    } else {
        ("\u{f036c}", "Mic on")
    };
    let half = (CONTENT_WIDTH - 8.0) / 2.0;
    let microphone = button(half, 24.0, format!("{icon}  {text}"), 9.0, muted)
        .on_click(|_| Audio::toggle_microphone_mute());
    let devices = button(half, 24.0, "Audio devices…", 9.0, false).on_click(|_| {
        // Rofi takes over the screen, so the menu folds out of its way
        close();
        crate::launch_audio_device_menu();
    });

    Row::new(vec![Box::new(microphone), Box::new(devices)]).gap(8.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    // runs a spring from one end to the other at 60 frames a second
    fn travel(from: f32, to: f32, stiffness: f32, damping: f32) -> (f32, f32, usize) {
        let mut spring = Spring {
            value: from,
            ..Spring::default()
        };
        let (mut low, mut high) = (from, from);
        for frame in 1..=240 {
            let moving = spring.step(to, stiffness, damping, 1.0 / 60.0);
            low = low.min(spring.value);
            high = high.max(spring.value);
            if !moving {
                return (low, high, frame);
            }
        }
        panic!("the spring never came to rest");
    }

    #[test]
    fn opening_overshoots_a_little_and_settles() {
        for (stiffness, damping) in [(380.0, 28.0), (230.0, 20.0)] {
            let (_, high, frames) = travel(0.0, 1.0, stiffness, damping);
            assert!(high > 1.0 && high < 1.07, "overshoot {high}");
            assert!(frames < 75, "took {frames} frames");
        }
    }

    #[test]
    fn closing_barely_passes_the_bar_pill() {
        for (stiffness, damping) in [(300.0, 31.0), (420.0, 38.0)] {
            let (low, _, frames) = travel(1.0, 0.0, stiffness, damping);
            assert!(low > -0.01, "undershoot {low}");
            assert!(frames < 60, "took {frames} frames");
        }
    }

    #[test]
    fn long_titles_are_shortened_by_characters() {
        assert_eq!(shorten("Clear", 8), "Clear");
        assert_eq!(shorten("São Paulo state", 6), "São P…");
    }
}
