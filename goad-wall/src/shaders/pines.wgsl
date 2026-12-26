// "pines": standing on the near shore of a mountain lake between two peaks, pine forest on
// either side, looking towards the equator. The sun and moon are where they really are, rising
// from behind the skyline on one side and setting on the other; the season changes the snow,
// the larches and what drifts about; and the trees, water, rain and snow follow the weather.
//
// Flat shapes, thin lit edges and the theme's colours only, like the other designs.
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
const SUN_R: f32 = 40.0;
const MOON_R: f32 = 34.0;

const TREES: u32 = 74u;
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

// the same in the plane, repeating every `period` cells across so it can drift for ever
fn noise_wrap(p: vec2f, period: f32) -> f32 {
    let i = floor(p);
    let f = p - i;
    let x0 = fmod(i.x, period);
    let x1 = fmod(i.x + 1.0, period);
    let u = vec2f(smooth01(f.x), smooth01(f.y));
    let top = mix(hash12(vec2f(x0, i.y)), hash12(vec2f(x1, i.y)), u.x);
    let low = mix(hash12(vec2f(x0, i.y + 1.0)), hash12(vec2f(x1, i.y + 1.0)), u.x);
    return mix(top, low, u.y);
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
    let crag = (noise1(x / 46.0 + m.x) - 0.5) * 30.0 + (noise1(x / 15.0 + m.x) - 0.5) * 11.0;
    return max(m.tall * pow(t, 1.5) + crag * smoothstep(0.02, 0.3, t), 0.0);
}

// the low blue range behind them
fn far_range(x: f32) -> f32 {
    return 46.0 + 58.0 * noise1(x / 190.0 + 3.0) + 16.0 * noise1(x / 47.0 + 9.0);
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
    let up = pow(clamp((HORIZON - p.y) / 600.0, 0.0, 1.0), 0.65);
    let night = mix(mix(g.deep.rgb, g.mantle.rgb, 0.7), mix(FLOOR, g.deep.rgb, 0.4), up);
    let day = mix(mix(g.accent.rgb, g.bright.rgb, 0.62), mix(g.mantle.rgb, g.accent.rgb, 0.48), up);
    var c = mix(night, day, daylight());

    // dawn and dusk: a wide band of light where the sun is coming or going
    let at = vec2f(W * 0.5 + g.params[0].x * AZIMUTH, HORIZON - 90.0);
    let wide = (p - at) / vec2f(760.0, 250.0);
    let near = (p - at) / vec2f(330.0, 140.0);
    c = mix(c, g.bright.rgb, dusk() * 0.62 * exp(-dot(wide, wide)));
    c = mix(c, g.logo_bottom.rgb, dusk() * 0.55 * exp(-dot(near, near)));

    // a lid of cloud flattens it all
    let lid = mix(g.base.rgb, mix(g.mantle.rgb, g.muted.rgb, 0.55), daylight());
    return mix(c, lid, overcast() * 0.78);
}

fn stars(p: vec2f) -> f32 {
    let dark = (1.0 - daylight()) * (1.0 - g.params[3].z) * (1.0 - g.params[3].w);
    if (dark <= 0.01) {
        return 0.0;
    }
    let cell = floor(p / 30.0);
    let pick = hash12(cell + 2.0);
    if (pick < 0.84) {
        return 0.0;
    }
    let at = (cell + 0.15 + 0.7 * vec2f(hash12(cell + 7.1), hash12(cell + 3.7))) * 30.0;
    let period = 4.0 + floor(hash12(cell + 11.0) * 4.0) * 2.0;
    let shine = (pick - 0.84) / 0.16 * (0.65 + 0.35 * osc(g.view.z, period, pick * 13.0));
    return cov(length(p - at), 1.2 + 1.6 * step(0.985, pick)) * shine * dark;
}

