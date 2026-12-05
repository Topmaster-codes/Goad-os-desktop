// SPDX-License-Identifier: GPL-3.0-or-later
//! The weather window: a large panel that stretches down out of the middle of the
//! bar when the weather in the center menu is clicked. Its sky and the water on
//! it are drawn by two Vulkan shaders (see src/shaders); what they show comes
//! from weather_scene.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use amane::{
    Center, Color, Column, Cursor, Full, Gradient, Key, Keyboard, Layer, LayerWindow, Padding,
    Parent, Rectangle, Row, Service, Stack, Start, Weight, Widget, Zone, request_frame,
    window_size,
};

use crate::bounce::{self, Entrance, Since, arriving, pressable};
use crate::morph::{Morph, Spring, mix, ramp};
use crate::weather::{self, Day, Hour, Reading, Weather};
use crate::weather_scene::{self, Conditions, Preview, Sky};
use crate::{Clock, PANEL_HEIGHT, TOP_MARGIN, accent, center_menu, dates, label, palette};

// the size the panel is laid out at; smaller screens get it scaled down
const WIDTH: f32 = 940.0;
const HEIGHT: f32 = 620.0;
const RADIUS: f32 = 24.0;
// the boxes' corners, which weather_glass.glsl follows: round at the top left and
// bottom right, cut close at the other two
const ROUND: f32 = 22.0;
const SHARP: f32 = 4.0;
// where it hangs from, level with the bar's pills
const TOP: f32 = TOP_MARGIN as f32 + 1.0;
// the clock in an hour: the shaders' numbers grow too coarse if it runs on and on
const CLOCK_WRAP: f32 = 3600.0;

#[derive(Clone, Copy)]
struct Frame {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

const fn frame(x: f32, y: f32, width: f32, height: f32) -> Frame {
    Frame {
        x,
        y,
        width,
        height,
    }
}

// the text boxes, which the glass shader rains on
const NOW: Frame = frame(24.0, 22.0, 392.0, 226.0);
const ASTRONOMY: Frame = frame(508.0, 216.0, 408.0, 32.0);
const DETAILS: Frame = frame(24.0, 268.0, 892.0, 72.0);
const HOURLY: Frame = frame(24.0, 358.0, 892.0, 118.0);
const DAILY: Frame = frame(24.0, 494.0, 892.0, 76.0);
const CARDS: [Frame; 5] = [NOW, ASTRONOMY, DETAILS, HOURLY, DAILY];
// each card pops in this long after the one before it, rising from this far below
const STAGGER: f32 = 0.06;
const RISE: f32 = 26.0;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Hours {
    #[default]
    Live,
    Day,
    Night,
}

impl Hours {
    fn next(self) -> Self {
        match self {
            Self::Live => Self::Day,
            Self::Day => Self::Night,
            Self::Night => Self::Live,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Live => "Sky: now",
            Self::Day => "Sky: day",
            Self::Night => "Sky: night",
        }
    }
}

pub struct WeatherWindow {
    open: bool,
    arrived: Since,
    preview: Preview,
    hours: Hours,
}

impl Service for WeatherWindow {
    fn new() -> Self {
        Self {
            open: false,
            arrived: Since::NEVER,
            preview: Preview::Live,
            hours: Hours::Live,
        }
    }

