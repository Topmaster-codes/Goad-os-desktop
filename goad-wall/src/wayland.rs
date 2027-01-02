//! The daemon: one background layer surface per output that has a live wallpaper, each drawn by
//! wgpu through Vulkan. Frames follow the compositor's frame callbacks and a frame rate limit,
//! and an output stops drawing altogether while a fullscreen window covers it.

use std::collections::HashSet;
use std::ffi::c_void;
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::time::{Duration, Instant, SystemTime};

use inotify::Inotify;
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, FrameCallbackData};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::generic::Generic;
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::calloop::{
    EventLoop, Interest, LoopHandle, Mode, PostAction, RegistrationToken,
};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::reexports::protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1::{self, WpFractionalScaleManagerV1},
    wp_fractional_scale_v1::{self, WpFractionalScaleV1},
};
use smithay_client_toolkit::reexports::protocols::wp::viewporter::client::{
    wp_viewport::{self, WpViewport},
    wp_viewporter::{self, WpViewporter},
};
use smithay_client_toolkit::reexports::protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{
    Shape, WpCursorShapeDeviceV1,
};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::pointer::cursor_shape::CursorShapeManager;
use smithay_client_toolkit::seat::pointer::{BTN_LEFT, PointerEvent, PointerEventKind, PointerHandler};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
    LayerSurfaceConfigure,
};
use smithay_client_toolkit::{delegate_dispatch2, delegate_registry, registry_handlers};
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::wl_output::{Transform, WlOutput};
use wayland_client::protocol::wl_pointer::WlPointer;
use wayland_client::protocol::wl_region::{self, WlRegion};
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};

use crate::design::Design;
use crate::egg::{self, Combo};
use crate::feed::Feed;
use crate::gpu::{Canvas, Gpu};
use crate::hypr::{self, Events, Hypr};
use crate::intro::{self, Cue, Intro};
use crate::live::World;
use crate::pacing::{self, Limiter};
use crate::palette::Palette;
use crate::state::{self, Selection};

// the compositor counts a fractional scale in 120ths
const DENOMINATOR: f32 = 120.0;
// how long outputs have to take up a request for the intro
const CUE_LASTS: Duration = Duration::from_secs(5);
// how long a new theme takes to fade in
const FADE: Duration = Duration::from_millis(800);
// a look at Hyprland even when it said nothing, in case an event was missed
const SAFETY_POLL: Duration = Duration::from_secs(5);

pub struct Options {
    /// A fixed frame rate limit for every output. Without it each output follows its own refresh
    /// rate.
    pub fps: Option<f32>,
    /// Below 1 the wallpaper is drawn smaller and stretched by the compositor, which is cheaper.
    pub render_scale: Option<f32>,
    /// Samples per pixel for the towers.
    pub msaa: Option<u32>,
    /// Keep running when no output has a live wallpaper.
    pub stay: bool,
    /// Print how many frames each output drew, every few seconds.
    pub stats: bool,
    /// Show this design on every output and ignore the saved choice.
    pub forced: Option<(Design, String)>,
}

/// The scale objects of a surface, both of which go before it.
struct Scaling {
    fractional: Option<WpFractionalScaleV1>,
    viewport: Option<WpViewport>,
}

impl Drop for Scaling {
    fn drop(&mut self) {
        if let Some(fractional) = &self.fractional {
            fractional.destroy();
        }
        if let Some(viewport) = &self.viewport {
            viewport.destroy();
        }
    }
}

/// One output's wallpaper. The fields drop in order: the gpu's surface before the wayland one.
struct Out {
    gpu_surface: wgpu::Surface<'static>,
    canvas: Option<Canvas>,
    swapchain: (u32, u32),
    scaling: Scaling,
    layer: LayerSurface,
    id: u64,
    name: String,
    output: WlOutput,
    design: Design,
    // the size the compositor gave the layer, in logical pixels
    size: (u32, u32),
    scale: f32,
    int_scale: i32,
    configured: bool,
    paused: bool,
    // a frame callback is out and has not come back yet
    waiting: bool,
    limiter: Limiter,
    timer: Option<RegistrationToken>,
    // frames drawn since the last line of --stats
    frames: u32,
    // where the surface takes clicks; nowhere, nearly always
    input: Vec<[i32; 4]>,
    // the way into the hidden wallpaper, while it plays, and the last note it answered
    intro: Option<Intro>,
    cue: u64,
}