fn moon(under: vec3f, p: vec2f) -> vec3f {
    let m = g.params[1];
    if (m.y < -3.0) {
        return under;
    }
    let at = body_at(m.x, m.y);
    let v = (p - at) / MOON_R;
    let d = length(p - at);
    if (d > 170.0) {
        return under;
    }
    let shown = mix(1.0, 0.5, daylight()) * (1.0 - overcast() * 0.92);
    var c = mix(under, g.bright.rgb, exp(-pow(d / 90.0, 2.0)) * 0.28 * m.z * shown * (1.0 - daylight()));
    let disc = clamp((MOON_R - d) * g.view.w + 0.5, 0.0, 1.0);
    // the terminator is half an ellipse across the face
    let edge = (1.0 - 2.0 * m.z) * sqrt(max(1.0 - v.y * v.y, 0.0));
    let lit = clamp((v.x * m.w - edge) * MOON_R * g.view.w + 0.5, 0.0, 1.0);
    let face = mix(g.ink.rgb, g.bright.rgb, clamp(v.y * 0.5 + 0.5, 0.0, 1.0) * 0.6);
    // a few round seas
    let sea_d = min(min(length(v - vec2f(-0.3, -0.34)) - 0.3, length(v - vec2f(0.18, -0.12)) - 0.22),
        min(length(v - vec2f(-0.44, 0.2)) - 0.17, length(v - vec2f(0.32, 0.42)) - 0.13));
    let seas = 1.0 - 0.13 * (1.0 - smoothstep(-0.04, 0.04, sea_d));
    c = mix(c, mix(c, g.muted.rgb, 0.16), disc * shown);
    c = mix(c, face * seas, disc * lit * shown);
    let ring = ring_cov(p, at, 54.0, 1.0) * 0.22
        + dash_ring(p, at, 72.0, 1.0, 2.0, 10.0, cycle(g.view.z, 200.0, 0.0)) * 0.14;
    return mix(c, g.bright.rgb, ring * shown * (1.0 - daylight() * 0.7) * (0.3 + 0.7 * m.z));
}

fn sun_disc(under: vec3f, p: vec2f) -> vec3f {
    let s = g.params[0];
    if (s.y < -7.0) {
        return under;
    }
    let at = body_at(s.x, s.y);
    let d = length(p - at);
    let shown = 1.0 - overcast() * 0.94;
    let breathing = breathe(g.view.z, 10.0, 0.0, 0.06);
    var c = mix(under, g.logo_bottom.rgb, exp(-pow(d / (115.0 * breathing), 2.0)) * 0.55 * shown);
    let down = clamp((p.y - at.y + SUN_R) / (2.0 * SUN_R), 0.0, 1.0);
    let low = mix(g.logo_bottom.rgb, g.bright.rgb, 1.0 - clamp(s.y / 20.0, 0.0, 1.0));
    c = mix(c, mix(g.logo_top.rgb, low, down), clamp((SUN_R - d) * g.view.w + 0.5, 0.0, 1.0) * shown);
    let ring = ring_cov(p, at, 62.0, 1.0) * 0.34 * breathing
        + dash_ring(p, at, 84.0, 1.0, 2.0, 10.0, cycle(g.view.z, 150.0, 0.0)) * 0.2;
    return mix(c, g.logo_bottom.rgb, ring * shown);
}

// flat banks of cloud with a lit upper edge, carried by the wind
fn clouds(under: vec3f, p: vec2f) -> vec3f {
    let cover = g.params[3].z;
    if (cover <= 0.03 || p.y > 520.0) {
        return under;
    }
    var c = under;
    let t = g.view.z;
    for (var i: i32 = 0; i < 3; i++) {
        let k = f32(i);
        let drift = g.params[5].x * (0.5 + 0.25 * k) + t / 600.0 * (1.0 + k);
        let cells = 4.0 + 2.0 * k;
        let q = vec2f((p.x / W - drift + 0.37 * k) * cells, p.y / (38.0 - 5.0 * k));
        let n = 0.74 * noise_wrap(q, cells) + 0.26 * noise_wrap(q * vec2f(4.0, 1.5) + 5.0, cells * 4.0);
        let band = 1.0 - smoothstep(60.0, 190.0, abs(p.y - (120.0 + 105.0 * k)));
        let level = n * band - mix(0.86, 0.22, cover);
        let body = smoothstep(0.0, 0.035, level);
        let edge = smoothstep(0.0, 0.012, level) * (1.0 - smoothstep(0.012, 0.04, level));
        let fill = mix(mix(g.mantle.rgb, g.base.rgb, 0.35), mix(g.muted.rgb, g.accent.rgb, 0.45), daylight());
        c = mix(c, mix(fill, g.bright.rgb, dusk() * 0.35), body * 0.62);
        c = mix(c, g.logo_bottom.rgb, edge * (0.12 + 0.2 * daylight() + 0.3 * dusk()) * (1.0 - 0.8 * overcast()));
    }
    return c;
}

