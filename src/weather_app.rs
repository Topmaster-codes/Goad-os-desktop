// SPDX-License-Identifier: GPL-3.0-or-later
//! The weather page of the center menu: clicking the weather there stretches the
//! same menu into a large view of it (center_menu draws the panel around it).
//! The weather behind the text and the water on the boxes are drawn by two Vulkan
//! shaders, and a third moves particles the pointer can push about (see
//! src/shaders); what they show comes from weather_scene.

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use amane::{
    Center, Color, Column, Cursor, Gradient, Rectangle, Row, Service, Stack, Start, Widget,
    request_frame,
};

use crate::bounce::{self, Entrance, Since, arriving, pressable};
use crate::center_menu::{self, button};
use crate::morph::{Morph, Spring, ramp};
use crate::theme::{self, Panel, angled, shader_dir};
use crate::weather::{self, Day, Hour, Reading, Weather};
use crate::weather_pointer::Pointer;
use crate::weather_scene::{self, Conditions, Preview, Sky, Strike};
use crate::{Clock, accent, dates, label, palette};

// the size the page is laid out at; narrower screens get it scaled down
pub const WIDTH: f32 = 940.0;
const HEIGHT: f32 = 564.0;
// what the row of test buttons adds while it is out
const TEST_ROW: f32 = 36.0;
// the strip along the top, which folds the menu like the center menu's header
const TOP_STRIP: f32 = 48.0;
// the boxes' corners, which weather_glass.glsl follows: round at the top left and
// bottom right, cut close at the other two (the temperature box is round at all)
const ROUND: f32 = 22.0;
const SHARP: f32 = 4.0;
// rain, snow or motes: enough to fill the page and little work for the GPU
const PARTICLES: u32 = 900;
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

// the text boxes, which the glass shader rains on, where they stand without the
// test row
const NOW: Frame = frame(20.0, 52.0, 392.0, 206.0);
const ASTRONOMY: Frame = frame(512.0, 226.0, 408.0, 32.0);
const DETAILS: Frame = frame(20.0, 272.0, 900.0, 66.0);
const HOURLY: Frame = frame(20.0, 352.0, 900.0, 112.0);
const DAILY: Frame = frame(20.0, 478.0, 900.0, 70.0);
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

pub struct WeatherPage {
    shown: bool,
    arrived: Since,
    // the buttons that try other weathers are out
    testing: bool,
    tested: Since,
    preview: Preview,
    hours: Hours,
}

impl Service for WeatherPage {
    fn new() -> Self {
        Self {
            shown: false,
            arrived: Since::NEVER,
            testing: false,
            tested: Since::NEVER,
            preview: Preview::Live,
            hours: Hours::Live,
        }
    }

    // it only changes through input
    fn listen() {}
}

#[derive(Default)]
struct Motion {
    // how far the center menu has grown into this page
    grow: Morph,
    // how far the test row is out
    test: Spring,
}

static MOTION: LazyLock<Mutex<Motion>> = LazyLock::new(Mutex::default);

// the pointer over the page, which the particles keep out of the way of
static POINTER: Mutex<Pointer> = Mutex::new(Pointer::new());

// the lightning of the frame drawn last, which the menu shakes with
static LAST_STRIKE: Mutex<Strike> = Mutex::new(Strike::NONE);

// when the shaders' clock started
static SCENE_START: Mutex<Option<Instant>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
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

pub fn is_shown() -> bool {
    WeatherPage::read().shown
}

pub fn show() {
    bounce::let_go();
    restart_scene();
    *lock(&POINTER) = Pointer::new();
    let mut page = WeatherPage::write();
    page.shown = true;
    page.arrived = Since::now();
    page.testing = false;
    page.preview = Preview::Live;
    page.hours = Hours::Live;
}

// The center menu is opening again, which it always does on its first page. One
// that had folded away completely also forgets how far it had grown.
pub fn reset(from_rest: bool) {
    if from_rest {
        *lock(&MOTION) = Motion::default();
    }
    // the read ends before the write begins
    let shown = is_shown();
    if shown {
        WeatherPage::write().shown = false;
    }
}

