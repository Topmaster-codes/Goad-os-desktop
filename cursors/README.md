# Goad-OS cursors

Four themes, `goad-os-blue`, `goad-os-red`, `goad-os-orange` and
`goad-os-purple`, each holding hyprcursor (Hyprland
and Wayland apps) and XCursor (XWayland apps, and apps that draw their own).

    python3 cursors/build.py      # build into ~/.local/share/icons, link ~/.icons
    hyprctl setcursor goad-os-blue 24

`install.sh` does the build, and the theme picker switches between them. The
size comes from `HYPRCURSOR_SIZE` / `XCURSOR_SIZE`; 24 or more shows the detail.

## Switching with the theme picker

`scripts/apply-theme` gives Hyprland and GTK the new theme name. XWayland apps
instead use the name `goad-os` throughout: `apply-theme` points that link at the
new color, so shapes loaded later are right, and runs
`scripts/x11-cursor-refresh` to swap the ones already loaded. An app that made
its own copy of a cursor image keeps it until restarted.

## How the morphing works

A cursor theme can only describe an animation per shape; it is never told which
shape came before. So every shape opens by morphing out of the spearhead with a
spring and then holds its last frame for ten minutes. Returning to the spearhead
plays a squash and bounce. The busy cursors turn for about six seconds and then
re-form.

## Changing it

`shapes.py` has everything visual: `PALETTES`, the outlines, `SHAPES` (with the
extra names applications ask for) and the spring. Rebuild, then switch away and
back (`hyprctl setcursor`) to reload.