    // it only changes through input
    fn listen() {}
}

// the stretch out of the bar, and what the panel shrinks back into
struct Motion {
    morph: Morph,
    // 0 while it is the size of the center menu it grew from, 1 the bar's pill
    to_pill: Spring,
}

static MOTION: LazyLock<Mutex<Motion>> = LazyLock::new(|| {
    Mutex::new(Motion {
        morph: Morph::default(),
        to_pill: Spring::new(),
    })
});

// when the shaders' clock started
static SCENE_START: Mutex<Option<Instant>> = Mutex::new(None);

// set while the window is open or still moving, which keeps the bar from hiding
static PINS_BAR: AtomicBool = AtomicBool::new(false);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn pins_bar() -> bool {
    PINS_BAR.load(Ordering::Relaxed)
}

fn restart_scene() {
    *lock(&SCENE_START) = Some(Instant::now());
}

fn scene_clock() -> f32 {
    lock(&SCENE_START)
        .get_or_insert_with(Instant::now)
        .elapsed()
        .as_secs_f32()
        % CLOCK_WRAP
}

pub fn open() {
    PINS_BAR.store(true, Ordering::Relaxed);
    center_menu::close();
    crate::notifications::close();
    bounce::let_go();
    // a window opened from rest grows out of the center menu again
    if !WeatherWindow::read().open {
        lock(&MOTION).to_pill = Spring::new();
    }
    restart_scene();
    let mut window = WeatherWindow::write();
    window.open = true;
    window.arrived = Since::now();
    window.preview = Preview::Live;
    window.hours = Hours::Live;
}

// the read ends before the write begins, and a closed window causes no redraw
pub fn close() {
    let open = WeatherWindow::read().open;
    if open {
        bounce::let_go();
        WeatherWindow::write().open = false;
    }
}

fn show_preview(preview: Preview) {
    restart_scene();
    WeatherWindow::write().preview = preview;
}

fn turn_the_sky() {
    let mut window = WeatherWindow::write();
    window.hours = window.hours.next();
}

// Amane loads a shader from a file, so the ones built into the shell are written
// out once each time it starts, which keeps the two in step.
struct Shaders {
    sky: PathBuf,
    glass: PathBuf,
}

const COMMON: &str = include_str!("shaders/weather_common.glsl");
const SKY: &str = include_str!("shaders/weather_sky.glsl");
const GLASS: &str = include_str!("shaders/weather_glass.glsl");

fn shader_dir() -> Option<PathBuf> {
    let set = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    let base = set("XDG_RUNTIME_DIR")
        .or_else(|| set("XDG_CACHE_HOME"))
        .map(PathBuf::from)
        .or_else(|| set("HOME").map(|home| PathBuf::from(home).join(".cache")))?;
    Some(base.join("amane-shaders"))
}

fn write_shader(path: &Path, body: &str) -> std::io::Result<()> {
    let partial = path.with_extension("part");
    fs::write(&partial, format!("{COMMON}\n{body}"))?;
    fs::rename(partial, path)
}

fn shaders() -> Option<&'static Shaders> {
    static SHADERS: OnceLock<Option<Shaders>> = OnceLock::new();
    SHADERS
        .get_or_init(|| {
            let dir = shader_dir()?;
            let shaders = Shaders {
                sky: dir.join("weather-sky.frag"),
                glass: dir.join("weather-glass.frag"),
            };
            let written = fs::create_dir_all(&dir)
                .and_then(|()| write_shader(&shaders.sky, SKY))
                .and_then(|()| write_shader(&shaders.glass, GLASS));
            match written {
                Ok(()) => Some(shaders),
                Err(error) => {
                    eprintln!("amane-shell: no weather effects, cannot write shaders: {error}");
                    None
                }
            }
        })
        .as_ref()
}

// what the window shows this frame
struct Shown {
    reading: Option<Reading>,
    // why there is no reading
    waiting: &'static str,
    // the place's date and minute of the day
    today: Option<dates::Date>,
    minute: u32,
    conditions: Conditions,
    sky: Sky,
    preview: Preview,
    hours: Hours,
}

fn system_minute() -> u32 {
    let time = Clock::read().time.clone();
    weather::clock_minutes(&time).unwrap_or(12 * 60)
}

// the date and time where the weather is
fn place_time(reading: Option<&Reading>) -> (Option<dates::Date>, u32) {
    let offset = reading.and_then(|reading| reading.utc_offset);
    let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH).ok();
    if let (Some(offset), Some(since_epoch)) = (offset, since_epoch) {
        let minutes = (since_epoch.as_secs() / 60) as i64 + i64::from(offset);
        let (date, minute) = dates::moment_at(minutes);
        return (Some(date), minute);
    }
    let date = reading
        .and_then(|reading| reading.days.first())
        .and_then(|day| dates::parse_iso(&day.date));
    (date, system_minute())
}

fn day_on(reading: &Reading, date: Option<dates::Date>) -> Option<&Day> {
    reading
        .days
        .iter()
        .find(|day| dates::parse_iso(&day.date) == date)
        .or_else(|| reading.days.first())
}