fn toggle_test() {
    restart_scene();
    // the other buttons move, so none is under the pointer for sure
    bounce::unhover();
    let mut page = WeatherPage::write();
    page.testing = !page.testing;
    page.tested = Since::now();
    // putting the buttons away goes back to the real weather
    page.preview = Preview::Live;
    page.hours = Hours::Live;
}

fn show_preview(preview: Preview) {
    restart_scene();
    WeatherPage::write().preview = preview;
}

fn turn_the_sky() {
    let mut page = WeatherPage::write();
    page.hours = page.hours.next();
}

// How far the thunder jolts the menu this frame, in pixels across and down.
pub fn shake() -> (f32, f32) {
    if is_shown() {
        lock(&LAST_STRIKE).shake
    } else {
        (0.0, 0.0)
    }
}

// one frame of the page's own motion
#[derive(Clone, Copy)]
pub struct Growth {
    // 0 is the center menu and 1 the full page, as width and height progress
    pub across: f32,
    pub down: f32,
    // how far the test row is out
    test: f32,
}

pub fn advance() -> Growth {
    let page = WeatherPage::read();
    let (shown, testing) = (page.shown, page.testing);
    drop(page);

    let mut motion = lock(&MOTION);
    let stretch = motion.grow.advance(shown);
    let target = if testing { 1.0 } else { 0.0 };
    let sliding = motion.test.advance(target, 380.0, 28.0, Instant::now());
    if sliding {
        request_frame();
    }
    Growth {
        across: stretch.across,
        down: stretch.down,
        test: motion.test.value,
    }
}

// how much the page is scaled to fit a window this wide
fn fit(window_width: f32) -> f32 {
    // the size is not known until the compositor has answered
    if window_width > 0.0 {
        ((window_width - 8.0) / WIDTH).clamp(0.3, 1.0)
    } else {
        1.0
    }
}

// the size the menu grows to for this page, with the test row this far out
fn sized(window_width: f32, test: f32) -> (f32, f32) {
    let fit = fit(window_width);
    (WIDTH * fit, (HEIGHT + TEST_ROW * test) * fit)
}

pub fn size(window_width: f32, growth: Growth) -> (f32, f32) {
    sized(window_width, growth.test)
}

// the size it comes to rest at, for the part of the bar that takes the pointer
pub fn resting_size(window_width: f32) -> (f32, f32) {
    let testing = WeatherPage::read().testing;
    sized(window_width, if testing { 1.0 } else { 0.0 })
}

// Amane loads a shader from a file, so the ones built into the shell are written
// out once each time it starts, which keeps the two in step.
struct Shaders {
    sky: PathBuf,
    glass: PathBuf,
    particles: PathBuf,
}

const COMMON: &str = include_str!("shaders/weather_common.glsl");
const SKY: &str = include_str!("shaders/weather_sky.glsl");
const GLASS: &str = include_str!("shaders/weather_glass.glsl");
const MOVING: &str = include_str!("shaders/weather_particles.glsl");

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
                particles: dir.join("weather-particles.comp"),
            };
            let written = fs::create_dir_all(&dir)
                .and_then(|()| write_shader(&shaders.sky, SKY))
                .and_then(|()| write_shader(&shaders.glass, GLASS))
                .and_then(|()| write_shader(&shaders.particles, MOVING));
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
    strike: Strike,
    sky: Sky,
    preview: Preview,
    hours: Hours,
    // how far the test row has pushed the boxes down
    lowered: f32,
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

fn gather(preview: Preview, hours: Hours, test: f32) -> Shown {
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

    let conditions = preview.conditions().unwrap_or(live);
    Shown {
        strike: weather_scene::strike(scene_clock(), conditions.thunder),
        sky: weather_scene::sky(
            sky_minute,
            day.sunrise,
            day.sunset,
            &day.moon_phase,
            day.moon_light,
        ),
        conditions,
        reading,
        waiting,
        today,
        minute,
        preview,
        hours,
        lowered: TEST_ROW * test,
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
        let y = card.y + shown.lowered + RISE * away;
        values.push([card.x, y, card.width, card.height]);
    }
    // the lightning, which the shaders and the text both follow
    let strike = shown.strike;
    values.push([
        strike.flash,
        if strike.bolt { 1.0 } else { 0.0 },
        strike.across,
        strike.seed,
    ]);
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

fn card(
    index: usize,
    arrived: Since,
    lowered: f32,
    child: impl Widget + 'static,
) -> Box<dyn Widget> {
    let mut place = CARDS[index];
    place.y += lowered;
    let body = Rectangle::new()
        .width(place.width)
        .height(place.height)
        .fill(card_fill())
        .border(1.0, accent(110))
        .align_child(Center, Center)
        .child(child);
    let round = ROUND.min(place.height / 2.0);
    // the temperature box, the first, is the same at all four corners
    let body = if index == 0 {
        body.radius(round)
    } else {
        angled(body, round, SHARP)
    };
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
        7.0,
        7.0,
    );
    if lit {
        inner = inner.fill(accent(88)).border(1.0, accent(150));
    }
    Box::new(
        Rectangle::new()
            .width(width)
            .height(height)
            .align_child(Center, Center)
            .child(inner),
    )
}

