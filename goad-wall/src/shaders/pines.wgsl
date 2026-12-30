// "pines": standing on the near shore of a mountain lake between two peaks, pine forest on
// either side, looking towards the equator. The sun and moon are where they really are, rising
// from behind the skyline on one side and setting on the other; the season changes the snow,
// the larches and what drifts about; and the trees, water, rain and snow follow the weather.
//
// Drawn like the other designs: dark ground, the theme's colours only, glowing edges, contour
// lines on anything solid, ringed discs and a faint grid.
//
// params (scenery.rs):
//   0  sun: degrees right of straight ahead, altitude, daylight 0..1, dawn and dusk glow 0..1
//   1  moon: degrees right, altitude, lit fraction, side of the lit limb (+1 right)
//   2  season: snow, spring, summer, autumn
//   3  weather: rain, snow, cloud, fog
//   4  wind: across (-1 left to 1 right), strength 0..1, gust phase, flutter phase
//   5  distance carried by the wind in screen widths, thunder

const HORIZON: f32 = 650.0;
// SVG units per degree across, and how high in the picture a body 75 degrees up is drawn
const AZIMUTH: f32 = 4.4;
const ZENITH: f32 = 150.0;
const SUN_R: f32 = 44.0;
const MOON_R: f32 = 36.0;

const TREES: u32 = 30u;
const FALLING: u32 = 900u;
const DRIFTING: u32 = 70u;

fn daylight() -> f32 { return g.params[0].z; }
fn dusk() -> f32 { return g.params[0].w; }
fn overcast() -> f32 { return smoothstep(0.55, 0.98, g.params[3].z); }

