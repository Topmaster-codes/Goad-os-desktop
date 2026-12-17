// SPDX-License-Identifier: GPL-3.0-or-later
mod bounce;
mod calendar;
mod center_menu;
mod dates;
mod morph;
mod notifications;
mod reminders;
mod settings;
mod theme;
mod ui;
mod visualizer;
mod weather;
mod weather_app;
mod weather_pointer;
mod weather_scene;

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use amane::{
    Align, App, Audio, Battery, Center, Color, End, Full, Horizontal, InputArea, Key, Keyboard,
    Layer, LayerWindow, Margin, Padding, Parent, Rectangle, Row, Scroll, Service, Shadow,
    SpaceBetween, Stack, Start, Text, Vertical, Weight, Widget, Workspaces, Zone, request_frame,
};

use crate::center_menu::NowPlaying;
use crate::reminders::Reminders;
use crate::theme::Panel;
use crate::ui::{Icon, Tone};
use crate::weather::Weather;

#[derive(Clone, Copy)]
struct Palette {
    accent: Color,
    // the theme's light color: brackets, icons that are lit, and the weather
    // window's water and glow
    bright: Color,
    ink: Color,
    muted: Color,
    // the darkest shade, for text on the light color
    deep: Color,
    // a panel's glass, and what it lifts to along the bottom
    panel: Color,
    lo: Color,
}

const BLUE_PALETTE: Palette = Palette {
    accent: Color::rgba(30, 122, 152, 255),
    bright: Color::rgba(98, 183, 201, 255),
    ink: Color::rgba(216, 237, 241, 255),
    muted: Color::rgba(132, 177, 188, 255),
    deep: Color::rgba(7, 27, 34, 255),
    panel: Color::rgba(10, 40, 50, 214),
    lo: Color::rgba(15, 58, 72, 209),
};

const RED_PALETTE: Palette = Palette {
    accent: Color::rgba(196, 35, 69, 255),
    bright: Color::rgba(255, 128, 148, 255),
    ink: Color::rgba(245, 225, 228, 255),
    muted: Color::rgba(217, 144, 156, 255),
    deep: Color::rgba(21, 6, 9, 255),
    panel: Color::rgba(38, 11, 15, 214),
    lo: Color::rgba(74, 16, 28, 209),
};

// Whether the saved theme is the red one. The Theme service keeps it current, so a
// theme switch recolors the bar without restarting it.
static RED: AtomicBool = AtomicBool::new(false);

fn theme_file() -> Option<PathBuf> {
    let state_home = std::env::var_os("XDG_STATE_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state"))
        })?;
    Some(state_home.join("amane/theme"))
}

fn saved_theme_is_red() -> bool {
    theme_file()
        .and_then(|path| fs::read_to_string(path).ok())
        .is_some_and(|theme| theme.trim() == "ragebait-red")
}

// bar() reads this, which is what redraws it when the theme changes
struct Theme;

impl Service for Theme {
    fn new() -> Self {
        RED.store(saved_theme_is_red(), Ordering::Relaxed);
        Self
    }

    fn listen() {
        let Some(path) = theme_file() else {
            return;
        };
        if path
            .parent()
            .is_none_or(|dir| fs::create_dir_all(dir).is_err())
        {
            return;
        }
        let Some(name) = path.to_str() else {
            return;
        };
        for () in amane::watch_file(name) {
            let red = saved_theme_is_red();
            if RED.swap(red, Ordering::Relaxed) != red {
                drop(Self::write());
            }
        }
    }
}

fn theme_is_red() -> bool {
    drop(Theme::read());
    RED.load(Ordering::Relaxed)
}

fn palette() -> Palette {
    if RED.load(Ordering::Relaxed) {
        RED_PALETTE
    } else {
        BLUE_PALETTE
    }
}

fn accent(alpha: u8) -> Color {
    let color = palette().accent;
    Color::rgba(color.red(), color.green(), color.blue(), alpha)
}
const BAR_HEIGHT: f32 = 32.0;
const PANEL_HEIGHT: f32 = 32.0;

// The gap above the resting bar. It is inside the window, which starts at the
// screen's top edge: a margin on the window would cut the slides off below it.
fn top_margin() -> i32 {
    settings::prefs::current().bar.top_margin
}
// The bar's window is taller than the bar so its menus have room to grow into
// (springs overshoot a little). Only the bar strip, plus a menu while it is
// open, takes the pointer.
const BAR_WINDOW_HEIGHT: f32 = 660.0;
// from a side panel's edge to its first button
const STATUS_EDGE: f32 = 13.0;
// the right-hand panel, whose NTF button stretches into the notification list
const STATUS_GAP: f32 = 2.0;
const POWER_WIDTH: f32 = 28.0;
// a button in a side panel, and one that holds nothing but an icon
const BUTTON_HEIGHT: f32 = 24.0;
const SQUARE: f32 = 28.0;
const BUTTON_SIDE: f32 = 8.0;
const BUTTON_GAP: f32 = 6.0;
const BAR_TEXT: f32 = 12.0;

