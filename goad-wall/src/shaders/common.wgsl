// Shared by every Goad-OS live wallpaper. All drawing is done in the 1920x1080 space of the SVG
// sources in wallpapers/svg, scaled to cover the output (the "cover" mode of the still images),
// so a frame at time 0 lines up with the picture it animates.
//
// Every period used by the designs divides 600 seconds and the daemon hands in the time modulo
// 600, so the animation loops without a jump and never loses float precision.

struct Globals {
    // x, y: render target in pixels, z: time in seconds (0 to 600), w: pixels per SVG unit
    view: vec4f,
    accent: vec4f,
    bright: vec4f,
    mantle: vec4f,
    base: vec4f,
    deep: vec4f,
    ink: vec4f,
    muted: vec4f,
    logo_top: vec4f,
    logo_bottom: vec4f,
    // what each design needs besides the palette, see design.rs
    params: array<vec4f, 16>,
};

@group(0) @binding(0) var<uniform> g: Globals;
// red: ink text, green: muted text, drawn once on the CPU from text.rs
@group(0) @binding(1) var text_mask: texture_2d<f32>;
@group(0) @binding(2) var text_sampler: sampler;

const W: f32 = 1920.0;
const H: f32 = 1080.0;
const TAU: f32 = 6.28318530718;
const PI: f32 = 3.14159265359;
const FLOOR: vec3f = vec3f(0.015686, 0.031373, 0.039216);

fn fmod(x: f32, y: f32) -> f32 {
    return x - y * floor(x / y);
}

// a sine that repeats every `period` seconds
fn osc(t: f32, period: f32, phase: f32) -> f32 {
    return sin(TAU * (t / period + phase));
}

// 0 to 1 over every `period` seconds
fn cycle(t: f32, period: f32, phase: f32) -> f32 {
    return fract(t / period + phase);
}

fn to_svg(frag: vec2f) -> vec2f {
    return (frag - g.view.xy * 0.5) / g.view.w + vec2f(W, H) * 0.5;
}

// coverage of a stroke `w` wide whose centre line is `d` away, both in SVG units
fn cov(d: f32, w: f32) -> f32 {
    return clamp((0.5 * w - d) * g.view.w + 0.5, 0.0, 1.0);
}

// coverage of the span lo to hi along a coordinate, with butt ends
fn span(m: f32, lo: f32, hi: f32) -> f32 {
    return clamp(min(m - lo, hi - m) * g.view.w + 0.5, 0.0, 1.0);
}