fn gather(preview: Preview, hours: Hours) -> Shown {
    let weather = Weather::read();
    let (reading, waiting) = match &*weather {
        Weather::Ready(reading) => (Some(Reading::clone(reading)), ""),
        Weather::Loading => (None, "Fetching weather…"),
        Weather::Unavailable => (None, "Weather unavailable"),
    };
    drop(weather);

    let (today, minute) = place_time(reading.as_ref());
    let day = reading
        .as_ref()
        .and_then(|reading| day_on(reading, today))
        .cloned()
        .unwrap_or_default();

    let live = reading.as_ref().map_or_else(
        || Preview::Cloudy.conditions().unwrap_or_default(),
        |reading| {
            weather_scene::conditions(
                reading.code,
                reading.cloud,
                reading.precipitation_mm,
                reading.wind_kmph,
                reading.wind_degrees,
            )
        },
    );
    let sky_minute = match hours {
        Hours::Live => minute,
        Hours::Day => 13 * 60,
        Hours::Night => 23 * 60,
    };

    Shown {
        sky: weather_scene::sky(
            sky_minute,
            day.sunrise,
            day.sunset,
            &day.moon_phase,
            day.moon_light,
        ),
        conditions: preview.conditions().unwrap_or(live),
        reading,
        waiting,
        today,
        minute,
        preview,
        hours,
    }
}

// the numbers both shaders read, laid out as weather_common.glsl lists them
fn shader_values(shown: &Shown, arrived: Since) -> Vec<[f32; 4]> {
    let Conditions {
        rain,
        snow,
        thunder,
        cloud,
        fog,
        wind,
    } = shown.conditions;
    let sky = shown.sky;
    let tint = palette().accent;
    let light = palette().bright;
    let part = |channel: u8| f32::from(channel) / 255.0;

    let mut values = vec![
        [scene_clock(), rain, wind, snow],
        [sky.daylight, sky.twilight, cloud, fog],
        [
            sky.across,
            sky.down,
            if sky.night { 1.0 } else { 0.0 },
            sky.moon,
        ],
        [
            thunder,
            CARDS.len() as f32,
            part(tint.red()),
            part(tint.green()),
        ],
        [
            part(tint.blue()),
            part(light.red()),
            part(light.green()),
            part(light.blue()),
        ],
    ];
    // the boxes as they are this frame, so the water rides them while they pop in
    for (index, card) in CARDS.iter().enumerate() {
        let away = 1.0 - arrived.pop(index as f32 * STAGGER);
        values.push([card.x, card.y + RISE * away, card.width, card.height]);
    }
    values
}

// puts a part at its place on the panel
fn at(place: Frame, child: impl Widget + 'static) -> Box<dyn Widget> {
    Box::new(
        Rectangle::new()
            .width(place.width)
            .height(place.height)
            .translate(place.x, place.y)
            .child(child),
    )
}

fn glass_fill(alpha: u8) -> Color {
    let panel = palette().panel;
    Color::rgba(panel.red(), panel.green(), panel.blue(), alpha)
}

// round at the top left and bottom right, cut close at the others
fn angled(rectangle: Rectangle, round: f32, sharp: f32) -> Rectangle {
    rectangle
        .radius_top_left(round)
        .radius_top_right(sharp)
        .radius_bottom_right(round)
        .radius_bottom_left(sharp)
}

// smoked glass that takes up the theme's color toward the bottom
fn card_fill() -> Gradient {
    Gradient::linear(
        0.0,
        [
            (0.0, accent(112)),
            (0.6, glass_fill(178)),
            (1.0, glass_fill(196)),
        ],
    )
}

fn card(index: usize, arrived: Since, child: impl Widget + 'static) -> Box<dyn Widget> {
    let place = CARDS[index];
    let body = Rectangle::new()
        .width(place.width)
        .height(place.height)
        .fill(card_fill())
        .border(1.0, accent(110))
        .align_child(Center, Center)
        .child(child);
    let body = angled(body, ROUND.min(place.height / 2.0), SHARP);
    at(
        place,
        arriving(
            place.width,
            place.height,
            arrived,
            index as f32 * STAGGER,
            Entrance {
                x: 0.0,
                y: RISE,
                shrink: 0.0,
            },
            body,
        ),
    )
}

// a cell of a fixed size with its lines stacked in the middle; a lit one stands
// out as the one under way
fn cell(width: f32, height: f32, lit: bool, lines: Vec<Box<dyn Widget>>) -> Box<dyn Widget> {
    let mut inner = angled(
        Rectangle::new()
            .width(width - 10.0)
            .height(height)
            .align_child(Center, Center)
            .child(Column::new(lines).gap(3.0).align(Center)),
        14.0,
        3.0,
    );
    if lit {
        inner = inner.fill(accent(88)).border(1.0, palette().bright);
    }
    Box::new(
        Rectangle::new()
            .width(width)
            .height(height)
            .align_child(Center, Center)
            .child(inner),
    )
}