/// A seat's pointer, and the means to give it the desktop's own cursor.
struct Pointer {
    seat: WlSeat,
    pointer: WlPointer,
    shape: Option<WpCursorShapeDeviceV1>,
}

impl Drop for Pointer {
    fn drop(&mut self) {
        if let Some(shape) = &self.shape {
            shape.destroy();
        }
        if self.pointer.version() >= 3 {
            self.pointer.release();
        }
    }
}

impl Out {
    fn pixels(&self, render_scale: f32) -> (u32, u32) {
        let k = if self.scaling.viewport.is_some() {
            self.scale * render_scale
        } else {
            self.int_scale as f32
        };
        (
            ((self.size.0 as f32 * k).round() as u32).max(1),
            ((self.size.1 as f32 * k).round() as u32).max(1),
        )
    }
}

struct App {
    // the outputs go first: they hold surfaces that need the gpu and the connection to be there
    outs: Vec<Out>,
    gpu: Option<Gpu>,
    // the readings behind the designs that follow them
    world: World,
    instance: wgpu::Instance,
    connection: Connection,
    qh: QueueHandle<App>,
    handle: LoopHandle<'static, App>,

    registry: RegistryState,
    output_state: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    fractional_manager: Option<WpFractionalScaleManagerV1>,
    viewporter: Option<WpViewporter>,
    seat_state: SeatState,
    cursor_shapes: Option<CursorShapeManager>,
    pointers: Vec<Pointer>,
    // clicks so far, and the output they were on
    combo: (u64, Combo),
    // the last time the intro was asked for, and its number
    cue: Option<(Cue, Instant)>,
    cues: u64,

    options: Options,
    // from settings.toml; the options given on the command line win over it
    settings: goad_config::Wallpaper,
    start: Instant,
    next_id: u64,
    running: bool,
    failure: Option<String>,

    state_dir: PathBuf,
    selection: Selection,
    inotify: Option<Inotify>,
    refresh_timer: Option<RegistrationToken>,

    palette: Palette,
    from: Palette,
    fade: Option<Instant>,

    hypr: Option<Hypr>,
    events: Option<Events>,
    covered: HashSet<String>,
    cover_timer: Option<RegistrationToken>,
}

pub fn run(options: Options) -> Result<(), String> {
    let connection = Connection::connect_to_env()
        .map_err(|e| format!("no wayland compositor to draw on: {e}"))?;
    let (globals, event_queue) = registry_queue_init::<App>(&connection)
        .map_err(|e| format!("could not read the wayland globals: {e}"))?;
    let qh = event_queue.handle();

    let compositor =
        CompositorState::bind(&globals, &qh).map_err(|e| format!("no wl_compositor: {e}"))?;
    let layer_shell =
        LayerShell::bind(&globals, &qh).map_err(|e| format!("no wlr-layer-shell: {e}"))?;
    let fractional_manager = globals.bind(&qh, 1..=1, ()).ok();
    let viewporter = globals.bind(&qh, 1..=1, ()).ok();

    // Vulkan, unless WGPU_BACKEND says otherwise
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::from_env().unwrap_or(wgpu::Backends::VULKAN),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });

    // the loop is declared before the app, so the app goes first
    let mut event_loop: EventLoop<'static, App> =
        EventLoop::try_new().map_err(|e| format!("could not make the event loop: {e}"))?;
    let handle = event_loop.handle();

    let state_dir = state::state_dir();
    let selection = match &options.forced {
        Some((design, theme)) => Selection::forced(*design, theme),
        None => Selection::read(&state_dir),
    };
    let palette = Palette::from_theme(&selection.theme);
    let hypr = Hypr::from_env();
    if hypr.is_none() {
        eprintln!(
            "goad-wall: not in a Hyprland session, so nothing can pause the wallpaper for a fullscreen window"
        );
    }

    let mut app = App {
        outs: Vec::new(),
        gpu: None,
        world: World::new(Feed::default()),
        instance,
        connection: connection.clone(),
        qh: qh.clone(),
        handle: handle.clone(),
        registry: RegistryState::new(&globals),
        output_state: OutputState::new(&globals, &qh),
        compositor,
        layer_shell,
        fractional_manager,
        viewporter,
        seat_state: SeatState::new(&globals, &qh),
        cursor_shapes: CursorShapeManager::bind(&globals, &qh).ok(),
        pointers: Vec::new(),
        combo: (0, Combo::default()),
        cue: None,
        cues: 0,
        options,
        settings: goad_config::load().wallpaper,
        start: Instant::now(),
        next_id: 1,
        running: true,
        failure: None,
        state_dir: state_dir.clone(),
        selection,
        inotify: None,
        refresh_timer: None,
        palette,
        from: palette,
        fade: None,
        hypr,
        events: None,
        covered: HashSet::new(),
        cover_timer: None,
    };

    if !app.selection.wants_any() && !app.options.stay {
        return Err("no live wallpaper is selected".to_string());
    }

    WaylandSource::new(connection, event_queue)
        .insert(handle.clone())
        .map_err(|e| format!("could not watch the wayland socket: {e}"))?;
    app.watch_state();
    app.take_cue();
    app.connect_events();
    app.refresh_cover();
    app.start_safety_poll();
    if app.options.stats {
        app.start_stats();
    }

    while app.running {
        event_loop
            .dispatch(None, &mut app)
            .map_err(|e| format!("the event loop failed: {e}"))?;
    }
    match app.failure.take() {
        Some(failure) => Err(failure),
        None => Ok(()),
    }
}