// ---- land ------------------------------------------------------------------------------

fn mountains(under: vec3f, p: vec2f) -> vec3f {
    // nothing of them reaches this high
    if (p.y < HORIZON - 420.0) {
        return under;
    }
    var c = under;
    let air = sky_colour(vec2f(p.x, HORIZON - 40.0));

    let back = HORIZON - far_range(p.x);
    c = mix(c, mix(air, g.mantle.rgb, 0.55), clamp((p.y - back) * g.view.w + 0.5, 0.0, 1.0));
    c = mix(c, g.bright.rgb, cov(abs(p.y - back), 1.0) * 0.16);

    // whichever of the sun and moon is up lights one face
    let light = select(g.params[1].x, g.params[0].x, g.params[0].y > -4.0);
    for (var i: i32 = 0; i < 2; i++) {
        let m = peak(i);
        let h = mountain(m, p.x);
        let top = HORIZON - h;
        let slope = (mountain(m, p.x + 3.0) - h) / 3.0;
        let off = (p.y - top) / sqrt(1.0 + slope * slope);
        let inside = clamp((p.y - top) * g.view.w + 0.5, 0.0, 1.0) * step(0.5, h);
        if (inside <= 0.0 && off < -3.0) {
            continue;
        }
        // the spur running down from the summit divides the two faces
        let down = p.y - (HORIZON - m.tall);
        let spur = m.x + 0.22 * down + (noise1(down / 34.0 + m.x) - 0.5) * 54.0 * smooth01(down / 90.0);
        let left_face = p.x < spur;
        let lit = select(0.0, 1.0, left_face == (light < 0.0));
        let depth = clamp(down / m.tall, 0.0, 1.0);

        var rock = mix(mix(g.mantle.rgb, g.base.rgb, 0.45), mix(g.deep.rgb, g.base.rgb, 0.5), depth);
        rock = mix(rock, mix(g.mantle.rgb, g.accent.rgb, 0.34), daylight() * (0.35 + 0.65 * lit));
        rock = mix(rock, g.accent.rgb, lit * (0.12 * (1.0 - daylight()) + 0.3 * dusk()));
        rock *= mix(0.78, 1.0, lit);
        rock = mix(rock, air, smooth01((depth - 0.55) / 0.45) * 0.3);

        // snow: a small cap in summer, most of the mountain in deep winter
        let winter = g.params[2].x;
        let reach = mix(0.2, 0.66, winter) - 0.11 * g.params[2].z;
        let along = p.x - 0.5 * down * select(-1.0, 1.0, left_face);
        let gully = 0.7 * noise1(along / 34.0 + 5.0) + 0.3 * noise1(along / 11.0 + 2.0);
        let line = m.tall * reach * (0.72 + 0.56 * gully);
        let snow = clamp((line - down) * g.view.w * 0.6 + 0.5, 0.0, 1.0);
        var white = mix(mix(g.muted.rgb, g.mantle.rgb, 0.42), mix(g.muted.rgb, g.ink.rgb, 0.7), daylight());
        white = mix(white, g.logo_bottom.rgb, dusk() * 0.6 * lit);
        white = mix(mix(white, rock, 0.45), white, lit);
        rock = mix(rock, white, snow);

        // faint contour lines, as on the other designs
        for (var k: i32 = 1; k < 4; k++) {
            let at = HORIZON - h * f32(k) * 0.24;
            rock = mix(rock, g.bright.rgb, cov(abs(p.y - at) / sqrt(1.0 + slope * slope * 0.06 * f32(k * k)), 1.0) * 0.07);
        }
        rock = mix(rock, g.bright.rgb, cov(abs(p.x - spur), 1.0) * 0.16 * step(0.0, down) * (1.0 - depth));
        c = mix(c, rock, inside);
        c = mix(c, g.bright.rgb, cov(abs(off), 1.3) * step(0.5, h) * (0.3 + 0.25 * dusk() + 0.15 * lit));
    }
    return c;
}