fn text(value: impl Into<String>, size: f32, color: Color) -> Box<dyn Widget> {
    Box::new(label(value, size, color))
}

fn heavy(value: impl Into<String>, size: f32, color: Color) -> Box<dyn Widget> {
    Box::new(label(value, size, color).weight(Weight::ExtraBold))
}

// small print: halfway from the theme's muted color to its ink, which stays
// readable where the boxes take up the accent
fn soft() -> Color {
    let (muted, ink) = (palette().muted, palette().ink);
    Color::rgba(
        muted.red().midpoint(ink.red()),
        muted.green().midpoint(ink.green()),
        muted.blue().midpoint(ink.blue()),
        255,
    )
}

fn now_card(shown: &Shown) -> Column {
    let ink = palette().ink;
    let soft = soft();
    let mut lines: Vec<Box<dyn Widget>> = Vec::new();
    let when = shown.today.map_or_else(String::new, |date| {
        format!(
            "{} · {}",
            dates::day_title(date),
            dates::clock((shown.minute / 60, shown.minute % 60))
        )
    });
    match &shown.reading {
        Some(reading) => {
            lines.push(heavy(reading.place.to_uppercase(), 15.0, ink));
            lines.push(text(when, 9.5, soft));
            lines.push(Box::new(
                Row::new(vec![
                    text(weather::icon(reading.code), 52.0, palette().bright),
                    heavy(reading.temperature.clone(), 62.0, ink),
                ])
                .gap(18.0)
                .align(Center),
            ));
            lines.push(heavy(
                reading.condition.to_uppercase(),
                13.0,
                palette().bright,
            ));
            lines.push(text(
                format!(
                    "Feels like {}   H {}   L {}",
                    reading.feels_like, reading.high, reading.low
                ),
                10.0,
                soft,
            ));
        }
        None => lines.push(text(shown.waiting, 15.0, ink)),
    }
    if shown.preview != Preview::Live {
        lines.push(text(
            format!("Previewing {} effects", shown.preview.name()),
            9.0,
            ink,
        ));
    }
    Column::new(lines).gap(5.0).align(Center)
}

fn astronomy_card(shown: &Shown) -> Row {
    let ink = palette().ink;
    let day = shown
        .reading
        .as_ref()
        .and_then(|reading| day_on(reading, shown.today));
    let time = |minute: Option<u32>| {
        minute.map_or_else(
            || String::from("--"),
            |minute| dates::clock((minute / 60, minute % 60)),
        )
    };
    let moon = day.map_or_else(String::new, |day| day.moon_phase.clone());
    Row::new(vec![
        text(
            format!("\u{f059c}  {}", time(day.and_then(|day| day.sunrise))),
            10.0,
            ink,
        ),
        text(
            format!("\u{f059b}  {}", time(day.and_then(|day| day.sunset))),
            10.0,
            ink,
        ),
        text(format!("\u{f0594}  {moon}"), 10.0, ink),
    ])
    .gap(22.0)
    .align(Center)
}

fn details_card(shown: &Shown) -> Row {
    let reading = shown.reading.as_ref();
    let value = |pick: fn(&Reading) -> &String| {
        reading
            .map(pick)
            .filter(|value| !value.is_empty())
            .map_or_else(|| String::from("--"), Clone::clone)
    };
    let stats = [
        ("\u{f059d}  WIND", value(|reading| &reading.wind)),
        ("\u{f058e}  HUMIDITY", value(|reading| &reading.humidity)),
        ("\u{f0597}  RAIN", value(|reading| &reading.precipitation)),
        ("\u{f029a}  PRESSURE", value(|reading| &reading.pressure)),
        (
            "\u{f0208}  VISIBILITY",
            value(|reading| &reading.visibility),
        ),
        ("\u{f0599}  UV INDEX", value(|reading| &reading.uv)),
    ];
    let width = (DETAILS.width - 12.0) / stats.len() as f32;
    let cells = stats
        .into_iter()
        .map(|(name, value)| {
            cell(
                width,
                DETAILS.height - 10.0,
                false,
                vec![
                    text(name, 8.5, palette().bright),
                    heavy(value, 13.0, palette().ink),
                ],
            )
        })
        .collect();
    Row::new(cells)
}