impl App {
    // ---- what the user chose -------------------------------------------------------------

    fn watch_state(&mut self) {
        if self.options.forced.is_some() {
            return;
        }
        let config_dir = goad_config::dir();
        if let Some(dir) = &config_dir {
            // so a settings file made later is noticed too
            let _ = std::fs::create_dir_all(dir);
        }
        let Some(inotify) = state::watch(&self.state_dir, config_dir.as_deref()) else {
            eprintln!(
                "goad-wall: cannot watch {}, so changes are only noticed every few seconds",
                self.state_dir.display()
            );
            return;
        };
        let Ok(fd) = inotify.as_fd().try_clone_to_owned() else {
            return;
        };
        self.inotify = Some(inotify);
        let source = Generic::new(fd, Interest::READ, Mode::Level);
        let _ = self.handle.insert_source(source, |_, _, app: &mut App| {
            app.drain_inotify();
            app.schedule_refresh();
            Ok(PostAction::Continue)
        });
    }

    fn drain_inotify(&mut self) {
        let Some(inotify) = &mut self.inotify else {
            return;
        };
        let mut buffer = [0u8; 4096];
        // the descriptor does not block, so this ends when everything has been read
        while inotify.read_events(&mut buffer).is_ok() {}
    }

    // the scripts write a theme and a wallpaper one after the other, so wait for both
    fn schedule_refresh(&mut self) {
        if self.refresh_timer.is_some() {
            return;
        }
        let timer = Timer::from_duration(Duration::from_millis(120));
        self.refresh_timer = self
            .handle
            .insert_source(timer, |_, _, app: &mut App| {
                app.refresh_timer = None;
                app.refresh_selection();
                TimeoutAction::Drop
            })
            .ok();
    }

    fn refresh_selection(&mut self) {
        if self.options.forced.is_some() {
            return;
        }
        if let Some(inotify) = &self.inotify {
            // the per-monitor directory may have appeared since
            state::add_watches(inotify, &self.state_dir, goad_config::dir().as_deref());
        }
        self.refresh_settings();
        self.world.check_location();
        self.take_cue();
        let selection = Selection::read(&self.state_dir);
        if selection == self.selection {
            return;
        }
        if selection.theme != self.selection.theme {
            let now = Instant::now();
            self.from = self.palette_at(now);
            self.palette = Palette::from_theme(&selection.theme);
            self.fade = Some(now);
        }
        self.selection = selection;
        if !self.selection.wants_any() && !self.options.stay {
            self.running = false;
            return;
        }
        self.sync_outputs();
    }

    fn refresh_settings(&mut self) {
        let settings = goad_config::load().wallpaper;
        if settings == self.settings {
            return;
        }
        let msaa_changed = settings.msaa != self.settings.msaa;
        self.settings = settings;
        if msaa_changed {
            let asked = self.msaa();
            if let Some(gpu) = &mut self.gpu {
                gpu.set_msaa(asked);
            }
            for out in &mut self.outs {
                out.canvas = None;
            }
        }
        // frame caps, and through a redraw the render scale
        self.sync_outputs();
        let ids: Vec<u64> = self.outs.iter().map(|o| o.id).collect();
        for id in ids {
            self.redraw_now(id);
        }
    }

    fn msaa(&self) -> u32 {
        self.options.msaa.unwrap_or(self.settings.msaa)
    }

    fn render_scale(&self) -> f32 {
        self.options
            .render_scale
            .unwrap_or(self.settings.scale)
            .clamp(0.25, 1.0)
    }