// a row of small pines along the far shore: `wide` apart and about `tall` high
fn tree_row(p: vec2f, base: f32, wide: f32, tall: f32, seed: f32) -> f32 {
    let up = base - p.y;
    if (up > tall * 1.8) {
        return 0.0;
    }
    // a solid foot, so no water shows between the trunks
    var k = clamp((up * -1.0 + tall * 0.22) * g.view.w + 0.5, 0.0, 1.0);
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
        let tier = fract((1.0 - f) * 5.0);
        let half = wide * 0.82 * (1.0 - f) * (0.62 + 0.38 * tier);
        k = max(k, clamp((half - abs(p.x - x - bend)) * g.view.w + 0.5, 0.0, 1.0));
    }
    return k;
}

fn far_forest(under: vec3f, p: vec2f) -> vec3f {
    if (p.y < HORIZON - 150.0) {
        return under;
    }
    // taller towards the sides, low where the sun comes to the water
    let side = smoothstep(80.0, 760.0, abs(p.x - W * 0.5));
    let snow = g.params[2].x;
    let air = sky_colour(vec2f(p.x, HORIZON - 20.0));
    var back = mix(mix(g.base.rgb, g.mantle.rgb, 0.4), air, 0.2);
    back = mix(back, g.muted.rgb, snow * 0.14);
    var front = mix(g.base.rgb, FLOOR, 0.45);
    front = mix(front, g.muted.rgb, snow * 0.07);
    var c = mix(under, back, tree_row(p, HORIZON - 7.0, 11.0, 17.0 + 34.0 * side, 3.0));
    c = mix(c, front, tree_row(p, HORIZON + 1.0, 15.0, 9.0 + 36.0 * side, 31.0));
    return c;
}

// everything above the water line, which the lake also reflects
fn above(p: vec2f) -> vec3f {
    var c = sky_colour(p);
    c = mix(c, g.ink.rgb, stars(p));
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
    return bank(x) + (noise1(x / 62.0) - 0.5) * 18.0 + (noise1(x / 17.0) - 0.5) * 5.0;
}