fn hash12(p: vec2f) -> f32 {
    var q = fract(vec3f(p.x, p.y, p.x) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn hash11(x: f32) -> f32 {
    var q = fract(x * 0.1031);
    q *= q + 33.33;
    q *= q + q;
    return fract(q);
}

// the vertical gradient every wallpaper sits on (build.py: backdrop)
fn sea(p: vec2f) -> vec3f {
    let q = p / vec2f(W, H);
    let d = vec2f(0.26, 1.0);
    let t = clamp(dot(q - vec2f(0.37, 0.0), d) / dot(d, d) / 0.85, 0.0, 1.0);
    return mix(g.deep.rgb, FLOOR, t);
}

// opacity of one of the accent glows
fn glow_a(p: vec2f, c: vec2f, r: vec2f, opacity: f32) -> f32 {
    return opacity * max(0.0, 1.0 - length((p - c) / r) / 0.7);
}

fn breathe(t: f32, period: f32, phase: f32, amount: f32) -> f32 {
    return 1.0 + amount * osc(t, period, phase);
}

// the thin grid of the designs: lines 1 wide at step * k + 0.5
fn grid_cov(p: vec2f, step: f32) -> f32 {
    let dx = abs(fmod(p.x - 0.5 + step * 0.5, step) - step * 0.5);
    let dy = abs(fmod(p.y - 0.5 + step * 0.5, step) - step * 0.5);
    let inside = select(0.0, 1.0, p.x < W - step * 0.5 && p.y < H - step * 0.5);
    return max(cov(dx, 1.0), cov(dy, 1.0)) * inside;
}

fn seg_d(p: vec2f, a: vec2f, b: vec2f) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
    return length(pa - ba * h);
}

fn ring_cov(p: vec2f, c: vec2f, r: f32, w: f32) -> f32 {
    return cov(abs(length(p - c) - r), w);
}

// a dashed ring: `on` long dashes every `period` along the circle, turned by `turn` of a revolution.
// The period is bent a little so a whole number of dashes fit and the ring has no seam.
fn dash_ring(p: vec2f, c: vec2f, r: f32, w: f32, on: f32, period: f32, turn: f32) -> f32 {
    let v = p - c;
    let n = max(round(TAU * r / period), 1.0);
    let u = fract(atan2(v.y, v.x) / TAU + turn);
    let per = fmod(u * n * period, period); // along the ring, from the start of a dash
    return cov(abs(length(v) - r), w) * span(per, 0.0, on);
}

// the "40 6 2 6" pattern of the outer rings
fn dash_dot_ring(p: vec2f, c: vec2f, r: f32, w: f32, turn: f32) -> f32 {
    let v = p - c;
    let n = max(round(TAU * r / 54.0), 1.0);
    let u = fract(atan2(v.y, v.x) / TAU + turn);
    let per = fmod(u * n * 54.0, 54.0);
    let on = max(span(per, 0.0, 40.0), span(per, 46.0, 48.0));
    return cov(abs(length(v) - r), w) * on;
}

// a lit point: a soft halo (build.py: dot) and a hard core
fn dot_layer(c: vec3f, p: vec2f, at: vec2f, k: vec3f, r: f32, halo: f32, strength: f32) -> vec3f {
    let d = length(p - at);
    let h = 0.28 * exp(-pow(d / (halo * 0.62 + 4.0), 2.0)) * strength;
    var o = mix(c, k, h);
    o = mix(o, k, cov(d, 2.0 * r) * min(strength, 1.0));
    return o;
}

fn text_overlay(c: vec3f, p: vec2f) -> vec3f {
    let m = textureSampleLevel(text_mask, text_sampler, p / vec2f(W, H), 0.0).rg;
    return mix(mix(c, g.ink.rgb, m.r), g.muted.rgb, m.g);
}

// the same text, for a pass that returns a premultiplied colour
fn text_premul(p: vec2f) -> vec4f {
    let m = textureSampleLevel(text_mask, text_sampler, p / vec2f(W, H), 0.0).rg;
    let a = max(m.r, m.g);
    let rgb = g.ink.rgb * m.r + g.muted.rgb * m.g * (1.0 - m.r);
    return vec4f(rgb, a);
}

// a triangle of dither noise, so the dark gradients do not band in 8 bits
fn finish(c: vec3f, frag: vec2f) -> vec4f {
    let n = hash12(frag) + hash12(frag + vec2f(17.3, 91.7)) - 1.0;
    return vec4f(clamp(c + n / 255.0, vec3f(0.0), vec3f(1.0)), 1.0);
}

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4f(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

// ---- line pass: segments drawn as capsules into a layer that keeps the strongest value ----

struct Inst {
    @location(0) a: vec4f, // p0.xy, p1.xy
    @location(1) b: vec4f, // phi0, phi1, hash, length of the whole line
    @location(2) c: vec4f, // mid.xy, opacity, colour (0 bright, 1 accent)
};

struct LineV {
    @builtin(position) pos: vec4f,
    @location(0) p: vec2f,
    @location(1) @interpolate(flat) seg: vec4f,
    @location(2) @interpolate(flat) b: vec4f,
    @location(3) @interpolate(flat) c: vec4f,
};

fn line_vertex(vi: u32, inst: Inst, a: vec2f, b: vec2f, pad: f32) -> LineV {
    var corner = array<vec2f, 6>(
        vec2f(0.0, -1.0), vec2f(1.0, -1.0), vec2f(0.0, 1.0),
        vec2f(0.0, 1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
    );
    let k = corner[vi];
    let ab = b - a;
    var dir = vec2f(1.0, 0.0);
    if (dot(ab, ab) > 1e-8) {
        dir = normalize(ab);
    }
    let nrm = vec2f(-dir.y, dir.x);
    let reach = pad + 1.5 / g.view.w;
    let p = mix(a - dir * reach, b + dir * reach, k.x) + nrm * k.y * reach;
    let px = (p - vec2f(W, H) * 0.5) * g.view.w + g.view.xy * 0.5;
    var o: LineV;
    o.pos = vec4f(px.x / g.view.x * 2.0 - 1.0, 1.0 - px.y / g.view.y * 2.0, 0.0, 1.0);
    o.p = p;
    o.seg = vec4f(a, b);
    o.b = inst.b;
    o.c = inst.c;
    return o;
}

// how far along the segment, 0 to 1, the point on it nearest to p lies
fn seg_t(p: vec2f, a: vec2f, b: vec2f) -> f32 {
    let ba = b - a;
    return clamp(dot(p - a, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
}

fn line_colour(slot: f32) -> vec3f {
    return mix(g.bright.rgb, g.accent.rgb, slot);
}

// premultiplied, for the layer that keeps the largest value of what lands on a pixel
fn line_out(rgb: vec3f, a: f32) -> vec4f {
    return vec4f(rgb * a, a);
}

// ---- compositing for the passes that lay things over the line layer (premultiplied) ----

fn over_c(dst: vec4f, color: vec3f, k: f32) -> vec4f {
    let a = clamp(k, 0.0, 1.0);
    return vec4f(color * a + dst.rgb * (1.0 - a), a + dst.a * (1.0 - a));
}

fn over_pp(dst: vec4f, src: vec4f) -> vec4f {
    return vec4f(src.rgb + dst.rgb * (1.0 - src.a), src.a + dst.a * (1.0 - src.a));
}

// the tick rule under a heading (build.py: ticks): `count` ticks every 8 units from x0, a long
// one then four short ones, standing on y. Returns opacity times coverage.
fn tick_rule(p: vec2f, x0: f32, y: f32, count: f32) -> f32 {
    let n = clamp(round((p.x - x0 - 0.5) / 8.0), 0.0, count - 1.0);
    let tx = x0 + n * 8.0 + 0.5;
    let long = fmod(n, 5.0) < 0.5;
    let h = select(4.0, 8.0, long);
    return cov(abs(p.x - tx), 1.0) * span(p.y, y - h, y) * select(0.28, 0.55, long);
}

// distance to a panel corner (build.py: bracket): `corner` is where it bends, sx and sy point
// back inside the panel
fn bracket_d(p: vec2f, corner: vec2f, sx: f32, sy: f32) -> f32 {
    let q = (p - corner) * vec2f(sx, sy);
    var d = min(seg_d(q, vec2f(0.0, 26.0), vec2f(0.0, 18.0)), seg_d(q, vec2f(18.0, 0.0), vec2f(26.0, 0.0)));
    if (q.x < 18.0 && q.y < 18.0) {
        d = min(d, abs(length(q - vec2f(18.0, 18.0)) - 18.0));
    }
    return d;
}

// signed distance to a rounded rectangle
fn rbox_d(p: vec2f, lo: vec2f, hi: vec2f, r: f32) -> f32 {
    let c = (lo + hi) * 0.5;
    let h = (hi - lo) * 0.5;
    let q = abs(p - c) - h + vec2f(r, r);
    return length(max(q, vec2f(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// the bearing of a point seen from `c`, in degrees clockwise from up, 0 to 360
fn bearing(p: vec2f, c: vec2f) -> f32 {
    let v = p - c;
    return fmod(degrees(atan2(v.x, -v.y)) + 360.0, 360.0);
}

// ---- the G of the Goad-OS logo (branding/goad-g-blue.svg), on its 1000x1000 canvas ----

var<private> LOGO_A: array<vec2f, 12> = array<vec2f, 12>(
    vec2f(356.0, 150.0), vec2f(936.0, 150.0), vec2f(756.0, 300.0), vec2f(396.0, 300.0),
    vec2f(288.0, 390.0), vec2f(244.0, 610.0), vec2f(316.0, 700.0), vec2f(610.0, 700.0),
    vec2f(430.0, 850.0), vec2f(216.0, 850.0), vec2f(64.0, 660.0), vec2f(128.0, 340.0),
);
var<private> LOGO_B: array<vec2f, 8> = array<vec2f, 8>(
    vec2f(583.0, 440.0), vec2f(848.0, 440.0), vec2f(802.0, 670.0), vec2f(586.0, 850.0),
    vec2f(486.0, 850.0), vec2f(618.0, 740.0), vec2f(651.0, 575.0), vec2f(421.0, 575.0),
);

// signed distance to a polygon, negative inside
fn poly_a(p: vec2f) -> f32 {
    var d = dot(p - LOGO_A[0], p - LOGO_A[0]);
    var s = 1.0;
    var j: i32 = 11;
    for (var i: i32 = 0; i < 12; i++) {
        let e = LOGO_A[j] - LOGO_A[i];
        let w = p - LOGO_A[i];
        let q = w - e * clamp(dot(w, e) / dot(e, e), 0.0, 1.0);
        d = min(d, dot(q, q));
        let c = vec3<bool>((p.y >= LOGO_A[i].y), (p.y < LOGO_A[j].y), (e.x * w.y > e.y * w.x));
        if (all(c) || all(!c)) {
            s = -s;
        }
        j = i;
    }
    return s * sqrt(d);
}

fn poly_b(p: vec2f) -> f32 {
    var d = dot(p - LOGO_B[0], p - LOGO_B[0]);
    var s = 1.0;
    var j: i32 = 7;
    for (var i: i32 = 0; i < 8; i++) {
        let e = LOGO_B[j] - LOGO_B[i];
        let w = p - LOGO_B[i];
        let q = w - e * clamp(dot(w, e) / dot(e, e), 0.0, 1.0);
        d = min(d, dot(q, q));
        let c = vec3<bool>((p.y >= LOGO_B[i].y), (p.y < LOGO_B[j].y), (e.x * w.y > e.y * w.x));
        if (all(c) || all(!c)) {
            s = -s;
        }
        j = i;
    }
    return s * sqrt(d);
}

// ---- the signature on the live wallpapers that have no emblem of their own ----

// the bottom right corner of the signature where its words are drawn (design.rs: signature)
const SIGNED: vec2f = vec2f(1856.0, 1024.0);

// The G with "GOAD-OS" and "DEEP CURRENT" beside it, in the bottom right corner of whatever part
// of the picture the screen shows, over a soft shade so it reads on anything. Premultiplied.
fn signature(p: vec2f) -> vec4f {
    let seen = g.view.xy / g.view.w;
    let size = clamp(min(seen.x, seen.y) / 1080.0, 0.55, 1.0);
    let corner = vec2f(W, H) * 0.5 + seen * 0.5 - vec2f(64.0, 56.0) * size;
    let q = SIGNED + (p - corner) / size;
    let away = (q - vec2f(1728.0, 1007.0)) / vec2f(150.0, 46.0);
    if (dot(away, away) > 7.0) {
        return vec4f(0.0);
    }
    var o = over_c(vec4f(0.0), FLOOR, 0.6 * exp(-dot(away, away)));

    let k = 44.0 / 700.0;
    let at = (q - vec2f(1609.8, 975.6)) / k;
    let pixels = k * size * g.view.w;
    let ga = vec2f(300.0, 700.0);
    let ta = clamp(dot(at - vec2f(250.0, 150.0), ga) / dot(ga, ga), 0.0, 1.0);
    let gb = vec2f(-200.0, 430.0);
    let tb = clamp(dot(at - vec2f(800.0, 430.0), gb) / dot(gb, gb), 0.0, 1.0);
    o = over_c(o, mix(g.logo_top.rgb, g.logo_bottom.rgb, ta), clamp(0.5 - poly_a(at) * pixels, 0.0, 1.0));
    o = over_c(o, mix(g.bright.rgb, g.accent.rgb, tb), clamp(0.5 - poly_b(at) * pixels, 0.0, 1.0));

    return over_pp(o, text_premul(q) * 0.92);
}
