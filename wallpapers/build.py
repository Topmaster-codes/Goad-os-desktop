#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Draws the Goad-OS wallpapers, in every theme's color, as WebP files next to this one.

Each design is an SVG written here, 1920x1080, rendered at 2560x1440. Needs
Playwright with Chromium, Pillow and the JetBrains Mono Nerd Font.

    python3 wallpapers/build.py            # every design
    python3 wallpapers/build.py sonar      # only some of them
    python3 wallpapers/build.py --svg DIR  # keep the SVGs too
"""

import io
import math
import random
import sys
from pathlib import Path

W, H = 1920, 1080

THEMES = {
    "blue": {"accent": "#1e7a98", "bright": "#62b7c9", "mantle": "#103c48",
             "base": "#0a2832", "deep": "#071b22", "ink": "#d8edf1", "muted": "#84b1bc",
             "logo": ("#eff9fb", "#91dce3")},
    "red": {"accent": "#c42345", "bright": "#ff8094", "mantle": "#481520",
            "base": "#260b0f", "deep": "#150609", "ink": "#f5e1e4", "muted": "#d9909c",
            "logo": ("#fff3f4", "#ff9aaa")},
    "orange": {"accent": "#d96b27", "bright": "#f08a36", "mantle": "#4c2c1d",
               "base": "#25292b", "deep": "#17191b", "ink": "#f5e9df", "muted": "#bda998",
               "logo": ("#fff5ec", "#f9b274")},
    "purple": {"accent": "#7928ca", "bright": "#b44cff", "mantle": "#431078",
               "base": "#190b2d", "deep": "#050509", "ink": "#efe4ff", "muted": "#b39bd6",
               "logo": ("#faf5ff", "#d3a0ff")},
}
FLOOR = "#04080a"

# the two parts of the G, from branding/goad-g-*.svg, on its 1000x1000 board
LOGO = (
    "M356 150L936 150L756 300L396 300L288 390L244 610L316 700L610 700L430 850L216 850L64 660L128 340Z",
    "M583 440L848 440L802 670L586 850L486 850L618 740L651 575L421 575Z",
)


# ---------------------------------------------------------------- shared parts

def circle(x, y, r, color, opacity, width=1.0, dash=None, fill="none"):
    dashed = f' stroke-dasharray="{dash}"' if dash else ""
    return (f'<circle cx="{x}" cy="{y}" r="{r}" fill="{fill}" stroke="{color}" '
            f'stroke-opacity="{opacity}" stroke-width="{width}"{dashed}/>')


def line(x1, y1, x2, y2, color, opacity, width=1.0):
    return (f'<line x1="{x1:.1f}" y1="{y1:.1f}" x2="{x2:.1f}" y2="{y2:.1f}" stroke="{color}" '
            f'stroke-opacity="{opacity}" stroke-width="{width}"/>')


def path(d, color, opacity, width=1.0, extra=""):
    return (f'<path d="{d}" fill="none" stroke="{color}" stroke-opacity="{opacity:.3f}" '
            f'stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round" {extra}/>')


def dot(x, y, color, r=3.0, halo=14.0):
    return (f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{halo}" fill="{color}" fill-opacity=".28" filter="url(#soft)"/>'
            f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{r}" fill="{color}"/>')


def text(x, y, words, color, size=12, spacing=.16, anchor="start", opacity=1.0, weight=400):
    # letter spacing also trails the last letter, so centered text is nudged back
    nudge = size * spacing / 2 if anchor == "middle" else 0
    return (f'<text x="{x + nudge:.1f}" y="{y:.1f}" fill="{color}" fill-opacity="{opacity}" '
            f'font-family="JetBrainsMono Nerd Font, JetBrains Mono, monospace" font-size="{size}" '
            f'font-weight="{weight}" letter-spacing="{size * spacing:.2f}" text-anchor="{anchor}">{words}</text>')


def ticks(x, y, width, color):
    """The tick rule under the menus' headings: a long tick, then four short ones."""
    out = []
    for index in range(int(width // 8) + 1):
        long = index % 5 == 0
        out.append(line(x + index * 8 + .5, y, x + index * 8 + .5, y - (8 if long else 4),
                        color, .55 if long else .28))
    return "".join(out)


def bracket(x, y, sx, sy, color, leg=26, bend=18, opacity=.8):
    """A panel's corner: (x, y) is the corner, sx and sy point back inside."""
    d = (f"M{x} {y + sy * leg}L{x} {y + sy * bend}Q{x} {y} {x + sx * bend} {y}"
         f"L{x + sx * leg} {y}")
    return (path(d, color, opacity * .7, 3, 'filter="url(#soft)"') + path(d, color, opacity, 2))


def glow(cx, cy, rx, ry, color, opacity, name):
    return (f'<radialGradient id="{name}" gradientUnits="userSpaceOnUse" cx="0" cy="0" r="1" '
            f'gradientTransform="translate({cx} {cy}) scale({rx} {ry})">'
            f'<stop offset="0" stop-color="{color}" stop-opacity="{opacity}"/>'
            f'<stop offset=".7" stop-color="{color}" stop-opacity="0"/></radialGradient>'
            f'<rect width="{W}" height="{H}" fill="url(#{name})"/>')


def grid(color, opacity=.04, step=48):
    out = [line(x + .5, 0, x + .5, H, color, opacity) for x in range(0, W, step)]
    out += [line(0, y + .5, W, y + .5, color, opacity) for y in range(0, H, step)]
    return "".join(out)


def backdrop(c, glows):
    out = [f'<linearGradient id="sea" x1=".37" y1="0" x2=".63" y2="1">'
           f'<stop offset="0" stop-color="{c["deep"]}"/><stop offset=".85" stop-color="{FLOOR}"/>'
           f'</linearGradient><rect width="{W}" height="{H}" fill="url(#sea)"/>']
    for index, (cx, cy, rx, ry, opacity) in enumerate(glows):
        out.append(glow(cx, cy, rx, ry, c["accent"], opacity, f"glow{index}"))
    return "".join(out)


def document(body):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}">'
            f'<defs><filter id="soft" x="-100%" y="-100%" width="300%" height="300%">'
            f'<feGaussianBlur stdDeviation="5"/></filter></defs>{body}</svg>')


