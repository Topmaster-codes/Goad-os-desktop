//! goad-wall: live Goad-OS wallpapers. Each design from `wallpapers/svg` is a fragment shader
//! that wgpu runs through Vulkan on a Wayland background layer, so the animation is drawn in real
//! time instead of played from a video. It follows the saved wallpaper choice, and stops drawing
//! on any output a fullscreen window covers.

mod design;
mod egg;
mod feed;
mod globe;
mod gpu;
mod hypr;
mod intro;
mod live;
mod pacing;
mod palette;
mod scenery;
mod sky;
mod state;
mod sun;
mod svg;
mod text;
mod wayland;

use std::fs::{File, TryLockError};
use std::process::ExitCode;

use design::Design;
use feed::{Feed, Readings, Weather, Wind};
use live::World;
use palette::Palette;

const HELP: &str = "\
goad-wall: live Goad-OS wallpapers, drawn in real time with Vulkan shaders

usage: goad-wall [options]

  --fps N          most frames per second on every output (default: each output's own refresh rate)
  --scale F        draw at this fraction of the output's resolution, 0.25 to 1 (default 1)
  --msaa N         smooth the edges of the towers with 2, 4 or 8 samples per pixel (default 1: off)
  --list-msaa      print the --msaa values this gpu can draw with
  --design NAME    show this design on every output instead of the saved choice
  --theme ID       with --design: default-blue, ragebait-red, lambda-orange or purple-nebula
  --stay           keep running while no output has a live wallpaper
  --stats          print the frame rate of each output every two seconds
  --list           print the design names
  --snapshot FILE  write one frame as a PNG and exit (with --design, --theme, --time, --size WxH,
                   and the readings: --stored GB, --wind KMH, --from DEG, --at LAT,LON,
                   --date UNIX_SECONDS, --weather CODE, --cloud PERCENT, --rain MM)

Without --design it follows the files in ~/.local/state/amane: a wallpaper saved as live:NAME
(emblem, current, trench, sonar, swell, rings, towers, wind, earth or pines) is drawn, and the
theme picks the colors. towers follows how much data is stored; wind, earth and pines ask
wttr.in for the weather where you are (~/.config/amane/weather.conf), and pines also follows the
sun, the moon and the season there. --weather takes a wttr.in condition code (113 clear, 302
rain, 338 heavy snow, 389 thunder, 248 fog). --fps, --scale and --msaa override what
is set in ~/.config/amane/settings.toml, which the settings menu (Super+I) writes and which is
read again whenever it changes.
An output stops drawing while a fullscreen window covers it, in Hyprland sessions.
";

struct Args(Vec<String>);

impl Args {
    fn value(&self, flag: &str) -> Option<String> {
        self.0
            .iter()
            .position(|a| a == flag)
            .and_then(|i| self.0.get(i + 1))
            .cloned()
    }

    fn has(&self, flag: &str) -> bool {
        self.0.iter().any(|a| a == flag)
    }

    fn number(&self, flag: &str, default: f32) -> Result<f32, String> {
        match self.value(flag) {
            None => Ok(default),
            Some(text) => text
                .parse::<f32>()
                .ok()
                .filter(|n| n.is_finite() && *n > 0.0)
                .ok_or(format!("{flag} wants a positive number, not {text:?}")),
        }
    }

    fn design(&self) -> Result<Option<Design>, String> {
        match self.value("--design") {
            None => Ok(None),
            Some(name) => Design::from_name(&name)
                .map(Some)
                .ok_or(format!("no design called {name:?}; try --list")),
        }
    }
}

fn main() -> ExitCode {
    let args = Args(std::env::args().skip(1).collect());
    match go(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("goad-wall: {message}");
            ExitCode::FAILURE
        }
    }
}

fn go(args: &Args) -> Result<(), String> {
    if args.has("--help") || args.has("-h") {
        print!("{HELP}");
        return Ok(());
    }
    if args.has("--list") {
        let found = egg::unlocked(&state::state_dir());
        for design in Design::ALL {
            if design == Design::Shattered && !found {
                continue;
            }
            println!("{}", design.name());
        }
        return Ok(());
    }
    if args.has("--list-msaa") {
        let gpu = gpu::Gpu::new(&vulkan(), None)?;
        let levels: Vec<String> = gpu.msaa_levels().iter().map(u32::to_string).collect();
        println!("{}", levels.join(" "));
        return Ok(());
    }
    if let Some(file) = args.value("--snapshot") {
        return snapshot(args, &file);
    }

    let theme = args.value("--theme").unwrap_or_default();
    let options = wayland::Options {
        fps: args
            .value("--fps")
            .map(|_| args.number("--fps", 0.0))
            .transpose()?,
        render_scale: args
            .value("--scale")
            .map(|_| args.number("--scale", 1.0))
            .transpose()?,
        msaa: msaa(args)?,
        stay: args.has("--stay"),
        stats: args.has("--stats"),
        forced: args.design()?.map(|design| (design, theme)),
    };
    // one daemon is enough, and the lock goes when the process does
    let _lock = lock()?;
    wayland::run(options)
}