    fn palette_at(&mut self, now: Instant) -> Palette {
        let Some(started) = self.fade else {
            return self.palette;
        };
        let t = (now.saturating_duration_since(started).as_secs_f32() / FADE.as_secs_f32())
            .clamp(0.0, 1.0);
        if t >= 1.0 {
            self.fade = None;
            return self.palette;
        }
        let eased = t * t * (3.0 - 2.0 * t);
        self.from.mix(self.palette, eased)
    }

    // ---- fullscreen windows --------------------------------------------------------------

    fn connect_events(&mut self) -> bool {
        let Some(hypr) = &self.hypr else { return false };
        let Ok(events) = hypr.events() else {
            return false;
        };
        let Ok(stream) = events.stream().try_clone() else {
            return false;
        };
        let source = Generic::new(stream, Interest::READ, Mode::Level);
        let inserted = self.handle.insert_source(source, |_, _, app: &mut App| {
            let Some(events) = &mut app.events else {
                return Ok(PostAction::Remove);
            };
            let pumped = events.pump();
            if pumped.events.iter().any(|e| hypr::is_relevant(e)) {
                app.schedule_cover_check();
            }
            if pumped.closed {
                app.events = None;
                app.reconnect_events();
                return Ok(PostAction::Remove);
            }
            Ok(PostAction::Continue)
        });
        if inserted.is_err() {
            return false;
        }
        self.events = Some(events);
        true
    }

    // Hyprland went away or restarted: try again until it answers
    fn reconnect_events(&mut self) {
        let timer = Timer::from_duration(Duration::from_secs(2));
        let _ = self.handle.insert_source(timer, |_, _, app: &mut App| {
            if app.connect_events() {
                app.refresh_cover();
                TimeoutAction::Drop
            } else {
                TimeoutAction::ToDuration(Duration::from_secs(2))
            }
        });
    }

    fn start_stats(&mut self) {
        const EVERY: Duration = Duration::from_secs(2);
        let timer = Timer::from_duration(EVERY);
        let _ = self.handle.insert_source(timer, |_, _, app: &mut App| {
            for out in &mut app.outs {
                let state = if out.paused { "paused" } else { "drawing" };
                eprintln!(
                    "goad-wall: {} {state}: {:.1} fps ({:?}, {}x{})",
                    out.name,
                    out.frames as f32 / EVERY.as_secs_f32(),
                    out.design,
                    out.swapchain.0,
                    out.swapchain.1
                );
                out.frames = 0;
            }
            TimeoutAction::ToDuration(EVERY)
        });
    }

    fn start_safety_poll(&mut self) {
        let timer = Timer::from_duration(SAFETY_POLL);
        let _ = self.handle.insert_source(timer, |_, _, app: &mut App| {
            app.refresh_cover();
            app.refresh_selection();
            TimeoutAction::ToDuration(SAFETY_POLL)
        });
    }

    // events come in bursts (a fullscreen game opens a window, moves it, switches workspace)
    fn schedule_cover_check(&mut self) {
        if self.cover_timer.is_some() {
            return;
        }
        let timer = Timer::from_duration(Duration::from_millis(40));
        self.cover_timer = self
            .handle
            .insert_source(timer, |_, _, app: &mut App| {
                app.cover_timer = None;
                app.refresh_cover();
                TimeoutAction::Drop
            })
            .ok();
    }

    fn refresh_cover(&mut self) {
        let Some(hypr) = &self.hypr else { return };
        // when Hyprland cannot be asked, drawing is the safe answer: a wallpaper stuck paused is worse
        let covered = hypr.covered().unwrap_or_default();
        if covered == self.covered {
            return;
        }
        self.covered = covered;
        self.apply_pauses();
    }

    fn apply_pauses(&mut self) {
        let mut resume = Vec::new();
        for i in 0..self.outs.len() {
            let should = self.covered.contains(&self.outs[i].name);
            if should == self.outs[i].paused {
                continue;
            }
            self.outs[i].paused = should;
            if should {
                self.cancel_timer(i);
            } else {
                resume.push(self.outs[i].id);
            }
        }
        for id in resume {
            self.redraw_now(id);
        }
    }

    // ---- outputs -------------------------------------------------------------------------

