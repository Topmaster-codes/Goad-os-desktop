# SPDX-License-Identifier: GPL-3.0-or-later
"""Geometry and animation of the Goad-OS cursor theme.

Units: a cursor of nominal size 32. The canvas is 64x64 with the hotspot in its
centre, so every point below is relative to the hotspot (x right, y down).

Every shape other than the spearhead opens by morphing out of the spearhead with
a spring, then holds. A cursor theme is never told which shape came before, so
the spearhead is the one fixed starting form.
"""

import math

CANVAS = 64.0
HOLD_MS = 600_000          # long enough that an animation reads as playing once
SPIN_REPEATS = 12          # spin cycles before a busy cursor re-forms

# Colours are the desktop's own (see CLAUDE.md), kept to the dark end.
PALETTES = {
    "goad-os-blue": {
        "label": "Goad-OS Deep Current",
        "void": "#020b0e", "deep": "#061a20", "base": "#0a2832",
        "mantle": "#103c48", "surface": "#164c58", "accent": "#1e7a98",
        "bright": "#62b7c9", "ink": "#d8edf1",
    },
    "goad-os-red": {
        "label": "Goad-OS Ragebait Red",
        "void": "#0b0204", "deep": "#180609", "base": "#260b0f",
        "mantle": "#481520", "surface": "#581a28", "accent": "#c42345",
        "bright": "#ff8094", "ink": "#f5e1e4",
    },
    "goad-os-orange": {
        "label": "Goad-OS Lambda Orange",
        "void": "#050606", "deep": "#0c0e0f", "base": "#15181a",
        "mantle": "#202426", "surface": "#2c3134", "accent": "#d96b27",
        "bright": "#f08a36", "ink": "#f5e9df",
    },
    "goad-os-purple": {
        "label": "Goad-OS Purple Nebula",
        "void": "#050509", "deep": "#0e0719", "base": "#190b2d",
        "mantle": "#2a1150", "surface": "#431078", "accent": "#7928ca",
        "bright": "#b44cff", "ink": "#efe4ff",
    },
}

# fill gradient (upper left, lower right), rim gradient, facet shade
STYLES = {
    "body": ("surface", "deep", "bright", "accent", "mantle"),
    "lit": ("accent", "surface", "ink", "bright", "bright"),
    "glyph": ("ink", "bright", "ink", "bright", "ink"),
}


# --- small vector helpers --------------------------------------------------

def add(a, b):
    return (a[0] + b[0], a[1] + b[1])


def mul(a, k):
    return (a[0] * k, a[1] * k)


def lerp(a, b, t):
    return (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t)


def centroid(pts):
    return (sum(p[0] for p in pts) / len(pts), sum(p[1] for p in pts) / len(pts))


def unit(deg):
    return (math.cos(math.radians(deg)), math.sin(math.radians(deg)))


def rotate(pts, deg, about=(0.0, 0.0)):
    c, s = unit(deg)
    return [(about[0] + (x - about[0]) * c - (y - about[1]) * s,
             about[1] + (x - about[0]) * s + (y - about[1]) * c) for x, y in pts]


def scale(pts, k, about=(0.0, 0.0)):
    return [(about[0] + (x - about[0]) * k, about[1] + (y - about[1]) * k)
            for x, y in pts]


# --- primitive outlines ----------------------------------------------------

def spear(tip, heading, length, spread=0.5, notch=0.69):
    """The notched spearhead of the reference, pointing along `heading` degrees."""
    d = unit(heading)
    side = (-d[1], d[0])

    def at(back, out):
        return add(add(tip, mul(d, -back * length)), mul(side, out * length))

    return [at(0, 0), at(1, spread), at(1, 0.13), at(notch, 0),
            at(1, -0.13), at(1, -spread)]


def ngon(center, radius, sides, turn=0.0):
    return [add(center, mul(unit(turn + 360.0 * i / sides), radius))
            for i in range(sides)]


def rect(x0, y0, x1, y1):
    return [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]


