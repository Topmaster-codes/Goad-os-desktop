# CLAUDE.md — Goad-OS desktop (Amane / Hyprland / Rofi)

Pre-analysis of this repo so you don't have to re-explore it. Trust it, but check
anything you are about to depend on: it was written from a read of the code, and
code changes.

## What this is

Config and installer for a CachyOS/Arch desktop: a Rust status bar (`amane-shell`,
built on the vendored `amane` UI library), Rofi menus, Hyprland integration and app
themes. It is **not** a bootable distro yet, and the local AI assistant in the README
is a future goal with no code. GPL-3.0-or-later; `vendor/amane` is MIT.

## Read this, not that

- Real docs: `Install instructions.md`. `README.md` is mostly marketing, and its
  packaging text is wrong (it says `.7z` and `./config/amane`; `bundle.sh` makes a
  `.tar.gz`).
- Don't read or broadly grep `vendor/amane` (184 files, ~20k lines of upstream
  library), `Cargo.lock` or `LICENSE`. The whole shell is in
  `src/`; if you must
  look in the library, grep for one symbol.
- `src/main.rs` is long: grep for the symbol you need instead of reading it.

## Layout

- `goad-apps/` (a workspace member): the native apps `goad-calc` and
  `goad-notepad`, one folder each under `src/bin/`, with the shared look and
  window setup in `src/lib.rs`, `theme.rs` and `widgets.rs`. They use eframe/egui
  on Wayland and wgpu, not Amane, which has no multi-line text editing, key
  modifiers or shortcuts and fixes every window's app id to `amane`. The
  calculator's parser (`expr.rs`) and the notepad's file handling (`document.rs`)
  and search (`search.rs`) are tested without a window. `assets/` has one SVG
  icon and `.desktop` entry per app, all named after its app id; a new app also
  goes in `APPS` in `install.sh`, in CI, and, if it should float, in
  `deep-current.lua`. Test the windows under headless Sway with lavapipe.
- `src/settings/` (the settings menu, Super+I or `amane-shell settings`: the clock
  pill morphs into it, in the bar's window, like the weather page. `mod.rs` is the
  frame, one file per page, `controls.rs` the widgets, `jobs.rs` runs commands off
  the view thread, `hypr.rs` generates and safely applies `goad-settings.lua`,
  `prefs.rs` is the bar's live copy of the settings) and `goad-config/` (workspace
  crate without dependencies, shared by the shell and goad-wall: reads and writes
  `~/.config/amane/settings.toml`, which stores only what the user changed).