// broken streaks of light on the water under something bright
fn glitter(p: vec2f, x: f32, strength: f32) -> f32 {
    let down = p.y - HORIZON;
    let row = floor(down / 8.0);
    let spread = 18.0 + down * 0.34 + 60.0 * g.params[4].y;
    let pick = hash11(row + 3.0);
    let centre = x + (pick - 0.5) * spread + 9.0 * osc(g.view.z, 8.0, pick * 5.0);
    let half = 6.0 + 30.0 * hash11(row + 19.0);
    let line = cov(abs(down - (row + 0.5) * 8.0), 1.6) * span(p.x, centre - half, centre + half);
    let shimmer = 0.55 + 0.45 * osc(g.view.z, 5.0, hash11(row + 41.0));
    return line * shimmer * strength * (1.0 - smoothstep(60.0, 320.0, down) * 0.7);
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
    let rough = 1.6 + 7.0 * g.params[4].y + 3.0 * g.params[3].x;
    let near = smooth01(down / 220.0);
    let ripple = (sin(p.y * 0.34 + TAU * t / 4.0 + noise1(p.x / 90.0) * 4.0)
        + 0.6 * sin(p.y * 0.13 - TAU * t / 6.0 + p.x / 70.0)) * rough * (0.25 + near);
    let mirrored = vec2f(p.x + ripple, HORIZON - down * 1.04 - abs(ripple) * 0.4);
    var c = above(mirrored);
    c = mix(c, mix(g.deep.rgb, FLOOR, 0.35), 0.28 + 0.46 * near);

    // wind lines sliding over the surface
    let row = floor(down / 13.0);
    let slide = p.x - g.params[5].x * W * (1.0 + floor(hash11(row) * 3.0)) * 0.25;
    let dash = step(0.62, noise_wrap(vec2f(slide / 96.0 + row * 3.0, row), 20.0));
    c = mix(c, g.bright.rgb, cov(abs(down - (row + 0.5) * 13.0), 1.0) * dash * (0.05 + 0.1 * g.params[4].y));

    let sun = g.params[0];
    if (sun.y > -1.0) {
        let low = 1.0 - clamp(sun.y / 55.0, 0.0, 0.8);
        c = mix(c, g.logo_bottom.rgb, glitter(p, body_at(sun.x, sun.y).x, 0.75 * low) * (1.0 - overcast()));
    }
    let m = g.params[1];
    if (m.y > 0.0) {
        c = mix(c, g.ink.rgb, glitter(p, body_at(m.x, m.y).x, 0.55 * m.z * (1.0 - daylight())) * (1.0 - overcast()));
    }
    c = mix(c, g.ink.rgb, rings(p) * 0.34);
    c = mix(c, g.bright.rgb, cov(abs(down - 1.0), 1.2) * 0.34);

    // in deep winter ice creeps out from the bank
    let ice = smoothstep(0.35, 0.9, g.params[2].x);
    if (ice > 0.0) {
        let edge = shore(p.x) - p.y - ice * (5.0 + 20.0 * noise1(p.x / 47.0 + 2.0) + 9.0 * noise1(p.x / 13.0));
        let frozen = clamp(-edge * g.view.w * 0.5 + 0.5, 0.0, 1.0);
        let sheet = mix(mix(g.base.rgb, g.muted.rgb, 0.3), mix(g.mantle.rgb, g.ink.rgb, 0.55), daylight());
        c = mix(c, sheet, frozen * 0.66);
        c = mix(c, g.ink.rgb, cov(abs(edge), 1.2) * 0.35 * ice);
        // loose plates of it further out
        let q = p + vec2f(3.0 * p.y, 0.0);
        let plate = noise_wrap(q / vec2f(34.0, 9.0), 128.0);
        let near_bank = 1.0 - smoothstep(0.0, 52.0, edge);
        c = mix(c, sheet, smoothstep(0.72, 0.78, plate) * near_bank * step(0.0, edge) * 0.45 * ice);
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
        k = max(k, cov(abs(p.x - x - lean * tall * f * f), 1.8 * (1.0 - f * 0.7)));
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
    var soil = mix(mix(g.base.rgb, g.deep.rgb, 0.4), FLOOR, depth);
    soil = mix(soil, g.mantle.rgb, daylight() * 0.45 * (1.0 - depth * 0.6));
    let drift = mix(mix(g.base.rgb, g.muted.rgb, 0.42), mix(g.muted.rgb, g.ink.rgb, 0.5), daylight());
    let lie = max(season.x, g.params[3].y * 0.6);
    // sheared, so the cells of the noise do not show as columns
    let q = p + vec2f(2.3 * p.y, 0.09 * p.x);
    let mottle = 0.7 * noise_wrap(q / vec2f(150.0, 34.0), 64.0) + 0.3 * noise_wrap(q / vec2f(48.0, 13.0), 64.0);
    let patchy = smoothstep(0.66 - 0.62 * lie, 0.86 - 0.56 * lie, mottle);
    // drifts fade into shadow towards the viewer
    let fallen = mix(drift, mix(g.base.rgb, g.deep.rgb, 0.4), smooth01(depth * 1.25) * 0.8);
    soil = mix(soil, fallen, patchy * smoothstep(0.02, 0.25, lie));

    // flowers in spring
    let cell = floor(p / 17.0);
    let at = (cell + vec2f(hash12(cell + 3.0), hash12(cell + 8.0))) * 17.0;
    soil = mix(soil, g.logo_bottom.rgb, cov(length(p - at), 3.2) * step(0.9, hash12(cell + 21.0))
        * season.y * (0.3 + 0.5 * daylight()) * (1.0 - depth));

    var c = mix(under, soil, clamp((p.y - top) * g.view.w + 0.5, 0.0, 1.0));
    c = mix(c, g.bright.rgb, cov(abs(p.y - top), 1.2) * 0.3);
    let blades = mix(mix(g.base.rgb, FLOOR, 0.3), g.accent.rgb, (0.2 * season.y + 0.14 * season.z) + 0.25 * season.w);
    return mix(c, blades, grass(p) * (1.0 - 0.75 * season.x));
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
        c = above(p);
    } else if (p.y < shore(p.x) + 2.0) {
        c = lake(p);
    } else {
        c = vec3f(0.0);
    }
    c = ground(c, p);

    // mist lying on the water: fog, and a little on autumn mornings and in rain
    let fog = g.params[3].w;
    let haze = mix(mix(g.mantle.rgb, g.muted.rgb, 0.28), mix(g.muted.rgb, g.ink.rgb, 0.3), daylight());
    let low = fog * 0.7 + g.params[2].w * 0.2 + g.params[3].x * 0.14 + g.params[3].y * 0.14;
    let waft = 0.65 + 0.7 * noise_wrap(vec2f(p.x / 240.0 - g.view.z / 37.5, p.y / 40.0), 16.0);
    c = mix(c, haze, clamp(low * waft * exp(-pow((p.y - HORIZON - 6.0) / 62.0, 2.0)), 0.0, 0.9));
    c = mix(c, haze, fog * 0.5);

    let flash = strike();
    if (flash.x > 0.0) {
        c += g.ink.rgb * flash.x * 0.22 * (1.0 - smoothstep(HORIZON - 200.0, H, p.y) * 0.7);
        let x = 420.0 + 1080.0 * hash11(flash.y + 33.0)
            + (noise1(p.y / 38.0 + flash.y) - 0.5) * 120.0 + (noise1(p.y / 9.0 + flash.y) - 0.5) * 22.0;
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

// The forest on either bank, the farthest drawn first. `at` is measured from the foot of the
// trunk; a is height, seed, nearness and x; b.x how far the tip leans.
fn tree(vi: u32, i: u32) -> Thing {
    let n = f32(i);
    let right = (i & 1u) == 1u;
    let near = f32(i / 2u) / f32(TREES / 2u - 1u);
    let seed = hash11(n + 3.7);
    // far ones stray towards the middle, near ones keep to the edges
    let inward = -30.0 + hash11(n * 1.7 + 11.0) * mix(540.0, 270.0, near);
    let x = select(inward, W - inward, right);
    let foot = mix(shore(x) + 12.0, 1135.0 - cropped(), pow(near, 1.5));
    let middle = 1.0 - 0.55 * smooth01((inward - 120.0) / 430.0);
    let tall = mix(96.0, 540.0, pow(near, 1.7)) * (0.72 + 0.56 * seed) * middle;

    let wind = g.params[4];
    let gust = sin(wind.z - x / 230.0 + seed * 1.8);
    let lean = (wind.x * (0.085 + 0.035 * gust) + wind.y * 0.032 * sin(wind.z * 2.0 + seed * 9.0)
        + 0.004 * osc(g.view.z, 6.0, seed)) * tall;

    let k = corner(vi);
    let half = tall * 0.27 + abs(lean) + 4.0;
    let local = vec2f(k.x * half, mix(-tall - 4.0, 6.0, k.y * 0.5 + 0.5));
    var o: Thing;
    o.pos = clip_of(vec2f(x, foot) + local);
    o.at = local;
    o.kind = TREE;
    o.a = vec4f(tall, seed, near, x);
    o.b = vec4f(lean, f32(i % 7u), 0.0, 0.0);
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
        let r = mix(1.2, 4.4, near * near);
        o.at = k * (r + 2.0);
        o.pos = clip_of(p + o.at);
        o.kind = SNOW;
        o.a = vec4f(r, mix(0.3, 0.85, near), 0.0, 0.0);
    } else {
        let turns = 620.0 + floor(near * 330.0);
        p = fract(seed + vec2f(g.params[5].x * pace, t * turns / 600.0)) * room - vec2f(160.0, 60.0);
        let along = normalize(vec2f(g.params[4].x * 0.55, 1.0));
        let half = 9.0 + 17.0 * near;
        let local = vec2f(k.x * 2.0, k.y * half);
        o.pos = clip_of(p + vec2f(along.y, -along.x) * local.x + along * local.y);
        o.at = local;
        o.kind = RAIN;
        o.a = vec4f(half, mix(0.16, 0.46, near), mix(0.8, 1.6, near), 0.0);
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
        o.at = k * 9.0;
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

fn pine(in: Thing) -> vec4f {
    let tall = in.a.x;
    let seed = in.a.y;
    let near = in.a.z;
    let up = -in.at.y / tall;
    if (up > 1.0) {
        return vec4f(0.0);
    }
    let f = clamp(up, 0.0, 1.0);
    var x = in.at.x - in.b.x * f * f;
    let widest = tall * 0.24;
    let out_along = clamp(abs(x) / widest, 0.0, 1.0);
    // boughs droop towards their tips, and tremble in a wind
    let tiers = 8.0 + floor(seed * 5.0);
    let s = (1.0 - f) * tiers - out_along * 0.55;
    let tier = fract(s);
    x -= g.params[4].y * tall * 0.008 * out_along * sin(g.params[4].w * 3.0 + floor(s) * 2.1 + seed * 40.0);
    let ragged = (noise1(f * tiers * 4.0 + seed * 90.0 + step(0.0, x) * 17.0) - 0.5) * tall * 0.026;
    var half = widest * pow(max(1.0 - f, 0.0), 0.82) * (0.46 + 0.54 * tier) + ragged * (1.0 - f);
    if (f < 0.09) {
        half = tall * 0.022;
    }
    let cover = clamp((half - abs(x)) * g.view.w + 0.5, 0.0, 1.0) * step(-0.02, up);
    if (cover <= 0.0) {
        return vec4f(0.0);
    }

    let season = g.params[2];
    var c = mix(mix(g.base.rgb, g.mantle.rgb, 0.5), mix(FLOOR, g.deep.rgb, 0.35), smooth01(near * 1.3));
    c = mix(c, g.mantle.rgb, daylight() * 0.4 * (1.0 - near * 0.6));
    // every seventh is a larch: fresh in spring, bright in autumn, thin in winter
    let larch = in.b.y > 5.5;
    var thin = 1.0;
    if (larch) {
        c = mix(c, g.accent.rgb, 0.3 * season.y + 0.14 * season.z);
        c = mix(c, mix(g.accent.rgb, g.bright.rgb, 0.3), season.w * (0.3 + 0.2 * daylight()) * (1.0 - 0.3 * near));
        thin = 1.0 - 0.4 * season.x * step(0.4, fract(s * 2.0));
    }
    let lit_side = select(g.params[1].x, g.params[0].x, g.params[0].y > -4.0);
    let toward = select(-1.0, 1.0, W * 0.5 + lit_side * AZIMUTH > in.a.w);
    let rim = clamp((x * toward - half + 2.0) * g.view.w, 0.0, 1.0) * step(0.09, f);
    c = mix(c, g.bright.rgb, rim * (0.04 + 0.1 * daylight() + 0.18 * dusk()) * (1.0 - overcast() * 0.6));
    // snow lies along the tops of the boughs
    let lie = max(season.x, g.params[3].y * 0.7);
    let cap = smoothstep(0.2, 0.55, abs(x) / max(half, 1.0)) * (1.0 - smoothstep(0.08, 0.34, tier));
    let white = mix(mix(g.muted.rgb, g.base.rgb, 0.3), mix(g.muted.rgb, g.ink.rgb, 0.55), daylight());
    c = mix(c, mix(white, c, 0.35 * near), max(cap, step(0.965, f)) * lie * step(0.09, f));
    if (f < 0.09) {
        c *= 0.85;
    }
    // thunder lights the whole forest for an instant
    c = mix(c, g.muted.rgb, strike().x * 0.12);
    let fog = g.params[3].w;
    c = mix(c, mix(g.mantle.rgb, g.muted.rgb, 0.28 + 0.3 * daylight()), fog * 0.6 * (1.0 - near * 0.7));
    return vec4f(c, cover * thin);
}

@fragment
fn fs_over(in: Thing) -> @location(0) vec4f {
    switch in.kind {
        case 0u: {
            return pine(in);
        }
        case 1u: {
            let fade = smoothstep(-in.a.x, in.a.x, in.at.y);
            return vec4f(mix(g.muted.rgb, g.ink.rgb, 0.4), cov(abs(in.at.x), in.a.z) * fade * in.a.y);
        }
        case 2u: {
            let d = length(in.at);
            let soft = clamp((in.a.x - d) * g.view.w * 0.6 + 0.5, 0.0, 1.0);
            return vec4f(mix(g.muted.rgb, g.ink.rgb, 0.7), soft * in.a.y);
        }
        case 3u: {
            let d = length(in.at);
            let core = clamp((in.a.x - d) * g.view.w + 0.5, 0.0, 1.0);
            return vec4f(g.logo_bottom.rgb, max(core, 0.4 * exp(-d * d / 14.0)) * in.a.y);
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