def plus(center, arm, half):
    cx, cy = center
    h, a = half, arm
    pts = [(-h, -a), (h, -a), (h, -h), (a, -h), (a, h), (h, h),
           (h, a), (-h, a), (-h, h), (-a, h), (-a, -h), (-h, -h)]
    return [(cx + x, cy + y) for x, y in pts]


# The tip sits a little inside the hotspot so that the rim's point lands on it.
HOME = spear((1.7, 1.7), 225, 24.0)


class Part:
    def __init__(self, pts, style="body", hole=None, grow="morph", layer=0,
                 width=2.2, line=None, facet=True):
        self.pts = pts
        self.style = style
        self.hole = hole
        self.grow = grow      # "morph": out of the spearhead, "pop": scales in
        self.layer = layer
        self.width = width    # rim width
        self.line = line      # open polyline drawn as a glyph instead
        self.facet = facet


# --- shapes ----------------------------------------------------------------

def default_parts():
    return [Part(HOME)]


BADGE = (21.5, 21.5)


def badge(glyphs):
    """Spearhead with a hexagonal tag at its lower right."""
    c = BADGE
    tag = Part(ngon(c, 8.0, 6, 0), grow="pop", layer=1, width=1.7, facet=False)
    return [Part(HOME), tag] + glyphs(c)


def glyph(pts):
    return Part(pts, style="glyph", grow="pop", layer=2, width=0.0, facet=False)


def glyph_line(points):
    return Part(points, grow="pop", layer=2, line=points, facet=False)


def help_badge(c):
    x, y = c
    hook = [(x - 2.6, y - 2.4), (x - 1.4, y - 4.2), (x + 1.4, y - 4.2),
            (x + 2.7, y - 2.4), (x + 2.2, y - 0.8), (x, y + 0.6), (x, y + 1.6)]
    return [glyph_line(hook), glyph(ngon((x, y + 4.3), 1.35, 4, 0))]


def menu_badge(c):
    x, y = c
    return [glyph(rect(x - 4, y + dy - 0.8, x + 4, y + dy + 0.8)) for dy in (-3, 0, 3)]


def copy_badge(c):
    return [glyph(plus(c, 4.6, 1.3))]


def alias_badge(c):
    x, y = c
    return [glyph(spear((x + 3.8, y - 3.8), -45, 8.4, 0.52))]


def no_drop_badge(c):
    x, y = c
    return [glyph(rotate(rect(x - 5, y - 1.3, x + 5, y + 1.3), 45, c))]


def pointer_parts():
    core = (21.3, 21.3)
    return [Part(HOME, style="lit"),
            Part(ngon(core, 3.9, 4, 45 + 45), style="lit", grow="pop", layer=1, width=1.4)]


def text_parts(turn=0):
    pts = [(-7.5, -15), (0, -11.8), (7.5, -15), (7.5, -10.8), (2.1, -8.2),
           (2.1, 8.2), (7.5, 10.8), (7.5, 15), (0, 11.8), (-7.5, 15),
           (-7.5, 10.8), (-2.1, 8.2), (-2.1, -8.2), (-7.5, -10.8)]
    return [Part(rotate(pts, turn), style="lit", width=1.2)]


def outward(headings, reach, length, spread=0.48):
    return [Part(spear(mul(unit(h), reach), h, length, spread, 0.58), width=1.8)
            for h in headings]


def double_arrow(heading):
    return outward([heading, heading + 180], 16.5, 11.5, 0.58) + [
        Part(ngon((0, 0), 3.0, 4, heading), style="lit", grow="pop", layer=1, width=1.2)]


def edge_arrow(heading):
    d = unit(heading)
    bar = rotate(rect(-9.0, -9.0, -5.4, 9.0), heading)
    return [Part(spear(mul(d, 13.0), heading, 14.0, 0.62, 0.62), width=1.9),
            Part(bar, style="lit", width=1.2)]


