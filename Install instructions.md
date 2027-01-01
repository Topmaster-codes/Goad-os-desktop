# Goad OS / Amane laptop installer

This project contains the Amane status bar, its Rofi menus, and matching
Hyprland, Mako, Fastfetch, Qt, and HyprFM configuration. The Rust UI library is
included in `vendor/amane`, so the laptop does not need this machine's cache
directory or source checkout to build it.

## Install

Create a clean transfer archive with:

```sh
./bundle.sh
```

Copy `goad-os-amane.tar.gz` to the laptop and extract it into a new folder.
Enter the extracted project directory (the folder name depends on the archive's
parent directory), then run:

```sh
./install.sh
```

Run it as your normal user, not with `sudo`. The installer builds a release
binary and installs it under `~/.local/bin/amane-shell`. It installs the app
scripts and theme files under `~/.config/amane`, installs app themes in their XDG
config locations, installs the files from `hypr/` into `~/.config/hypr`, and adds
`require("deep-current")` to an existing `hyprland.lua` that doesn't have it. Log
out and back in after installation.

### Your settings are kept

These files are installed only if you don't have them:

- `~/.config/hypr/`: `hyprland.lua`, `input.lua`, `looks.lua`, `monitors.lua`
  and `hyprlock.conf`
- `~/.config/qt5ct/qt5ct.conf` and `~/.config/qt6ct/qt6ct.conf`
- `~/.config/fastfetch/config.jsonc`

The one exception: a `hyprlock.conf` or Fastfetch `config.jsonc` that you never
edited (it matches an earlier Goad-OS version exactly) is updated, after a
backup, so it picks up the theme colors.

Later changes to these files in the project don't reach an existing install. To
take a new version, move your file aside and run the installer again, then copy
your own settings back in. `deep-current.lua`, the scripts and the theme files
are always updated.

If you only have a `hyprland.conf`, the installer adds `hyprland.lua`, and
Hyprland then uses that instead. Move over any settings you need.

### Settings

Press `Super+I`, click **Settings** in the center menu, run `goad-os settings` or
open **Goad-OS Settings** from the app menu. The clock stretches into the settings
menu, with six pages:

- **Appearance**: theme, wallpaper (for all monitors or one) and cursor size
- **Live wallpaper**: MSAA, frame cap, render scale and the location
- **Bar**: autohide, margins, workspaces and which items the bar shows
- **Desktop**: gaps, borders, rounding, blur, animations and input; keybinds are listed
- **Displays**: resolution, refresh rate, scale, position and main monitor. A change
  is undone after 15 seconds unless you press **Keep**
- **System**: power profile, CPU scheduler and other system tools. A control whose
  program isn't installed is hidden. Changes that need root ask for your password
  through your polkit agent (`hyprpolkitagent` on CachyOS)

`Escape` goes back and then closes it. Your choices are saved in
`~/.config/amane/settings.toml`. The Hyprland ones are written to
`~/.config/hypr/goad-settings.lua`, which `hyprland.lua` loads last (the installer
adds the line), so they win over `looks.lua`, `input.lua` and `monitors.lua`
without editing those. Don't edit `goad-settings.lua` by hand: it is rewritten.
The reset button beside a setting hands it back to your own files.

### Wallpapers and themes

Press `Super+W` to open the wallpaper and theme picker. It can apply one image
or video to all monitors or choose a monitor and assign it its own image or
video from `~/Pictures/wallpapers`. The installer puts six Goad-OS wallpapers
there, each in blue, red, orange and purple. Until you pick a wallpaper, the Goad-OS emblem in
your theme's color is shown. Per-monitor assignments and the all-monitor
fallback are restored at login. The picker also switches between four themes:
Default Blue, Ragebait Red, Lambda Orange and Purple Nebula. The theme updates
the Amane bar, Rofi menus, Mako
notifications, Kitty, HyprFM, Qt apps, the lock screen and window borders.
Fastfetch follows the Kitty colors. Qt apps that are already open change when
you restart them. HyprFM and Qt keep the theme file names `amane-teal` and
`amane-teal-light`, so existing settings still work; the picker overwrites those
files, so save your own color changes under another name. If you edited your
`hyprlock.conf`, copy the `source` line and the `$goad_` colors from
`hypr/hyprlock.conf` into it. Wallpaper and theme selections are saved under
`~/.local/state/amane`.

Videos (MP4, MKV, WebM, MOV, AVI, M4V, and GIF) appear in the same list as
images, marked `[video]`, and are played by `mpvpaper`. Images keep using
Hyprpaper, and the two can be mixed across monitors. Picking an image for a
monitor stops the video playing on it. Videos play silently, loop, and crop to
fill the monitor. Set `AMANE_MPVPAPER_OPTIONS` (default
`no-audio loop-file=inf panscan=1.0`) to change the mpv options, or
`AMANE_MPVPAPER_ARGS` to pass extra mpvpaper flags such as `--auto-pause` to
save power while the wallpaper is hidden. Export either from your Hyprland
config. Monitors plugged in after login do not get the video until you pick it
again. Output goes to `mpvpaper.log` in the runtime directory
(`$XDG_RUNTIME_DIR`).