// Amane's services redraw the bar when a service changes. This small service
// keeps the local clock fresh without continuously redrawing the whole shell.
struct Clock {
    date: String,
    time: String,
    // the time as the bar shows it: on the clock chosen for reminders
    face: String,
    twelve_hour: bool,
}

impl Service for Clock {
    fn new() -> Self {
        read_clock()
    }

    fn interval() -> Duration {
        Duration::from_secs(15)
    }

    fn update(&mut self) -> bool {
        let next = read_clock();
        if next.date == self.date && next.time == self.time && next.face == self.face {
            return false;
        }
        *self = next;
        true
    }
}

fn read_clock() -> Clock {
    let twelve_hour = reminders::uses_twelve_hour();
    Command::new("date")
        .arg("+%a %d %b|%I:%M %p|%H:%M")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .and_then(|value| {
            let mut parts = value.split('|');
            let date = parts.next()?.to_owned();
            let time = parts.next()?.to_owned();
            let day = parts.next()?;
            let face = if twelve_hour {
                time.trim_start_matches('0').to_owned()
            } else {
                day.to_owned()
            };
            Some(Clock {
                date,
                time,
                face,
                twelve_hour,
            })
        })
        .unwrap_or_else(|| Clock {
            date: String::from("--- -- ---"),
            time: String::from("--:-- --"),
            face: String::from("--:--"),
            twelve_hour,
        })
}

// Small native resource monitor. CPU is calculated from deltas in /proc/stat;
// RAM uses MemTotal and MemAvailable from /proc/meminfo. No extra crate needed.
struct ResourceStats {
    cpu_percent: u8,
    ram_percent: u8,
    previous_cpu: Option<(u64, u64)>,
}

impl Service for ResourceStats {
    fn new() -> Self {
        Self {
            cpu_percent: 0,
            ram_percent: read_ram_percent().unwrap_or(0),
            previous_cpu: read_cpu_counters(),
        }
    }

    fn interval() -> Duration {
        Duration::from_secs(2)
    }

    fn update(&mut self) -> bool {
        let mut changed = false;

        if let Some((total, idle)) = read_cpu_counters() {
            if let Some((previous_total, previous_idle)) = self.previous_cpu {
                let total_delta = total.saturating_sub(previous_total);
                let idle_delta = idle.saturating_sub(previous_idle);
                if total_delta > 0 {
                    let busy = total_delta.saturating_sub(idle_delta);
                    let next = ((busy.saturating_mul(100) / total_delta).min(100)) as u8;
                    if next != self.cpu_percent {
                        self.cpu_percent = next;
                        changed = true;
                    }
                }
            }
            self.previous_cpu = Some((total, idle));
        }

        if let Some(next) = read_ram_percent()
            && next != self.ram_percent
        {
            self.ram_percent = next;
            changed = true;
        }

        changed
    }
}

fn read_cpu_counters() -> Option<(u64, u64)> {
    let contents = fs::read_to_string("/proc/stat").ok()?;
    let mut fields = contents.lines().next()?.split_whitespace();
    if fields.next()? != "cpu" {
        return None;
    }
    let counters: Vec<u64> = fields
        .take(8)
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    if counters.len() < 4 {
        return None;
    }
    let total = counters.iter().copied().sum();
    let idle = counters[3] + counters.get(4).copied().unwrap_or(0);
    Some((total, idle))
}

fn read_ram_percent() -> Option<u8> {
    let contents = fs::read_to_string("/proc/meminfo").ok()?;
    let mut total_kb = None;
    let mut available_kb = None;
    for line in contents.lines() {
        let mut fields = line.split_whitespace();
        let Some(key) = fields.next() else {
            continue;
        };
        match key {
            "MemTotal:" => total_kb = fields.next()?.parse::<u64>().ok(),
            "MemAvailable:" => available_kb = fields.next()?.parse::<u64>().ok(),
            _ => {}
        }
    }
    let total = total_kb?;
    let available = available_kb?;
    if total == 0 {
        return None;
    }
    let used = total.saturating_sub(available);
    Some(((used.saturating_mul(100) / total).min(100)) as u8)
}

// Keep the bar visible while the pointer is over the bar or notification
// dropdown. Fullscreen clients suppress the top-edge trigger; otherwise reveal
// from the strip at the top edge and hide when a client overlaps the bar area.
//
// A change only takes effect once it has held for its dwell time, so a pointer
// that briefly slips off the bar does not make it flicker. Both times are
// settings; by default the edge reveals at once and hiding waits 250ms.

// While a change is waiting out its dwell, check again this often instead of at
// the normal interval, so the dwell is not rounded up to whole polling ticks.
const PENDING_POLL: Duration = Duration::from_millis(60);

