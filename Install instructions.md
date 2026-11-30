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

The installer builds a release binary and installs it under
`~/.local/bin/amane-shell`. It installs the app scripts and theme files under
`~/.config/amane`, installs optional app themes in their XDG config locations,
installs every bundled file from `hypr/` into `~/.config/hypr` (including
`input.lua` and `deep-current.lua`), and adds `require("deep-current")` to an
existing Hyprland Lua config. Log out and back in after installation. If the
Hyprland config is not Lua, follow the message from the installer and add the
integration in the appropriate config.

Press `Super+W` to open the wallpaper and theme picker. It can apply one image
or video to all monitors or choose a monitor and assign it its own image or
video from `~/Pictures/wallpapers`. Per-monitor assignments and the all-monitor
fallback are restored at login. The picker also switches the Rofi menus between
Default Blue and Ragebait Red; the theme updates the Amane bar, Mako
notifications, and Kitty colors. Wallpaper and theme selections are saved under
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

Rust/Cargo and a working Hyprland Lua setup are required to build and use the
bar. The first build downloads Rust crate dependencies, so it needs an internet
connection and the system development libraries for Fontconfig, PulseAudio,
Wayland, and Vulkan. Menus and services use Rofi (preferably `rofi-wayland`), Mako, Hyprpaper,
Hyprland utilities, PipeWire/WirePlumber (`wpctl` and `pw-dump`), Python 3,
`flock`, and standard shell utilities. `mpvpaper` is optional and only needed
for video wallpapers. Optional themes are for Fastfetch,
Qt5CT/Qt6CT, and HyprFM. The main-monitor picker also uses `xrandr` from
`xorg-xrandr`.

Click the clock in the middle of the bar to stretch it into the center menu:
date, weather, media controls, a small visualizer, volume, microphone mute, and
the audio device menu. Click the top of the menu to fold it back, or just move
the pointer away. The visualizer needs `cava` (optional; it only runs while the
menu is open). Weather needs `curl` and `jq` and comes from
[wttr.in](https://wttr.in), refreshed every 15 minutes while the bar runs. By
default wttr.in guesses the location from your IP address, and the locale picks
the units. To set either, create `~/.config/amane/weather.conf`, then restart
the bar:

```
location=Chicago
units=F
```

The `NTF` button stretches into the recent notification list the same way. Click
the top of the list or move the pointer away to fold it back. Only one of the two
menus is open at a time.

Clicking something on the bar closes any open Rofi menu. So over a fullscreen
window you can open the app menu (Super+Space) to bring up the bar, then click
straight through to its menus.

The `MON` button beside the power button selects a monitor from Hyprland and
marks its matching XRandR output as primary for X11/XWayland apps. It also
moves workspace 1 there, reloads the saved workspace rule, and restores that
monitor as the default at the next Hyprland login.

On CachyOS/Arch, the main runtime packages are commonly available as `rofi`
(or `rofi-wayland` where packaged), `mako`, `hyprpaper`, `pipewire`,
`wireplumber`, `python`, and `util-linux`; install the matching Hyprland and
Rust toolchain packages for the laptop. Package names can vary by enabled
repositories.

## Existing tools and backups

The installer reports common competing bars, launchers, notification daemons,
wallpaper daemons, and NetworkManager. It leaves installed packages and system
services alone. Pass `--replace-conflicts` to comment out recognized competing
startup lines and Wofi/Tofi/Fuzzel/Bemenu bindings in `hyprland.conf` or
`hyprland.lua`; each edited file is backed up first. Running processes are
reported but not killed.

Every replaced user config file is backed up under
`~/.local/state/goad-os-backups/<timestamp>/`. An existing
`~/.config/hypr/monitors.lua` is never replaced, because monitor settings differ
between machines. The bundled one is installed only if you don't have one.

```sh
./install.sh --replace-conflicts
```

## Login screen (greetd + tuigreet)

The optional themed greeter has Matrix rain, a gradient Goad-OS logo, a short
decrypt intro and the blue or red Deep Current palette. It needs `greetd` and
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
- Previous setup: copy the newest `/etc/greetd/config.toml.goad-os-backup-*`
  over `/etc/greetd/config.toml`

Then run `sudo systemctl restart greetd` (this ends the session greetd started),
or reboot.