    fn sync_outputs(&mut self) {
        let mut wanted: Vec<(WlOutput, String, Design, f32)> = Vec::new();
        for output in self.output_state.outputs() {
            let Some(info) = self.output_state.info(&output) else {
                continue;
            };
            let name = info.name.unwrap_or_default();
            // each monitor at its own refresh rate, unless a rate was asked for
            let refresh = info
                .modes
                .iter()
                .find(|m| m.current)
                .map_or(0, |m| m.refresh_rate);
            // a cap from the settings menu never draws faster than the monitor shows
            let own = pacing::refresh_cap(refresh);
            let cap = self
                .options
                .fps
                .unwrap_or_else(|| self.settings.fps.map_or(own, |fps| (fps as f32).min(own)));
            if let Some(design) = self.selection.design_for(&name) {
                wanted.push((output, name, design, cap));
            }
        }

        let mut designs: Vec<Design> = wanted.iter().map(|w| w.2).collect();
        // the intro starts from the earth, which wants to know where home is
        if wanted
            .iter()
            .any(|w| w.2 == Design::Shattered && self.cued(&w.1))
        {
            designs.push(Design::Earth);
        }
        self.world.want(&designs);

        // the ones that are no longer wanted
        let mut i = 0;
        while i < self.outs.len() {
            if wanted.iter().any(|(o, ..)| *o == self.outs[i].output) {
                i += 1;
            } else {
                self.cancel_timer(i);
                self.outs.remove(i);
            }
        }

        for (output, name, design, cap) in wanted {
            match self.outs.iter().position(|o| o.output == output) {
                Some(i) => {
                    self.outs[i].name = name;
                    // a monitor can change its mode, or be swapped, while the daemon runs
                    self.outs[i].limiter.set_fps(cap);
                    if self.outs[i].design != design {
                        self.outs[i].design = design;
                        self.outs[i].canvas = None;
                        self.outs[i].intro = None;
                        self.start_cued(i);
                        let id = self.outs[i].id;
                        self.redraw_now(id);
                    }
                }
                None => self.open(output, name, design, cap),
            }
        }
        self.trim_gpu();
        for i in 0..self.outs.len() {
            self.update_input(i);
        }
    }

    // ---- the intro -----------------------------------------------------------------------

    // has the intro been asked for, just now
    fn take_cue(&mut self) {
        if self.options.forced.is_some() {
            return;
        }
        if let Some(cue) = Cue::take(&self.state_dir) {
            self.ask_intro(cue);
        }
    }

    fn ask_intro(&mut self, cue: Cue) {
        self.cue = Some((cue, Instant::now()));
        self.cues += 1;
        // outputs already showing it begin again; the others when they switch to it
        for i in 0..self.outs.len() {
            if self.start_cued(i) {
                let id = self.outs[i].id;
                self.redraw_now(id);
            }
        }
    }

    // outputs can take a moment to switch over or to appear
    fn cued(&self, output: &str) -> bool {
        self.cue
            .as_ref()
            .is_some_and(|(cue, at)| at.elapsed() < CUE_LASTS && cue.covers(output))
    }

    /// Begins the intro on an output that shows the hidden wallpaper and was asked to.
    fn start_cued(&mut self, i: usize) -> bool {
        let out = &self.outs[i];
        if out.design != Design::Shattered || out.cue == self.cues || !self.cued(&out.name) {
            return false;
        }
        self.outs[i].intro = Some(Intro::default());
        self.outs[i].cue = self.cues;
        true
    }

    // ---- clicks --------------------------------------------------------------------------

    /// A wallpaper lets every click through, but for the few letters of egg.rs while they count.
    fn update_input(&mut self, i: usize) {
        let out = &self.outs[i];
        if !out.configured {
            return;
        }
        let listens = self.options.forced.is_none()
            && egg::listens(
                out.design,
                &self.selection.theme,
                egg::unlocked(&self.state_dir),
            );
        let wanted: Vec<[i32; 4]> = if listens {
            egg::letters(out.size.0 as f32, out.size.1 as f32)
                .iter()
                .map(egg::Rect::whole)
                .collect()
        } else {
            Vec::new()
        };
        if wanted == out.input {
            return;
        }
        let region = self.compositor.wl_compositor().create_region(&self.qh, ());
        for &[x, y, width, height] in &wanted {
            region.add(x, y, width, height);
        }
        let surface = out.layer.wl_surface();
        surface.set_input_region(Some(&region));
        region.destroy();
        surface.commit();
        self.outs[i].input = wanted;
    }