// the three-hour steps from the one under way, as many as fit
fn upcoming(reading: &Reading, today: Option<dates::Date>, minute: u32) -> Vec<&Hour> {
    let now = today.map(|date| dates::minutes_at(date, minute));
    reading
        .days
        .iter()
        .flat_map(|day| {
            let date = dates::parse_iso(&day.date);
            day.hours.iter().filter(move |hour| match (date, now) {
                (Some(date), Some(now)) => dates::minutes_at(date, hour.minute) > now - 180,
                _ => true,
            })
        })
        .take(8)
        .collect()
}

fn wet_chance(rain: u8, snow: u8) -> String {
    if snow > rain {
        format!("\u{f0598} {snow}%")
    } else {
        format!("\u{f058c} {rain}%")
    }
}

// "3 PM"
fn hour_name(minute: u32) -> String {
    let hour = minute / 60;
    let half = if hour < 12 { "AM" } else { "PM" };
    let shown = match hour % 12 {
        0 => 12,
        hour => hour,
    };
    format!("{shown} {half}")
}

fn hourly_card(shown: &Shown) -> Column {
    let hours = shown.reading.as_ref().map_or_else(Vec::new, |reading| {
        upcoming(reading, shown.today, shown.minute)
    });
    if hours.is_empty() {
        return Column::new(vec![text("No hourly forecast", 10.0, soft())]);
    }
    let width = (HOURLY.width - 12.0) / 8.0;
    let cells = hours
        .into_iter()
        .enumerate()
        .map(|(index, hour)| {
            cell(
                width,
                HOURLY.height - 34.0,
                index == 0,
                vec![
                    text(hour_name(hour.minute), 8.5, soft()),
                    text(weather::icon(hour.code), 20.0, palette().bright),
                    heavy(hour.temperature.clone(), 12.0, palette().ink),
                    text(wet_chance(hour.rain_chance, hour.snow_chance), 8.5, soft()),
                ],
            )
        })
        .collect();
    Column::new(vec![
        heavy("NEXT 24 HOURS", 8.0, palette().bright),
        Box::new(Row::new(cells)),
    ])
    .gap(4.0)
    .align(Center)
}

fn daily_card(shown: &Shown) -> Row {
    let Some(reading) = &shown.reading else {
        return Row::new(vec![text("No forecast", 10.0, soft())]);
    };
    let width = (DAILY.width - 12.0) / 3.0;
    let cells = reading
        .days
        .iter()
        .take(3)
        .map(|day| {
            let date = dates::parse_iso(&day.date);
            let ahead = match (date, shown.today) {
                (Some(date), Some(today)) => {
                    Some((dates::minutes_at(date, 0) - dates::minutes_at(today, 0)) / 1440)
                }
                _ => None,
            };
            let name = match (ahead, date) {
                (Some(0), _) => String::from("Today"),
                (Some(1), _) => String::from("Tomorrow"),
                (_, Some(date)) => dates::day_title(date),
                _ => day.date.clone(),
            };
            // the sky at the middle of the day stands for all of it
            let code = day
                .hours
                .iter()
                .min_by_key(|hour| hour.minute.abs_diff(12 * 60))
                .map_or(reading.code, |hour| hour.code);
            let rain = day.hours.iter().map(|hour| hour.rain_chance).max();
            let snow = day.hours.iter().map(|hour| hour.snow_chance).max();
            cell(
                width,
                DAILY.height - 10.0,
                ahead == Some(0),
                vec![
                    heavy(name.to_uppercase(), 8.5, soft()),
                    Box::new(
                        Row::new(vec![
                            text(weather::icon(code), 20.0, palette().bright),
                            heavy(format!("{} / {}", day.high, day.low), 13.0, palette().ink),
                        ])
                        .gap(10.0)
                        .align(Center),
                    ),
                    text(
                        wet_chance(rain.unwrap_or(0), snow.unwrap_or(0)),
                        8.5,
                        soft(),
                    ),
                ],
            )
        })
        .collect();
    Row::new(cells)
}

fn chip(width: f32, value: &str, active: bool) -> Rectangle {
    let (fill, color) = if active {
        (palette().accent, Color::WHITE)
    } else {
        (glass_fill(190), palette().ink)
    };
    let edge = if active {
        palette().bright
    } else {
        accent(150)
    };
    angled(
        Rectangle::new()
            .width(width)
            .height(28.0)
            .fill(fill)
            .border(1.0, edge)
            .align_child(Center, Center)
            .child(label(value.to_uppercase(), 8.5, color).weight(Weight::Bold)),
        11.0,
        3.0,
    )
}