// Text the lightning can flicker: each piece made is the next one's turn, so
// they go out and come back at times of their own.
struct Dim {
    strike: Strike,
    next: Cell<u32>,
}

impl Dim {
    fn new(strike: Strike) -> Self {
        Self {
            strike,
            next: Cell::new(0),
        }
    }

    fn text(&self, value: impl Into<String>, size: f32, color: Color) -> Box<dyn Widget> {
        let part = self.next.get();
        self.next.set(part + 1);
        let lit = self.strike.lights(part);
        let color = if lit < 1.0 {
            let alpha = (f32::from(color.alpha()) * lit).round() as u8;
            Color::rgba(color.red(), color.green(), color.blue(), alpha)
        } else {
            color
        };
        Box::new(label(value, size, color))
    }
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

fn now_card(shown: &Shown, dim: &Dim) -> Column {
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
            lines.push(dim.text(reading.place.clone(), 14.0, ink));
            lines.push(dim.text(when, 9.5, soft));
            lines.push(Box::new(
                Row::new(vec![
                    dim.text(weather::icon(reading.code), 48.0, ink),
                    dim.text(reading.temperature.clone(), 56.0, ink),
                ])
                .gap(18.0)
                .align(Center),
            ));
            lines.push(dim.text(reading.condition.clone(), 13.0, ink));
            lines.push(dim.text(
                format!(
                    "Feels like {}   H {}   L {}",
                    reading.feels_like, reading.high, reading.low
                ),
                10.0,
                soft,
            ));
        }
        None => lines.push(dim.text(shown.waiting, 15.0, ink)),
    }
    if shown.preview != Preview::Live {
        lines.push(dim.text(
            format!("Previewing {} effects", shown.preview.name()),
            9.0,
            ink,
        ));
    }
    Column::new(lines).gap(5.0).align(Center)
}

fn astronomy_card(shown: &Shown, dim: &Dim) -> Row {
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
        dim.text(
            format!("\u{f059c}  {}", time(day.and_then(|day| day.sunrise))),
            10.0,
            ink,
        ),
        dim.text(
            format!("\u{f059b}  {}", time(day.and_then(|day| day.sunset))),
            10.0,
            ink,
        ),
        dim.text(format!("\u{f0594}  {moon}"), 10.0, ink),
    ])
    .gap(22.0)
    .align(Center)
}

fn details_card(shown: &Shown, dim: &Dim) -> Row {
    let reading = shown.reading.as_ref();
    let value = |pick: fn(&Reading) -> &String| {
        reading
            .map(pick)
            .filter(|value| !value.is_empty())
            .map_or_else(|| String::from("--"), Clone::clone)
    };
    let stats = [
        ("\u{f059d}  Wind", value(|reading| &reading.wind)),
        ("\u{f058e}  Humidity", value(|reading| &reading.humidity)),
        ("\u{f0597}  Rain", value(|reading| &reading.precipitation)),
        ("\u{f029a}  Pressure", value(|reading| &reading.pressure)),
        (
            "\u{f0208}  Visibility",
            value(|reading| &reading.visibility),
        ),
        ("\u{f0599}  UV index", value(|reading| &reading.uv)),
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
                    dim.text(name, 8.5, soft()),
                    dim.text(value, 13.0, palette().ink),
                ],
            )
        })
        .collect();
    Row::new(cells)
}