// Bottom edge of the bar in screen pixels. The shell script below gets this and
// the reveal strip height from the same setting that places the bar.
fn bar_bottom() -> i32 {
    top_margin() + BAR_HEIGHT as i32
}

// The bar draws both of its slides itself: the Hyprland rule for amane-bar turns
// compositor animation off, because the window is much taller than the bar and a
// compositor slide would travel (and bounce) by the whole window height. On hide
// the surface stays mapped while the content slides up off the screen and fades, then
// unmaps.
const HIDE_ANIMATION: Duration = Duration::from_millis(260);
const SHOW_ANIMATION: Duration = Duration::from_millis(900);

// 0 to 1 along the spring the bar has always dropped in with (mass 1,
// stiffness 220, damping 13), including its small overshoot.
fn show_spring(seconds: f32) -> f32 {
    let natural = 220.0_f32.sqrt();
    let decay = 13.0 / 2.0;
    let damped = (natural * natural - decay * decay).sqrt();
    let wave = (damped * seconds).cos() + decay / damped * (damped * seconds).sin();
    1.0 - (-decay * seconds).exp() * wave
}

struct Slide {
    shown: bool,
    since: Instant,
    // where the bar was when it last changed direction
    from: f32,
}

// 1.0 is fully in place and 0.0 fully gone.
fn bar_slide_progress(shown: bool) -> f32 {
    static SLIDE: OnceLock<Mutex<Slide>> = OnceLock::new();
    let mut slide = SLIDE
        .get_or_init(|| {
            // start as if a hide already finished, so a bar that is hidden at
            // launch does not flash
            let now = Instant::now();
            Mutex::new(Slide {
                shown: false,
                since: now.checked_sub(HIDE_ANIMATION).unwrap_or(now),
                from: 0.0,
            })
        })
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    let position = |slide: &Slide| {
        let elapsed = slide.since.elapsed();
        if slide.shown {
            if elapsed >= SHOW_ANIMATION {
                return 1.0;
            }
            slide.from + (1.0 - slide.from) * show_spring(elapsed.as_secs_f32())
        } else {
            let elapsed = (elapsed.as_secs_f32() / HIDE_ANIMATION.as_secs_f32()).min(1.0);
            // smoothstep: eases out of the start and into the end
            slide.from * (1.0 - elapsed * elapsed * (3.0 - 2.0 * elapsed))
        }
    };

    if shown != slide.shown {
        let from = position(&slide);
        *slide = Slide {
            shown,
            since: Instant::now(),
            from,
        };
    }

    // keep drawing until the slide is over; once the bar unmaps, a hidden
    // window redraws on request at once, so stop asking
    let duration = if shown {
        SHOW_ANIMATION
    } else {
        HIDE_ANIMATION
    };
    if slide.since.elapsed() < duration {
        request_frame();
    }

    position(&slide)
}

struct BarVisibility {
    visible: bool,
}

impl Service for BarVisibility {
    fn new() -> Self {
        Self {
            visible: should_show_bar(),
        }
    }

    fn interval() -> Duration {
        Duration::from_millis(160)
    }

    // The default loop holds the service's write lock while update() runs, and
    // bar() reads this service while drawing, so a slow Hyprland query would
    // stall the bar. Ask first, and take the lock only to publish a change.
    fn listen() {
        let mut shown = Self::write().visible;
        let mut pending: Option<Instant> = None;

        loop {
            thread::sleep(if pending.is_some() {
                PENDING_POLL
            } else {
                Self::interval()
            });

            let wanted = should_show_bar();
            if wanted == shown {
                pending = None;
                continue;
            }

            let bar = settings::prefs::current().bar;
            let dwell =
                Duration::from_millis(u64::from(if wanted { bar.reveal_ms } else { bar.hide_ms }));
            let since = *pending.get_or_insert_with(Instant::now);
            if since.elapsed() >= dwell {
                shown = wanted;
                pending = None;
                Self::write().visible = wanted;
            }
        }
    }
}

fn should_show_bar() -> bool {
    // a bar that never hides has nothing to ask Hyprland
    if !settings::prefs::current().bar.autohide
        || center_menu::pins_bar()
        || notifications::pins_bar()
        || bar_hovered()
    {
        return true;
    }

    const SCRIPT: &str = r#"
set -u
# BAR_REVEAL_PX and BAR_BOTTOM_PX come from TOP_MARGIN and the bar height in
# main.rs. Fall back to the current layout if they are missing or not numbers.
reveal="${BAR_REVEAL_PX:-4}"
bottom="${BAR_BOTTOM_PX:-36}"
case "$reveal$bottom" in
    *[!0-9]*) reveal=4; bottom=36 ;;
esac

# If Hyprland is temporarily unavailable, fail open (show the bar).
workspace_json="$(hyprctl -j activeworkspace 2>/dev/null || true)"
if [ -z "$workspace_json" ]; then
    echo show
    exit 0