def split_arrow(heading):
    bar = rotate(rect(-1.7, -13.5, 1.7, 13.5), heading)
    return [Part(spear(mul(unit(h), 17.0), h, 10.5, 0.62, 0.6), width=1.8)
            for h in (heading, heading + 180)] + [Part(bar, style="lit", width=1.2)]


def move_parts():
    return outward([-90, 0, 90, 180], 17.5, 9.5) + [
        Part(ngon((0, 0), 3.6, 4, 0), style="lit", grow="pop", layer=1, width=1.2)]


def all_scroll_parts():
    return outward([-90, 0, 90, 180], 18.0, 8.5) + [
        Part(ngon((0, 0), 6.0, 6, 0), hole=ngon((0, 0), 2.4, 6, 0), style="lit",
             grow="pop", layer=1, width=1.2)]


def all_resize_parts():
    return outward([-135, -45, 45, 135], 18.5, 9.5) + [
        Part(ngon((0, 0), 3.6, 4, 45), style="lit", grow="pop", layer=1, width=1.2)]


def petals(inner, outer, half):
    parts = []
    for h in (-135, -45, 45, 135):
        pts = [(inner, 0), (outer - 3.0, -half), (outer, -half + 2.2),
               (outer, half - 2.2), (outer - 3.0, half)]
        parts.append(Part(rotate(pts, h), width=1.8))
    return parts


def grab_parts():
    return petals(6.0, 17.0, 5.8)


def grabbing_parts():
    return petals(2.6, 11.0, 5.4) + [
        Part(ngon((0, 0), 3.0, 4, 0), style="lit", grow="pop", layer=1, width=1.0)]


def crosshair_parts():
    blades = [Part([mul(unit(h), 4.8),
                    add(mul(unit(h), 16.0), mul(unit(h + 90), 3.9)),
                    add(mul(unit(h), 16.0), mul(unit(h + 90), -3.9))], width=1.6)
              for h in (-90, 0, 90, 180)]
    return blades + [Part(ngon((0, 0), 1.7, 4, 0), style="lit", grow="pop", layer=1, width=0.8)]


def cell_parts():
    return [Part(plus((0, 0), 14.0, 4.2))]


def ring(center, outer, inner, sides, turn, **kwargs):
    return Part(ngon(center, outer, sides, turn), hole=ngon(center, inner, sides, turn), **kwargs)


def not_allowed_parts():
    slash = rotate(rect(-10.5, -2.4, 10.5, 2.4), 45)
    return [ring((0, 0), 15.5, 9.2, 8, 22.5), Part(slash, style="lit", layer=1, width=1.2)]


def zoom_parts(mark):
    handle = rotate([(10.0, -2.8), (19.5, -2.8), (22.0, 0), (19.5, 2.8), (10.0, 2.8)], 45)
    return [ring((0, 0), 13.0, 8.4, 6, 0), Part(handle, width=1.8),
            glyph(mark)]


def rotor(center, radius, length, angle, width):
    """Three small spearheads chasing each other round `center`."""
    parts = []
    for i in range(3):
        a = angle + 120 * i - 90
        tip = add(center, mul(unit(a), radius))
        # Heading leans inward from the tangent so the blade follows the circle.
        parts.append(Part(spear(tip, a + 90 + 22, length, 0.55), width=width))
    return parts


def wait_parts(angle=0.0):
    return rotor((0, 0), 13.5, 14.5, angle, 2.0) + [
        Part(ngon((0, 0), 3.4, 4, angle * 0.75), style="lit", grow="pop", layer=1, width=1.0)]


def progress_parts(angle=0.0):
    """The spearhead with a three-pointed rotor turning inside its tag."""
    star = [add(BADGE, mul(unit(angle - 90 + 60 * i), 6.6 if i % 2 == 0 else 1.9))
            for i in range(6)]
    return badge(lambda c: [glyph(star)])