// switches the effects to another weather, to see what they look like
fn preview_chips(shown: &Shown) -> Vec<Box<dyn Widget>> {
    const CHIP: f32 = 76.0;
    const GAP: f32 = 6.0;
    const Y: f32 = 580.0;
    let mut chips: Vec<Box<dyn Widget>> = Preview::ALL
        .iter()
        .enumerate()
        .map(|(index, &preview)| {
            let button = pressable(
                chip(CHIP, preview.name(), preview == shown.preview),
                ("weather-preview", index as u32),
                0.12,
                move || show_preview(preview),
            );
            at(
                frame(24.0 + index as f32 * (CHIP + GAP), Y, CHIP, 28.0),
                button,
            )
        })
        .collect();
    let sky = pressable(
        chip(132.0, shown.hours.name(), shown.hours != Hours::Live),
        ("weather-hours", 0),
        0.1,
        turn_the_sky,
    );
    chips.push(at(frame(784.0, Y, 132.0, 28.0), sky));
    chips
}

// the panel's contents at their full size: sky, text boxes, then the water on them
fn face(shown: &Shown, arrived: Since) -> Stack {
    let values = shader_values(shown, arrived);
    let shaders = shaders();

    let mut sky = Rectangle::new().width(WIDTH).height(HEIGHT);
    sky = match shaders {
        Some(shaders) => sky.shader(&shaders.sky).shader_values(values.clone()),
        None => sky.fill(glass_fill(255)),
    };

    let mut layers: Vec<Box<dyn Widget>> = vec![
        Box::new(sky),
        card(0, arrived, now_card(shown)),
        card(1, arrived, astronomy_card(shown)),
        card(2, arrived, details_card(shown)),
        card(3, arrived, hourly_card(shown)),
        card(4, arrived, daily_card(shown)),
    ];
    // it takes no input, so clicks pass through the water to what is under it
    if let Some(shaders) = shaders {
        layers.push(Box::new(
            Rectangle::new()
                .width(WIDTH)
                .height(HEIGHT)
                .shader(&shaders.glass)
                .shader_values(values),
        ));
    }
    // the buttons stay dry
    layers.extend(preview_chips(shown));
    let cross = pressable(
        chip(30.0, "\u{f0156}", false),
        ("weather-close", 0),
        0.16,
        close,
    );
    layers.push(at(frame(886.0, 20.0, 30.0, 28.0), cross));

    Stack::new(layers).width(WIDTH).height(HEIGHT)
}

// one step of the stretch: (across, down, toward the pill, still moving)
fn advance(open: bool) -> (f32, f32, f32, bool) {
    let mut motion = lock(&MOTION);
    let stretch = motion.morph.advance(open);
    let target = if open { 0.0 } else { 1.0 };
    if motion.to_pill.advance(target, 300.0, 31.0, Instant::now()) {
        request_frame();
    }
    (
        stretch.across,
        stretch.down,
        motion.to_pill.value.clamp(0.0, 1.0),
        stretch.moving,
    )
}