# ---------------------------------------------------------------- the designs

def emblem(c):
    """The G in a ring of instruments: the default."""
    a, b, cx, cy = c["accent"], c["bright"], W / 2, 500
    out = [backdrop(c, [(cx, cy, 620, 520, .30), (cx, H * 1.12, 1300, 600, .26)]), grid(b, .032)]
    for side in (-1, 1):
        out.append(line(cx + side * 372, cy, cx + side * 960, cy, b, .14))
        out.append(ticks(cx + side * 520 - 100, cy - 10, 200, b))
        out.append(dot(cx + side * 372, cy, b, 2.5, 9))
    out.append(circle(cx, cy, 212, a, .7, 1.2))
    out.append(circle(cx, cy, 228, b, .16, 1, "2 8"))
    for index in range(180):
        angle = math.radians(index * 2)
        long = index % 15 == 0
        inner, outer = 262, 262 + (16 if long else 7)
        out.append(line(cx + inner * math.cos(angle), cy + inner * math.sin(angle),
                        cx + outer * math.cos(angle), cy + outer * math.sin(angle),
                        b, .55 if long else .22))
    out.append(circle(cx, cy, 312, b, .13))
    out.append(circle(cx, cy, 372, b, .10, 1, "40 6 2 6"))
    # four lit arcs, where a panel would have its corners
    for start in (45, 135, 225, 315):
        first, last = math.radians(start - 11), math.radians(start + 11)
        d = (f"M{cx + 312 * math.cos(first):.1f} {cy + 312 * math.sin(first):.1f}"
             f"A312 312 0 0 1 {cx + 312 * math.cos(last):.1f} {cy + 312 * math.sin(last):.1f}")
        out.append(path(d, b, .7, 4, 'filter="url(#soft)"') + path(d, b, .95, 2.5))
    top, bottom = c["logo"]
    scale = .30
    out.append(f'<linearGradient id="ga" gradientUnits="userSpaceOnUse" x1="250" y1="150" x2="550" y2="850">'
               f'<stop offset="0" stop-color="{top}"/><stop offset="1" stop-color="{bottom}"/></linearGradient>'
               f'<linearGradient id="gb" gradientUnits="userSpaceOnUse" x1="800" y1="430" x2="600" y2="860">'
               f'<stop offset="0" stop-color="{b}"/><stop offset="1" stop-color="{a}"/></linearGradient>')
    place = f"translate({cx - 500 * scale} {cy - 500 * scale}) scale({scale})"
    out.append(f'<g transform="{place}" opacity=".5" filter="url(#soft)">'
               f'<path fill="{b}" d="{LOGO[0]}"/><path fill="{a}" d="{LOGO[1]}"/></g>')
    out.append(f'<g transform="{place}"><path fill="url(#ga)" d="{LOGO[0]}"/>'
               f'<path fill="url(#gb)" d="{LOGO[1]}"/></g>')
    out.append(text(cx, 944, "GOAD-OS", c["ink"], 28, .62, "middle", .92, 600))
    out.append(text(cx, 978, "DEEP CURRENT", c["muted"], 12, .5, "middle", .85))
    return "".join(out)