# name -> (parts, other names applications ask for)
SHAPES = {
    "default": (default_parts, "left_ptr arrow top_left_arrow center_ptr right_ptr"),
    "pointer": (pointer_parts, "hand hand1 hand2 pointing_hand e29285e634086352946a0e7090d73106 "
                "9d800788f1b08800ae810202380a0822"),
    "text": (text_parts, "xterm ibeam"),
    "vertical-text": (lambda: text_parts(90), ""),
    "wait": (wait_parts, "watch"),
    "progress": (progress_parts, "left_ptr_watch half-busy 00000000000000020006000e7e9ffc3f "
                 "3ecb610c1bf2410f44200f48c40d3599 08e8e1c95fe2fc01f976f1e063a24ccd"),
    "help": (lambda: badge(help_badge), "question_arrow whats_this left_ptr_help "
             "5c6cd98b3f3ebcb1f9c7f1c204630408 d9ce0ab605698f320427677b458ad60b"),
    "context-menu": (lambda: badge(menu_badge), ""),
    "copy": (lambda: badge(copy_badge), "dnd-copy 6407b0e94181790501fd1e167b474872 "
             "b66166c04f8c3109214a4fbd64a50fc8 1081e37283d90000800003c07f3ef6bf"),
    "alias": (lambda: badge(alias_badge), "link dnd-link 3085a0e285430894940527032f8b26df "
              "640fb0e74195791501fd1ed57b41487f a2a266d0498c3104214a47bd64ab0fc8"),
    "no-drop": (lambda: badge(no_drop_badge), "dnd-no-drop dnd_no_drop"),
    "dnd-ask": (lambda: badge(help_badge), ""),
    "not-allowed": (not_allowed_parts, "forbidden crossed_circle circle X_cursor pirate "
                    "03b6e0fcb3499374a867c041f52298f0"),
    "crosshair": (crosshair_parts, "cross tcross cross_reverse diamond_cross dotbox"),
    "cell": (cell_parts, "plus"),
    "move": (move_parts, "fleur size_all dnd-move dnd-none 4498f0e0c1937ffe01fd06f973665830 "
             "9081237383d90e509aa00f00170e968f"),
    "all-scroll": (all_scroll_parts, ""),
    "all-resize": (all_resize_parts, ""),
    "grab": (grab_parts, "openhand 5aca4d189052212118709018842178c0"),
    "grabbing": (grabbing_parts, "closedhand 208530c400c041818281048008011002"),
    "zoom-in": (lambda: zoom_parts(plus((0, 0), 5.2, 1.5)), "zoom_in f41c0e382c94c0958e07017e42b00462"),
    "zoom-out": (lambda: zoom_parts(rect(-5.2, -1.5, 5.2, 1.5)), "zoom_out f41c0e382c97c0938e07017e42800402"),
    "ew-resize": (lambda: double_arrow(0), "sb_h_double_arrow h_double_arrow size_hor size-hor "
                  "028006030e0e7ebffc7f7070c0600140"),
    "ns-resize": (lambda: double_arrow(90), "sb_v_double_arrow v_double_arrow size_ver size-ver "
                  "double_arrow 00008160000006810000408080010102"),
    "nwse-resize": (lambda: double_arrow(45), "size_fdiag size-fdiag bd_double_arrow "
                    "c7088f0f3e6c8088236ef8e1e3e70000"),
    "nesw-resize": (lambda: double_arrow(-45), "size_bdiag size-bdiag fd_double_arrow "
                    "fcf1c3c7cd4491d801f1e1c78f100000"),
    "col-resize": (lambda: split_arrow(0), "split_h 14fef782d02440884392942c11205230"),
    "row-resize": (lambda: split_arrow(90), "split_v 2870a09082c103050810ffdffffe0204"),
    "n-resize": (lambda: edge_arrow(-90), "top_side sb_up_arrow up_arrow"),
    "s-resize": (lambda: edge_arrow(90), "bottom_side sb_down_arrow down_arrow"),
    "e-resize": (lambda: edge_arrow(0), "right_side sb_right_arrow right_arrow"),
    "w-resize": (lambda: edge_arrow(180), "left_side sb_left_arrow left_arrow"),
    "ne-resize": (lambda: edge_arrow(-45), "top_right_corner ur_angle"),
    "nw-resize": (lambda: edge_arrow(-135), "top_left_corner ul_angle"),
    "se-resize": (lambda: edge_arrow(45), "bottom_right_corner lr_angle"),
    "sw-resize": (lambda: edge_arrow(135), "bottom_left_corner ll_angle"),
}