    fn click(&mut self, surface: &WlSurface, x: f64, y: f64) {
        let Some(out) = self.outs.iter().find(|o| o.layer.wl_surface() == surface) else {
            return;
        };
        if out.input.is_empty() {
            return;
        }
        let (width, height) = (out.size.0 as f32, out.size.1 as f32);
        let Some(letter) = egg::letter_at(width, height, x as f32, y as f32) else {
            return;
        };
        if self.combo.0 != out.id {
            self.combo = (out.id, Combo::default());
        }
        if self.combo.1.press(letter) {
            let name = out.name.clone();
            self.reveal(&name);
        }
    }

    // remember it, and show it where the earth was
    fn reveal(&mut self, output: &str) {
        let own = self.selection.has_own(output);
        let chosen = if own {
            self.state_dir.join("wallpapers-by-monitor").join(output)
        } else {
            self.state_dir.join("wallpaper")
        };
        let choice = format!("live:{}\n", Design::Shattered.name());
        let saved = egg::unlock(&self.state_dir)
            .and_then(|()| goad_config::write_atomically(&chosen, &choice));
        if let Err(e) = saved {
            eprintln!("goad-wall: could not save the unlocked wallpaper: {e}");
            return;
        }
        self.ask_intro(Cue::new(own.then_some(output)));
        self.schedule_refresh();
    }

