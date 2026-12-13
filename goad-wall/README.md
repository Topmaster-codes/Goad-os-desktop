# goad-wall

Live Goad-OS wallpapers: the six designs in `wallpapers/svg`, animated in real
time by Vulkan shaders (WGSL through wgpu) on a Wayland background layer. All
Rust, no video.

```
goad-wall                      follow the saved wallpaper choice, each output at its own refresh rate
goad-wall --design swell       show one design everywhere (--theme default-blue|ragebait-red)
goad-wall --fps 30 --scale 0.5 cheaper: capped at 30 fps, drawn at half size and stretched
goad-wall --stats              print the frame rate of each output
goad-wall --snapshot out.png --design sonar --time 7 --size 2560x1440
```

## How it works

- `design.rs` reads each design's geometry from the blue SVG (streamlines,
  contours, stars, crests, speckles) and turns it into line instances and shader
  parameters. The red SVGs have identical geometry (a test checks it), so a
  palette switch is all that separates the themes.
- `shaders/*.wgsl` draw the design in the SVG's 1920x1080 space, "cover" scaled
  like the stills, with the animation as a function of time. Every period
  divides 600 s and the daemon passes time modulo 600, so the loop is seamless
  and never loses precision. Designs with many lines draw them into a layer
  first (`fs_lines`), then composite it (`fs_front`).
- `text.rs` rasterizes the labels with a small stroke font into a mask, laid out
  like the SVG's text.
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