// the three-hour steps still to come where the weather is, for the center menu
pub fn next_hours(reading: &Reading, count: usize) -> Vec<&Hour> {
    let (today, minute) = place_time(Some(reading));
    let mut hours = upcoming(reading, today, minute);
    // the first may be the step already under way
    if hours
        .first()
        .is_some_and(|hour| hour.minute <= minute && minute - hour.minute < 180)
    {
        hours.remove(0);
    }
    hours.truncate(count);
    hours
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
pub fn hour_name(minute: u32) -> String {
    let hour = minute / 60;
    let half = if hour < 12 { "AM" } else { "PM" };
    let shown = match hour % 12 {
        0 => 12,
        hour => hour,
    };
    format!("{shown} {half}")
}

fn hourly_card(shown: &Shown, dim: &Dim) -> Column {
    let hours = shown.reading.as_ref().map_or_else(Vec::new, |reading| {
        upcoming(reading, shown.today, shown.minute)
    });
    if hours.is_empty() {
        return Column::new(vec![dim.text("No hourly forecast", 10.0, soft())]);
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
                    dim.text(hour_name(hour.minute), 8.5, soft()),
                    dim.text(weather::icon(hour.code), 20.0, palette().ink),
                    dim.text(hour.temperature.clone(), 12.0, palette().ink),
                    dim.text(wet_chance(hour.rain_chance, hour.snow_chance), 8.5, soft()),
                ],
            )
        })
        .collect();
    Column::new(vec![
        dim.text("Next 24 hours", 8.5, soft()),
        Box::new(Row::new(cells)),
    ])
    .gap(4.0)
    .align(Center)
}