def current(c):
    """Evenly spaced streamlines: the deep current itself."""
    b = c["bright"]
    rng = random.Random(11)
    apart, step = 13.0, 5.0
    taken = {}

    def angle(x, y):
        return (-.34 + .62 * math.sin(x / 330 + 1.4 * math.sin(y / 290))
                + .38 * math.sin(y / 170 - x / 520 + 2.0))

    def free(x, y, own):
        gx, gy = int(x // apart), int(y // apart)
        for i in (gx - 1, gx, gx + 1):
            for j in (gy - 1, gy, gy + 1):
                for px, py, owner in taken.get((i, j), ()):
                    if owner != own and (px - x) ** 2 + (py - y) ** 2 < apart * apart:
                        return False
        return True

    def trace(x, y, direction, own):
        points = []
        for _ in range(420):
            turn = angle(x, y)
            x += math.cos(turn) * step * direction
            y += math.sin(turn) * step * direction
            if not (-60 < x < W + 60 and -60 < y < H + 60) or not free(x, y, own):
                break
            points.append((x, y))
        return points

    seeds = [(rng.uniform(-40, W + 40), rng.uniform(-40, H + 40)) for _ in range(5200)]
    out = [backdrop(c, [(W * .62, H * .66, 1100, 520, .34), (W * .08, H * .02, 800, 480, .18)])]
    heads = []
    for own, (x, y) in enumerate(seeds):
        if not free(x, y, own):
            continue
        points = trace(x, y, -1, own)[::-1] + [(x, y)] + trace(x, y, 1, own)
        if len(points) < 14:
            continue
        for px, py in points:
            taken.setdefault((int(px // apart), int(py // apart)), []).append((px, py, own))
        # lit along a band that rises across the screen
        mx, my = points[len(points) // 2]
        off = my - (H * .80 - mx * .30 + 90 * math.sin(mx / 380))
        near = math.exp(-(off / 190) ** 2)
        d = "M" + "L".join(f"{px:.1f} {py:.1f}" for px, py in points)
        out.append(path(d, b, .055 + .50 * near, 1.0 + .7 * near))
        if near > .72 and len(points) > 40:
            heads.append(points[-1])
    rng.shuffle(heads)
    lit = []
    for px, py in heads:
        if len(lit) < 9 and 40 < px < W - 40 and all(math.dist((px, py), other) > 240 for other in lit):
            lit.append((px, py))
            out.append(dot(px, py, b, 2.4, 11))
    out.append(text(W - 64, H - 56, "DEEP CURRENT", c["muted"], 12, .5, "end", .8))
    out.append(ticks(W - 232, H - 80, 168, b))
    return "".join(out)


def trench(c):
    """A chart of the sea floor, drawn as depth contours."""
    a, b = c["accent"], c["bright"]
    rng = random.Random(7)
    lattice = {}

    def noise(x, y):
        x0, y0 = math.floor(x), math.floor(y)
        fx, fy = x - x0, y - y0
        fx, fy = fx * fx * (3 - 2 * fx), fy * fy * (3 - 2 * fy)

        def at(i, j):
            if (i, j) not in lattice:
                lattice[(i, j)] = rng.random()
            return lattice[(i, j)]

        top = at(x0, y0) + (at(x0 + 1, y0) - at(x0, y0)) * fx
        low = at(x0, y0 + 1) + (at(x0 + 1, y0 + 1) - at(x0, y0 + 1)) * fx
        return top + (low - top) * fy

    deepest = (W * .68, H * .60)

    def height(x, y):
        rough = noise(x / 330, y / 330) + .45 * noise(x / 150 + 31, y / 150 + 17) + .12 * noise(x / 70, y / 70)
        # a long trough running up to the right through the deepest point
        dx, dy = x - deepest[0], y - deepest[1]
        along, across = dx * .90 - dy * .43, dx * .43 + dy * .90
        trough = math.exp(-((across / 190) ** 2) - (along / 640) ** 2)
        return rough - .95 * trough

    cell = 8
    cols, rows = W // cell + 2, H // cell + 2
    field = [[height(i * cell, j * cell) for i in range(cols)] for j in range(rows)]
    low = min(map(min, field))
    high = max(map(max, field))
    levels = 30
    out = [backdrop(c, [(deepest[0], deepest[1], 760, 520, .36), (W * .05, H * 1.05, 900, 500, .16)]),
           grid(b, .03, 96)]
    for number in range(1, levels):
        level = low + (high - low) * number / levels
        pieces = []
        for j in range(rows - 1):
            for i in range(cols - 1):
                corners = ((i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1))
                values = [field[y][x] - level for x, y in corners]
                crossings = []
                for k in range(4):
                    v1, v2 = values[k], values[(k + 1) % 4]
                    if (v1 > 0) != (v2 > 0):
                        (x1, y1), (x2, y2) = corners[k], corners[(k + 1) % 4]
                        t = v1 / (v1 - v2)
                        crossings.append(((x1 + (x2 - x1) * t) * cell, (y1 + (y2 - y1) * t) * cell))
                for p, q in zip(crossings[::2], crossings[1::2]):
                    pieces.append(f"M{p[0]:.1f} {p[1]:.1f}L{q[0]:.1f} {q[1]:.1f}")
        index = number % 5 == 0
        deep = 1 - number / levels
        opacity = (.34 if index else .12) + .22 * deep * deep
        lit = index or deep > .6
        out.append(path("".join(pieces), b if lit else a, opacity if lit else opacity * 2.2,
                        1.4 if index else 1))
    # the mark on the deepest point found
    spot = min(((field[j][i], i * cell, j * cell) for j in range(rows) for i in range(cols)
                if 200 < i * cell < W - 300 and 200 < j * cell < H - 160))
    _, x, y = spot
    out.append(circle(x, y, 26, b, .8) + circle(x, y, 44, b, .35, 1, "2 7"))
    for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
        out.append(line(x + dx * 34, y + dy * 34, x + dx * 64, y + dy * 64, b, .7))
    out.append(dot(x, y, b, 3.5, 16))
    # a clear patch, so that no contour runs through the words
    out.append(f'<rect x="{x + 88}" y="{y - 120}" width="172" height="58" rx="8" '
               f'fill="{c["deep"]}" fill-opacity=".82"/>')
    out.append(path(f"M{x + 40} {y - 40}L{x + 90} {y - 90}L{x + 250} {y - 90}", b, .6))
    out.append(text(x + 96, y - 100, "DEPTH 4 210 M", c["ink"], 13, .2, opacity=.9))
    out.append(text(x + 96, y - 72, "SECTOR 07", c["muted"], 11, .3, opacity=.85))
    for gx in range(192, W - 100, 384):
        for gy in range(192, H - 100, 384):
            out.append(line(gx - 7, gy, gx + 7, gy, b, .45) + line(gx, gy - 7, gx, gy + 7, b, .45))
    return "".join(out)


def sonar(c):
    """A sonar scope, off to one side."""
    a, b = c["accent"], c["bright"]
    rng = random.Random(3)
    cx, cy, reach = 1330, 590, 430
    out = [backdrop(c, [(cx, cy, 720, 640, .33), (W * .05, H * .0, 800, 460, .14)]), grid(b, .032)]

    def at(bearing, radius):
        turn = math.radians(bearing - 90)
        return cx + radius * math.cos(turn), cy + radius * math.sin(turn)

    # the sweep: wedges side by side, fading behind the leading edge. Crisp edges
    # leave no seams between them.
    lead, tail = 58, 82
    for index in range(tail):
        x1, y1 = at(lead - index - 1, reach)
        x2, y2 = at(lead - index, reach)
        out.append(f'<path d="M{cx} {cy}L{x1:.2f} {y1:.2f}A{reach} {reach} 0 0 1 {x2:.2f} {y2:.2f}Z" '
                   f'fill="{a}" fill-opacity="{.32 * (1 - index / tail) ** 1.6:.3f}" '
                   f'shape-rendering="crispEdges"/>')
    out.append(line(cx, cy, *at(lead, reach), b, .9, 1.6))
    for radius in range(86, reach + 1, 86):
        out.append(circle(cx, cy, radius, b, .34 if radius == reach else .17, 1.4 if radius == reach else 1))
    out.append(circle(cx, cy, reach + 66, b, .12, 1, "40 6 2 6"))
    for bearing in range(0, 360, 30):
        out.append(line(*at(bearing, 30), *at(bearing, reach), b, .09))
        x, y = at(bearing, reach + 38)
        out.append(text(x, y + 4, f"{bearing:03d}", c["muted"], 11, .12, "middle", .8))
    for bearing in range(0, 360, 3):
        out.append(line(*at(bearing, reach), *at(bearing, reach + (14 if bearing % 15 == 0 else 7)),
                        b, .6 if bearing % 15 == 0 else .25))
    for bearing, radius, name in ((34, 250, "C-1"), (17, 365, "C-2"), (352, 150, ""), (228, 300, "C-3"),
                                  (121, 205, ""), (300, 388, "")):
        x, y = at(bearing, radius)
        fresh = (lead - bearing) % 360 < tail
        out.append(dot(x, y, b, 4 if fresh else 2.5, 18 if fresh else 9))
        if name:
            out.append(circle(f"{x:.1f}", f"{y:.1f}", 13, b, .55))
            out.append(text(x + 20, y - 8, name, c["ink"], 11, .15, opacity=.85))
    for _ in range(90):
        x, y = at(rng.uniform(0, 360), reach * math.sqrt(rng.random()))
        out.append(f'<circle cx="{x:.1f}" cy="{y:.1f}" r="1" fill="{b}" fill-opacity="{rng.uniform(.12, .4):.2f}"/>')
    out.append(dot(cx, cy, b, 3, 12))
    left = 150
    out.append(bracket(left, 820, 1, 1, b) + bracket(left + 330, 960, -1, -1, b))
    out.append(text(left + 28, 862, "GOAD-OS", c["ink"], 22, .42, weight=600, opacity=.92))
    out.append(ticks(left + 28, 888, 272, b))
    out.append(text(left + 28, 916, "SONAR  /  PASSIVE", c["muted"], 11, .3))
    out.append(text(left + 28, 936, "DEEP CURRENT", c["muted"], 11, .3))
    return "".join(out)


def swell(c):
    """Layers of swell rolling in under a thin horizon."""
    a, b = c["accent"], c["bright"]
    rng = random.Random(23)
    horizon = 610
    out = [backdrop(c, [(W / 2, horizon, 1050, 330, .46), (W / 2, H * .0, 900, 520, .10)])]
    for _ in range(150):
        x, y = rng.uniform(0, W), rng.uniform(40, horizon - 130)
        out.append(f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{rng.choice((.8, .8, 1.3))}" fill="{b}" '
                   f'fill-opacity="{rng.uniform(.12, .55):.2f}"/>')
    # a moon made of the same rings as the rest
    mx, my = W / 2, 410
    out.append(f'<linearGradient id="moon" x1="0" y1="0" x2="0" y2="1">'
               f'<stop offset="0" stop-color="{b}" stop-opacity=".85"/>'
               f'<stop offset="1" stop-color="{a}" stop-opacity=".15"/></linearGradient>')
    out.append(f'<circle cx="{mx}" cy="{my}" r="86" fill="{b}" fill-opacity=".22" filter="url(#soft)"/>')
    out.append(f'<circle cx="{mx}" cy="{my}" r="86" fill="url(#moon)"/>')
    out.append(circle(mx, my, 118, b, .22) + circle(mx, my, 152, b, .12, 1, "2 8"))
    out.append(line(0, horizon, W, horizon, b, .5))
    layers = 11
    for layer in range(layers):
        near = layer / (layers - 1)
        base = horizon + 8 + (H - horizon - 40) * near ** 1.45
        tall = 4 + 40 * near
        long = 90 + 360 * near
        shift = rng.uniform(0, 7)
        points = []
        for x in range(-10, W + 11, 6):
            y = (base + tall * math.sin(x / long + shift)
                 + tall * .45 * math.sin(x / (long * .43) - shift * 2.1)
                 + tall * .16 * math.sin(x / (long * .17) + shift * 3.3))
            points.append((x, y))
        crest = "M" + "L".join(f"{x} {y:.1f}" for x, y in points)
        out.append(f'<linearGradient id="wave{layer}" gradientUnits="userSpaceOnUse" x1="0" y1="{base - tall}" '
                   f'x2="0" y2="{base + 130}"><stop offset="0" stop-color="{c["mantle"]}" stop-opacity=".93"/>'
                   f'<stop offset="1" stop-color="{FLOOR}"/></linearGradient>')
        out.append(f'<path d="{crest}L{W + 10} {H + 10}L-10 {H + 10}Z" fill="url(#wave{layer})"/>')
        out.append(path(crest, b, .18 + .34 * (1 - abs(near - .45)), 1 + .6 * near))
    # the moon's light on the water
    for index in range(46):
        near = index / 45
        y = horizon + 10 + 420 * near ** 1.3
        width = (14 + 130 * near) * rng.uniform(.35, 1)
        x = mx + rng.uniform(-1, 1) * (10 + 60 * near)
        out.append(line(x - width / 2, y, x + width / 2, y, b, round(.55 * (1 - near) + .08, 3), 1.4))
    out.append(text(W / 2, H - 52, "GOAD-OS", c["muted"], 13, .62, "middle", .85))
    return "".join(out)


def rings(c):
    """The quiet one from the style render: a grid and rings in the corner."""
    b = c["bright"]
    x, y = W - 210, H - 130
    return (backdrop(c, [(W * .72, H * 1.12, W * .7, H * .6, .38), (W * .12, -H * .08, W * .55, H * .45, .2)])
            + grid(b)
            + circle(x, y, 120, b, .13) + circle(x, y, 200, b, .13, 1, "2 8")
            + circle(x, y, 280, b, .13) + circle(x, y, 360, b, .13, 1, "40 6 2 6"))


DESIGNS = {design.__name__: design for design in (emblem, current, trench, sonar, swell, rings)}


def main(arguments):
    from PIL import Image
    from playwright.sync_api import sync_playwright

    keep = None
    if "--svg" in arguments:
        at = arguments.index("--svg")
        keep = Path(arguments[at + 1])
        keep.mkdir(parents=True, exist_ok=True)
        del arguments[at:at + 2]
    here = Path(__file__).resolve().parent
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch()
        page = browser.new_page(viewport={"width": W, "height": H}, device_scale_factor=4 / 3)
        for name in arguments or DESIGNS:
            for color, palette in THEMES.items():
                svg = document(DESIGNS[name](palette))
                if keep:
                    (keep / f"goad-os-{name}-{color}.svg").write_text(svg)
                page.set_content(f'<body style="margin:0">{svg}</body>')
                page.evaluate("document.fonts.ready.then(() => true)")
                image = Image.open(io.BytesIO(page.screenshot())).convert("RGB")
                target = here / f"goad-os-{name}-{color}.webp"
                image.save(target, quality=95, method=6)
                print(f"{target.name}  {target.stat().st_size // 1024} KB")
        browser.close()


if __name__ == "__main__":
    main(sys.argv[1:])