# --- morphing --------------------------------------------------------------

def area(pts):
    return sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(pts, pts[1:] + pts[:1])) / 2


def arc_params(pts):
    lengths = [math.dist(a, b) for a, b in zip(pts, pts[1:] + pts[:1])]
    total = sum(lengths) or 1.0
    params, run = [], 0.0
    for length in lengths:
        params.append(run / total)
        run += length
    return params


def point_at(pts, params, s):
    s %= 1.0
    for i in range(len(pts) - 1, -1, -1):
        if s >= params[i] - 1e-9:
            end = params[i + 1] if i + 1 < len(pts) else 1.0
            span = end - params[i]
            t = (s - params[i]) / span if span > 1e-9 else 0.0
            return lerp(pts[i], pts[(i + 1) % len(pts)], max(0.0, min(1.0, t)))
    return pts[0]


def correspond(src, dst):
    """Two point lists of equal length that trace `src` and `dst` exactly,
    keeping the corners of both, matched so that points travel least."""
    if area(src) * area(dst) < 0:
        dst = [dst[0]] + dst[:0:-1]
    ps, pd = arc_params(src), arc_params(dst)
    cs, cd = centroid(src), centroid(dst)
    probes = [i / 40 for i in range(40)]
    base = [add(point_at(src, ps, s), mul(cs, -1)) for s in probes]

    def cost(offset):
        return sum(math.dist(a, add(point_at(dst, pd, s + offset), mul(cd, -1))) ** 2
                   for a, s in zip(base, probes))

    offset = min((i / 80 for i in range(80)), key=cost)
    stops = sorted(set(round(s, 6) for s in ps) | set(round((s - offset) % 1.0, 6) for s in pd))
    return ([point_at(src, ps, s) for s in stops],
            [point_at(dst, pd, s + offset) for s in stops])


def spring(t, zeta=0.46, omega=23.0):
    """Underdamped step response: 0 at t=0, overshoots 1, settles at 1."""
    if t <= 0:
        return 0.0
    wd = omega * math.sqrt(1 - zeta * zeta)
    return 1 - math.exp(-zeta * omega * t) * (
        math.cos(wd * t) + zeta * omega / wd * math.sin(wd * t))


# milliseconds each intro frame is shown
INTRO = [16, 16, 18, 18, 20, 20, 22, 22, 24, 26, 30, 34, 40]


def intro_times():
    t, out = 0.0, []
    for ms in INTRO:
        out.append((t / 1000.0, ms))
        t += ms
    return out


# --- drawing ---------------------------------------------------------------

def rgb(hexa):
    return tuple(int(hexa[i:i + 2], 16) for i in (1, 3, 5))


def mix(a, b, t):
    t = max(0.0, min(1.0, t))
    return "#%02x%02x%02x" % tuple(round(x + (y - x) * t) for x, y in zip(rgb(a), rgb(b)))


class Drawn:
    """A part as it looks in one frame."""

    def __init__(self, part, pts, hole=None, line=None, lit=None, alpha=1.0):
        self.part, self.pts, self.hole, self.line = part, pts, hole, line
        self.lit = (0.0 if part.style == "body" else 1.0) if lit is None else lit
        self.alpha = alpha


def path(pts, close=True):
    body = " L".join(f"{x + CANVAS / 2:.2f},{y + CANVAS / 2:.2f}" for x, y in pts)
    return "M" + body + (" Z" if close else "")