Live wallpapers are the Goad-OS designs animated in real time, listed first
in the picker and marked `[live]`. They are not videos: `goad-wall`, a Rust
program, draws each design as a Vulkan shader straight onto the desktop, so
there is no video file, no decoder and no bitrate to worry about. They are all
vector art or computed by the shaders, so they are sharp on any monitor. Six are
the same designs as the still wallpapers (`wallpapers/svg`), and all follow the theme, so
switching themes fades the colors. They can be
mixed with images and videos across monitors, and the choice is saved as
`live:<design>` in the same files as any other wallpaper.

Four live wallpapers follow what is really going on:

- **towers**: looking straight down into a drifting fog, at stone and glass
  towers rising out of it, one for every 16 GB stored on your local disks (at
  least six, up to 64). They also stand taller the more you store. The dim
  squares far below are the free places. It looks again every 30 seconds.
- **wind**: ribbons of light and drifting motes. The motes travel in the
  direction the wind is blowing where you are, at a pace set by its speed.
- **earth**: the planet seen from space, turning to face your location, with day,
  twilight and night where the sun really is. City lights come on after dark.
- **pines**: a lake between two mountains, seen from the near shore through a
  pine forest. The sun and the moon rise, cross and set where and when they
  really do for your location, and the moon shows its real phase. The view faces
  the equator, so they rise on the left and set on the right (the other way round
  south of it). The ground, the trees and the snow on the peaks change with the
  season, the trees sway with the wind and lean the way it blows, and rain, snow,
  cloud, fog and lightning follow the weather.

All four carry the Goad-OS signature in the bottom right corner.

`wind`, `earth` and `pines` ask wttr.in every 15 minutes, using the same
`~/.config/amane/weather.conf` as the bar (`location=Chicago`; left out, wttr.in
guesses from your IP address). To put the globe's marker on an exact spot, or to
time the sun and moon for one, add `latitude=41.88` and `longitude=-87.63` lines
there.

`goad-wall` stays out of the way of games. In Hyprland it stops drawing on any
monitor that a fullscreen window covers, including a borderless window the size
of the monitor, and starts again when the window goes away or you switch
workspace. Each monitor is drawn at its own refresh rate, so a 144 Hz monitor
animates at 144 fps and a 60 Hz one at 60. If that costs too much, run
`goad-wall --fps 30` to cap every monitor, or `--scale 0.5` to draw at half
size (`goad-wall --help` lists the options). It needs a Vulkan driver, like the
bar. `goad-os wall --status`, `--start`, `--stop` and
`--restart` control it, and `goad-wall --stats` prints the frame rate of each
monitor. Output goes to `goad-wall.log` in the runtime directory.

Rust/Cargo and a working Hyprland Lua setup are required to build and use the
bar. The build uses the exact versions in `Cargo.lock`. The first build downloads
Rust crate dependencies, so it needs an internet connection and the system
development libraries for Fontconfig, PulseAudio, Wayland, libxkbcommon, and
Vulkan. Running the bar needs a Vulkan driver. Menus and services use Rofi, Mako, Hyprpaper,
Hyprland utilities, PipeWire/WirePlumber (`wpctl` and `pw-dump`), Python 3,
`flock`, `jq`, `notify-send`, and standard shell utilities. The installer lists
any tools it can't find, with what each is for. `mpvpaper` is optional and only
needed for video wallpapers. Optional themes are for Fastfetch, Qt5CT/Qt6CT, and
HyprFM. The main-monitor picker also uses `xrandr` from
`xorg-xrandr`.