- `src/morph.rs` (springs shared by the bar's menus), `src/bounce.rs` (pop-in,
  shake and bouncy-button helpers; buttons in the bar and its menus go through
  `pressable`; a half-faded rectangle costs a GPU layer, so don't fade crowds of
  them), `src/notifications.rs`
  (the NTF chip that morphs into the history list and reminder form; `status_panel`
  leaves a gap for it), `src/center_menu.rs` (the clock pill that morphs into the
  center menu), `src/calendar.rs` (month view and a day's reminders),
  `src/reminders.rs`, `src/dates.rs`, `src/weather.rs` (wttr.in via curl and jq),
  `src/visualizer.rs` (cava), `src/weather_app.rs` (the weather page: the center
  menu grows into it in place, in the bar's window, which `BAR_WINDOW_HEIGHT` must
  leave room for; a separate hidden layer window was tried and its button stopped
  working after a theme switch),
  `src/weather_scene.rs` (weather to effect amounts, and the lightning schedule that
  the shaders, the text flicker and the menu's shake all follow, plain std: `strike()`
  is stateless, and `Strike::lights(part)` gives each piece of text its own flicker
  and return time; `weather_app` hands out parts in order through `Dim::text`, and
  `weather_app::shake()` is the last frame's offset, which `center_menu.rs` applies
  to the pill) and `src/shaders/`
  (Vulkan GLSL drawing flat themed effects behind and over its boxes, with no
  background of their own so the menu's panel shows; `weather_common.glsl` lists
  the `values` layout and repeats the box corner radii of `weather_app.rs`; a test
  compiles them with naga). Every color there is derived from the palette's
  `accent` and `bright`, passed to the shaders in `values`.
  `weather_particles.glsl` is a compute shader moving the rain, snow and motes,
  and `src/weather_pointer.rs` (plain std) is the mouse as it reads it. Particles
  are our addition to Amane, kept apart from upstream in `amane-additions/`
  (`particles.rs`, `particles.wgsl` which draws dots, streaks and stars and is
  checked by the same test, `hooks.patch`, `apply.sh`; see its README): edit the
  new files there, and change the hooks in both the patch and `vendor/amane`. The user wants the weather
  to match the other menus (same panel and buttons), stylized rather than
  realistic rain, no teardrop-shaped drops and no dimming of the screen.
  Amane is changed to default to the
  Vulkan backend (`vendor/amane/src/graphics/gpu/shared.rs`). No web views or
  browser code: the user wants the desktop native. The bar window is taller than the bar and limits clicks
  with `input_region`, so the `amane-bar` layer rule needs `no_anim` and the bar
  animates its own slides.
  Don't run processes inside a view or while holding a service's write lock.
- `src/theme.rs`: the panel look shared by the bar and its menus (dark glass, a 1px
  accent line and 2px glowing corner brackets from `shaders/edge.glsl`, brighter
  under the pointer), and `src/ui.rs`, the parts inside them (spaced captions, tick
  rule, status dot, badge, divider, borderless buttons via `press`/`tile`, icons
  drawn with `Canvas`). The look follows a mockup the user approved ("Goad-OS Style
  Render"). Shape follows `Panel`: left bar round at top left and bottom right,
  right bar and notification menu mirrored, clock pill round all over (8, open 18)
  with all four brackets. Buttons are plain rounded rectangles with no outline. The
  bar is 32px with a 4px top and 10px side margin. The weather page's boxes keep
  their earlier style (the mockup has no weather page); its temperature box is
  round and bracketed at all four corners (`all_round` in `weather_common.glsl`).
  New panels go through `dressed` and `lights_up`; the pill's brackets draw in
  (`slim`) under the weather page, which the user found crowded. `edge.glsl` must
  not contain the word `time`, or Amane redraws the bar without end; the weather
  glass shader reads the glow from `values[11]`.
- `src/main.rs`: the rest of the bar. `Palette` and `THEMES`, `Service` structs (clock,
  CPU/RAM, networkd, power daemon), chips and panels, `bar()`,
  `main()`. Buttons run scripts through `launch_amane_script(name)`: audio-device-menu,
  network-manager-menu, power-profile-menu, power-menu, monitor-manager-menu.
- `scripts/` (installed to `~/.config/amane/scripts`; bash, except the Python
  `audio-applications`, `google-calendar-sync` and `x11-cursor-refresh`):
  - `rofi-single`: every menu goes through it. Picks `rofi-wayland`, else `rofi`;
    flock single-instance lock; chooses `rofi/amane.rasi` or `amane-<colour>.rasi` from
    the saved theme.
  - `rofi-dismiss`: run by the bar on clicks (`dismiss_rofi` in `src/main.rs`, and
    before `launch_amane_script`). It sends SIGTERM, so a waiting script sees exit
    143, not Escape's 1. A menu that reopens its parent on cancel must exit on 143.
  - `wallpaper-menu`: Super+W. Wallpaper picker (images via Hyprpaper, videos via
    mpvpaper, `[live]` designs via goad-wall) plus the theme picker.
  - `wallpaper-lib`: sourced helpers: `read_state`, `wallpaper_is_video`, `wallpaper_is_live`, `goad_wall_start`, `mpvpaper_*`.
  - `apply-theme`: applies the saved theme to Mako and Kitty, copies it to the
    greeter's theme file if that is writable, starts `amane-shell` if it isn't running.
  - `set-theme`, `set-wallpaper`: the non-interactive halves of `wallpaper-menu`,
    shared with the settings menu.
  - `start-amane-services`: run on `hyprland.start`. Applies theme, restores main
    monitor, starts the bar and Hyprpaper, restores saved wallpapers.
  - `monitor-manager-menu` (main monitor via xrandr + workspace 1; `--apply-saved` at
    login and from `deep-current.lua`'s `monitor.added` hook; `--set NAME` for the
    settings menu. `xrandr` exits 0 and clears the primary when given an unknown
    output, so check the name first and read the flag back),
    `audio-device-menu` + `audio-applications` (PipeWire),
    `network-manager-menu` (systemd-networkd), `power-menu`, `power-profile-menu`.
  - `google-calendar-sync` (Python, stdlib only): run by the calendar's Sync button
    through `calendar::sync`, never on a schedule. OAuth loopback sign-in with the
    user's own client in `~/.config/amane/google-calendar.json`; token in the state
    dir. It only reads the reminders file and prints `link`/`put`/`drop` lines that
    `reminders::parse_changes` and `Reminders::apply` take in: the shell stays the
    only writer of the file. Tested offline against a fake Google server by pointing
    `AMANE_GCAL_TOKEN_URL` and `AMANE_GCAL_API_URL` at it, with a fake `notify-send`
    and `BROWSER` that calls the redirect back.
- `hypr/`: `hyprland.lua` requires `input`, `looks`, `monitors`, `deep-current`, and
  last `goad-settings` (generated by the settings menu; the shipped one is empty).
  `deep-current.lua` is the Amane integration: workspace-1 rule from the saved main
  monitor, layer blur and animation rules, keybinds (Super+Space drun, Super+O power
  profile, Super+W wallpaper), starts `start-amane-services`. Uses the Hyprland 0.55+
  Lua API (`hl.*`).
- Themes: `rofi/amane*.rasi`, `mako*.conf`, `kitty/themes/*`, `hyprfm/variants/*`
  (dark and light), `qt/*` (Qt 5 and 6 share one file) and `hyprlock/*`, one per theme:
  `default-blue`, `ragebait-red`, `lambda-orange`, `purple-nebula` (file suffixes `blue`,
  `red`, `orange`, `purple`). A new theme is added in `THEMES` (`src/main.rs`),
  `goad-wall/src/palette.rs`, `goad-apps/src/theme.rs`, `set-theme`, `apply-theme`,
  `rofi-single`, `wallpaper-menu`, `wallpaper-lib`, `deep-current.lua`, `greeter`,
  `install.sh`, `cursors/shapes.py` and `wallpapers/build.py`, plus the files above. `apply-theme` copies the HyprFM, Qt and hyprlock ones over fixed
  names (`amane-teal*`, `~/.config/hypr/amane-lock-theme.conf`). Window borders are set
  in `deep-current.lua`; `wallpaper-menu` runs `hyprctl reload` to apply them.
  Fastfetch uses ANSI slots, so it follows Kitty.
- `goad-wall/` (a workspace member, all Rust, built with the shell by `cargo build`):
  the live wallpapers, the six `wallpapers/svg` designs animated in real time by
  WGSL shaders on wgpu's Vulkan backend, plus `towers` (data stored), `wind`
  (wind speed and direction), `earth` (location and sun; its map is
  `assets/earth.svg`, built by `assets/build-earth.py`) and `pines` (a lake, two
  mountains and a pine forest; `sky.rs` places the sun and moon and picks the
  season, `scenery.rs` eases the weather and wind): `feed.rs` reads the
  world, `live.rs` makes the per-frame `params`. `towers` is a top-down view
  after the PS2 boot screen with flat-noise fog (the user asked for no
  volumetric fog, to keep it light). Those four carry the signature (`signature`
  in `common.wgsl`, which also holds the G's polygons). The user wants only vector
  (SVG) or shader-drawn graphics, no raster images. They run on one `wlr-layer-shell` background
  surface per output. It is not video and must stay Rust (the user said so
  twice). See `goad-wall/README.md`. `design.rs` reads geometry from the blue SVGs
  (`include_str!`; the other colors are identical, a test checks it), `shaders/` has one file per
  design plus `common.wgsl` (the `Globals` layout is repeated in `gpu.rs`), and a
  test compiles every shader with naga. Animation periods must divide 600 s: the
  daemon passes time modulo 600. `hypr.rs` stops an output completely while a
  fullscreen or monitor-sized window covers it (Hyprland IPC, events plus a 5 s
  poll); `pacing.rs` caps each output at its own refresh rate (`--fps` overrides); `state.rs` follows the state
  files with inotify. A wallpaper is saved as `live:<design>` where a path would
  go; `wallpaper_is_live` and `goad_wall_start` in `wallpaper-lib` handle it, and
  the daemon exits by itself when nothing live is left. The `goad-wall` layer
  rule in `deep-current.lua` needs `no_anim`. Test with `--snapshot` under
  lavapipe, or the daemon under headless Sway.
  `shattered` is a secret design (`egg.rs`): keep it out of the README, menus and
  `--list` until `unlocked` in the state dir names it, and give the click no hint (no
  hover effect, the default cursor). The surface's input region is empty otherwise.
  Finding it, or picking it again, plays a 17.5 s intro (`intro.rs`, `shaders/intro.wgsl`
  laid over `earth` and then `shattered`; the rockets are raymarched, modelled on the ones in Black
  Ops Zombies' Moon map, and deliberately carry no insignia). `set-wallpaper` asks for it with a one-off
  `intro` file in the state dir, so a login plays nothing; `--snapshot --intro SECONDS`
  renders a frame of it.
- `wallpapers/`: six designs in every theme's color (`emblem`, `current`, `trench`, `sonar`,
  `swell`, and `rings` from the mockup), 2560x1440 WebP drawn by `build.py` (SVG
  rendered with Playwright; rerun it rather than editing images; `svg/` holds the
  vector sources, rewritten by `build.py --svg wallpapers/svg`, and `install.sh` ignores it). `install.sh` copies
  them into `~/Pictures/wallpapers` when missing. While nothing is saved and
  `hyprpaper.conf` sets nothing, `default_wallpaper` (`wallpaper-lib`) shows the
  emblem in the theme's color, at login and on theme switch, without saving it. App
  windows get a 1px accent line and a glow instead of brackets (`deep-current.lua`),
  and the Kitty themes set `background_opacity`.
- Palette (blue / red): base `0a2832`/`260b0f`, mantle `103c48`/`481520`, surface
  `164c58`/`581a28`, accent `1e7a98`/`c42345`, bright `62b7c9`/`ff8094`, ink
  `d8edf1`/`f5e1e4`, muted `84b1bc`/`d9909c`. The full set is at the top of the Discord
  themes in `vencordandotherdiscordclients-themes/`.
  Lambda Orange: base `15181a`, mantle `202426`, surface `2c3134`, accent `d96b27`,
  bright `f08a36`, ink `f5e9df`, muted `bda998`; rust `a84720` is its second accent.
  Purple Nebula: deep `050509`, base `190b2d`, mantle `2a1150`, surface `431078`,
  accent `7928ca`, bright `b44cff`, ink `efe4ff`, muted `b39bd6`.
- `cursors/`: the cursor themes `goad-os-<colour>`, one per theme. `shapes.py` holds
  the palettes, geometry and animation, `build.py` writes hyprcursor and XCursor
  into one folder per theme (`~/.local/share/icons`, linked from `~/.icons` because
  not every libXcursor searches the former). Only the source is in git; `install.sh`
  builds it, `apply-theme` and `deep-current.lua` select it. See its README.
  Switching live also needs `XCURSOR_THEME=goad-os`, a link in
  `~/.local/share/icons` that `apply-theme` retargets (X apps keep the name they
  started with), and `scripts/x11-cursor-refresh` for cursors already loaded.
- `greetd/`: themed login screen, installed by `install.sh --system-greeter`.
  `config.toml` (greetd), `tuigreet.toml` (needs tuigreet 0.11+; ANSI color names
  only), `greeter` (launcher: console palette, katakana unimap, intro, fallback to a
  plain tuigreet; deliberately no `set -e`).
- `bin/goad-os`: the `goad-os` command (`bar --restart|--start|--stop`),
  installed to `~/.local/bin` by `install.sh`; add subcommands there.
- `amane compile` (the upstream Amane tool) builds against another Amane and
  fails on this branch: build with `install.sh`, which uses `vendor/amane`.
- `install.sh` (builds, then installs `scripts/ rofi/ kitty/` to `~/.config/amane`
  and `hypr/` to `~/.config/hypr`; theme variants also go under `~/.config/amane`), `bundle.sh`, `.github/workflows/ci.yml`.
  `install.sh` only installs personal settings when missing: `hypr/{hyprland,input,
  looks,monitors}.lua`, `hypr/hyprlock.conf`, the qt5ct/qt6ct `.conf` files and
  fastfetch `config.jsonc`. So a fix in those never reaches existing installs; put
  integration changes in `deep-current.lua` or the scripts. `hyprlock.conf` and
  `config.jsonc` are also replaced when unmodified: if you change either, add the
  previously shipped file's SHA-256 to its `upgrade_if_unmodified` call. It refuses to run as
  root, builds with `--locked`, and its `check_tools` list needs updating when a
  script starts using a new command.

The main logo (gradient ASCII art plus "DEEP CURRENT") has four copies to keep in
step: the greeting in `greetd/tuigreet.toml`, the intro art in `greetd/greeter`,
`fastfetch/goad-os.txt` and `assets/goad-os-logo.svg` (letters stored as paths, used
by the README). `goad-os.txt` holds raw ANSI color codes (slots 97/96/94/34/95), so
it follows the Kitty theme and needs no `logo.color` in the Fastfetch config.

`branding/` holds the angular "G" logo: SVGs (blue, red, white, black, blue and red
app icons), a transparent 1024px PNG and a preview sheet. The README footer uses
`goad-g-icon-blue.svg`. `install.sh` doesn't install any of it.

## State and runtime files

State, in `${XDG_STATE_HOME:-~/.local/state}/amane/`, one line each:
`theme` (`default-blue` or `ragebait-red`; anything else means blue), `wallpaper`
(global path), `wallpapers-by-monitor/<monitor>` (per-monitor path, overrides the
global one), `main-monitor`, `time-format` (`12` or `24`, the reminder form's
clock). A wallpaper state file holds a path (the extension
decides image vs video) or `live:<design>` for a live wallpaper. Besides those: `reminders` (`when<TAB>text` per line, plus a
third `<TAB>google event id` column once synced) and `google-calendar-token.json`
(mode 600).

Runtime, in `RUNTIME_DIR=${XDG_RUNTIME_DIR:-${XDG_CACHE_HOME:-~/.cache}/amane}`. With
`XDG_RUNTIME_DIR` set that is the bare runtime dir, so files land directly in it:
`mako.conf`, `*.log` (`goad-wall.log` too), `goad-wall.lock`, `amane-mpvpaper/<monitor>.pid`. The rofi lock is
`$XDG_RUNTIME_DIR/deep-current/rofi.lock`.

## Themes are hardcoded in several code files

Ids are `default-blue` and `ragebait-red`. A new theme must touch `palette()` in
`src/main.rs`, `scripts/rofi-single`, the `case` blocks in `scripts/apply-theme`, and
the theme labels and `case` arms in `scripts/wallpaper-menu`, plus the paired
rofi/mako/kitty/hyprfm/qt/hyprlock files, plus the palette `case` in `greetd/greeter`,
the border colors in `hypr/deep-current.lua` and the theme check in `install.sh`. The bar watches the theme file and recolors itself (`Theme` service and `palette()`),
so `apply-theme` only starts a bar when none is running. Don't cache palette colors.

## Script conventions

All scripts: `#!/usr/bin/env bash`, an `# SPDX-License-Identifier: GPL-3.0-or-later`
header and `set -euo pipefail`. The menu scripts (everything launched from the bar or a
keybind) also use `SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"`
and a local `notify()` that falls back to stderr, and call
`rofi-single -dmenu -format s -p ... -l N`. Validate monitor names against
`^[A-Za-z0-9_.:-]+$`. Write state atomically (temp file, then `mv -f`). Background
daemons: `cmd >>log 2>&1 &` then `disown`.

## Gotchas

1. **Never read state with `$(<f 2>/dev/null || true)`.** It always yields an empty
   string (bash only reads the file for a bare `$(<f)`). It silently broke theme
   apply, wallpaper restore and main-monitor restore until fixed. Use `read_state`
   from `wallpaper-lib`, or `IFS= read -r v <"$f"` behind a `[[ -r "$f" ]]` check.
2. **`bundle.sh` archives `git ls-files`**, so `git add` new files. `install.sh` copies
   every file under `scripts/`, `rofi/` and `kitty/`; the executable bit decides mode
   755 vs 644, so sourced libraries stay non-executable and new executables need
   `chmod +x` before commit.
3. **CI doesn't check most scripts.** It runs Rust fmt, check, clippy `-D warnings` and
   `cargo test -p amane-shell -p goad-apps -p goad-wall -p goad-config`, a release build, plus `bash -n` on `install.sh`, `bundle.sh` and `greetd/greeter`,
   and `py_compile` of the two Python scripts only. Run `bash -n` on any script you touch.
4. **Rofi:** the user runs plain `rofi` 2.1.2; a flag fixed the squash/stretch resize
   animation that 2.1.1 broke. Which flag is unconfirmed: both themes set
   `click-to-exit: false`, which 2.1.0 turned on for Wayland, so keep it. The themes draw the bar's
   outline with pictures in `rofi/assets/` (a blue and a red set) on `head`, `foot`,
   the tick rule and the chosen row, and a 1px side border on `body`, so new widgets
   go inside `body`, and `head` and `foot` must keep the pictures' heights (43px of
   head is fixed by `head-strut`, 49px of foot by `foot-strut`). Rofi only loads a
   picture by full path, so `rofi-single` passes them with `-theme-str`; for `-dmenu`
   calls it also drops icons and the mode tabs, and otherwise binds Tab to switch
   mode. The sandbox has no packaged rofi: it was tested with 2.0.0 built from
   source (needs `librsvg2-common` and `/usr/share/mime` for the SVGs).
5. **Video wallpapers:** one mpvpaper process per monitor, tracked by PID file.
   Overrides: `AMANE_MPVPAPER_OPTIONS`, `AMANE_MPVPAPER_ARGS`. `--auto-pause` is opt-in
   because its syntax differs between mpvpaper versions.
6. Branding: don't rename "Goad-OS" or edit `BRANDING.md` or `fastfetch/goad-os.txt`
   unless asked.

## Working in the agent sandbox

- Missing there (checked): `hyprctl`, `rofi`, `mpvpaper`, `mpv`, `shellcheck`. Present:
  bash, jq, python3, cargo.
- With the package registries reachable, `cargo test -p goad-wall` works after
  `apt-get install libwayland-dev libxkbcommon-dev pkg-config` (the shell also
  needs `libfontconfig1-dev libpam0g-dev libpulse-dev`). Where it is offline,
  say so rather than claim Rust edits build. Match the surrounding code
  (rustfmt, clippy `-D warnings`). CI runs on every pushed branch, so check its
  result after a push.
- Shaders can be previewed with real software Vulkan: `VK_ICD_FILENAMES=
  /opt/lavapipe/lvp_icd.json`, then ffmpeg's `libplacebo` filter with the GLSL
  wrapped in a `//!HOOK MAIN` user shader.
- **Testing scripts without Hyprland** works well. Use a temp `HOME` with
  `XDG_CONFIG_HOME`, `XDG_STATE_HOME` and `XDG_RUNTIME_DIR` inside it. Copy `scripts/`
  and `rofi/` to `$XDG_CONFIG_HOME/amane/`. Put stubs for `hyprctl` (`-j monitors`
  JSON, `hyprpaper ...`), `rofi` (reads the menu on stdin, answers from a file so
  multi-step menus are scriptable), `notify-send`, `mpvpaper`, `hyprpaper`, `mako` and
  `xrandr` first in `PATH`, then assert on the calls they log and on the state files.
  To prove a bug, run the script from `git show HEAD:path` next to the fixed one.