fn msaa(args: &Args) -> Result<Option<u32>, String> {
    match args.value("--msaa").as_deref() {
        None => Ok(None),
        Some("1") => Ok(Some(1)),
        Some("2") => Ok(Some(2)),
        Some("4") => Ok(Some(4)),
        Some("8") => Ok(Some(8)),
        Some(text) => Err(format!("--msaa wants 1, 2, 4 or 8, not {text:?}")),
    }
}

fn vulkan() -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::from_env().unwrap_or(wgpu::Backends::VULKAN),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    })
}

fn lock() -> Result<File, String> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("goad-wall.lock"))
        .map_err(|e| format!("cannot make the lock file: {e}"))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err("already running".to_string()),
        Err(TryLockError::Error(e)) => Err(format!("cannot lock: {e}")),
    }
}

// the made-up readings a snapshot is drawn with
fn readings(args: &Args) -> Result<Readings, String> {
    let signed = |flag: &str, text: &str| {
        text.trim()
            .parse::<f32>()
            .ok()
            .filter(|n| n.is_finite())
            .ok_or(format!("{flag} wants a number, not {text:?}"))
    };
    let place = match args.value("--at") {
        None => (41.9, -87.6),
        Some(text) => {
            let (latitude, longitude) = text
                .split_once(',')
                .ok_or(format!("--at wants LAT,LON, not {text:?}"))?;
            (signed("--at", latitude)?, signed("--at", longitude)?)
        }
    };
    let from = match args.value("--from") {
        None => 270.0,
        Some(text) => signed("--from", &text)?,
    };
    let stored = args.number("--stored", 400.0)?;
    let whole = |flag: &str, default: u16| match args.value(flag) {
        None => Ok(default),
        Some(text) => text
            .parse::<u16>()
            .map_err(|_| format!("{flag} wants a whole number, not {text:?}")),
    };
    Ok(Readings {
        stored_bytes: Some((f64::from(stored) * 1e9) as u64),
        wind: Some(Wind {
            kmh: args.number("--wind", 15.0)?,
            degrees: from,
        }),
        place: Some(place),
        weather: Some(Weather {
            code: whole("--weather", 113)?,
            cloud: whole("--cloud", 0)?.min(100) as u8,
            precipitation_mm: match args.value("--rain") {
                None => 0.0,
                Some(text) => signed("--rain", &text)?.max(0.0),
            },
        }),
    })
}

fn snapshot(args: &Args, file: &str) -> Result<(), String> {
    let design = args.design()?.unwrap_or(Design::Emblem);
    let theme = args.value("--theme").unwrap_or_default();
    let time = match args.value("--time") {
        None => 0.0,
        Some(text) => text
            .parse::<f32>()
            .ok()
            .filter(|t| t.is_finite() && *t >= 0.0)
            .ok_or(format!("--time wants seconds, not {text:?}"))?,
    };
    let size = match args.value("--size") {
        None => (1920, 1080),
        Some(text) => text
            .split_once('x')
            .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
            .filter(|(w, h): &(u32, u32)| *w > 0 && *h > 0)
            .ok_or(format!("--size wants WxH, not {text:?}"))?,
    };

    let mut world = World::new(Feed::fixed(readings(args)?));
    let date = match args.value("--date") {
        None => std::time::SystemTime::now()
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64()),
        Some(text) => text
            .parse::<f64>()
            .ok()
            .filter(|t| t.is_finite())
            .ok_or(format!("--date wants seconds since 1970, not {text:?}"))?,
    };
    world.settle(time, date);
    // not in the help, like the wallpaper it leads to: one frame of the intro, this many seconds in
    let intro = match args.value("--intro") {
        None => None,
        Some(text) => Some(
            text.parse::<f32>()
                .ok()
                .filter(|t| (0.0..=intro::LENGTH).contains(t))
                .ok_or(format!("--intro wants seconds, not {text:?}"))?,
        ),
    };
    let design = intro.map_or(design, intro::design);
    let mut live = world.params(design, time);
    if let (Some(at), Some(params)) = (intro, &mut live) {
        intro::apply(params, at);
    }

    let mut gpu = gpu::Gpu::new(&vulkan(), None)?;
    gpu.set_msaa(msaa(args)?.unwrap_or(1));
    let palette = Palette::from_theme(&theme);
    let rgba = gpu.snapshot(design, size, time, &palette, live.as_ref(), intro.is_some());

    let out = File::create(file).map_err(|e| format!("cannot write {file}: {e}"))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(out), size.0, size.1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&rgba))
        .map_err(|e| format!("cannot write {file}: {e}"))
}