fn smooth01(x: f32) -> f32 {
    let t = clamp(x, 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// value noise along a line
fn noise1(x: f32) -> f32 {
    let i = floor(x);
    return mix(hash11(i + 40.0), hash11(i + 41.0), smooth01(x - i));
}

// the same with straight runs between its points, for the angular edges of rock and snow
fn facet(x: f32) -> f32 {
    let i = floor(x);
    return mix(hash11(i + 40.0), hash11(i + 41.0), x - i);
}

// value noise in the plane, repeating every `period` cells across so it can drift for ever:
// the value, and its slopes across and down, which keep contour lines the same width
fn noise_grad(p: vec2f, period: f32) -> vec3f {
    let i = floor(p);
    let f = p - i;
    let x0 = fmod(i.x, period);
    let x1 = fmod(i.x + 1.0, period);
    let u = vec2f(smooth01(f.x), smooth01(f.y));
    let du = 6.0 * f * (1.0 - f);
    let a = hash12(vec2f(x0, i.y));
    let b = hash12(vec2f(x1, i.y));
    let c = hash12(vec2f(x0, i.y + 1.0));
    let d = hash12(vec2f(x1, i.y + 1.0));
    return vec3f(
        mix(mix(a, b, u.x), mix(c, d, u.x), u.y),
        du.x * mix(b - a, d - c, u.y),
        du.y * (mix(c, d, u.x) - mix(a, b, u.x)),
    );
}

fn noise_wrap(p: vec2f, period: f32) -> f32 {
    return noise_grad(p, period).x;
}

// ---- the skyline -----------------------------------------------------------------------

struct Peak {
    x: f32,
    tall: f32,
    left: f32,
    right: f32,
}

fn peak(i: i32) -> Peak {
    if (i == 0) {
        return Peak(380.0, 385.0, 700.0, 660.0);
    }
    return Peak(1545.0, 320.0, 630.0, 660.0);
}

// height of a mountain above the water at x
fn mountain(m: Peak, x: f32) -> f32 {
    let d = x - m.x;
    let reach = select(m.right, m.left, d < 0.0);
    let t = clamp(1.0 - abs(d) / reach, 0.0, 1.0);
    let crag = (facet(x / 58.0 + m.x) - 0.5) * 34.0 + (facet(x / 21.0 + m.x) - 0.5) * 12.0;
    return max(m.tall * pow(t, 1.5) + crag * smoothstep(0.02, 0.3, t), 0.0);
}

// the low range behind them
fn far_range(x: f32) -> f32 {
    return 46.0 + 58.0 * facet(x / 150.0 + 3.0) + 16.0 * facet(x / 47.0 + 9.0);
}

// what the sun and moon come up from behind
fn skyline(x: f32) -> f32 {
    return max(max(mountain(peak(0), x), mountain(peak(1), x)), far_range(x));
}

// Where a body is drawn: by its bearing across, and by its height between the skyline there and
// the top of the picture. So it touches the skyline exactly when it really rises or sets, and
// is never hidden behind a mountain while it is up.
fn body_at(aside: f32, altitude: f32) -> vec2f {
    let x = W * 0.5 + aside * AZIMUTH;
    let ridge = HORIZON - skyline(x);
    if (altitude < 0.0) {
        return vec2f(x, ridge - altitude * 7.0);
    }
    // as high as this screen shows
    let top = max(ZENITH, H * 0.5 - g.view.y / g.view.w * 0.5 + 60.0);
    return vec2f(x, mix(ridge, top, pow(min(altitude / 75.0, 1.0), 0.8)));
}

// ---- the sky ---------------------------------------------------------------------------

fn sky_colour(p: vec2f) -> vec3f {
    let up = pow(clamp((HORIZON - p.y) / 640.0, 0.0, 1.0), 0.7);
    // dark at any hour: day only lifts it as far as the other designs' glows
    let night = mix(mix(FLOOR, g.deep.rgb, 0.85), FLOOR, up);
    let day = mix(mix(g.mantle.rgb, g.accent.rgb, 0.7), mix(g.deep.rgb, g.mantle.rgb, 0.65), up);
    var c = mix(night, day, daylight());
    c = mix(c, g.accent.rgb, glow_a(p, vec2f(W * 0.5, HORIZON), vec2f(1150.0, 360.0), 0.3 + 0.2 * daylight()));

    // dawn and dusk: a wide band of light where the sun is coming or going
    let at = vec2f(W * 0.5 + g.params[0].x * AZIMUTH, HORIZON - 90.0);
    let wide = (p - at) / vec2f(760.0, 240.0);
    let near = (p - at) / vec2f(300.0, 130.0);
    c = mix(c, g.accent.rgb, dusk() * 0.8 * exp(-dot(wide, wide)));
    c = mix(c, g.bright.rgb, dusk() * 0.6 * exp(-dot(near, near)));

    // a lid of cloud flattens it all
    let lid = mix(g.base.rgb, g.mantle.rgb, daylight());
    return mix(c, lid, overcast() * 0.75);
}

fn stars(c: vec3f, p: vec2f) -> vec3f {
    let dark = (1.0 - daylight()) * (1.0 - g.params[3].z) * (1.0 - g.params[3].w);
    if (dark <= 0.01) {
        return c;
    }
    let cell = floor(p / 34.0);
    let pick = hash12(cell + 2.0);
    if (pick < 0.84) {
        return c;
    }
    let at = (cell + 0.25 + 0.5 * vec2f(hash12(cell + 7.1), hash12(cell + 3.7))) * 34.0;
    let period = 4.0 + floor(hash12(cell + 11.0) * 4.0) * 2.0;
    let shine = (pick - 0.84) / 0.16 * (0.65 + 0.35 * osc(g.view.z, period, pick * 13.0)) * dark;
    // the brightest few are lit points with a halo, as on the other designs
    if (pick > 0.993) {
        return dot_layer(c, p, at, g.bright.rgb, 1.5, 9.0, shine);
    }
    return mix(c, g.ink.rgb, cov(length(p - at), 1.4) * shine);
}

// the four short marks of a reticle round a body
fn reticle(v: vec2f, lo: f32, hi: f32) -> f32 {
    return max(cov(abs(v.y), 1.0) * span(abs(v.x), lo, hi), cov(abs(v.x), 1.0) * span(abs(v.y), lo, hi));
}

fn moon(under: vec3f, p: vec2f) -> vec3f {
    let m = g.params[1];
    if (m.y < -3.0) {
        return under;
    }
    let at = body_at(m.x, m.y);
    let v = (p - at) / MOON_R;
    let d = length(p - at);
    if (d > 190.0) {
        return under;
    }
    let shown = mix(1.0, 0.5, daylight()) * (1.0 - overcast() * 0.92);
    var c = mix(under, g.bright.rgb, exp(-pow(d / 90.0, 2.0)) * 0.24 * m.z * shown * (1.0 - daylight()));
    let disc = clamp((MOON_R - d) * g.view.w + 0.5, 0.0, 1.0);
    // the terminator is half an ellipse across the face
    let edge = (1.0 - 2.0 * m.z) * sqrt(max(1.0 - v.y * v.y, 0.0));
    let lit = clamp((v.x * m.w - edge) * MOON_R * g.view.w + 0.5, 0.0, 1.0);
    let face = mix(g.ink.rgb, g.bright.rgb, clamp(v.y * 0.5 + 0.5, 0.0, 1.0) * 0.8);
    c = mix(c, mix(c, g.muted.rgb, 0.14), disc * shown);
    c = mix(c, face, disc * lit * shown);
    // contour lines for its seas
    let sea_d = min(length(v - vec2f(-0.28, -0.3)) - 0.3, length(v - vec2f(0.22, 0.24)) - 0.22);
    let sea = cov(abs(sea_d) * MOON_R, 1.0) + cov(abs(sea_d + 0.13) * MOON_R, 1.0);
    c = mix(c, g.accent.rgb, sea * disc * lit * shown * 0.7);
    let rim = cov(abs(d - MOON_R), 1.2) * 0.6;
    let ring = ring_cov(p, at, 56.0, 1.0) * 0.3
        + dash_ring(p, at, 76.0, 1.0, 2.0, 10.0, cycle(g.view.z, 200.0, 0.0)) * 0.2
        + reticle(p - at, 88.0, 108.0) * 0.3;
    return mix(c, g.bright.rgb, (rim + ring) * shown * (1.0 - daylight() * 0.7) * (0.35 + 0.65 * m.z));
}

fn sun_disc(under: vec3f, p: vec2f) -> vec3f {
    let s = g.params[0];
    if (s.y < -7.0) {
        return under;
    }
    let at = body_at(s.x, s.y);
    let d = length(p - at);
    let shown = 1.0 - overcast() * 0.94;
    let breathing = breathe(g.view.z, 10.0, 0.0, 0.08);
    var c = mix(under, g.bright.rgb, exp(-pow(d / (110.0 * breathing), 2.0)) * 0.36 * shown);
    // fading towards its foot, like the moon over the swell
    let down = clamp((p.y - at.y + SUN_R) / (2.0 * SUN_R), 0.0, 1.0);
    let face = mix(g.logo_top.rgb, mix(g.bright.rgb, g.accent.rgb, down), smooth01(down * 1.3));
    c = mix(c, face, clamp((SUN_R - d) * g.view.w + 0.5, 0.0, 1.0) * shown * mix(1.0, 0.7, down));
    // slits across the lower half
    let slit = step(0.56, down) * step(fract(down * 11.0), (down - 0.5) * 0.9);
    c = mix(c, under, slit * clamp((SUN_R - d) * g.view.w + 0.5, 0.0, 1.0) * 0.8 * shown);
    let ring = ring_cov(p, at, 66.0, 1.2) * 0.55 * breathing
        + dash_ring(p, at, 90.0, 1.2, 2.0, 10.0, cycle(g.view.z, 150.0, 0.0)) * 0.42
        + dash_dot_ring(p, at, 118.0, 1.0, cycle(g.view.z, 300.0, 0.0)) * 0.24
        + reticle(p - at, 100.0, 140.0) * 0.55;
    return mix(c, g.bright.rgb, ring * shown);
}

// cloud as stretched contour maps, carried by the wind
fn clouds(under: vec3f, p: vec2f) -> vec3f {
    let cover = g.params[3].z;
    if (cover <= 0.03 || p.y > 520.0) {
        return under;
    }
    var c = under;
    let t = g.view.z;
    for (var i: i32 = 0; i < 3; i++) {
        let k = f32(i);
        let centre = 120.0 + 105.0 * k;
        let away = abs(p.y - centre);
        if (away >= 190.0) {
            continue;
        }
        let drift = g.params[5].x * (0.5 + 0.25 * k) + t / 600.0 * (1.0 + k);
        let cells = 4.0 + 2.0 * k;
        let tall = 52.0 - 7.0 * k;
        let q = vec2f((p.x / W - drift + 0.37 * k) * cells, p.y / tall);
        let a = noise_grad(q, cells);
        let b = noise_grad(q * vec2f(4.0, 1.5) + 5.0, cells * 4.0);
        let n = 0.78 * a.x + 0.22 * b.x;
        let s = clamp((away - 60.0) / 130.0, 0.0, 1.0);
        let band = 1.0 - smooth01(s);
        let level = n * band - mix(0.84, 0.2, cover);
        // the slope of `level` across the picture, so its contours are lines of even width
        let fall = -6.0 * s * (1.0 - s) / 130.0 * sign(p.y - centre);
        let slope = vec2f(
            (0.78 * a.y + 0.88 * b.y) * cells / W * band,
            (0.78 * a.z + 0.33 * b.z) / tall * band + n * fall,
        );
        let steep = max(length(slope), 0.002);
        let fill = mix(mix(g.base.rgb, g.mantle.rgb, 0.5), g.mantle.rgb, daylight());
        c = mix(c, fill, smoothstep(0.0, 0.03, level) * 0.55);
        var lines = 0.0;
        for (var j: i32 = 0; j < 4; j++) {
            let iso = f32(j) * 0.075;
            lines = max(lines, cov(abs(level - iso) / steep, 1.1) * (0.46 - 0.09 * f32(j)));
        }
        let ink = mix(g.bright.rgb, g.logo_bottom.rgb, dusk() * 0.6);
        c = mix(c, ink, lines * mix(0.65, 1.0, daylight()) * (1.0 - 0.45 * overcast()));
    }
    return c;
}

// ---- land ------------------------------------------------------------------------------

fn mountains(under: vec3f, p: vec2f) -> vec3f {
    // nothing of them reaches this high
    if (p.y < HORIZON - 440.0) {
        return under;
    }
    var c = under;
    let air = sky_colour(vec2f(p.x, HORIZON - 40.0));
    let t = g.view.z;

    let back = HORIZON - far_range(p.x);
    c = mix(c, mix(air, g.base.rgb, 0.55), clamp((p.y - back) * g.view.w + 0.5, 0.0, 1.0));
    c = mix(c, g.bright.rgb, cov(abs(p.y - back), 1.0) * 0.3);

    // whichever of the sun and moon is up lights one face
    let light = select(g.params[1].x, g.params[0].x, g.params[0].y > -4.0);
    for (var i: i32 = 0; i < 2; i++) {
        let m = peak(i);
        let h = mountain(m, p.x);
        let top = HORIZON - h;
        let rise = (mountain(m, p.x + 3.0) - h) / 3.0;
        let off = (p.y - top) / sqrt(1.0 + rise * rise);
        let there = step(0.5, h);
        let inside = clamp((p.y - top) * g.view.w + 0.5, 0.0, 1.0) * there;
        if (inside <= 0.0 && off < -30.0) {
            continue;
        }
        // a soft light along the ridge, against the sky
        c = mix(c, g.bright.rgb, exp(min(off, 0.0) / 9.0) * 0.13 * (1.0 - inside) * smoothstep(4.0, 60.0, h));

        // the spur running down from the summit divides the two faces
        let down = p.y - (HORIZON - m.tall);
        let spur = m.x + 0.22 * down + (facet(down / 40.0 + m.x) - 0.5) * 56.0 * smooth01(down / 90.0);
        let left_face = p.x < spur;
        let lit = select(0.0, 1.0, left_face == (light < 0.0));
        let depth = clamp(down / m.tall, 0.0, 1.0);

        var rock = mix(mix(g.base.rgb, g.mantle.rgb, 0.45), mix(g.base.rgb, FLOOR, 0.55), depth);
        rock = mix(rock, g.mantle.rgb, daylight() * 0.4 * (1.0 - depth * 0.7));
        rock = mix(rock, g.accent.rgb, lit * (0.12 + 0.16 * dusk()) * (1.0 - depth));
        rock *= mix(0.82, 1.06, lit);

        // snow: a small cap in summer, most of the mountain in deep winter
        let winter = g.params[2].x;
        let reach = mix(0.2, 0.62, winter) - 0.11 * g.params[2].z;
        let along = abs(p.x - spur) - 0.45 * down + select(0.0, 977.0, left_face);
        let line = m.tall * reach * (0.8 + 0.34 * facet(along / 44.0 + 5.0)) + 14.0 * (facet(along / 17.0 + 2.0) - 0.5);
        let snow = clamp((line - down) * g.view.w * 0.6 + 0.5, 0.0, 1.0);
        var white = mix(mix(g.base.rgb, g.muted.rgb, 0.4), mix(g.mantle.rgb, g.muted.rgb, 0.8), daylight());
        white = mix(white, g.bright.rgb, dusk() * 0.35 * lit);
        rock = mix(rock, mix(mix(white, rock, 0.55), white, lit), snow);

        // contour lines, every fourth one stronger, like the trench
        let n = noise_grad(vec2f(p.x / 120.0 + f32(i) * 17.0, p.y / 70.0), 64.0);
        let field = (p.y - HORIZON + 0.4 * m.tall + 0.6 * h) / 23.0 + 2.2 * n.x;
        let slope = vec2f(0.6 * rise / 23.0 + 2.2 * n.y / 120.0, 1.0 / 23.0 + 2.2 * n.z / 70.0);
        let index = floor(field + 0.5);
        let major = step(fmod(index, 4.0), 0.5);
        let line_cov = cov(abs(field - index) / max(length(slope), 0.02), 1.0);
        let strength = (0.14 + 0.16 * major) * (1.0 - 0.75 * smooth01((depth - 0.4) / 0.6));
        rock = mix(rock, mix(g.bright.rgb, g.ink.rgb, snow), line_cov * strength * (1.0 + snow * 0.8));
        // the edge of the snow and the spur are drawn too
        rock = mix(rock, g.ink.rgb, cov(abs(down - line), 1.2) * 0.4 * step(0.0, down));
        rock = mix(rock, g.bright.rgb, cov(abs(p.x - spur), 1.0) * 0.34 * step(0.0, down) * (1.0 - depth));
        c = mix(c, rock, inside);

        // light slides along the ridge
        let glint = 1.0 + 0.6 * max(0.0, osc(t, 20.0, p.x / 1100.0 + f32(i) * 0.43));
        let edge = (0.52 + 0.22 * lit + 0.2 * dusk()) * glint;
        c = mix(c, g.bright.rgb, cov(abs(off), 1.5) * there * min(edge, 1.0));
    }
    return c;
}

// a row of small bushy pines along the far shore, `wide` apart and about `tall` high: how far
// inside their outline a point is, negative outside
fn tree_row(p: vec2f, base: f32, wide: f32, tall: f32, seed: f32) -> f32 {
    let up = base - p.y;
    if (up > tall * 1.8) {
        return -100.0;
    }
    // a solid foot, so no water shows between the trunks
    var sd = tall * 0.2 - up;
    let cell = floor(p.x / wide);
    for (var j: i32 = -1; j <= 1; j++) {
        let i = cell + f32(j);
        let x = (i + 0.5 + 0.6 * (hash11(i + seed) - 0.5)) * wide;
        let h = tall * (0.6 + 0.9 * hash11(i + seed + 7.0)) * (0.8 + 0.4 * noise1(x / 130.0 + seed));
        let f = up / h;
        if (f < 0.0 || f > 1.0) {
            continue;
        }
        let bend = (g.params[4].x * 0.14 + g.params[4].y * 0.07 * sin(g.params[4].z - x / 190.0)) * h * f * f;
        let tier = fract((1.0 - f) * 4.0);
        let half = wide * 1.02 * pow(1.0 - f, 0.85) * (0.56 + 0.44 * tier);
        sd = max(sd, half - abs(p.x - x - bend));
    }
    return sd;
}

fn far_forest(under: vec3f, p: vec2f) -> vec3f {
    if (p.y < HORIZON - 160.0) {
        return under;
    }
    // taller towards the sides, low where the sun comes to the water
    let side = smoothstep(80.0, 760.0, abs(p.x - W * 0.5));
    let snow = g.params[2].x;
    let air = sky_colour(vec2f(p.x, HORIZON - 20.0));
    var back = mix(mix(g.base.rgb, FLOOR, 0.3), air, 0.22);
    back = mix(back, g.muted.rgb, snow * 0.1);
    var front = mix(g.base.rgb, FLOOR, 0.65);
    front = mix(front, g.muted.rgb, snow * 0.05);
    let a = tree_row(p, HORIZON - 7.0, 13.0, 20.0 + 36.0 * side, 3.0);
    var c = mix(under, back, clamp(a * g.view.w + 0.5, 0.0, 1.0));
    c = mix(c, g.bright.rgb, cov(abs(a), 1.1) * 0.24);
    let b = tree_row(p, HORIZON + 1.0, 18.0, 10.0 + 38.0 * side, 31.0);
    c = mix(c, front, clamp(b * g.view.w + 0.5, 0.0, 1.0));
    return mix(c, g.bright.rgb, cov(abs(b), 1.1) * 0.3);
}

// everything above the water line, which the lake also reflects; `grid` 0 leaves the grid out
fn above(p: vec2f, grid: f32) -> vec3f {
    var c = sky_colour(p);
    c = mix(c, g.bright.rgb, grid_cov(p, 48.0) * 0.034 * grid);
    c = stars(c, p);
    c = moon(c, p);
    c = sun_disc(c, p);
    c = clouds(c, p);
    c = mountains(c, p);
    return far_forest(c, p);
}

// ---- the lake and the near shore -------------------------------------------------------

// how much of the bottom of the picture a wide screen cuts off, which the foreground moves up by
fn cropped() -> f32 {
    return max(H * 0.5 - g.view.y / g.view.w * 0.5, 0.0);
}

// the near bank, and the same without its ragged edge
fn bank(x: f32) -> f32 {
    return 958.0 - 128.0 * smoothstep(140.0, 900.0, abs(x - W * 0.5)) - 0.8 * cropped();
}

fn shore(x: f32) -> f32 {
    return bank(x) + (facet(x / 62.0) - 0.5) * 16.0 + (facet(x / 21.0) - 0.5) * 5.0;
}

// broken streaks of light on the water under something bright
fn glitter(p: vec2f, x: f32, strength: f32) -> f32 {
    let down = p.y - HORIZON;
    let row = floor(down / 8.0);
    let spread = 18.0 + down * 0.34 + 60.0 * g.params[4].y;
    let pick = hash11(row + 3.0);
    let centre = x + (pick - 0.5) * spread + 9.0 * osc(g.view.z, 8.0, pick * 5.0);
    let half = 6.0 + 32.0 * hash11(row + 19.0);
    let line = cov(abs(down - (row + 0.5) * 8.0), 1.6) * span(p.x, centre - half, centre + half);
    let shimmer = 0.55 + 0.45 * osc(g.view.z, 5.0, hash11(row + 41.0));
    return line * shimmer * strength * (1.0 - smoothstep(60.0, 320.0, down) * 0.7);
}

// thin crests rolling over the water, closer together with distance, as on the swell
fn crests(p: vec2f) -> f32 {
    let d = p.y - HORIZON;
    if (d < 6.0) {
        return 0.0;
    }
    let t = g.view.z;
    let k = floor(pow((d - 3.0) / 7.0, 0.625));
    var a = 0.0;
    for (var j: i32 = -1; j <= 1; j++) {
        let r = k + f32(j);
        if (r < 1.0) {
            continue;
        }
        let rough = (0.5 + 0.22 * r) * (1.0 + 1.8 * g.params[4].y + 0.6 * g.params[3].x);
        let long = 34.0 + 13.0 * r;
        let phi = TAU * hash11(r + 5.0) + TAU * g.params[5].x * 4.0 * sign(g.params[4].x + 0.001);
        let y = 3.0 + 7.0 * pow(r, 1.6) + rough * (sin(p.x / long + phi + TAU * t / 10.0)
            + 0.45 * sin(p.x / (long * 0.43) - TAU * t / 6.0 + phi * 2.0));
        let glint = 1.0 + 0.9 * max(0.0, osc(t, 20.0, p.x / 700.0 + r * 0.137));
        let op = (0.07 + 0.15 * (1.0 - min(abs(r / 14.0 - 0.45), 1.0))) * glint;
        a = max(a, cov(abs(d - y), 0.9 + 0.05 * r) * op);
    }
    return a;
}

// the rings rain makes, squashed by looking along the water
fn rings(p: vec2f) -> f32 {
    let rain = g.params[3].x;
    // every other row is shifted, so they do not fall in a grid
    let row = floor(p.y / 22.0);
    let x = p.x + 64.0 * hash11(row + 2.0);
    let cell = vec2f(floor(x / 64.0), row);
    let pick = hash12(cell + 13.0);
    if (pick > rain * 0.45) {
        return 0.0;
    }
    let age = cycle(g.view.z, 1.5, hash12(cell + 29.0));
    let at = (cell + vec2f(0.3 + 0.4 * hash12(cell + 5.0), 0.5)) * vec2f(64.0, 22.0);
    let q = (vec2f(x, p.y) - at) * vec2f(1.0, 2.8);
    return cov(abs(length(q) - 3.0 - 24.0 * age), 1.4) * (1.0 - age);
}

fn lake(p: vec2f) -> vec3f {
    let down = p.y - HORIZON;
    let t = g.view.z;
    let rough = 1.2 + 6.0 * g.params[4].y + 3.0 * g.params[3].x;
    let near = smooth01(down / 240.0);
    let ripple = (sin(p.y * 0.34 + TAU * t / 4.0 + noise1(p.x / 90.0) * 4.0)
        + 0.6 * sin(p.y * 0.13 - TAU * t / 6.0 + p.x / 70.0)) * rough * (0.2 + near);
    let mirrored = vec2f(p.x + ripple, HORIZON - down * 1.04 - abs(ripple) * 0.4);
    var c = above(mirrored, 0.0);
    c = mix(c, mix(g.base.rgb, FLOOR, 0.6), 0.34 + 0.5 * near);
    c = mix(c, g.bright.rgb, crests(p) * (1.0 + 0.3 * daylight()));

    let sun = g.params[0];
    if (sun.y > -1.0) {
        let low = 1.0 - clamp(sun.y / 55.0, 0.0, 0.8);
        c = mix(c, g.bright.rgb, glitter(p, body_at(sun.x, sun.y).x, 0.85 * low) * (1.0 - overcast()));
    }
    let m = g.params[1];
    if (m.y > 0.0) {
        c = mix(c, g.ink.rgb, glitter(p, body_at(m.x, m.y).x, 0.55 * m.z * (1.0 - daylight())) * (1.0 - overcast()));
    }
    c = mix(c, g.ink.rgb, rings(p) * 0.34);
    c = mix(c, g.bright.rgb, cov(abs(down - 1.0), 1.2) * 0.55);

    // in deep winter ice creeps out from the bank, in angular plates
    let ice = smoothstep(0.35, 0.9, g.params[2].x);
    if (ice > 0.0) {
        let edge = shore(p.x) - p.y - ice * (5.0 + 22.0 * facet(p.x / 47.0 + 2.0) + 8.0 * facet(p.x / 17.0));
        let frozen = clamp(-edge * g.view.w * 0.5 + 0.5, 0.0, 1.0);
        let sheet = mix(mix(g.base.rgb, g.muted.rgb, 0.2), mix(g.mantle.rgb, g.muted.rgb, 0.6), daylight());
        c = mix(c, sheet, frozen * 0.7);
        c = mix(c, g.ink.rgb, cov(abs(edge), 1.2) * 0.55 * ice);
        c = mix(c, g.ink.rgb, cov(abs(edge + 9.0), 1.0) * 0.18 * ice);
    }
    return c;
}

// tufts along the bank, leaning with the wind
fn grass(p: vec2f) -> f32 {
    let cell = floor(p.x / 7.0);
    var k = 0.0;
    for (var j: i32 = -2; j <= 2; j++) {
        let i = cell + f32(j);
        let x = (i + hash11(i + 61.0)) * 7.0;
        let foot = shore(x) + 6.0 + 10.0 * hash11(i + 17.0);
        let tall = 9.0 + 22.0 * hash11(i + 5.0) * noise1(x / 90.0);
        let f = (foot - p.y) / tall;
        if (f < 0.0 || f > 1.0) {
            continue;
        }
        let lean = (hash11(i + 9.0) - 0.5) * 0.5 + g.params[4].x * 0.9
            + (0.05 + 0.3 * g.params[4].y) * sin(g.params[4].w * 2.0 + x / 60.0);
        k = max(k, cov(abs(p.x - x - lean * tall * f * f), 1.6 * (1.0 - f * 0.7)));
    }
    return k;
}

fn ground(under: vec3f, p: vec2f) -> vec3f {
    let top = shore(p.x);
    if (p.y < top - 40.0) {
        return under;
    }
    let season = g.params[2];
    let depth = clamp((p.y - bank(p.x)) / 180.0, 0.0, 1.0);
    var soil = mix(mix(g.base.rgb, FLOOR, 0.45), FLOOR, depth);
    soil = mix(soil, g.base.rgb, daylight() * 0.55 * (1.0 - depth * 0.6));
    let lie = max(season.x, g.params[3].y * 0.6);
    let drift = mix(mix(g.base.rgb, g.muted.rgb, 0.3), mix(g.mantle.rgb, g.muted.rgb, 0.65), daylight());
    soil = mix(soil, mix(drift, soil, smooth01(depth * 1.2) * 0.85), smoothstep(0.02, 0.6, lie));

    // the lie of the land in contour lines
    let n = noise_grad(vec2f(p.x / 140.0, p.y / 46.0), 64.0);
    let rise = (bank(p.x + 3.0) - bank(p.x)) / 3.0;
    let field = (p.y - bank(p.x)) / 19.0 + 1.7 * n.x;
    let slope = vec2f(-rise / 19.0 + 1.7 * n.y / 140.0, 1.0 / 19.0 + 1.7 * n.z / 46.0);
    let line = cov(abs(field - floor(field + 0.5)) / max(length(slope), 0.02), 1.0);
    soil = mix(soil, mix(g.bright.rgb, g.ink.rgb, lie), line * (0.11 + 0.1 * lie) * (1.0 - depth * 0.7));

    // flowers in spring
    let cell = floor(p / 19.0);
    let at = (cell + 0.2 + 0.6 * vec2f(hash12(cell + 3.0), hash12(cell + 8.0))) * 19.0;
    soil = mix(soil, g.logo_bottom.rgb, cov(length(p - at), 3.0) * step(0.9, hash12(cell + 21.0))
        * season.y * (0.3 + 0.5 * daylight()) * (1.0 - depth));

    var c = mix(under, soil, clamp((p.y - top) * g.view.w + 0.5, 0.0, 1.0));
    let off = abs(p.y - top);
    c = mix(c, g.bright.rgb, exp(-off / 6.0) * 0.12);
    c = mix(c, g.bright.rgb, cov(off, 1.4) * 0.62);
    let blades = mix(g.base.rgb, g.accent.rgb, 0.35 + 0.35 * season.y + 0.2 * season.z + 0.45 * season.w);
    return mix(c, blades, grass(p) * (1.0 - 0.8 * season.x) * (1.0 - depth));
}

// when thunder is about, a strike every so often: how bright it is now, and which one
fn strike() -> vec2f {
    let slot = floor(g.view.z / 5.0);
    if (hash11(slot + 71.0) > g.params[5].y * 0.55) {
        return vec2f(0.0, slot);
    }
    let since = g.view.z - slot * 5.0 - 2.0 * hash11(slot + 5.0);
    if (since < 0.0) {
        return vec2f(0.0, slot);
    }
    return vec2f(min(exp(-since * 9.0) + 0.8 * exp(-abs(since - 0.24) * 16.0), 1.0), slot);
}

@fragment
fn fs_back(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = to_svg(frag.xy);
    var c: vec3f;
    if (p.y < HORIZON) {
        c = above(p, 1.0);
    } else if (p.y < shore(p.x) + 2.0) {
        c = lake(p);
    } else {
        c = vec3f(0.0);
    }
    c = ground(c, p);

    // mist lying on the water: fog, and a little on autumn mornings and in rain
    let fog = g.params[3].w;
    let haze = mix(mix(g.mantle.rgb, g.muted.rgb, 0.2), mix(g.mantle.rgb, g.muted.rgb, 0.75), daylight());
    let low = fog * 0.7 + g.params[2].w * 0.2 + g.params[3].x * 0.14 + g.params[3].y * 0.14;
    let waft = 0.65 + 0.7 * noise_wrap(vec2f(p.x / 240.0 - g.view.z / 37.5, p.y / 40.0), 16.0);
    c = mix(c, haze, clamp(low * waft * exp(-pow((p.y - HORIZON - 6.0) / 62.0, 2.0)), 0.0, 0.9));
    c = mix(c, haze, fog * 0.45);

    let flash = strike();
    if (flash.x > 0.0) {
        c += g.ink.rgb * flash.x * 0.22 * (1.0 - smoothstep(HORIZON - 200.0, H, p.y) * 0.7);
        let x = 420.0 + 1080.0 * hash11(flash.y + 33.0)
            + (facet(p.y / 38.0 + flash.y) - 0.5) * 120.0 + (facet(p.y / 9.0 + flash.y) - 0.5) * 22.0;
        if (p.y < HORIZON - skyline(p.x)) {
            let d = abs(p.x - x);
            c = mix(c, g.logo_top.rgb, (cov(d, 2.6) + 0.35 * exp(-d * d / 220.0)) * flash.x);
        }
    }
    return finish(c, frag.xy);
}

// ---- what stands and falls in front ----------------------------------------------------

struct Thing {
    @builtin(position) pos: vec4f,
    // where in the thing, in SVG units
    @location(0) at: vec2f,
    @location(1) @interpolate(flat) kind: u32,
    @location(2) @interpolate(flat) a: vec4f,
    @location(3) @interpolate(flat) b: vec4f,
};

const TREE: u32 = 0u;
const RAIN: u32 = 1u;
const SNOW: u32 = 2u;
const FIREFLY: u32 = 3u;
const LEAF: u32 = 4u;
const SIGNATURE: u32 = 5u;

fn corner(vi: u32) -> vec2f {
    var k = array<vec2f, 6>(
        vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(-1.0, 1.0),
        vec2f(-1.0, 1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
    );
    return k[vi];
}

fn clip_of(p: vec2f) -> vec4f {
    let px = (p - vec2f(W, H) * 0.5) * g.view.w + g.view.xy * 0.5;
    return vec4f(px.x / g.view.x * 2.0 - 1.0, 1.0 - px.y / g.view.y * 2.0, 0.0, 1.0);
}

fn nothing() -> Thing {
    var o: Thing;
    o.pos = vec4f(2.0, 2.0, 0.0, 1.0);
    return o;
}

// The forest on either bank, placed by hand, the farthest drawn first: how far in from the
// edge, how far down the bank from the water, and how tall. As on real ground, a tree grows on
// screen the further down it stands, so the nearest tower out of the frame and close it in.
fn stand(k: u32) -> vec3f {
    var t = array<vec3f, 15>(
        vec3f(396.0, 12.0, 112.0), vec3f(108.0, 14.0, 168.0), vec3f(462.0, 16.0, 82.0),
        vec3f(206.0, 16.0, 196.0), vec3f(296.0, 18.0, 144.0), vec3f(14.0, 22.0, 226.0),
        vec3f(346.0, 26.0, 98.0), vec3f(262.0, 62.0, 224.0), vec3f(356.0, 80.0, 124.0),
        vec3f(168.0, 100.0, 350.0), vec3f(-10.0, 150.0, 560.0), vec3f(300.0, 178.0, 196.0),
        vec3f(196.0, 215.0, 540.0), vec3f(58.0, 300.0, 900.0), vec3f(258.0, 330.0, 240.0),
    );
    return t[k];
}

// the half width of a tree's lowest boughs: giants are a little slimmer for their height
fn spread(tall: f32) -> f32 {
    return tall * mix(0.39, 0.28, smooth01((tall - 250.0) / 600.0));
}

// `at` is measured from the foot of the trunk; a is height, seed, nearness and x; b is how far
// the tip leans, which of seven it is, and the height of its foot
fn tree(vi: u32, i: u32) -> Thing {
    let n = f32(i);
    let right = (i & 1u) == 1u;
    let seed = hash11(n + 3.7);
    // the far bank mirrors the near one, loosely
    var place = stand(i / 2u);
    if (right) {
        place += vec3f(56.0 * (hash11(n + 11.0) - 0.5), 0.0, place.z * 0.2 * (hash11(n + 19.0) - 0.5));
    }
    let near = clamp(place.y / 260.0, 0.0, 1.0);
    let x = select(place.x, W - place.x, right);
    let foot = min(shore(x) + place.y, 1190.0 - cropped());
    let tall = place.z;

    // a giant gives less to the same wind
    let wind = g.params[4];
    let gust = sin(wind.z - x / 230.0 + seed * 1.8);
    let lean = (wind.x * (0.085 + 0.035 * gust) + wind.y * 0.032 * sin(wind.z * 2.0 + seed * 9.0)
        + 0.004 * osc(g.view.z, 6.0, seed)) * tall * (1.0 - 0.55 * smooth01((tall - 250.0) / 700.0));

    let k = corner(vi);
    // narrowing towards the top like the tree, so less empty air is shaded
    let half = spread(tall) * mix(0.6, 1.45, k.y * 0.5 + 0.5) + abs(lean) + 4.0;
    let below = spread(tall) * 0.3 + 6.0;
    let local = vec2f(k.x * half, mix(-tall - 4.0, below, k.y * 0.5 + 0.5));
    var o: Thing;
    o.pos = clip_of(vec2f(x, foot) + local);
    o.at = local;
    o.kind = TREE;
    o.a = vec4f(tall, seed, near, x);
    o.b = vec4f(lean, f32(i % 7u), foot, 0.0);
    return o;
}

// rain or snow, carried by the wind; a whole number of 64ths keeps the loop seamless
fn falling(vi: u32, i: u32) -> Thing {
    let n = f32(i);
    let rain = g.params[3].x;
    let snow = g.params[3].y;
    let amount = max(rain, snow);
    if (hash11(n + 101.0) > amount) {
        return nothing();
    }
    let is_snow = hash11(n + 7.0) * (rain + snow) < snow;
    let near = hash11(n + 77.1);
    let seed = vec2f(hash11(n + 1.7), hash11(n + 31.3));
    let pace = (48.0 + floor(near * 64.0)) / 64.0;
    let room = vec2f(W + 320.0, H + 120.0);
    let t = g.view.z;
    var k = corner(vi);
    var o: Thing;
    var p: vec2f;
    if (is_snow) {
        let turns = 45.0 + floor(near * 45.0);
        p = fract(seed + vec2f(g.params[5].x * pace, t * turns / 600.0)) * room - vec2f(160.0, 60.0);
        p.x += 16.0 * osc(t, 6.0, hash11(n + 5.0)) + 8.0 * osc(t, 4.0, hash11(n + 9.0));
        let r = mix(1.0, 3.8, near * near);
        o.at = k * (r * 3.0);
        o.pos = clip_of(p + o.at);
        o.kind = SNOW;
        o.a = vec4f(r, mix(0.35, 0.9, near), 0.0, 0.0);
    } else {
        let turns = 620.0 + floor(near * 330.0);
        p = fract(seed + vec2f(g.params[5].x * pace, t * turns / 600.0)) * room - vec2f(160.0, 60.0);
        let along = normalize(vec2f(g.params[4].x * 0.55, 1.0));
        let half = 9.0 + 17.0 * near;
        let local = vec2f(k.x * 2.0, k.y * half);
        o.pos = clip_of(p + vec2f(along.y, -along.x) * local.x + along * local.y);
        o.at = local;
        o.kind = RAIN;
        o.a = vec4f(half, mix(0.18, 0.5, near), mix(0.8, 1.5, near), 0.0);
    }
    return o;
}

// fireflies on summer nights, needles off the larches in autumn, pollen on spring days
fn drifting(vi: u32, i: u32) -> Thing {
    let n = f32(i);
    let season = g.params[2];
    let dry = 1.0 - min(max(g.params[3].x, g.params[3].y) * 2.0, 1.0);
    let t = g.view.z;
    let seed = vec2f(hash11(n + 201.0), hash11(n + 231.0));
    let pick = hash11(n + 251.0);
    let fireflies = season.z * (1.0 - daylight()) * (1.0 - g.params[4].y);
    let k = corner(vi);
    var o: Thing;
    if (pick < fireflies * dry) {
        // along the banks, wandering
        let side = step(0.5, hash11(n + 261.0));
        let inward = seed.x * 640.0;
        var p = vec2f(mix(inward, W - inward, side), 800.0 + seed.y * 230.0);
        p += vec2f(30.0, 18.0) * vec2f(osc(t, 12.0, seed.y), osc(t, 10.0, seed.x));
        let glow = pow(max(osc(t, 3.0 + floor(pick * 4.0), seed.x * 3.0), 0.0), 2.0);
        o.at = k * 12.0;
        o.pos = clip_of(p + o.at);
        o.kind = FIREFLY;
        o.a = vec4f(1.8, glow * 0.95, 0.0, 0.0);
        return o;
    }
    let leaves = (season.w * 0.85 + season.y * daylight() * 0.5) * dry;
    if (pick < leaves) {
        let pace = (32.0 + floor(seed.x * 64.0)) / 64.0;
        let room = vec2f(W + 240.0, 640.0);
        var p = fract(seed + vec2f(g.params[5].x * pace, t * (12.0 + floor(seed.y * 12.0)) / 600.0)) * room
            + vec2f(-120.0, 430.0);
        p += vec2f(22.0, 12.0) * vec2f(osc(t, 5.0, seed.y), osc(t, 4.0, seed.x));
        let turn = TAU * fract(t / (2.0 + floor(seed.y * 3.0)) + seed.x);
        let autumn = step(season.y, season.w);
        let r = mix(1.4, 3.6, autumn) * (0.7 + 0.6 * seed.y);
        o.at = k * (r + 2.0);
        o.pos = clip_of(p + vec2f(o.at.x * cos(turn) - o.at.y * sin(turn), o.at.x * sin(turn) + o.at.y * cos(turn)));
        o.kind = LEAF;
        o.a = vec4f(r, 0.75, autumn, 0.0);
        return o;
    }
    return nothing();
}

// the G and the name, over everything, in the corner of what the screen shows
fn signed(vi: u32) -> Thing {
    let seen = g.view.xy / g.view.w;
    let size = clamp(min(seen.x, seen.y) / 1080.0, 0.55, 1.0);
    let corner_at = vec2f(W, H) * 0.5 + seen * 0.5 - vec2f(64.0, 56.0) * size;
    let k = corner(vi) * 0.5 + 0.5;
    let q = mix(vec2f(1320.0, 884.0), vec2f(1990.0, 1130.0), k);
    let p = corner_at + (q - SIGNED) * size;
    var o: Thing;
    o.pos = clip_of(p);
    o.at = p;
    o.kind = SIGNATURE;
    return o;
}

@vertex
fn vs_over(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> Thing {
    if (ii < TREES) {
        return tree(vi, ii);
    }
    if (ii < TREES + FALLING) {
        return falling(vi, ii - TREES);
    }
    if (ii < TREES + FALLING + DRIFTING) {
        return drifting(vi, ii - TREES - FALLING);
    }
    return signed(vi);
}

// Where a point lies round a cone: `across` is -1 to 1 over its width, and the answer counts
// clumps of needles, narrowing towards the sides as they turn away
fn around(across: f32, clumps: f32, phase: f32) -> f32 {
    return (asin(clamp(across, -0.96, 0.96)) / PI + 0.5) * clumps + phase;
}

// A full spruce, drawn flat but built like a solid: each tier is the skirt of a cone seen from
// the viewer's eye, so the hems above the horizon arch and show their dark undersides and the
// ones below it curve the other way; boughs run round it from the trunk; the light wraps it
// from the side the sun is on; and it casts a shadow towards the viewer.
fn pine(in: Thing) -> vec4f {
    let tall = in.a.x;
    let seed = in.a.y;
    let near = in.a.z;
    let up = -in.at.y / tall;
    if (up > 1.02) {
        return vec4f(0.0);
    }
    let f = clamp(up, 0.0, 1.0);
    let x = in.at.x - in.b.x * f * f;
    // how far below the tip
    let d = tall + in.at.y;

    let season = g.params[2];
    // every seventh is a larch: slimmer, fresh in spring, bright in autumn, bare-edged in winter
    let larch = in.b.y > 5.5;
    let widest = spread(tall) * select(1.0, 0.84, larch);
    let count = 6.0 + floor(seed * 2.0) + floor(tall / 310.0);
    let s = tall * 0.83 / count;

    // paler with distance, so one tree stands clear of the next
    let far_tone = mix(mix(g.base.rgb, g.mantle.rgb, 0.7), g.accent.rgb, 0.06 + 0.26 * daylight());
    let mid_tone = mix(g.base.rgb, g.mantle.rgb, 0.45 + 0.35 * daylight());
    let near_tone = mix(g.base.rgb, FLOOR, 0.62 - 0.3 * daylight());
    var body = mix(mix(far_tone, mid_tone, smooth01(near * 2.5)), near_tone, smooth01((near - 0.4) * 1.7));
    var edge = g.bright.rgb;
    if (larch) {
        body = mix(body, g.accent.rgb, 0.3 * season.y + 0.16 * season.z + season.w * (0.5 - 0.2 * near));
        edge = mix(g.bright.rgb, g.logo_bottom.rgb, season.w);
    }
    // they sink into the dark with the rest at night
    let glow = max(daylight(), dusk());
    body = mix(body, FLOOR, 0.26 * (1.0 - glow));
    let lit_side = select(g.params[1].x, g.params[0].x, g.params[0].y > -4.0);
    let toward = select(-1.0, 1.0, W * 0.5 + lit_side * AZIMUTH > in.a.w);
    let rim_base = (0.24 + 0.2 * glow + 0.18 * dusk()) * (1.0 - overcast() * 0.45);
    // snow lies on the boughs, heaped on each clump
    let lie = max(season.x, g.params[3].y * 0.7);
    let white = mix(mix(g.base.rgb, g.muted.rgb, 0.62), mix(g.muted.rgb, g.ink.rgb, 0.35), daylight());

    // the boughs are gathered front to back, so those hidden behind are never shaded
    var colour = vec3f(0.0);
    var alpha = 0.0;
    // how far inside the outline of the whole crown
    var inside = -100.0;

    // the tiers that can reach this height, the highest, which lies over the rest, first
    let first = i32(floor(d / s - 2.9)) + 1;
    for (var k: i32 = 0; k < 5; k++) {
        let i = first + k;
        if (i < 0 || f32(i) >= count) {
            continue;
        }
        let fi = f32(i);
        // above its trunk end, or below anything it hangs
        if (d < (fi - 1.1) * s || d > (fi + 3.0) * s) {
            continue;
        }
        let id = seed * 97.0 + fi * 3.1;
        let half = widest * pow((fi + 1.0) / count, 0.72) * (0.9 + 0.2 * hash11(id));
        let across = x / half;
        let u = abs(across);
        if (u > 1.0) {
            continue;
        }
        // boughs tremble at their tips in a wind
        let y = d - g.params[4].y * s * 0.09 * u * sin(g.params[4].w * 3.0 + fi * 2.1 + seed * 40.0 + sign(x));
        let from_y = max(fi - 0.9, 0.0) * s;
        // where the outermost tips hang, below the trunk end of the tier
        let tip = (fi + 1.32 + 0.25 * smooth01((tall - 300.0) / 500.0)) * s;
        // the top flares out from the trunk; nothing of this tier is above it
        let top = from_y + (tip - from_y) * pow(u, 0.85);
        let top_slope = (tip - from_y) * 0.85 * pow(max(u, 0.08), -0.15) / half;
        let in_top = (y - top) / sqrt(1.0 + top_slope * top_slope);
        if (in_top < -1.0) {
            continue;
        }
        // how steeply the eye looks down on this hem: negative is up, from under it
        let view = clamp((in.b.z - tall + tip - HORIZON) / 1700.0, -0.09, 0.13);
        let lift = half * view;
        let bulge = sqrt(max(1.0 - u * u, 0.0));
        let base = tip - 0.45 * s * (1.0 - u * u) + lift * bulge;
        // clumps of needles, evenly spaced round the cone
        let clumps = 4.0 + floor(fi * 0.55);
        let phase = hash11(id + 7.0);
        let along = around(across, clumps, phase);
        let part = fract(along) * 2.0 - 1.0;
        let hang = s * (0.22 + 0.22 * hash11(floor(along) + id * 3.0)) * (1.0 - smoothstep(0.82, 1.0, u));
        // near enough to make out the needles themselves
        let fringe = s * 0.09 * smooth01((near - 0.45) * 2.5) * abs(fract(along * 4.0 + 0.3 * sin(along * 7.0)) * 2.0 - 1.0)
            * hash11(floor(along * 4.0) + id) * bulge;
        let front = base + hang * (1.0 - part * part) + fringe * (1.0 - smoothstep(0.82, 1.0, u))
            + 0.16 * s * u * u * u * (1.0 - smoothstep(0.86, 1.0, u));
        // seen from below, the far side of the skirt shows under the near side
        let back = tip - 0.3 * s * (1.0 - u * u) - min(lift, 0.0) * 0.4 * bulge;
        let bottom = max(front, back);
        let bottom_slope = min(abs(2.0 * part * clumps * hang / (half * max(bulge, 0.35))) + u * s / half, 4.0);
        let in_bottom = (bottom - y) / sqrt(1.0 + bottom_slope * bottom_slope);
        let sd = min(in_top, in_bottom);
        inside = max(inside, sd);
        let cover = clamp(sd * g.view.w + 0.5, 0.0, 1.0);
        if (cover <= 0.0) {
            continue;
        }

        // round the cone: boughs run from the trunk, and the light wraps from one side
        let v = clamp((y - from_y) / max(base - from_y, 1.0), 0.14, 1.1);
        let surface = clamp(across / v, -1.0, 1.0);
        let facing = sqrt(max(1.0 - surface * surface, 0.0));
        let diffuse = clamp(0.42 + 0.58 * surface * toward + 0.12 * facing, 0.0, 1.0);
        // banded, so it stays a drawing
        let step_at = diffuse * 3.0;
        let band = (floor(step_at) + smoothstep(0.35, 0.65, fract(step_at))) / 3.0;
        // shadow under the tier above, lifting towards the hem
        let above_hem = base - s + 0.3 * s * (1.0 - part * part);
        let open = smooth01((y - above_hem + 0.1 * s) / (0.7 * s));
        var tone = body * mix(0.5, 1.6, band) * mix(0.55, 1.14, open);
        let groove = smoothstep(0.55, 1.0, abs(fract(around(surface, clumps, phase)) * 2.0 - 1.0));
        tone *= 1.0 - 0.3 * groove * smoothstep(0.25, 0.8, v);

        let shown = clamp((front - y) * g.view.w + 0.5, 0.0, 1.0);
        let in_front = (front - y) / sqrt(1.0 + bottom_slope * bottom_slope);
        let patch_of = hash11(floor(along) * 7.0 + id);
        // (thinner on the closest trees; only the middle of each clump varies, so it joins up)
        let thin = smooth01((near - 0.4) * 2.0);
        let heap = 0.2 * (1.0 - part * part) * (1.0 - thin * (0.85 - 0.7 * patch_of));
        let cap = s * (0.08 * (1.0 - 0.45 * thin) + heap) * smoothstep(0.02, 0.7, lie);
        let snow = clamp((cap - in_front) * g.view.w * 0.7 + 0.5, 0.0, 1.0) * step(0.05, lie);
        tone = mix(tone, mix(white * mix(0.7, 1.05, open), body, min(0.1 + 0.28 * near + 0.55 * (1.0 - band), 0.85)), snow);
        // the underside, in its own shade, its boughs running out from the trunk
        tone = mix(body * (0.42 + 0.22 * band) * (1.0 - 0.3 * groove), tone, shown);
        // the lit hem
        let rim_light = rim_base * mix(0.35, 1.1, band);
        tone = mix(tone, edge, cov(abs(in_front - 0.7), 1.4) * rim_light * 0.85);
        colour += tone * cover * (1.0 - alpha);
        alpha += cover * (1.0 - alpha);
        // solid, and too far inside to be on the outline
        if (alpha > 0.995 && inside > 2.0) {
            break;
        }
    }

    if (alpha < 0.995) {
        // the trunk, round, flaring into its roots
        let flare = 1.0 + 1.1 * smoothstep(-0.07, 0.0, in.at.y / tall);
        let thick = tall * 0.027 * flare;
        let wood = clamp((thick - abs(x)) * g.view.w + 0.5, 0.0, 1.0) * step(tall * 0.7, d) * step(in.at.y, 0.0);
        let turn = clamp(x / thick * toward, -1.0, 1.0);
        let bark = mix(mix(FLOOR, g.base.rgb, 0.15), mix(g.base.rgb, g.mantle.rgb, 0.7), smoothstep(-0.2, 1.0, turn));
        colour += bark * wood * (1.0 - alpha);
        alpha += wood * (1.0 - alpha);
        // its shadow on the ground, falling towards the viewer and away from the light
        let shade_r = vec2f(widest * 1.05, widest * 0.17);
        let from_shade = (in.at - vec2f(-toward * shade_r.x * 0.32, shade_r.y * 0.45)) / shade_r;
        let cast_on = (1.0 - smoothstep(0.35, 1.0, length(from_shade))) * (0.4 + 0.3 * glow) * (1.0 - overcast() * 0.5);
        colour += FLOOR * cast_on * (1.0 - alpha);
        alpha += cast_on * (1.0 - alpha);
    }
    if (alpha <= 0.0) {
        return vec4f(0.0);
    }
    var c = colour / alpha;
    // one clean line round the whole crown, strongest on the side the light comes from
    let side = select(0.45, 1.25, x * toward > 0.0);
    c = mix(c, edge, cov(abs(inside - 0.7), 1.4) * min(rim_base * side * mix(0.8, 1.15, near), 0.9));
    // thunder lights the whole forest for an instant
    c = mix(c, g.muted.rgb, strike().x * 0.12);
    let fog = g.params[3].w;
    c = mix(c, mix(g.mantle.rgb, g.muted.rgb, 0.2 + 0.4 * daylight()), fog * 0.6 * (1.0 - near * 0.7));
    return vec4f(c, alpha);
}

@fragment
fn fs_over(in: Thing) -> @location(0) vec4f {
    switch in.kind {
        case 0u: {
            return pine(in);
        }
        case 1u: {
            let fade = smoothstep(-in.a.x, in.a.x, in.at.y);
            return vec4f(mix(g.muted.rgb, g.bright.rgb, 0.5), cov(abs(in.at.x), in.a.z) * fade * in.a.y);
        }
        case 2u: {
            // a lit point with a halo
            let d = length(in.at);
            let core = clamp((in.a.x - d) * g.view.w * 0.6 + 0.5, 0.0, 1.0);
            let halo = 0.22 * exp(-d * d / (in.a.x * in.a.x * 3.0));
            return vec4f(mix(g.muted.rgb, g.ink.rgb, 0.75), max(core, halo) * in.a.y);
        }
        case 3u: {
            let d = length(in.at);
            let core = clamp((in.a.x - d) * g.view.w + 0.5, 0.0, 1.0);
            return vec4f(g.logo_bottom.rgb, max(core, 0.45 * exp(-d * d / 24.0)) * in.a.y);
        }
        case 4u: {
            // a sliver: needles and petals are longer than wide
            let d = length(in.at * vec2f(1.0, mix(1.0, 2.6, in.a.z)));
            let soft = clamp((in.a.x - d) * g.view.w + 0.5, 0.0, 1.0);
            return vec4f(mix(g.logo_bottom.rgb, g.bright.rgb, in.a.z), soft * in.a.y);
        }
        default: {
            let mark = signature(in.at);
            if (mark.a <= 0.0) {
                return vec4f(0.0);
            }
            return vec4f(mark.rgb / mark.a, mark.a);
        }
    }
}