Click the clock in the middle of the bar to stretch it into the center menu:
date, weather, media controls, a small visualizer, volume, microphone mute, the
audio device menu, and a calendar. Click the top of the menu to fold it back, or
just move the pointer away. Escape closes it too. The visualizer needs `cava`
(optional; it only runs while the menu is open). The Calendar button swaps the
controls for a month view. A day with reminders is boxed and badged with how
many it has. Click any day to list its reminders with their times (scroll if
there are many), and **‹ Month** to go back. Use the arrows to change month and
Back to return to the controls. A reminder leaves the calendar once it has gone
off. Weather needs `curl` and `jq` and comes from
[wttr.in](https://wttr.in), refreshed every 15 minutes while the bar runs. By
default wttr.in guesses the location from your IP address, and the locale picks
the units. To set either, create `~/.config/amane/weather.conf`, then restart
the bar:

```
location=Chicago
units=F
```

### Calculator and notepad

`./install.sh` builds two native apps, installs them in `~/.local/bin` and adds
them to the app menu (`Super+Space`). Both are Rust, run on Wayland and draw with
Vulkan, and follow the theme picker while open.

**Goad-OS Calculator** (`goad-calc`) is a scientific calculator with variables, a
history and up to six function graphs. It floats over your windows, and a
keyboard's calculator key opens it. Type an expression and press `Enter`; `r = 5`
saves a variable; `Up` and `Down` bring back earlier entries. `Ctrl+1` and
`Ctrl+2` switch between the calculator and the graph (`goad-calc --graph` opens
on the graph). In the graph, drag to move, scroll to zoom and double-click to
reset. The calculator starts in degrees and the graph in radians.

**Goad-OS Notepad** (`goad-notepad [files...]`) is a plain text editor with tabs,
find and replace, line numbers and word wrap. `Ctrl+N`, `Ctrl+O`, `Ctrl+S` and
`Ctrl+W` make, open, save and close a tab, `Ctrl+F` and `Ctrl+H` find and
replace, `Ctrl+G` goes to a line and `Alt+Z` toggles wrapping. It opens UTF-8 text
files up to 2 MB (with no single line over 500 KB), asks before discarding unsaved changes, and tells you if a file
changed on disk before saving over it.

File managers offer the notepad for text files. If you have never chosen a
default text editor, it may become the one that opens them; choose another with
`xdg-mime default <app>.desktop text/plain`.

### The goad-os command

`./install.sh` also puts a `goad-os` command next to `amane-shell` in
`~/.local/bin`. `goad-os bar --restart` stops the bar if it is running and starts
it again, for example after installing an update; `--stop` and `--start` do the
two halves. Run `goad-os help` for the list.

### The weather view

Click the weather in the center menu and the same menu stretches into a large
weather view: current conditions, wind, humidity, rain, pressure, visibility and
UV, the next 24 hours, three days, sunrise, sunset and the moon. Behind it the
weather is drawn flat in your theme's colors (`Super+W` picks the theme): the
sun or moon, clouds, stars, lightning, snow, fog and rain in the theme's color, which
gets heavier or lighter with the conditions. In front, a few hundred particles are
simulated on the GPU: rain splashes on the boxes, runs along them, down their
sides and off; snow drifts and settles on them; and in dry weather small motes
float about. Move the pointer through them to push them aside and sweep them
along, or click to scatter them. This needs the Amane in this repository
(`vendor/amane`), so build with `./install.sh`; `amane compile` builds against
another copy of Amane and stops with "no method named `particles`".

**Test** at the top left brings out buttons that preview each kind of
weather, and **Sky** switches between now, day and night; press **Test** again to
return to the real weather. Like the rest of the center menu, it folds back into
the bar when you press Escape, the cross or the strip along its top, or when the
pointer leaves it. It redraws continuously while open, and not at all once
closed. In a storm a strike draws a branching bolt, flashes the view and
jolts the whole menu a few pixels. Each strike also flickers the text in the boxes
like a TV on a bad power supply: every piece of text stutters, usually goes out for
a moment and comes back at a time of its own, not all together; the strikes come at
uneven times. Close the view or avoid the **Storm** preview if flashing light
bothers you.

The effects are Vulkan shaders (`src/shaders`), and Amane now draws with Vulkan,
so it needs your GPU's Vulkan driver (`vulkan-radeon`, `vulkan-intel` or
`nvidia-utils` on CachyOS/Arch). `~/.local/bin/amane-shell` prints the GPU and
backend it picked when it starts. To use another backend, set `WGPU_BACKEND`
(for example `gl`).

Click NTF in the bar to open the notification list, then **+ Reminder** to set
a reminder. Type what to be reminded of, then the date (`2026-12-25`,
`12/25/2026`, `today` or `tomorrow`) and the time (`14:30`, `2:30 pm` or `2pm`),
and press Enter or **Set reminder**. The date starts as today and the time as
the next full hour. **12-hour** switches the time field to a 12-hour clock: type
`2:30` and pick **AM** or **PM**. **24-hour** switches back, and the choice is
saved in `~/.local/state/amane/time-format`. When the moment comes, the reminder
appears as a normal notification through `notify-send` (so Mako shows it and it
lands in the list) and stays until you dismiss it. Reminders are saved in
`~/.local/state/amane/reminders`, one per line, and one that came due while the
bar was not running goes off the next time it starts.

### Google Calendar sync

The calendar has a **Sync** button that syncs with your primary Google Calendar.
It only runs when you press it: nothing syncs in the background. One press

- adds the events of the next 60 days to your reminders, so they go off when
  they start (all-day events at 09:00), and updates or removes the ones you moved
  or deleted in Google Calendar;