pub fn window() -> LayerWindow {
    let (open, arrived, preview, hours) = {
        let window = WeatherWindow::read();
        (window.open, window.arrived, window.preview, window.hours)
    };
    let (across, down, to_pill, moving) = advance(open);
    let visible = open || moving || down > 0.001;
    PINS_BAR.store(visible, Ordering::Relaxed);

    let content = if visible {
        let (screen_width, screen_height) = window_size();
        // the size is not known until the compositor has answered
        let fit = if screen_width > 0.0 && screen_height > 0.0 {
            ((screen_width - 24.0) / WIDTH)
                .min((screen_height - TOP - 12.0) / HEIGHT)
                .clamp(0.3, 1.0)
        } else {
            1.0
        };
        let from_width = mix(420.0, center_menu::CLOSED_WIDTH, to_pill);
        let from_height = mix(238.0, PANEL_HEIGHT, to_pill);
        let width = mix(from_width, WIDTH * fit, across).max(center_menu::CLOSED_WIDTH - 4.0);
        let height = mix(from_height, HEIGHT * fit, down).max(PANEL_HEIGHT - 4.0);
        let reveal = down.clamp(0.0, 1.0);

        // keeps drawing: the weather never holds still
        request_frame();

        let shown = gather(preview, hours);
        // scaled about its middle, so it is moved back up to stay hung from the top
        let scaled = Rectangle::new()
            .width(WIDTH)
            .height(HEIGHT)
            .scale(fit)
            .translate(0.0, -HEIGHT * (1.0 - fit) / 2.0)
            .opacity(ramp(reveal, 0.05, 0.55))
            .child(face(&shown, arrived));
        let panel = Rectangle::new()
            .width(width)
            .height(height)
            .fill(glass_fill(245))
            .radius(mix(8.0, RADIUS, reveal))
            .border(1.0, accent(220))
            .align_child(Center, Start)
            .clip()
            .child(scaled)
            // a click on the panel itself must not reach the backdrop behind it
            .on_click(|_| {})
            .cursor(Cursor::Default);
        let dim = (110.0 * reveal) as u8;
        let mut backdrop = Rectangle::new()
            .width(Parent)
            .height(Parent)
            .fill(Color::rgba(0, 0, 0, dim))
            .padding(Padding {
                top: TOP,
                right: 0.0,
                bottom: 0.0,
                left: 0.0,
            })
            .align_child(Center, Start)
            .child(panel.opacity(ramp(reveal, 0.0, 0.18)))
            .on_hover(|inside| {
                if !inside {
                    bounce::unhover();
                }
            });
        if open {
            backdrop = backdrop.on_click(|_| close());
        }
        backdrop
    } else {
        Rectangle::new().width(Parent).height(Parent)
    };

    let mut window = LayerWindow::new()
        .width(Full)
        .height(Full)
        .layer(Layer::Top)
        .space(Zone::Respect)
        .namespace("amane-weather")
        .keyboard(if open {
            Keyboard::Exclusive
        } else {
            Keyboard::None
        })
        .on_key(|key| {
            if matches!(key, Key::Escape) {
                close();
            }
        })
        .visible(visible)
        .child(content);
    // while it folds away, clicks already go to what is underneath
    if !open {
        window = window.click_through();
    }
    window
}

#[cfg(test)]
mod tests {
    use naga::ShaderStage;
    use naga::front::glsl::{Frontend, Options};
    use naga::valid::{Capabilities, ValidationFlags, Validator};

    use super::*;

    // what Amane puts in front of a GLSL shader (vendor/amane, gpu/shader.rs)
    const INPUTS: &str = "#version 450
layout(location = 0) in vec2 uv;
layout(location = 0) out vec4 color;
layout(set = 0, binding = 0) uniform Size { vec2 size; };
layout(set = 0, binding = 1) uniform Time { float time; };
layout(set = 0, binding = 3) uniform Values { vec4 values[16]; };
";

    // a mistake in a shader would otherwise only show once the window is opened
    #[test]
    fn the_shaders_compile_for_vulkan() {
        for (name, body) in [("sky", SKY), ("glass", GLASS)] {
            let source = format!("{INPUTS}{COMMON}\n{body}");
            let module = Frontend::default()
                .parse(&Options::from(ShaderStage::Fragment), &source)
                .unwrap_or_else(|errors| panic!("{name}: {}", errors.emit_to_string(&source)));
            Validator::new(ValidationFlags::all(), Capabilities::default())
                .validate(&module)
                .unwrap_or_else(|error| panic!("{name}: {error:?}"));
        }
    }

    #[test]
    fn hours_are_named_on_a_twelve_hour_clock() {
        assert_eq!(hour_name(0), "12 AM");
        assert_eq!(hour_name(9 * 60), "9 AM");
        assert_eq!(hour_name(12 * 60), "12 PM");
        assert_eq!(hour_name(21 * 60), "9 PM");
    }

    #[test]
    fn the_cards_stay_on_the_panel_and_apart() {
        for (index, card) in CARDS.iter().enumerate() {
            assert!(card.x >= 0.0 && card.x + card.width <= WIDTH);
            assert!(card.y >= 0.0 && card.y + card.height <= HEIGHT);
            for other in &CARDS[index + 1..] {
                let apart = card.x + card.width <= other.x
                    || other.x + other.width <= card.x
                    || card.y + card.height <= other.y
                    || other.y + other.height <= card.y;
                assert!(apart, "two cards overlap");
            }
        }
    }
}
