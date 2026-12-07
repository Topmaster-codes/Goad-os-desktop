#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Build the Goad-OS cursor themes, each holding both cursor formats.

    <out>/goad-os-blue/manifest.hl, hyprcursors/*.hlc   hyprcursor (SVG frames)
    <out>/goad-os-blue/index.theme, cursors/*           XCursor (XWayland, GTK)

Needs only Python and the librsvg and cairo libraries, which Hyprland already
depends on. No xcursorgen or hyprcursor-util.
"""

import argparse
import ctypes
import ctypes.util
import os
import shutil
import struct
import sys
import tempfile
import zipfile
from pathlib import Path

sys.dont_write_bytecode = True
import shapes  # noqa: E402

XCURSOR_SIZES = (16, 20, 24, 32, 48, 64)
VERSION = "1.0"
ALIAS = "goad-os"          # the XCursor name applications keep across switches


# --- SVG to pixels ---------------------------------------------------------

class Rect(ctypes.Structure):
    _fields_ = [(n, ctypes.c_double) for n in ("x", "y", "width", "height")]


def load(name, soname):
    try:
        return ctypes.CDLL(ctypes.util.find_library(name) or soname)
    except OSError:
        sys.exit(f"build.py: the {name} library was not found. Install librsvg and cairo.")


def libraries():
    rsvg = load("rsvg-2", "librsvg-2.so.2")
    cairo = load("cairo", "libcairo.so.2")
    gobject = load("gobject-2.0", "libgobject-2.0.so.0")
    p, i = ctypes.c_void_p, ctypes.c_int

    def sig(lib, fn, restype, *argtypes):
        f = getattr(lib, fn)
        f.restype, f.argtypes = restype, list(argtypes)

    sig(rsvg, "rsvg_handle_new_from_data", p, ctypes.c_char_p, ctypes.c_size_t, p)
    sig(rsvg, "rsvg_handle_render_document", i, p, p, ctypes.POINTER(Rect), p)
    sig(cairo, "cairo_image_surface_create", p, i, i, i)
    sig(cairo, "cairo_create", p, p)
    sig(cairo, "cairo_destroy", None, p)
    sig(cairo, "cairo_surface_flush", None, p)
    sig(cairo, "cairo_surface_destroy", None, p)
    sig(cairo, "cairo_image_surface_get_data", p, p)
    sig(cairo, "cairo_image_surface_get_stride", i, p)
    sig(gobject, "g_object_unref", None, p)
    return rsvg, cairo, gobject


def render(libs, svg, side):
    """Premultiplied ARGB rows of `svg` at side x side."""
    rsvg, cairo, gobject = libs
    data = svg.encode()
    handle = rsvg.rsvg_handle_new_from_data(data, len(data), None)
    if not handle:
        raise RuntimeError("librsvg rejected a frame")
    surface = cairo.cairo_image_surface_create(0, side, side)
    context = cairo.cairo_create(surface)
    ok = rsvg.rsvg_handle_render_document(handle, context, ctypes.byref(Rect(0, 0, side, side)), None)
    cairo.cairo_surface_flush(surface)
    stride = cairo.cairo_image_surface_get_stride(surface)
    raw = ctypes.string_at(cairo.cairo_image_surface_get_data(surface), stride * side)
    cairo.cairo_destroy(context)
    cairo.cairo_surface_destroy(surface)
    gobject.g_object_unref(handle)
    if not ok:
        raise RuntimeError("librsvg could not draw a frame")
    return [raw[y * stride:y * stride + side * 4] for y in range(side)]


def crop(rows, hot):
    """Trim empty borders, keeping the hotspot. Cursor memory is loaded by every
    Wayland client, so the padding is worth removing."""
    left, right, top, bottom = hot, hot, hot, hot
    for y, row in enumerate(rows):
        alpha = row[3::4]
        trimmed = alpha.lstrip(b"\0")
        if not trimmed:
            continue
        first = len(alpha) - len(trimmed)
        last = len(alpha.rstrip(b"\0")) - 1
        left, right = min(left, first), max(right, last)
        top, bottom = min(top, y), max(bottom, y)
    pixels = b"".join(r[left * 4:(right + 1) * 4] for r in rows[top:bottom + 1])
    return right - left + 1, bottom - top + 1, hot - left, hot - top, pixels


# --- XCursor ---------------------------------------------------------------

IMAGE = 0xFFFD0002


def write_xcursor(path, sequences):
    """`sequences` maps a nominal size to [(frame, delay)]. Repeated frames
    share one chunk in the file."""
    entries = [(size, frame, delay) for size, seq in sequences.items() for frame, delay in seq]
    offset = 16 + 12 * len(entries)
    toc, chunks, seen = [], [], {}
    for size, frame, delay in entries:
        key = (size, delay, frame)
        if key not in seen:
            width, height, xhot, yhot, pixels = frame
            chunk = struct.pack("<9I", 36, IMAGE, size, 1, width, height, xhot, yhot, delay) + pixels
            seen[key] = offset
            chunks.append(chunk)
            offset += len(chunk)
        toc.append(struct.pack("<3I", IMAGE, size, seen[key]))
    path.write_bytes(struct.pack("<4s3I", b"Xcur", 16, 0x10000, len(entries))
                     + b"".join(toc) + b"".join(chunks))


# --- hyprcursor ------------------------------------------------------------

def write_hlc(path, aliases, frames):
    """`frames` is [(svg, delay)]; identical frames are stored once."""
    names = {}
    lines = [
        "resize_algorithm = bilinear",
        "hotspot_x = 0.5",
        "hotspot_y = 0.5",
        "# The canvas is twice the nominal size, leaving room for the morphs.",
        "nominal_size = 0.5",
    ]
    lines += [f"define_override = {alias}" for alias in aliases]
    for svg, delay in frames:
        name = names.setdefault(svg, f"f{len(names):03d}.svg")
        lines.append(f"define_size = 0, {name}, {delay}")
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("meta.hl", "\n".join(lines) + "\n")
        for svg, name in names.items():
            archive.writestr(name, svg)


# --- themes ----------------------------------------------------------------

def link_alias(out, theme, legacy):
    """`goad-os` points at the active colour. apply-theme moves it, so X apps
    never have to learn a new theme name."""
    alias = out / ALIAS
    if alias.exists() and not alias.is_symlink():
        print(f"  note: {alias} exists and is not a link; XWayland apps won't switch live")
        return
    if not alias.exists():             # missing, or left pointing at nothing
        if alias.is_symlink():
            alias.unlink()
        alias.symlink_to(theme)
    if legacy:
        link = legacy / ALIAS
        if link.is_symlink():
            link.unlink()
        if not link.exists():
            legacy.mkdir(parents=True, exist_ok=True)
            link.symlink_to(alias.absolute())      # not resolved: follow the alias


def link_legacy(target, legacy):
    """Not every libXcursor searches ~/.local/share/icons, and XWayland apps use
    libXcursor, so each theme is also linked into ~/.icons."""
    link = legacy / target.name
    index = link / "index.theme"
    if link.is_symlink():
        link.unlink()
    elif index.is_file() and f"Name={target.name}\n" in index.read_text():
        shutil.rmtree(link)        # an unpacked copy of this theme; replace it
    elif link.exists():
        print(f"  note: {link} exists, so X apps will use it instead of {target}")
        return
    legacy.mkdir(parents=True, exist_ok=True)
    link.symlink_to(target.resolve())


def build_theme(libs, theme, out, sizes, only):
    palette = shapes.PALETTES[theme]
    root = out / theme
    (root / "cursors").mkdir(parents=True)
    (root / "hyprcursors").mkdir()
    (root / "index.theme").write_text(
        f"[Icon Theme]\nName={theme}\nComment={palette['label']} cursors\n")
    (root / "manifest.hl").write_text(
        f"name = {theme}\ndescription = {palette['label']} cursors\n"
        f"version = {VERSION}\ncursors_directory = hyprcursors\n")

    for name, (_, other_names) in shapes.SHAPES.items():
        if only and name not in only:
            continue
        aliases = other_names.split()
        frames = [(shapes.svg(drawn, palette), delay) for drawn, delay in shapes.animation(name)]
        write_hlc(root / "hyprcursors" / f"{name}.hlc", aliases, frames)

        cache, sequences = {}, {}
        for size in sizes:
            sequence = []
            for svg, delay in frames:
                if (svg, size) not in cache:
                    cache[svg, size] = crop(render(libs, svg, size * 2), size)
                sequence.append((cache[svg, size], delay))
            sequences[size] = sequence
        write_xcursor(root / "cursors" / name, sequences)
        for alias in aliases:
            os.symlink(name, root / "cursors" / alias)
    return root


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    default_out = Path.home() / ".local/share/icons"
    parser.add_argument("--out", type=Path, default=default_out,
                        help="icon directory to install into (default: %(default)s)")
    parser.add_argument("--theme", action="append", choices=sorted(shapes.PALETTES),
                        help="build only this theme (repeatable)")
    parser.add_argument("--sizes", default=",".join(map(str, XCURSOR_SIZES)),
                        help="XCursor sizes (default: %(default)s)")
    parser.add_argument("--link", type=Path,
                        help="also link each theme into this directory (default: ~/.icons "
                             "when --out is not given)")
    parser.add_argument("--only", action="append", help=argparse.SUPPRESS)
    args = parser.parse_args()
    sizes = [int(s) for s in args.sizes.split(",")]

    libs = libraries()
    args.out.mkdir(parents=True, exist_ok=True)
    themes = args.theme or sorted(shapes.PALETTES)
    legacy = args.link or (Path.home() / ".icons" if args.out == default_out else None)
    for theme in themes:
        target = args.out / theme
        index = target / "index.theme"
        if target.exists() and not (index.is_file() and f"Name={theme}\n" in index.read_text()):
            sys.exit(f"build.py: {target} exists and is not this theme; leaving it alone.")
        # Build beside the target and swap, so a failed build changes nothing.
        with tempfile.TemporaryDirectory(dir=args.out, prefix=".goad-cursors-") as temporary:
            built = build_theme(libs, theme, Path(temporary), sizes, args.only)
            if target.exists():
                shutil.rmtree(target)
            built.rename(target)
        print(f"  built cursor theme: {target}")
        if legacy:
            link_legacy(target, legacy)
    link_alias(args.out, themes[0], legacy)


if __name__ == "__main__":
    main()