fi
cursor_json="$(hyprctl -j cursorpos 2>/dev/null || true)"
[ -n "$cursor_json" ] || cursor_json='{"y": 999999}'
clients="$(hyprctl -j clients 2>/dev/null || true)"

# One jq pass answers three questions about the active workspace, in order:
# is a client fullscreen, is the pointer in the top-edge strip, and does a client
# overlap the bar area. Any failure (bad JSON, missing fields) leaves the answer
# empty, which fails open below.
answers="$(printf '%s\n' "$clients" | jq -r \
    --argjson ws "$workspace_json" \
    --argjson cur "$cursor_json" \
    --argjson reveal "$reveal" \
    --argjson bottom "$bottom" '
    if $ws.id == null then error("no active workspace") else . end
    | [ .[]
        | select((.mapped // false) == true
                 and (.hidden // false) == false
                 and .workspace.id == $ws.id) ] as $on_workspace
    | [
        ($on_workspace | any(.[]; .fullscreen == true or .fullscreen == 2 or .fullscreen == 3)),
        ((($cur.y // 999999) | floor) <= $reveal),
        ($on_workspace | any(.[];
            (.at[1] // 999999) < $bottom
            and ((.at[1] // 0) + (.size[1] // 0)) > $reveal))
      ]
    | map(tostring) | join(" ")' 2>/dev/null || true)"
set -- $answers
if [ "$#" -ne 3 ]; then
    echo show
    exit 0
fi
fullscreen="$1"
in_strip="$2"
overlaps="$3"

# Menus are Wayland layer surfaces and do not reliably appear in the Hyprland
# client list. Keep the bar available for the full lifetime of any Rofi menu,
# over a fullscreen window too, so that its menus can be reached from there.
if command -v pgrep >/dev/null 2>&1 \
    && pgrep -u "$(id -u)" -x 'rofi(-wayland)?' >/dev/null 2>&1; then
    echo show
    exit 0
fi

# A fullscreen client on the active workspace suppresses the edge trigger.
# This prevents games from opening the bar when the pointer touches the top.
if [ "$fullscreen" = true ]; then
    echo hide
    exit 0
fi

# Reveal the bar when the pointer reaches the strip at the top edge.
if [ "$in_strip" = true ]; then
    echo show
    exit 0
fi

if [ "$overlaps" = true ]; then
    echo hide
else
    echo show
fi
"#;

    let Ok(output) = Command::new("sh")
        .arg("-c")
        .arg(SCRIPT)
        // with no margin at all there is still a pixel to reach for
        .env("BAR_REVEAL_PX", top_margin().max(1).to_string())
        .env("BAR_BOTTOM_PX", bar_bottom().to_string())
        .output()
    else {
        return true;
    };
    let decision = String::from_utf8_lossy(&output.stdout);
    !decision.trim().eq("hide")
}

fn label(value: impl Into<String>, size: f32, color: Color) -> Text {
    Text::new(value).size(size).color(color)
}

// Hyprland supplies the backdrop blur through the amane-bar layer rule.
// Keep the widget fill translucent and do not apply Amane's own blur here.
fn panel(
    which: Panel,
    width: f32,
    horizontal: impl Into<Align>,
    child: impl Widget + 'static,
) -> Rectangle {
    let body = Rectangle::new()
        .width(width)
        .height(PANEL_HEIGHT)
        .padding(Padding {
            top: 0.0,
            right: STATUS_EDGE,
            bottom: 0.0,
            left: STATUS_EDGE,
        })
        .align_child(horizontal, Center)
        .child(child);
    let corners = (theme::BAR_ROUND, theme::BAR_SHARP);
    theme::lights_up(theme::dressed(body, which, corners, 0.0), which)
}

// a button's room, with its parts in a row in the middle
fn chip(width: f32, height: f32, parts: Vec<Box<dyn Widget>>) -> Rectangle {
    Rectangle::new()
        .width(width)
        .height(height)
        .align_child(Center, Center)
        .child(Row::new(parts).gap(BUTTON_GAP).align(Center))
}

// how wide a button is that holds these parts
fn chip_width(parts: &[f32]) -> f32 {
    BUTTON_SIDE * 2.0
        + parts.iter().sum::<f32>()
        + parts.len().saturating_sub(1) as f32 * BUTTON_GAP
}

fn bar_text(value: impl Into<String>, color: Color) -> Box<dyn Widget> {
    Box::new(label(value, BAR_TEXT, color))
}

// A cell that comes or goes moves the buttons after it, and a button moved from
// under the pointer never hears that it left.
fn let_go_if_moved(shown: Vec<i64>) {
    static SHOWN: Mutex<Vec<i64>> = Mutex::new(Vec::new());
    let mut last = SHOWN
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if *last != shown {
        *last = shown;
        bounce::unhover();
    }
}

const WORKSPACE_WIDTH: f32 = 26.0;
const WORKSPACE_GAP: f32 = 4.0;

// a workspace's button: lit when it has the keyboard, dotted when it has windows
fn workspace_cell(index: u32, id: i64, focused: bool, active: bool, busy: bool) -> Rectangle {
    let color = if focused {
        Color::WHITE
    } else if active {
        palette().ink
    } else {
        palette().muted
    };
    let mut number = label(index.to_string(), BAR_TEXT, color);
    if focused {
        number = number.weight(Weight::SemiBold);
    }
    let number = Rectangle::new()
        .width(WORKSPACE_WIDTH)
        .height(BUTTON_HEIGHT)
        .align_child(Center, Center)
        .child(number);
    let mut layers: Vec<Box<dyn Widget>> = vec![Box::new(number)];
    if busy && !focused {
        let dot = Rectangle::new()
            .width(3.0)
            .height(3.0)
            .radius(1.5)
            .fill(palette().bright);
        layers.push(Box::new(
            Rectangle::new()
                .width(WORKSPACE_WIDTH)
                .height(BUTTON_HEIGHT)
                .padding(Padding {
                    top: 0.0,
                    right: 0.0,
                    bottom: 2.0,
                    left: 0.0,
                })
                .align_child(Center, End)
                .child(dot),
        ));
    }
    let cell = Rectangle::new()
        .width(WORKSPACE_WIDTH)
        .height(BUTTON_HEIGHT)
        .child(Stack::new(layers));
    let tone = if focused { Tone::On } else { Tone::Bare };
    ui::press(cell, ("workspace", index), tone, 0.12, move || {
        dismiss_rofi();
        Workspaces::focus(id);
    })
}

fn workspace_panel() -> Rectangle {
    // number, id, focused, on screen, has windows
    // the first few are always on the bar, whether or not anything is on them
    let fixed = settings::prefs::current().bar.workspaces;
    let mut cells: Vec<(u32, i64, bool, bool, bool)> = (1..=fixed)
        .map(|index| (index, i64::from(index), false, false, false))
        .collect();
    for workspace in Workspaces::read().list() {
        let busy = workspace.windows() > 0;
        let cell = (
            workspace.index(),
            workspace.id(),
            workspace.focused(),
            workspace.active(),
            busy,
        );
        match cells.iter_mut().find(|known| known.0 == cell.0) {
            Some(known) => *known = cell,
            None if workspace.active() || busy => cells.push(cell),
            None => {}
        }
    }
    cells.sort_by_key(|cell| cell.0);
    let_go_if_moved(cells.iter().map(|cell| cell.1).collect());

    let count = cells.len() as f32;
    let width = STATUS_EDGE * 2.0 + count * WORKSPACE_WIDTH + (count - 1.0) * WORKSPACE_GAP;
    let cells: Vec<Box<dyn Widget>> = cells
        .into_iter()
        .map(|(index, id, focused, active, busy)| {
            Box::new(workspace_cell(index, id, focused, active, busy)) as Box<dyn Widget>
        })
        .collect();
    panel(
        Panel::Workspaces,
        width,
        Start,
        Row::new(cells).gap(WORKSPACE_GAP),
    )
}

const SEGMENTS: u8 = 8;

// how many of the load meter's bars are lit
fn lit_segments(percent: u8) -> u8 {
    ((u16::from(percent.min(100)) * u16::from(SEGMENTS) + 50) / 100) as u8
}

// the processor's load as bars and a figure, then how full the memory is
fn resource_readout() -> (f32, Rectangle) {
    let (cpu, ram) = {
        let stats = ResourceStats::read();
        (stats.cpu_percent, stats.ram_percent)
    };
    let lit = lit_segments(cpu);
    let segments: Vec<Box<dyn Widget>> = (0..SEGMENTS)
        .map(|index| {
            let mut segment = Rectangle::new().width(3.0).height(10.0).radius(1.0);
            segment = if index < lit {
                segment
                    .fill(palette().bright)
                    .shadow(Shadow::drop(palette().bright).blur(6.0).opacity(0.6))
            } else {
                segment.fill(ui::bright(0.2))
            };
            Box::new(segment) as Box<dyn Widget>
        })
        .collect();
    let meter_width = f32::from(SEGMENTS) * 3.0 + f32::from(SEGMENTS - 1) * 2.0;
    // padded, so the panel does not change width between 9% and 10%
    let cpu = format!("{cpu:>2}%");
    let ram = format!("{ram:>2}%");
    let width = chip_width(&[
        ui::text_width("CPU", BAR_TEXT),
        meter_width,
        ui::text_width(&cpu, BAR_TEXT),
        ui::text_width("RAM", BAR_TEXT),
        ui::text_width(&ram, BAR_TEXT),
    ]);
    let parts = vec![
        bar_text("CPU", palette().muted),
        Box::new(Row::new(segments).gap(2.0).align(Center)) as Box<dyn Widget>,
        bar_text(cpu, palette().ink),
        bar_text("RAM", palette().muted),
        bar_text(ram, palette().ink),
    ];
    (width, chip(width, BUTTON_HEIGHT, parts))
}

// Amane reports positive Scroll.y for downward scrolling. Raising the wheel
// raises volume; lowering it reduces volume. Two percent per wheel line is
// responsive without making a normal wheel notch too aggressive.
fn adjust_default_output_volume(scroll: Scroll) {
    if !scroll.y.is_finite() || scroll.y.abs() < 0.05 {
        return;
    }

    let amount = (scroll.y.abs() * 2.0).clamp(0.5, 10.0);
    let direction = if scroll.y < 0.0 { "+" } else { "-" };
    let adjustment = format!("{amount:.1}%{direction}");

    let _ = Command::new("wpctl")
        .args([
            "set-volume",
            "@DEFAULT_SINK@",
            adjustment.as_str(),
            "--limit",
            "1.0",
        ])
        .status();
}

fn launch_audio_device_menu() {
    launch_amane_script("audio-device-menu");
}

struct NetworkdStatus {
    active: bool,
    ethernet_in_use: bool,
}

impl Service for NetworkdStatus {
    fn new() -> Self {
        Self {
            active: networkd_is_active(),
            ethernet_in_use: networkd_ethernet_in_use(),
        }
    }

    fn interval() -> Duration {
        Duration::from_secs(3)
    }

    // The commands run before the lock is taken: bar() reads this service, and
    // waiting on them there would stutter the animations.
    fn listen() {
        loop {
            thread::sleep(Self::interval());
            let active = networkd_is_active();
            let ethernet_in_use = networkd_ethernet_in_use();
            let changed = {
                let status = Self::read();
                active != status.active || ethernet_in_use != status.ethernet_in_use
            };
            if changed {
                let mut status = Self::write();
                status.active = active;
                status.ethernet_in_use = ethernet_in_use;
            }
        }
    }
}

fn networkd_is_active() -> bool {
    Command::new("systemctl")
        .args(["is-active", "--quiet", "systemd-networkd.service"])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn networkd_ethernet_in_use() -> bool {
    let Ok(output) = Command::new("networkctl")
        .args(["--no-pager", "--no-legend", "list"])
        .output()
    else {
        return false;
    };
    if !output.status.success() {
        return false;
    }

    String::from_utf8_lossy(&output.stdout).lines().any(|line| {
        let mut fields = line.split_whitespace();
        let _index = fields.next();
        let _name = fields.next();
        let kind = fields.next();
        let operational = fields.next();
        matches!(kind, Some("ether")) && matches!(operational, Some("routable" | "degraded"))
    })
}

// a square button that holds an icon and opens one of the menus
fn icon_button(which: Icon, script: &'static str) -> (f32, Rectangle) {
    let button = chip(
        SQUARE,
        SQUARE,
        vec![Box::new(ui::icon(which, palette().ink))],
    );
    (SQUARE, script_button(button, script))
}

fn network_chip() -> Option<(f32, Rectangle)> {
    let status = NetworkdStatus::read();
    let active = status.active;
    let ethernet_in_use = status.ethernet_in_use;
    drop(status);
    let which = if ethernet_in_use {
        Icon::Ethernet
    } else {
        Icon::Wifi
    };
    active.then(|| icon_button(which, "network-manager-menu"))
}

// Makes a chip of the status panel a bouncy button that opens one of the menus.
fn script_button(chip: Rectangle, script: &'static str) -> Rectangle {
    ui::press(chip, (script, 0), Tone::Bare, 0.1, move || {
        launch_amane_script(script);
    })
}

// the output volume: a click mutes it and the wheel turns it
fn volume_button() -> (f32, Rectangle) {
    let (volume, muted) = {
        let audio = Audio::read();
        (audio.volume(), audio.muted())
    };
    let (which, color) = if muted {
        (Icon::SpeakerOff, palette().muted)
    } else {
        (Icon::Speaker, palette().ink)
    };
    let value = format!("{volume:>2}");
    let width = chip_width(&[ui::ICON, ui::text_width(&value, BAR_TEXT)]);
    let button = chip(
        width,
        BUTTON_HEIGHT,
        vec![Box::new(ui::icon(which, color)), bar_text(value, color)],
    );
    let button = ui::press(button, ("volume", 0), Tone::Bare, 0.1, || {
        dismiss_rofi();
        Audio::toggle_mute();
    });
    (width, button.on_scroll(adjust_default_output_volume))
}

// Hovering the bar or an open menu keeps the bar shown and the menu open. Only
// the bar strip and open menus take the pointer, so one flag covers them all.
static BAR_HOVERED: AtomicBool = AtomicBool::new(false);

fn set_bar_hovered(hovering: bool) {
    BAR_HOVERED.store(hovering, Ordering::Relaxed);
    if !hovering {
        bounce::unhover();
        theme::unhover();
    }
}

fn bar_hovered() -> bool {
    BAR_HOVERED.load(Ordering::Relaxed)
}

fn battery_chip() -> Option<(f32, Rectangle)> {
    let battery = Battery::read();
    let present = battery.present();
    let percent = battery.percent();
    let charging = battery.charging();
    drop(battery);

    if !present {
        return None;
    }

    let marker = if charging { "+" } else { "" };
    let value = format!("{percent}%{marker}");
    let width = chip_width(&[
        ui::text_width("BAT", BAR_TEXT),
        ui::text_width(&value, BAR_TEXT),
    ]);
    let parts = vec![
        bar_text("BAT", palette().muted),
        bar_text(value, palette().ink),
    ];
    Some((width, chip(width, BUTTON_HEIGHT, parts)))
}

struct PowerDaemon {
    available: bool,
    profile: String,
}

impl Service for PowerDaemon {
    fn new() -> Self {
        let (available, profile) = read_power_daemon();
        Self { available, profile }
    }

    fn interval() -> Duration {
        Duration::from_secs(2)
    }

    // The commands run before the lock is taken, and the view only ever reads
    // the cached answer, so drawing a frame never waits on a process.
    fn listen() {
        loop {
            thread::sleep(Self::interval());
            let (available, profile) = read_power_daemon();
            let changed = {
                let daemon = Self::read();
                available != daemon.available || profile != daemon.profile
            };
            if changed {
                let mut daemon = Self::write();
                daemon.available = available;
                daemon.profile = profile;
            }
        }
    }
}

fn read_power_daemon() -> (bool, String) {
    let available = power_daemon_active();
    let profile = if available {
        power_profile_name()
    } else {
        String::new()
    };
    (available, profile)
}

fn power_daemon_active() -> bool {
    Command::new("sh")
        .arg("-c")
        .arg("command -v powerprofilesctl >/dev/null 2>&1 && systemctl is-active --quiet power-profiles-daemon.service")
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn amane_config_dir() -> Option<PathBuf> {
    if let Some(config_home) = std::env::var_os("XDG_CONFIG_HOME") {
        return Some(PathBuf::from(config_home).join("amane"));
    }

    std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|home| home.join(".config/amane"))
}

fn amane_script(name: &str) -> Option<Command> {
    amane_config_dir().map(|dir| Command::new(dir.join("scripts").join(name)))
}

// returns once any open Rofi menu is gone
fn close_rofi() {
    if let Some(mut script) = amane_script("rofi-dismiss") {
        let _ = script.status();
    }
}

fn dismiss_rofi() {
    thread::spawn(close_rofi);
}

fn launch_amane_script(name: &str) {
    let script = amane_script(name);
    thread::spawn(move || {
        // first, or rofi-single would refuse to open a second menu
        close_rofi();
        if let Some(mut script) = script {
            let _ = script.spawn();
        }
    });
}

fn power_profile_name() -> String {
    Command::new("powerprofilesctl")
        .arg("get")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .unwrap_or_else(|| String::from("unavailable"))
}

fn power_chip() -> Option<(f32, Rectangle)> {
    let battery_present = Battery::read().present();
    if !battery_present {
        return None;
    }

    let daemon = PowerDaemon::read();
    let available = daemon.available;
    let profile = daemon.profile.clone();
    drop(daemon);
    if !available {
        return None;
    }

    let (value, color) = match profile.as_str() {
        "performance" => ("HIGH", palette().bright),
        "balanced" => ("BAL", palette().ink),
        "power-saver" => ("SAVE", palette().muted),
        _ => ("--", palette().muted),
    };

    let width = chip_width(&[
        ui::text_width("PWR", BAR_TEXT),
        ui::text_width(value, BAR_TEXT),
    ]);
    let parts = vec![bar_text("PWR", palette().muted), bar_text(value, color)];
    let button = chip(width, BUTTON_HEIGHT, parts);
    Some((width, script_button(button, "power-profile-menu")))
}

fn status_panel() -> Option<Rectangle> {
    let shown = settings::prefs::current().bar.chips;
    let mut items = Vec::new();
    if shown.monitor {
        items.push(icon_button(Icon::Screen, "monitor-manager-menu"));
    }
    if shown.network {
        items.extend(network_chip());
    }
    if shown.volume {
        items.push(volume_button());
    }
    if shown.battery {
        items.extend(battery_chip());
    }
    if shown.power_profile {
        items.extend(power_chip());
    }
    if shown.notifications {
        items.push((notifications::CHIP_WIDTH, notifications::chip()));
    }
    if shown.power {
        items.push(icon_button(Icon::Power, "power-menu"));
    }
    if shown.cpu {
        if !items.is_empty() {
            items.insert(0, (ui::DIVIDER_WIDTH, ui::divider()));
        }
        items.insert(0, resource_readout());
    }
    if items.is_empty() {
        return None;
    }

    let width = STATUS_EDGE * 2.0
        + items.iter().map(|(width, _)| width).sum::<f32>()
        + items.len().saturating_sub(1) as f32 * STATUS_GAP;
    let items: Vec<Box<dyn Widget>> = items
        .into_iter()
        .map(|(_, item)| Box::new(item) as Box<dyn Widget>)
        .collect();
    Some(panel(
        Panel::Status,
        width,
        End,
        Row::new(items).gap(STATUS_GAP).align(Center),
    ))
}

fn input_region(menu_open: bool) -> Vec<InputArea> {
    let mut areas = center_menu::input_region(menu_open);
    areas.extend(notifications::input_area());
    // they all hang from the bar's top; stretch them over the gap above it too
    for area in &mut areas {
        area.height += top_margin();
    }
    areas
}

fn bar() -> LayerWindow {
    drop(Theme::read());
    let prefs = settings::prefs::current().bar;
    let menu_open = center_menu::is_open();
    // an open menu shows the bar at once, however it was opened
    let shown = BarVisibility::read().visible || menu_open || !prefs.autohide;
    let progress = bar_slide_progress(shown);
    let visible = shown || progress > 0.001;
    let notices = notifications::advance();
    // Keys only reach the bar while it has keyboard focus, so it takes it just
    // while a menu is open, and gives it back the moment that menu closes, or
    // while the settings menu has a password prompt up.
    let keyboard = if (menu_open || notifications::is_open()) && !settings::wants_keyboard_free() {
        Keyboard::Exclusive
    } else {
        Keyboard::None
    };
    let mut panels: Vec<Box<dyn Widget>> = vec![Box::new(workspace_panel())];
    panels.extend(status_panel().map(|panel| Box::new(panel) as Box<dyn Widget>));
    let side_panels = Row::new(panels)
        .width(Parent)
        .height(BAR_HEIGHT)
        .justify(SpaceBetween)
        .align(Center);
    // after the side panels, so an open menu draws over them
    let mut layers: Vec<Box<dyn Widget>> = vec![
        Box::new(side_panels),
        Box::new(center_menu::view(menu_open)),
        Box::new(notifications::view(notices)),
    ];
    // grown into the weather, the center menu reaches over the notification chip
    if weather_app::is_shown() || settings::is_shown() {
        layers.swap(1, 2);
    }
    let content = Stack::new(layers).width(Parent).height(Parent);

    let inset = Rectangle::new()
        .width(Parent)
        .height(Parent)
        .padding(Padding {
            top: prefs.top_margin as f32,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        })
        .child(content);

    // A bar that stays keeps windows out from under it. The reserved strip is the
    // window's height plus its bottom margin, so the margin takes off the room
    // that is only there for the menus.
    let (zone, bottom) = if prefs.autohide {
        (Zone::Respect, 0)
    } else {
        (Zone::Reserve, -((BAR_WINDOW_HEIGHT - BAR_HEIGHT) as i32))
    };

    LayerWindow::new()
        .width(Full)
        .height(BAR_WINDOW_HEIGHT + prefs.top_margin as f32)
        .anchor_vertical(Vertical::Top)
        .anchor_horizontal(Horizontal::Middle)
        .margin(Margin {
            top: 0,
            right: prefs.side_margin,
            bottom,
            left: prefs.side_margin,
        })
        .layer(Layer::Top)
        .space(zone)
        .namespace("amane-bar")
        .keyboard(keyboard)
        .on_key(|key| {
            if matches!(key, Key::Escape) && !settings::back() {
                center_menu::close();
                notifications::close();
            }
        })
        .input_region(input_region(menu_open))
        .visible(visible)
        .child(
            Rectangle::new()
                .width(Parent)
                .height(Parent)
                .fill(Color::TRANSPARENT)
                .child(inset)
                .opacity(progress.clamp(0.0, 1.0))
                .translate(0.0, -(bar_bottom() as f32) * (1.0 - progress))
                .on_hover(set_bar_hovered),
        )
}

fn main() {
    // `amane-shell settings` asks the bar that is running to open its settings
    if std::env::args().nth(1).as_deref() == Some("settings") {
        std::process::exit(settings::ask_to_open());
    }

    drop(Theme::read());
    // start these early, so the first opening of the center menu has them ready
    drop(Weather::read());
    drop(NowPlaying::read());
    // Reminders go off from this service's own thread, so it has to be running
    // whether or not a menu is ever opened.
    drop(Reminders::read());

    App::new()
        .font("JetBrainsMono Nerd Font")
        .ipc("settings", |_| {
            center_menu::toggle_settings();
            String::from("ok")
        })
        .window(bar)
        .run();
}