def svg(drawn, pal):
    defs, body = [], []

    def colour(d, index):
        style = d.part.style if d.part.style != "body" else "lit"
        return mix(pal[STYLES["body"][index]], pal[STYLES[style][index]], d.lit)

    def shape_path(d):
        return path(d.pts) + (" " + path(d.hole) if d.hole else "")

    for layer in sorted({d.part.layer for d in drawn}):
        group = [d for d in drawn if d.part.layer == layer and d.alpha > 0.01]
        # A soft accent halo, then a dark keyline, both under the whole layer so
        # that overlapping pieces fuse while they morph.
        for width, tone, opacity in ((8.0, "accent", 0.10), (6.2, "accent", 0.17),
                                     (4.6, "void", 0.96)):
            for d in group:
                w = width if d.part.width else width * 0.45
                if d.line:
                    if tone == "void":
                        body.append(f'<path d="{path(d.line, False)}" fill="none" stroke="{pal[tone]}" '
                                    f'stroke-width="3.8" stroke-linecap="round" stroke-linejoin="round"/>')
                    continue
                if layer == 2 and tone != "void":
                    continue
                body.append(f'<path d="{shape_path(d)}" fill="{pal[tone]}" fill-rule="evenodd" '
                            f'stroke="{pal[tone]}" stroke-width="{w:.2f}" stroke-linejoin="round" '
                            f'opacity="{opacity * d.alpha:.3f}"/>')
        for d in group:
            if d.line:
                body.append(f'<path d="{path(d.line, False)}" fill="none" stroke="{pal["ink"]}" '
                            f'stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round" '
                            f'opacity="{d.alpha:.3f}"/>')
                continue
            n = len(defs)
            xs = [p[0] + CANVAS / 2 for p in d.pts]
            ys = [p[1] + CANVAS / 2 for p in d.pts]
            grad = (f'gradientUnits="userSpaceOnUse" x1="{min(xs):.2f}" y1="{min(ys):.2f}" '
                    f'x2="{max(xs):.2f}" y2="{max(ys):.2f}"')
            defs.append(
                f'<linearGradient id="f{n}" {grad}><stop offset="0" stop-color="{colour(d, 0)}"/>'
                f'<stop offset="1" stop-color="{colour(d, 1)}"/></linearGradient>'
                f'<linearGradient id="r{n}" {grad}><stop offset="0" stop-color="{colour(d, 2)}"/>'
                f'<stop offset="0.55" stop-color="{mix(colour(d, 2), colour(d, 3), 0.45)}"/>'
                f'<stop offset="1" stop-color="{colour(d, 3)}"/></linearGradient>'
                f'<clipPath id="c{n}"><path d="{shape_path(d)}" clip-rule="evenodd"/></clipPath>')
            body.append(f'<g opacity="{d.alpha:.3f}">')
            body.append(f'<path d="{shape_path(d)}" fill="url(#f{n})" fill-rule="evenodd"/>')
            if d.part.facet:
                # One half of the piece catches the light, split down its spine.
                c = centroid(d.pts)
                a, side = (0.7071, 0.7071), (0.7071, -0.7071)
                half = [add(c, mul(a, -48)), add(c, mul(a, 48)),
                        add(add(c, mul(a, 48)), mul(side, 48)),
                        add(add(c, mul(a, -48)), mul(side, 48))]
                body.append(f'<path d="{path(half)}" fill="{colour(d, 4)}" opacity="0.55" '
                            f'clip-path="url(#c{n})"/>')
            if d.part.width:
                body.append(f'<path d="{shape_path(d)}" fill="none" stroke="url(#r{n})" '
                            f'stroke-width="{d.part.width}" stroke-linejoin="miter" '
                            f'stroke-miterlimit="3"/>')
            body.append("</g>")
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{CANVAS:.0f}" height="{CANVAS:.0f}" '
            f'viewBox="0 0 {CANVAS:.0f} {CANVAS:.0f}"><defs>{"".join(defs)}</defs>{"".join(body)}</svg>')


# --- animations ------------------------------------------------------------

def rest(parts):
    return [Drawn(p, p.pts, p.hole, p.line) for p in parts]