    fn open(&mut self, output: WlOutput, name: String, design: Design, cap: f32) {
        let surface = self.compositor.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(
            &self.qh,
            surface,
            Layer::Background,
            Some("goad-wall"),
            Some(&output),
        );
        let surface = layer.wl_surface().clone();
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, 0);
        // under the bar and everything else, not pushed aside by them
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);

        // a wallpaper takes no clicks, so whatever is under it gets them (see `update_input`)
        let region = self.compositor.wl_compositor().create_region(&self.qh, ());
        surface.set_input_region(Some(&region));
        region.destroy();

        let fractional = self
            .fractional_manager
            .as_ref()
            .map(|manager| manager.get_fractional_scale(&surface, &self.qh, surface.clone()));
        let viewport = self
            .viewporter
            .as_ref()
            .map(|viewporter| viewporter.get_viewport(&surface, &self.qh, ()));
        let scaling = Scaling {
            fractional,
            viewport,
        };

        let display = self.connection.backend().display_ptr() as *mut c_void;
        let window = surface.id().as_ptr() as *mut c_void;
        let gpu_surface = match self.gpu_surface(display, window) {
            Ok(surface) => surface,
            Err(e) => return self.fail(e),
        };
        if self.gpu.is_none() {
            match Gpu::new(&self.instance, Some(&gpu_surface)) {
                Ok(mut gpu) => {
                    gpu.set_msaa(self.msaa());
                    self.gpu = Some(gpu);
                }
                Err(e) => return self.fail(e),
            }
        }
        // the first commit asks the compositor for the layer's size
        layer.commit();

        let id = self.next_id;
        self.next_id += 1;
        let paused = self.covered.contains(&name);
        self.outs.push(Out {
            gpu_surface,
            canvas: None,
            swapchain: (0, 0),
            scaling,
            layer,
            id,
            name,
            output,
            design,
            size: (0, 0),
            scale: 1.0,
            int_scale: 1,
            configured: false,
            paused,
            waiting: false,
            limiter: Limiter::new(cap),
            timer: None,
            frames: 0,
            input: Vec::new(),
            intro: None,
            cue: 0,
        });
        self.start_cued(self.outs.len() - 1);
    }

    fn gpu_surface(
        &self,
        display: *mut c_void,
        window: *mut c_void,
    ) -> Result<wgpu::Surface<'static>, String> {
        let display = NonNull::new(display).ok_or("no wayland display to draw on")?;
        let window = NonNull::new(window).ok_or("no wayland surface to draw on")?;
        let target = wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(wgpu::rwh::RawDisplayHandle::Wayland(
                wgpu::rwh::WaylandDisplayHandle::new(display),
            )),
            raw_window_handle: wgpu::rwh::RawWindowHandle::Wayland(
                wgpu::rwh::WaylandWindowHandle::new(window),
            ),
        };
        // the connection and the layer's surface outlive the gpu surface: Out drops it first
        unsafe { self.instance.create_surface_unsafe(target) }
            .map_err(|e| format!("could not draw to the output: {e}"))
    }

    fn fail(&mut self, message: String) {
        self.failure = Some(message);
        self.running = false;
    }

    fn out_by_surface(&mut self, surface: &WlSurface) -> Option<&mut Out> {
        self.outs
            .iter_mut()
            .find(|o| o.layer.wl_surface() == surface)
    }

    fn trim_gpu(&mut self) {
        let keep: Vec<_> = self
            .outs
            .iter()
            .filter_map(|o| o.canvas.as_ref().map(|c| (c.design, c.size)))
            .collect();
        if let Some(gpu) = &mut self.gpu {
            gpu.forget_except(&keep);
        }
    }

    // ---- frames --------------------------------------------------------------------------

    fn cancel_timer(&mut self, i: usize) {
        if let Some(token) = self.outs[i].timer.take() {
            self.handle.remove(token);
        }
    }

    fn arm_timer(&mut self, i: usize, wait: Duration) {
        if self.outs[i].timer.is_some() {
            return;
        }
        let id = self.outs[i].id;
        let timer = Timer::from_duration(wait);
        self.outs[i].timer = self
            .handle
            .insert_source(timer, move |_, _, app: &mut App| {
                if let Some(out) = app.outs.iter_mut().find(|o| o.id == id) {
                    out.timer = None;
                }
                app.draw(id);
                TimeoutAction::Drop
            })
            .ok();
    }

    /// A change that should show at once, not at the next frame the limiter allows.
    fn redraw_now(&mut self, id: u64) {
        if let Some(i) = self.outs.iter().position(|o| o.id == id) {
            self.cancel_timer(i);
            self.outs[i].limiter.reset();
            self.draw(id);
        }
    }

    fn draw(&mut self, id: u64) {
        let Some(i) = self.outs.iter().position(|o| o.id == id) else {
            return;
        };
        {
            let out = &self.outs[i];
            // nothing is drawn, and no frame is asked for, until the output is shown again
            if !out.configured || out.paused || out.size.0 == 0 || out.size.1 == 0 {
                return;
            }
        }
        let now = Instant::now();
        let wait = self.outs[i].limiter.wait(now);
        if !wait.is_zero() {
            self.arm_timer(i, wait);
            return;
        }

        let palette = self.palette_at(now);
        if self.outs[i].intro.is_some() {
            self.world.arrive();
        }
        let at = self.outs[i]
            .intro
            .as_mut()
            .map(|intro| intro.advance(now))
            .filter(|at| *at < intro::LENGTH);
        if at.is_none() {
            self.outs[i].intro = None;
        }
        let time = pacing::loop_time(now.saturating_duration_since(self.start));
        let unix = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64());
        self.world.advance(now, unix);
        let render_scale = self.render_scale();
        let Some(gpu) = self.gpu.as_mut() else { return };
        let out = &mut self.outs[i];
        out.limiter.started(now);
        out.frames += 1;

        let px = out.pixels(render_scale);
        let mut rebuilt = false;
        if out.swapchain != px {
            out.gpu_surface
                .configure(&gpu.device, &gpu.surface_config(&out.gpu_surface, px));
            out.swapchain = px;
            out.canvas = None;
        }
        // on the way into the hidden wallpaper the earth is shown first
        let shown = at.map_or(out.design, intro::design);
        if !matches!(&out.canvas, Some(c)
            if c.design == shown && c.size == px && c.is_staged() == at.is_some())
        {
            let mut canvas = gpu.canvas(shown, px);
            if at.is_some() {
                gpu.stage(&mut canvas);
            }
            out.canvas = Some(canvas);
            rebuilt = true;
        }

        let surface = out.layer.wl_surface().clone();
        match &out.scaling.viewport {
            Some(viewport) => viewport.set_destination(out.size.0 as i32, out.size.1 as i32),
            None => surface.set_buffer_scale(out.int_scale),
        }
        // asked for before presenting, so the commit that presents carries it
        if !out.waiting {
            out.waiting = true;
            surface.frame(&self.qh, FrameCallbackData(surface.clone()));
        }

        let frame = {
            use wgpu::CurrentSurfaceTexture as Next;
            match out.gpu_surface.get_current_texture() {
                Next::Success(frame) | Next::Suboptimal(frame) => Some(frame),
                Next::Outdated | Next::Lost => {
                    out.gpu_surface
                        .configure(&gpu.device, &gpu.surface_config(&out.gpu_surface, px));
                    match out.gpu_surface.get_current_texture() {
                        Next::Success(frame) | Next::Suboptimal(frame) => Some(frame),
                        _ => None,
                    }
                }
                // hidden or busy: the next callback tries again
                _ => None,
            }
        };
        match frame {
            Some(frame) => {
                let view = frame.texture.create_view(&Default::default());
                if let Some(canvas) = &out.canvas {
                    let mut live = self.world.params(shown, time);
                    if let (Some(at), Some(params)) = (at, &mut live) {
                        intro::apply(params, at);
                    }
                    gpu.draw(canvas, &view, time, &palette, live.as_ref());
                }
                // presenting attaches the frame to the wayland surface and commits it
                gpu.queue.present(frame);
            }
            // nothing was committed, so the frame request goes out on its own
            None => surface.commit(),
        }
        if rebuilt {
            self.trim_gpu();
        }
    }
}