fn daily_card(shown: &Shown, dim: &Dim) -> Row {
    let Some(reading) = &shown.reading else {
        return Row::new(vec![dim.text("No forecast", 10.0, soft())]);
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
                    dim.text(name, 9.0, soft()),
                    Box::new(
                        Row::new(vec![
                            dim.text(weather::icon(code), 20.0, palette().ink),
                            dim.text(format!("{} / {}", day.high, day.low), 13.0, palette().ink),
                        ])
                        .gap(10.0)
                        .align(Center),
                    ),
                    dim.text(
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

// the strip along the top: the test button, the time, and the cross
fn top_strip(shown: &Shown, testing: bool, live: bool) -> Vec<Box<dyn Widget>> {
    const HEIGHT: f32 = 26.0;
    const Y: f32 = 12.0;
    let clock = Clock::read();
    let now = format!("{}   {}", clock.date, clock.face);
    drop(clock);

    let mut strip = Rectangle::new()
        .width(WIDTH)
        .height(TOP_STRIP)
        .align_child(Center, Center)
        .child(label(now, 11.0, palette().ink));
    let mut test = button(64.0, HEIGHT, "Test", 9.0, testing);
    let mut cross = button(30.0, HEIGHT, "\u{f0156}", 12.0, false);
    if live {
        strip = strip.cursor(Cursor::Pointer).on_click(|_| {
            crate::dismiss_rofi();
            center_menu::close();
        });
        test = pressable(test, ("weather-test", 0), 0.12, toggle_test);
        cross = pressable(cross, ("weather-close", 0), 0.16, center_menu::close);
    }
    let mut parts: Vec<Box<dyn Widget>> = vec![
        Box::new(strip),
        at(frame(20.0, Y, 64.0, HEIGHT), test),
        at(frame(WIDTH - 50.0, Y, 30.0, HEIGHT), cross),
    ];
    if shown.lowered > 0.5 {
        parts.push(test_row(shown, testing, live));
    }
    parts
}

// switches the effects to another weather, to see what they look like
fn test_row(shown: &Shown, testing: bool, live: bool) -> Box<dyn Widget> {
    const WIDE: f32 = 80.0;
    const HEIGHT: f32 = 24.0;
    const GAP: f32 = 6.0;
    // they drop out of the test button one after another, and leave together
    let tested = if testing {
        WeatherPage::read().tested
    } else {
        Since::NEVER
    };
    let drop_in = |index: usize, x: f32, width: f32, part: Rectangle| {
        let delay = index as f32 * 0.02;
        let away = 1.0 - tested.pop(delay);
        at(
            frame(x, 0.0, width, HEIGHT),
            Rectangle::new()
                .width(width)
                .height(HEIGHT)
                .opacity(tested.shown(delay))
                .translate(-14.0 * away, -10.0 * away)
                .child(part),
        )
    };
    let mut row: Vec<Box<dyn Widget>> = Preview::ALL
        .iter()
        .enumerate()
        .map(|(index, &preview)| {
            let mut chip = button(WIDE, HEIGHT, preview.name(), 9.0, preview == shown.preview);
            if live {
                chip = pressable(chip, ("weather-preview", index as u32), 0.12, move || {
                    show_preview(preview);
                });
            }
            drop_in(index, 20.0 + index as f32 * (WIDE + GAP), WIDE, chip)
        })
        .collect();
    let mut sky = button(
        120.0,
        HEIGHT,
        shown.hours.name(),
        9.0,
        shown.hours != Hours::Live,
    );
    if live {
        sky = pressable(sky, ("weather-hours", 0), 0.1, turn_the_sky);
    }
    row.push(drop_in(Preview::ALL.len(), WIDTH - 140.0, 120.0, sky));
    Box::new(
        Rectangle::new()
            .width(WIDTH)
            .height(HEIGHT)
            .translate(0.0, TOP_STRIP)
            .opacity((shown.lowered / TEST_ROW).clamp(0.0, 1.0))
            .child(Stack::new(row).width(WIDTH).height(HEIGHT)),
    )
}

// The rain, snow or motes in front of everything but the buttons. While `live`
// it follows the pointer, which pushes them about, and a click scatters them.
fn particles(shader: &Path, mut values: Vec<[f32; 4]>, height: f32, live: bool) -> Rectangle {
    values.extend(lock(&POINTER).frame(Instant::now()));
    let layer = Rectangle::new()
        .width(WIDTH)
        .height(height)
        .particles(shader, PARTICLES)
        .shader_values(values);
    if !live {
        return layer;
    }
    layer
        .on_move(|point| lock(&POINTER).moved(point.x, point.y))
        .on_hover(|inside| {
            if !inside {
                lock(&POINTER).left();
            }
        })
        .on_click(|_| {
            crate::dismiss_rofi();
            lock(&POINTER).click(Instant::now());
        })
}

// The page at its full size: the weather, the text boxes, the water on them, the
// particles and the buttons. It has no background of its own: the menu's panel
// shows through.
fn layers(shown: &Shown, arrived: Since, testing: bool, live: bool) -> Stack {
    let height = HEIGHT + shown.lowered;
    let values = shader_values(shown, arrived);
    let shaders = shaders();

    let mut sky = Rectangle::new().width(WIDTH).height(height);
    if let Some(shaders) = shaders {
        sky = sky.shader(&shaders.sky).shader_values(values.clone());
    }

    let lowered = shown.lowered;
    // the text gives way to the lightning piece by piece
    let dim = Dim::new(shown.strike);
    let mut layers: Vec<Box<dyn Widget>> = vec![
        Box::new(sky),
        card(0, arrived, lowered, now_card(shown, &dim)),
        card(1, arrived, lowered, astronomy_card(shown, &dim)),
        card(2, arrived, lowered, details_card(shown, &dim)),
        card(3, arrived, lowered, hourly_card(shown, &dim)),
        card(4, arrived, lowered, daily_card(shown, &dim)),
    ];
    // it takes no input, so clicks pass through the water to what is under it
    if let Some(shaders) = shaders {
        // the glass also reads how lit the menu's edges are under the pointer
        let mut glass = values.clone();
        glass.push([theme::glow(Panel::Menu), 0.0, 0.0, 0.0]);
        layers.push(Box::new(
            Rectangle::new()
                .width(WIDTH)
                .height(height)
                .shader(&shaders.glass)
                .shader_values(glass),
        ));
        layers.push(Box::new(particles(
            &shaders.particles,
            values,
            height,
            live,
        )));
    }
    // the buttons stay dry
    layers.extend(top_strip(shown, testing, live));

    Stack::new(layers).width(WIDTH).height(height)
}

// The page as the center menu shows it, scaled to the window and faded in by
// `opacity`. Its buttons work only while it is `live`.
pub fn face(window_width: f32, growth: Growth, opacity: f32, live: bool) -> Rectangle {
    let page = WeatherPage::read();
    let (arrived, testing, preview, hours) = (page.arrived, page.testing, page.preview, page.hours);
    drop(page);

    // keeps drawing: the weather never holds still
    request_frame();

    let shown = gather(preview, hours, growth.test.max(0.0));
    *lock(&LAST_STRIKE) = shown.strike;
    let height = HEIGHT + shown.lowered;
    let fit = fit(window_width);
    // scaled about its middle, so it is moved back up to stay hung from the top
    Rectangle::new()
        .width(WIDTH)
        .height(height)
        .scale(fit)
        .translate(0.0, -height * (1.0 - fit) / 2.0)
        .opacity(opacity * ramp(growth.down, 0.15, 0.7))
        .align_child(Center, Start)
        .child(layers(&shown, arrived, testing, live))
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

    // what Amane puts in front of a particle shader (amane-additions/particles.rs)
    const MOVING_INPUTS: &str = "#version 450
layout(local_size_x = 64) in;
layout(set = 0, binding = 0) uniform Size { vec2 size; };
layout(set = 0, binding = 1) uniform Time { float time; };
layout(set = 0, binding = 2) uniform Frame { float delta; float population; };
layout(set = 0, binding = 3) uniform Values { vec4 values[16]; };
struct Particle { vec4 place; vec4 color; vec4 shape; vec4 memory; };
layout(std430, set = 0, binding = 4) buffer Particles { Particle particles[]; };
";

    // and what draws them afterwards
    const PAINTER: &str = include_str!("../amane-additions/particles.wgsl");

    fn validate(name: &str, module: &naga::Module) {
        Validator::new(ValidationFlags::all(), Capabilities::default())
            .validate(module)
            .unwrap_or_else(|error| panic!("{name}: {error:?}"));
    }

    fn check_glsl(name: &str, stage: ShaderStage, source: &str) {
        let module = Frontend::default()
            .parse(&Options::from(stage), source)
            .unwrap_or_else(|errors| panic!("{name}: {}", errors.emit_to_string(source)));
        validate(name, &module);
    }

    // a mistake in a shader would otherwise only show once the window is opened
    #[test]
    fn the_shaders_compile_for_vulkan() {
        for (name, body) in [("sky", SKY), ("glass", GLASS)] {
            let source = format!("{INPUTS}{COMMON}\n{body}");
            check_glsl(name, ShaderStage::Fragment, &source);
        }
        let edge = include_str!("shaders/edge.glsl");
        check_glsl("edge", ShaderStage::Fragment, &format!("{INPUTS}{edge}"));
        // the word alone would have Amane redraw the whole bar without end
        let mut words = edge.split(|letter: char| !letter.is_alphanumeric() && letter != '_');
        assert!(words.all(|word| word != "time"));
        let source = format!("{MOVING_INPUTS}{COMMON}\n{MOVING}");
        check_glsl("particles", ShaderStage::Compute, &source);
        let painter = naga::front::wgsl::parse_str(PAINTER)
            .unwrap_or_else(|error| panic!("painter: {}", error.emit_to_string(PAINTER)));
        validate("painter", &painter);
    }

    #[test]
    fn hours_are_named_on_a_twelve_hour_clock() {
        assert_eq!(hour_name(0), "12 AM");
        assert_eq!(hour_name(9 * 60), "9 AM");
        assert_eq!(hour_name(12 * 60), "12 PM");
        assert_eq!(hour_name(21 * 60), "9 PM");
    }

    #[test]
    fn the_grown_menu_fits_in_the_bar_window() {
        // the center menu's springs overshoot by under a tenth of the way
        let (_, height) = sized(1920.0, 1.0);
        let reach = center_menu::PILL_TOP + height * 1.07;
        assert!(reach < crate::BAR_WINDOW_HEIGHT, "reaches {reach}");
        assert!(sized(800.0, 0.0).0 <= 800.0);
    }

    #[test]
    fn the_cards_stay_on_the_panel_and_apart() {
        for (index, card) in CARDS.iter().enumerate() {
            assert!(card.x >= 0.0 && card.x + card.width <= WIDTH);
            assert!(card.y >= TOP_STRIP && card.y + card.height <= HEIGHT);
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