def squash(pts, amount):
    """Squash along the spearhead's axis and widen across it, about the tip."""
    out = []
    for x, y in pts:
        u, v = (x + y) * 0.7071, (x - y) * 0.7071
        u, v = u * (1 - amount), v * (1 + amount * 0.85)
        out.append(((u + v) * 0.7071, (u - v) * 0.7071))
    return out


def pulse(t):
    return math.sin(t * 24.0) * math.exp(-t * 11.0)


def home_frames():
    """Back to the spearhead: starts at rest (compositors use frame 0 as the
    still image), recoils, springs past and settles."""
    parts = default_parts()
    frames = []
    for t, ms in intro_times():
        amount = 0.42 * pulse(t)
        flash = 0.55 * math.exp(-((t - 0.06) / 0.05) ** 2) if t else 0.0
        frames.append(([Drawn(p, squash(p.pts, amount), lit=flash) for p in parts], ms))
    frames.append((rest(parts), HOLD_MS))
    return frames


def jelly(pts, wobble):
    """Stretch wider than tall on the way past, and the reverse on the way back."""
    return [(x * (1 + wobble * 1.25), y * (1 + wobble * 0.55)) for x, y in pts]


def morph_frames(parts):
    pairs = {}
    for i, part in enumerate(parts):
        if part.grow == "morph":
            pairs[i] = correspond(HOME, part.pts)

    frames = []
    landed = False
    for t, ms in intro_times():
        p = spring(t)
        landed = landed or p >= 1.0
        # The outline morphs until it first arrives. The spring's overshoot then
        # moves the finished shape, so it bounces like jelly without distorting.
        m = 1.0 if landed else p
        wobble = p - 1.0 if landed else 0.0
        late = spring(t - 0.07, 0.42, 27.0)   # pops follow the body
        drawn = []
        for i, part in enumerate(parts):
            if part.grow == "morph":
                src, dst = pairs[i]
                pts = jelly([lerp(a, b, m) for a, b in zip(src, dst)], wobble)
                if part.pts is HOME:
                    pts = squash(part.pts, 0.34 * pulse(t))
                hole = None
                if part.hole:
                    seed = centroid(HOME)
                    hole = jelly([lerp(seed, q, m) for q in part.hole], wobble)
                lit = (0.0 if part.style == "body" else 1.0) * min(1.0, t / 0.12)
                drawn.append(Drawn(part, pts, hole, lit=lit))
            elif late > 0.02:
                # Glyphs scale about the middle of their group, not their own.
                c = BADGE if centroid(part.pts)[0] > 12 else (0.0, 0.0)
                drawn.append(Drawn(
                    part, scale(part.pts, late, c),
                    scale(part.hole, late, c) if part.hole else None,
                    scale(part.line, late, c) if part.line else None,
                    alpha=min(1.0, late * 1.6)))
        frames.append((drawn, ms))
    frames.append((rest(parts), HOLD_MS))
    return frames


def back_ease(t, over=1.3):
    """Ease in and out, overshooting a little at both ends."""
    c = over * 1.525
    if t < 0.5:
        return ((2 * t) ** 2 * ((c + 1) * 2 * t - c)) / 2
    return ((2 * t - 2) ** 2 * ((c + 1) * (2 * t - 2) + c) + 2) / 2


def spin_frames(make, steps=16, ms=32):
    """Morph in, then turn a third at a time with a bounce at each stop."""
    intro = morph_frames(make(0.0))[:-1]
    cycle = [(rest(make(120.0 * back_ease(i / steps))), ms) for i in range(steps)]
    return intro, cycle


def animation(name):
    """Frames of one cursor as a list of (drawn parts, milliseconds)."""
    if name == "default":
        return home_frames()
    if name in ("wait", "progress"):
        intro, cycle = spin_frames(wait_parts if name == "wait" else progress_parts)
        return intro + cycle * SPIN_REPEATS
    return morph_frames(SHAPES[name][0]())