- sends the reminders you made here to Google Calendar as 15-minute events,
  without Google's own alerts, since Amane already fires them.

Events that have already started are skipped, and a reminder that has gone off is
not sent. The button reads *Syncing…* while it works and then *Synced* or *Failed*;
the details (what was added, or what went wrong) arrive as a notification.

Set it up once. It needs `python3` (and `xdg-utils`, to open the browser).

1. In the [Google Cloud console](https://console.cloud.google.com/), create a
   project, turn on the **Google Calendar API**, and set up the OAuth consent
   screen (add yourself as a test user while the app is unpublished).
2. Create credentials: **OAuth client ID**, application type **Desktop app**.
3. Put the client ID and secret in `~/.config/amane/google-calendar.json`, or save
   the JSON file Google lets you download there:

   ```
   { "client_id": "…apps.googleusercontent.com", "client_secret": "…" }
   ```

   Pressing Sync once without this file creates it empty and tells you where it is.

The first sync opens your browser to sign in and allow Amane to manage your
calendar events (the `calendar.events` scope). The sign-in is kept in
`~/.local/state/amane/google-calendar-token.json`, readable only by you; delete
that file to sign out. While an OAuth app is in testing, Google ends the sign-in
after 7 days, and the next sync simply asks again.

Each synced reminder carries its Google event's id as a third column in the
`reminders` file. A reminder with an id follows Google Calendar: change or delete
the event there and the next sync follows.

The `NTF` button stretches into the recent notification list the same way. Click
the top of the list or move the pointer away to fold it back. Only one of the two
menus is open at a time.

Clicking something on the bar closes any open Rofi menu. So over a fullscreen
window you can open the app menu (Super+Space) to bring up the bar, then click
straight through to its menus.

The `MON` button beside the power button selects a monitor from Hyprland and
marks its matching XRandR output as primary for X11/XWayland apps. It also
moves workspace 1 there, reloads the saved workspace rule, and restores that
monitor as the default at the next Hyprland login and whenever it is plugged
back in. If XWayland or `xrandr` is unavailable, workspace 1 still moves and a
notification says that X11 apps were not told. The login and hotplug restores
log to `$XDG_RUNTIME_DIR/main-monitor.log`.

On CachyOS/Arch, the installer's list of missing tools names the package for
each. Package names can vary by enabled repositories.

## Existing tools and backups

The installer reports common competing bars, launchers, notification daemons,
wallpaper daemons, and NetworkManager. It leaves installed packages and system
services alone. Pass `--replace-conflicts` to comment out recognized competing
startup lines and Wofi/Tofi/Fuzzel/Bemenu bindings in `hyprland.conf` or
`hyprland.lua`; each edited file is backed up first. In Lua, only a complete
one-line call is changed. Other matching lines are listed for you to check.
Other config files aren't edited, and running processes aren't killed.

Every user config file the installer replaces or edits is backed up under
`~/.local/state/goad-os-backups/<timestamp>/`.

```sh
./install.sh --replace-conflicts
```

## Login screen (greetd + tuigreet)

The optional themed greeter has Matrix rain, a gradient Goad-OS logo, a short
decrypt intro, all in your theme's colors. It needs `greetd` and
`greetd-tuigreet` 0.11 or newer:

```sh
sudo pacman -S --needed greetd greetd-tuigreet
```

Preview it first from the checkout. This uses tuigreet's mock mode, so nothing
is authenticated; press `Ctrl+X` to exit:

```sh
./greetd/greeter --preview
```

A terminal emulator shows real katakana and may not match the text console
exactly. Then install it, which requires `sudo`:

```sh
./install.sh --system-greeter
```

This backs up `/etc/greetd/config.toml`, then installs the greeter to
`/etc/greetd/goad-os/`. It does not enable or disable services. If another
display manager is active, disable it, then run
`sudo systemctl enable greetd.service`.

The login screen follows the `Super+W` theme picker. The new colors show the
next time the login screen appears. No `sudo` is needed: the installer makes
your user the owner of `/etc/greetd/goad-os/theme`, and only that file. If
several people use the computer, only the account that ran the installer
changes the login screen. If you installed the greeter before this was added,
run `./install.sh --system-greeter` again.

To skip the intro, run `sudo touch /etc/greetd/goad-os/no-intro`.

### If the login screen misbehaves

Switch to another console with `Ctrl+Alt+F2` and log in. Either of these helps:

- Unthemed greeter: `sudo touch /etc/greetd/goad-os/plain`
- Previous setup: list the backups that don't use this greeter with
  `grep -L goad-os/greeter /etc/greetd/config.toml.goad-os-backup-*`, check the
  one you want, and copy it over `/etc/greetd/config.toml` with `sudo cp`

Then run `sudo systemctl restart greetd` (this ends the session greetd started),
or reboot.