// ---- wayland handlers ----------------------------------------------------------------------

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &WlSurface,
        factor: i32,
    ) {
        let Some(out) = self.out_by_surface(surface) else {
            return;
        };
        out.int_scale = factor.max(1);
        // a fractional scale, when there is one, already says the exact scale
        if out.scaling.fractional.is_some() {
            return;
        }
        out.scale = factor.max(1) as f32;
        let id = out.id;
        self.redraw_now(id);
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, _: u32) {
        let Some(out) = self.out_by_surface(surface) else {
            return;
        };
        out.waiting = false;
        let id = out.id;
        self.draw(id);
    }

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &WlOutput,
    ) {
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.sync_outputs();
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.sync_outputs();
    }

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.sync_outputs();
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if let Some(i) = self
            .outs
            .iter()
            .position(|o| o.layer.wl_surface() == layer.wl_surface())
        {
            self.cancel_timer(i);
            self.outs.remove(i);
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let Some(out) = self.out_by_surface(layer.wl_surface()) else {
            return;
        };
        let size = configure.new_size;
        let changed = out.size != size || !out.configured;
        out.size = size;
        out.configured = true;
        let id = out.id;
        if changed {
            if let Some(i) = self.outs.iter().position(|o| o.id == id) {
                self.update_input(i);
            }
            self.redraw_now(id);
        }
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }

    registry_handlers![OutputState, SeatState];
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        if capability != Capability::Pointer || self.pointers.iter().any(|p| p.seat == seat) {
            return;
        }
        let Ok(pointer) = self.seat_state.get_pointer(qh, &seat) else {
            return;
        };
        let shape = self
            .cursor_shapes
            .as_ref()
            .map(|shapes| shapes.get_shape_device(&pointer, qh));
        self.pointers.push(Pointer {
            seat,
            pointer,
            shape,
        });
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer {
            self.pointers.retain(|p| p.seat != seat);
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: WlSeat) {
        self.pointers.retain(|p| p.seat != seat);
    }
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        pointer: &WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            match event.kind {
                // the same arrow as on the bare desktop, so the letters do not give themselves away
                PointerEventKind::Enter { serial } => {
                    let shape = self
                        .pointers
                        .iter()
                        .find(|p| p.pointer == *pointer)
                        .and_then(|p| p.shape.as_ref());
                    if let Some(shape) = shape {
                        shape.set_shape(serial, Shape::Default);
                    }
                }
                PointerEventKind::Press {
                    button: BTN_LEFT, ..
                } => self.click(&event.surface, event.position.0, event.position.1),
                _ => {}
            }
        }
    }
}

impl Dispatch<WpFractionalScaleV1, WlSurface> for App {
    fn event(
        app: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        surface: &WlSurface,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let wp_fractional_scale_v1::Event::PreferredScale { scale } = event else {
            return;
        };
        let Some(out) = app.out_by_surface(surface) else {
            return;
        };
        let scale = scale as f32 / DENOMINATOR;
        if (out.scale - scale).abs() < f32::EPSILON {
            return;
        }
        out.scale = scale;
        let id = out.id;
        app.redraw_now(id);
    }
}

// these send no events, but wayland-client still needs somewhere to put them
impl Dispatch<WpFractionalScaleManagerV1, ()> for App {
    fn event(
        _: &mut Self,
        _: &WpFractionalScaleManagerV1,
        _: wp_fractional_scale_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpViewporter, ()> for App {
    fn event(
        _: &mut Self,
        _: &WpViewporter,
        _: wp_viewporter::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpViewport, ()> for App {
    fn event(
        _: &mut Self,
        _: &WpViewport,
        _: wp_viewport::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlRegion, ()> for App {
    fn event(
        _: &mut Self,
        _: &WlRegion,
        _: wl_region::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_registry!(App);
delegate_dispatch2!(App);
