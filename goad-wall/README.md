# goad-wall

Live Goad-OS wallpapers, drawn in real time by Vulkan shaders (WGSL through
wgpu) on a Wayland background layer: the six designs in `wallpapers/svg`, and
four that follow readings (`towers`: data stored; `wind`: the wind; `earth`:
your location and the sun; `pines`: the sun, moon, season and weather). All
Rust, no video, and no raster images, so every design is as sharp as the screen.

```
goad-wall                      follow the saved wallpaper choice, each output at its own refresh rate
goad-wall --design swell       show one design everywhere (--theme default-blue|ragebait-red|lambda-orange|purple-nebula)
goad-wall --fps 30 --scale 0.5 cheaper: capped at 30 fps, drawn at half size and stretched
goad-wall --msaa 4             smooth the towers' edges with 4 samples per pixel (default: off; --list-msaa)
goad-wall --stats              print the frame rate of each output
goad-wall --snapshot out.png --design sonar --time 7 --size 2560x1440
goad-wall --snapshot out.png --design earth --at 41.9,-87.6 --date 1797184800
goad-wall --snapshot out.png --design wind --wind 40 --from 315
goad-wall --snapshot out.png --design towers --stored 800
goad-wall --snapshot out.png --design pines --date 1797184800 --weather 338 --cloud 90 --wind 30
```

The frame cap, render scale and MSAA level are normally set in the settings menu
(`Super+I`, Live wallpaper), which saves them in `~/.config/amane/settings.toml`.
A running daemon picks up changes there without a restart; `--fps`, `--scale` and
`--msaa` override the file.

## How it works

- `design.rs` reads each design's geometry from the blue SVG (streamlines,
  contours, stars, crests, speckles) and turns it into line instances and shader
  parameters. The other colors' SVGs have identical geometry (a test checks it), so a
  palette switch is all that separates the themes.
- `shaders/*.wgsl` draw the design in the SVG's 1920x1080 space, "cover" scaled
  like the stills, with the animation as a function of time. Every period
  divides 600 s and the daemon passes time modulo 600, so the loop is seamless
  and never loses precision. Designs with many lines draw them into a layer
  first (`fs_lines`), then composite it (`fs_front`).
- `feed.rs` reads the outside world on a background thread: used space on local
  disks (`/proc/self/mounts` and `statvfs`, one count per device), and weather,
  wind and location from wttr.in through `curl`, kept in
  `~/.cache/amane/goad-wall-weather`. Only what is on screen is looked up.
  `live.rs` turns that into each frame's shader `params`: tower heights, how far
  the wind has carried things, and the camera over the globe (`sun.rs` says
  where it is noon).
- `assets/earth.svg` is the globe's vector map, built by `assets/build-earth.py`
  from Natural Earth coastlines (public domain) and GeoNames cities (CC BY 4.0).
  `globe.rs` cuts its land into triangles and hands coasts and cities to the
  line shader; `earth.wgsl` wraps them round a sphere.
- `pines`: `sky.rs` computes where the sun and moon are, the moon's phase and the
  season; `scenery.rs` places them in the picture and eases the weather and wind
  from one reading to the next. `pines.wgsl` draws the land, sky and lake, then
  the near trees, rain, snow and drifting things as instanced shapes. No file
  holds its geometry.
- `text.rs` rasterizes the labels with a small stroke font into a mask, laid out
  like the SVG's text.
- `signature` in `common.wgsl` draws the G and the name in the bottom right
  corner of what each screen shows (`towers`, `wind`, `earth`, `pines`); its words are
  `signature()` in `design.rs`.
- `wayland.rs` makes one `wlr-layer-shell` background surface per output, with
  fractional scale and a viewport, and draws it through wgpu's Vulkan backend.
  The frame callback paces drawing, `pacing.rs` caps it, and nothing is drawn
  while the compositor withholds callbacks.
- `hypr.rs` asks Hyprland which monitors a fullscreen window covers and listens
  to its event socket. A covered output stops completely: no frames, no timers,
  no GPU work. The 5 s safety poll catches any missed event.
- `state.rs` reads `~/.local/state/amane` (`theme`, `wallpaper`,
  `wallpapers-by-monitor/<monitor>`), where a live wallpaper is saved as
  `live:<design>`, and watches it with inotify. The daemon exits when no output
  has a live wallpaper, unless `--stay`.

## Testing without Hyprland

`--snapshot` renders offscreen (`VK_ICD_FILENAMES=/opt/lavapipe/lvp_icd.json`
gives software Vulkan). For the daemon, run a headless Sway
(`WLR_BACKENDS=headless WLR_RENDERER=pixman sway`), start `goad-wall --stats`
there, and point `XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/` at a
program that answers `j/monitors`, `j/workspaces` and `j/clients` to try the
fullscreen pause.
