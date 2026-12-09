// SPDX-License-Identifier: GPL-3.0-or-later
mod bounce;
mod calendar;
mod center_menu;
mod dates;
mod morph;
mod notifications;
mod reminders;
mod theme;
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
    Align, App, Battery, Blend, Center, Color, End, Full, Horizontal, InputArea, Key, Keyboard,
    Layer, LayerWindow, Margin, Padding, Parent, Rectangle, Row, Scroll, Service, SpaceBetween,
    Stack, Start, Text, Vertical, Widget, Workspaces, Zone, request_frame,
};

use crate::bounce::{self, pressable};
use crate::center_menu::NowPlaying;
use crate::reminders::Reminders;
use crate::theme::Panel;
use crate::weather::Weather;

#[derive(Clone, Copy)]
struct Palette {
    accent: Color,
    // the theme's light color, which the weather window's water and glow take
    bright: Color,
    ink: Color,
    muted: Color,
    panel: Color,
    panel_soft: Color,
    edge: Color,
}

const BLUE_PALETTE: Palette = Palette {
    accent: Color::rgba(30, 122, 152, 255),
    bright: Color::rgba(98, 183, 201, 255),
    ink: Color::rgba(216, 237, 241, 255),
    muted: Color::rgba(132, 177, 188, 255),
    panel: Color::rgba(10, 40, 50, 224),
    panel_soft: Color::rgba(16, 60, 72, 205),
    edge: Color::rgba(30, 122, 152, 150),
};

const RED_PALETTE: Palette = Palette {
    accent: Color::rgba(196, 35, 69, 255),
    bright: Color::rgba(255, 128, 148, 255),
    ink: Color::rgba(245, 225, 228, 255),
    muted: Color::rgba(217, 144, 156, 255),
    panel: Color::rgba(38, 11, 15, 224),
    panel_soft: Color::rgba(72, 21, 32, 205),
    edge: Color::rgba(196, 35, 69, 150),
};

fn palette() -> Palette {
    static PALETTE: OnceLock<Palette> = OnceLock::new();
    *PALETTE.get_or_init(|| {
        let state_home = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state"))
            });
        let theme_file = state_home.map(|home| home.join("amane/theme"));
        if theme_file
            .and_then(|path| fs::read_to_string(path).ok())
            .is_some_and(|theme| theme.trim() == "ragebait-red")
        {
            RED_PALETTE
        } else {
            BLUE_PALETTE
        }
    })
}

fn accent(alpha: u8) -> Color {
    let color = palette().accent;
    Color::rgba(color.red(), color.green(), color.blue(), alpha)
}
const BAR_HEIGHT: f32 = 30.0;
// The gap above the resting bar. It is inside the window, which starts at the
// screen's top edge: a margin on the window would cut the slides off below it.
const TOP_MARGIN: i32 = 3;
const PANEL_HEIGHT: f32 = 28.0;
// the CPU and memory chip: label, meter, load and memory
const METRICS_WIDTH: f32 = 130.0;
// The bar's window is taller than the bar so its menus have room to grow into
// (springs overshoot a little). Only the bar strip, plus a menu while it is
// open, takes the pointer.
const BAR_WINDOW_HEIGHT: f32 = 660.0;
// the right-hand panel, whose NTF chip stretches into the notification list
const STATUS_EDGE: f32 = 12.0;
const STATUS_GAP: f32 = 2.0;
const MONITOR_WIDTH: f32 = 34.0;
const POWER_WIDTH: f32 = 28.0;

// Amane's services redraw the bar when a service changes. This small service
// keeps the local clock fresh without continuously redrawing the whole shell.
struct Clock {
    date: String,
    time: String,
    long_date: String,
}

impl Service for Clock {
    fn new() -> Self {
        let (date, time, long_date) = read_clock();
        Self {
            date,
            time,
            long_date,
        }
    }

    fn interval() -> Duration {
        Duration::from_secs(15)
    }

    fn update(&mut self) -> bool {
        let (date, time, long_date) = read_clock();
        if date == self.date && time == self.time && long_date == self.long_date {
            return false;
        }
        self.date = date;
        self.time = time;
        self.long_date = long_date;
        true
    }
}

fn read_clock() -> (String, String, String) {
    Command::new("date")
        .arg("+%a %d %b|%I:%M %p|%A, %B %-d")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .and_then(|value| {
            let (date, rest) = value.split_once('|')?;
            let (time, long_date) = rest.split_once('|')?;
            Some((date.to_owned(), time.to_owned(), long_date.to_owned()))
        })
        .unwrap_or_else(|| {
            (
                String::from("--- -- ---"),
                String::from("--:-- --"),
                String::new(),
            )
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
// from the 3px strip and hide when a client overlaps the bar area.
//
// A change only takes effect once it has held for its dwell time, so a pointer
// that briefly slips off the bar does not make it flicker. REVEAL_DWELL is zero
// by default (the edge trigger reveals immediately); raise it if the bar pops up
// when you only meant to reach a tab strip or title bar at the top.
const REVEAL_DWELL: Duration = Duration::ZERO;
const HIDE_DWELL: Duration = Duration::from_millis(250);

// While a change is waiting out its dwell, check again this often instead of at
// the normal interval, so the dwell is not rounded up to whole polling ticks.
const PENDING_POLL: Duration = Duration::from_millis(60);

// Bottom edge of the bar in screen pixels. The shell script below gets this and
// the reveal strip height from the same constants that place the bar.
const BAR_BOTTOM: i32 = TOP_MARGIN + BAR_HEIGHT as i32;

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

            let dwell = if wanted { REVEAL_DWELL } else { HIDE_DWELL };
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
    if center_menu::pins_bar() || notifications::pins_bar() || bar_hovered() {
        return true;
    }

    const SCRIPT: &str = r#"
set -u
# BAR_REVEAL_PX and BAR_BOTTOM_PX come from TOP_MARGIN and the bar height in
# main.rs. Fall back to the current layout if they are missing or not numbers.
reveal="${BAR_REVEAL_PX:-3}"
bottom="${BAR_BOTTOM_PX:-33}"
case "$reveal$bottom" in
    *[!0-9]*) reveal=3; bottom=33 ;;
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
        .env("BAR_REVEAL_PX", TOP_MARGIN.to_string())
        .env("BAR_BOTTOM_PX", BAR_BOTTOM.to_string())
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
        .opacity(1.0)
        .padding(Padding {
            top: 1.0,
            right: STATUS_EDGE,
            bottom: 1.0,
            left: STATUS_EDGE,
        })
        .align_child(horizontal, Center)
        .child(child);
    let corners = (theme::BAR_ROUND, theme::BAR_SHARP);
    let body = theme::dressed(body, which, corners, palette().panel, theme::BAR_TINT, 0.0);
    theme::lights_up(body, which)
}

// the fill of a button with no outline: nothing at rest, the accent under the pointer
fn quiet(id: bounce::Id) -> Color {
    Color::blend(accent(0), accent(95), bounce::lit(id))
}

// eight small segments, as many lit as the load fills
fn meter(percent: u8) -> Row {
    let lit = ((usize::from(percent) + 6) * 8 / 100).min(8);
    let bright = palette().bright;
    let segments = (0..8)
        .map(|index| {
            let color = if index < lit {
                bright
            } else {
                Color::rgba(bright.red(), bright.green(), bright.blue(), 50)
            };
            Box::new(
                Rectangle::new()
                    .width(3.0)
                    .height(10.0)
                    .radius(1.0)
                    .fill(color),
            ) as Box<dyn Widget>
        })
        .collect();
    Row::new(segments).gap(2.0).align(Center)
}

// the processor and memory in one chip, so the bar shows less at rest
fn metric_chip(cpu: u8, ram: u8) -> Rectangle {
    let cells: Vec<Box<dyn Widget>> = vec![
        Box::new(label("CPU", 8.0, palette().muted)),
        Box::new(meter(cpu)),
        Box::new(label(format!("{cpu}%"), 8.0, palette().ink)),
        Box::new(label(format!("RAM {ram}%"), 8.0, palette().ink)),
    ];
    Rectangle::new()
        .width(METRICS_WIDTH)
        .height(22.0)
        .fill(accent(0))
        .align_child(Center, Center)
        .child(Row::new(cells).gap(5.0).align(Center))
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

fn workspace_panel() -> Rectangle {
    let mut cells: Vec<Box<dyn Widget>> = Vec::new();
    let resources = ResourceStats::read();
    cells.push(Box::new(metric_chip(
        resources.cpu_percent,
        resources.ram_percent,
    )));
    drop(resources);
    let workspaces = Workspaces::read();
    let mut shown = Vec::new();

    for workspace in workspaces.list() {
        if !workspace.active() && workspace.windows() == 0 {
            continue;
        }
        let id = workspace.id();
        let index = workspace.index();
        let focused = workspace.focused();
        let (fill, text_color) = if focused {
            (palette().accent, Color::WHITE)
        } else {
            (quiet(("workspace", id as u32)), palette().muted)
        };

        let cell = Rectangle::new()
            .width(19.0)
            .height(22.0)
            .fill(fill)
            .radius(5.0)
            .align_child(Center, Center)
            .child(label(format!("{index}"), 10.0, text_color));
        let cell = pressable(cell, ("workspace", id as u32), 0.16, move || {
            dismiss_rofi();
            Workspaces::focus(id);
        });
        shown.push(id);

        cells.push(Box::new(cell));
    }
    let workspace_count = workspaces
        .list()
        .iter()
        .filter(|workspace| workspace.active() || workspace.windows() > 0)
        .count();
    drop(workspaces);
    let_go_if_moved(shown);

    // the chip + 19px per actual workspace, gaps, and inner edge padding.
    let width = STATUS_EDGE * 2.0 + METRICS_WIDTH + workspace_count as f32 * 22.0;
    panel(Panel::Workspaces, width, Start, Row::new(cells).gap(3.0))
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

fn network_chip(live: bool) -> Option<Rectangle> {
    let status = NetworkdStatus::read();
    let active = status.active;
    let ethernet_in_use = status.ethernet_in_use;
    drop(status);
    if !active || ethernet_in_use {
        return None;
    }

    let chip = Rectangle::new()
        .width(48.0)
        .height(22.0)
        .fill(accent(0))
        .radius(5.0)
        .align_child(Center, Center)
        .child(label("NETD ON", 8.2, palette().accent));
    Some(script_button(chip, "network-manager-menu", live))
}

// Makes a chip of the status panel a bouncy button that opens one of the menus.
// While the notification list covers the panel it is left inert, or the hidden
// chip would take the hover from the list's own buttons.
fn script_button(chip: Rectangle, script: &'static str, live: bool) -> Rectangle {
    if !live {
        return chip;
    }
    let id = (script, 0);
    pressable(chip.fill(quiet(id)), id, 0.12, move || {
        launch_amane_script(script)
    })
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

fn battery_chip() -> Option<Rectangle> {
    let battery = Battery::read();
    let present = battery.present();
    let percent = battery.percent();
    let charging = battery.charging();
    drop(battery);

    if !present {
        return None;
    }

    let marker = if charging { "+" } else { "" };
    Some(
        Rectangle::new()
            .width(42.0)
            .height(22.0)
            .fill(accent(0))
            .radius(5.0)
            .align_child(Center, Center)
            .child(label(
                format!("BAT {percent:02}%{marker}"),
                7.2,
                palette().ink,
            )),
    )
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

fn power_chip(live: bool) -> Option<Rectangle> {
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
        "performance" => ("PWR HIGH", palette().accent),
        "balanced" => ("PWR BAL", palette().ink),
        "power-saver" => ("PWR SAVE", palette().muted),
        _ => ("PWR --", palette().muted),
    };

    let chip = Rectangle::new()
        .width(48.0)
        .height(22.0)
        .fill(accent(0))
        .radius(7.0)
        .align_child(Center, Center)
        .child(label(value, 7.2, color));
    Some(script_button(chip, "power-profile-menu", live))
}

fn power_menu_button(live: bool) -> Rectangle {
    let chip = Rectangle::new()
        .width(POWER_WIDTH)
        .height(22.0)
        .fill(accent(0))
        .radius(5.0)
        .align_child(Center, Center)
        .child(label("⏻", 12.0, palette().accent));
    script_button(chip, "power-menu", live)
}

fn monitor_button(live: bool) -> Rectangle {
    let chip = Rectangle::new()
        .width(MONITOR_WIDTH)
        .height(22.0)
        .fill(accent(0))
        .radius(5.0)
        .align_child(Center, Center)
        .child(label("MON", 7.2, palette().ink));
    script_button(chip, "monitor-manager-menu", live)
}

fn status_panel(live: bool) -> Rectangle {
    let mut items: Vec<Box<dyn Widget>> = Vec::new();
    let mut item_widths = Vec::new();

    if let Some(network) = network_chip(live) {
        items.push(Box::new(network));
        item_widths.push(48.0);
    }
    if let Some(battery) = battery_chip() {
        items.push(Box::new(battery));
        item_widths.push(42.0);
    }
    if let Some(power) = power_chip(live) {
        items.push(Box::new(power));
        item_widths.push(48.0);
    }
    // the NTF chip is drawn over this gap by notifications::view
    items.push(Box::new(
        Rectangle::new()
            .width(notifications::CHIP_WIDTH)
            .height(notifications::CHIP_HEIGHT),
    ));
    item_widths.push(notifications::CHIP_WIDTH);
    items.push(Box::new(monitor_button(live)));
    item_widths.push(MONITOR_WIDTH);
    items.push(Box::new(power_menu_button(live)));
    item_widths.push(POWER_WIDTH);

    let width = STATUS_EDGE * 2.0
        + item_widths.iter().sum::<f32>()
        + items.len().saturating_sub(1) as f32 * STATUS_GAP;
    panel(Panel::Status, width, End, Row::new(items).gap(STATUS_GAP))
}

fn input_region(menu_open: bool) -> Vec<InputArea> {
    let mut areas = center_menu::input_region(menu_open);
    areas.extend(notifications::input_area());
    // they all hang from the bar's top; stretch them over the gap above it too
    for area in &mut areas {
        area.height += TOP_MARGIN;
    }
    areas
}

fn bar() -> LayerWindow {
    let shown = BarVisibility::read().visible;
    let progress = bar_slide_progress(shown);
    let visible = shown || progress > 0.001;
    let menu_open = center_menu::is_open();
    let notices = notifications::advance();
    // keys only reach the bar while it has keyboard focus, so it takes it just
    // while a menu is open, and gives it back the moment that menu closes
    let keyboard = if menu_open || notifications::is_open() {
        Keyboard::Exclusive
    } else {
        Keyboard::None
    };
    let status = status_panel(!notices.is_open()).opacity(notices.status_opacity());
    let side_panels = Row::new(vec![Box::new(workspace_panel()), Box::new(status)])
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
    if weather_app::is_shown() {
        layers.swap(1, 2);
    }
    let content = Stack::new(layers).width(Parent).height(Parent);

    let inset = Rectangle::new()
        .width(Parent)
        .height(Parent)
        .padding(Padding {
            top: TOP_MARGIN as f32,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        })
        .child(content);

    LayerWindow::new()
        .width(Full)
        .height(BAR_WINDOW_HEIGHT + TOP_MARGIN as f32)
        .anchor_vertical(Vertical::Top)
        .anchor_horizontal(Horizontal::Middle)
        .margin(Margin {
            top: 0,
            right: 18,
            bottom: 0,
            left: 18,
        })
        .layer(Layer::Top)
        .space(Zone::Respect)
        .namespace("amane-bar")
        .keyboard(keyboard)
        .on_key(|key| {
            if matches!(key, Key::Escape) {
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
                .translate(0.0, -(BAR_BOTTOM as f32) * (1.0 - progress))
                .on_hover(set_bar_hovered),
        )
}

fn main() {
    // start these early, so the first opening of the center menu has them ready
    drop(Weather::read());
    drop(NowPlaying::read());
    // Reminders go off from this service's own thread, so it has to be running
    // whether or not a menu is ever opened.
    drop(Reminders::read());

    App::new().font("JetBrainsMono Nerd Font").window(bar).run();
}
