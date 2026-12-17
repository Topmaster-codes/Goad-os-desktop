// "towers": looking straight down into a deep blue fog, and out of it stand glass and stone
// towers, one for every 16 GB stored and taller the more there is (live.rs: towers). Dim squares
// far below are the free plots, and a few lights wander across. All of it is computed, so it is
// as sharp as the screen, and the fog is flat noise, nothing is marched through.
//
// The world has x to the right, z down the screen and y up, towards the camera, which hangs
// EYE above the ground and drifts a little. The towers reach down out of sight.

@group(1) @binding(0) var layer: texture_2d<f32>;

const ACROSS: i32 = 8;
const CELL: vec2f = vec2f(1.45, 0.95);
const EYE: f32 = 10.0;
const ROOT: f32 = -12.0; // where the towers end, long after they have faded

fn tall_screen() -> bool {
    return g.view.y > g.view.x;
}

// SVG units for one world unit at ground level: less where part of the 1920x1080 space is cut
fn unit() -> f32 {
    let seen = g.view.xy / g.view.w;
    return 112.0 * min(max(seen.x, seen.y) / 1920.0, 1.0);
}

// where the camera is over the ground; whole numbers of swings in 600 seconds
fn eye() -> vec2f {
    let t = g.view.z;
    return vec2f(0.55 * osc(t, 100.0, 0.0), 0.35 * osc(t, 75.0, 0.2));
}

// a world point on the screen, in SVG units, and how far below the camera it is
fn project(p: vec3f) -> vec3f {
    let e = eye();
    let down = EYE - p.y;
    // the ground stays where it is as the camera drifts, what stands off it shifts
    var v = ((p.xz - e) * (EYE / down) + e) * unit();
    if (tall_screen()) {
        v = v.yx;
    }
    let roll = 0.07 * osc(g.view.z, 150.0, 0.0);
    v = vec2f(v.x * cos(roll) - v.y * sin(roll), v.x * sin(roll) + v.y * cos(roll));
    return vec3f(v + vec2f(W, H) * 0.5, down);
}

// ---- fog ----

fn noise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash12(i), hash12(i + vec2f(1.0, 0.0)), u.x),
        mix(hash12(i + vec2f(0.0, 1.0)), hash12(i + vec2f(1.0, 1.0)), u.x),
        u.y,
    );
}

fn billows(p: vec2f) -> f32 {
    return 0.533 * noise(p) + 0.267 * noise(p * 2.03 + vec2f(5.2, 1.3))
        + 0.133 * noise(p * 4.01 + vec2f(1.7, 9.2)) + 0.067 * noise(p * 8.05);
}

// the clouds of the fog, 0 to 1; they drift in circles, so the loop closes
fn cloud(p: vec2f) -> f32 {
    let t = g.view.z;
    let q = (p - vec2f(W, H) * 0.5) / 330.0;
    let a = TAU * t / 120.0;
    let b = TAU * t / 200.0;
    let warp = billows(q * 0.8 + 0.45 * vec2f(cos(b), sin(b)));
    return billows(q * 1.3 + warp * 1.6 + 0.35 * vec2f(cos(a), sin(a)));
}

fn abyss() -> vec3f {
    return FLOOR * 0.35;
}

@fragment
fn fs_back(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = to_svg(frag.xy);
    let t = g.view.z;
    let seen = g.view.xy / g.view.w;
    let r = (p - vec2f(W, H) * 0.5) / (seen * 0.5);
    let middle = exp(-dot(r, r) * 1.9) * breathe(t, 20.0, 0.0, 0.08);
    let puff = smoothstep(0.30, 0.78, cloud(p));

    var c = abyss();
    c = mix(c, g.deep.rgb, clamp(middle * 1.3, 0.0, 1.0));
    c = mix(c, g.mantle.rgb, middle * puff);
    c = mix(c, g.accent.rgb, middle * puff * puff * 0.42);
    // thinner banks further out
    c = mix(c, g.base.rgb, puff * 0.35 * (1.0 - middle) * exp(-dot(r, r) * 0.7));
    return finish(c, frag.xy);
}

// ---- the towers, drawn from the outside in so the nearer lie over the farther ----

struct TowerV {
    @builtin(position) pos: vec4f,
    // across the face, 0 to 1
    @location(0) uv: vec2f,
    // where on the tower, in world units, for the grain
    @location(1) surf: vec2f,
    // height of this point, and of the top
    @location(2) rise: vec2f,
    // face (0 top, 1 side along x, 2 side along z), its light, kind (0 stone, 1 glass, 2 free),
    // and how pale the stone is
    @location(3) @interpolate(flat) shape: vec4f,
};

// the k-th of `n` in an order that works in from both ends and finishes at `at`
fn inwards(k: i32, at: i32) -> i32 {
    if (k < at) {
        return k;
    }
    if (k < ACROSS - 1) {
        return ACROSS - 1 - (k - at);
    }
    return at;
}

// each row of plots is shifted along by its own amount, so they do not line up
fn row_shift(iz: i32) -> f32 {
    return (hash11(f32(iz) * 7.7 + 2.3) - 0.5) * 0.9;
}

fn cell_of(x: f32) -> i32 {
    return clamp(i32(floor(x + 4.0)), 0, ACROSS - 1);
}

@vertex
fn vs_over(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> TowerV {
    let e = eye();
    // the rows farthest from the camera first, and in each the plots farthest from it
    let iz = inwards(i32(ii) / ACROSS, cell_of(e.y / CELL.y));
    let shift = row_shift(iz);
    let ix = inwards(i32(ii) % ACROSS, cell_of((e.x - shift) / CELL.x));
    let plot = ix + ACROSS * iz;
    let n = f32(plot);

    // each tower keeps to its own cell, so none of them cross
    let half = 0.29 + 0.17 * hash11(n + 3.1) * hash11(n + 57.0) + 0.05 * hash11(n + 71.0);
    let room = CELL * 0.5 - vec2f(half + 0.01);
    let at = vec2f((f32(ix) - 3.5) * CELL.x + shift, (f32(iz) - 3.5) * CELL.y)
        + room * (vec2f(hash11(n + 11.7), hash11(n + 29.3)) * 2.0 - 1.0);

    // towers in the middle stand lower, down in the fog
    let ring = smoothstep(0.3, 0.9, length(vec2f(f32(ix), f32(iz)) - vec2f(3.5)) / 3.5);
    let stored = g.params[plot / 4][plot % 4];
    // the data sets the height; each tower takes it a little differently
    let own = 0.45 + 1.1 * hash11(n + 83.0);
    var top = min(0.3 + 0.85 * stored * own, 5.0) * mix(0.2, 1.0, ring) - 2.6 * (1.0 - ring);
    var kind = select(0.0, 1.0, hash11(n + 23.0) > 0.80);
    var gone = false;
    if (stored <= 0.0) {
        top = -3.0 - 4.0 * hash11(n + 41.0);
        kind = 2.0;
        gone = hash11(n + 9.7) < 0.62;
    }

    // three faces, the sides first: the top lies over them
    let face = 2u - vi / 6u;
    var corner = array<vec2f, 6>(
        vec2f(0.0, 0.0), vec2f(1.0, 0.0), vec2f(0.0, 1.0),
        vec2f(0.0, 1.0), vec2f(1.0, 0.0), vec2f(1.0, 1.0),
    );
    let k = corner[vi % 6u];
    var p: vec3f;
    var surf: vec2f;
    var light = 1.0;
    if (face == 0u) {
        p = vec3f(at.x + (k.x * 2.0 - 1.0) * half, top, at.y + (k.y * 2.0 - 1.0) * half);
        surf = p.xz;
    } else if (face == 1u) {
        // only the side that looks towards the camera, if either does
        let side = select(-1.0, 1.0, e.x > at.x);
        gone = gone || abs(e.x - at.x) <= half;
        p = vec3f(at.x + side * half, mix(ROOT, top, k.y), at.y + (k.x * 2.0 - 1.0) * half);
        surf = p.zy;
        light = select(0.42, 0.68, side > 0.0);
    } else {
        let side = select(-1.0, 1.0, e.y > at.y);
        gone = gone || abs(e.y - at.y) <= half;
        p = vec3f(at.x + (k.x * 2.0 - 1.0) * half, mix(ROOT, top, k.y), at.y + side * half);
        surf = p.xy + vec2f(3.7, 0.0);
        light = select(0.54, 0.24, side > 0.0);
    }

    let s = project(p);
    let px = (s.xy - vec2f(W, H) * 0.5) * g.view.w + g.view.xy * 0.5;
    let ndc = vec2f(px.x / g.view.x * 2.0 - 1.0, 1.0 - px.y / g.view.y * 2.0);
    var o: TowerV;
    // w carries the depth, so what is on a face stays true when it is seen at a slant
    o.pos = vec4f(ndc * s.z, 0.5 * s.z, s.z);
    if (gone) {
        o.pos = vec4f(0.0, 0.0, 0.0, 1.0);
    }
    o.uv = k;
    o.surf = surf;
    o.rise = vec2f(p.y, top);
    // stone of its own shade
    o.shape = vec4f(f32(face), light, kind, 0.55 + 0.45 * hash11(n + 97.0));
    return o;
}

@fragment
fn fs_over(in: TowerV) -> @location(0) vec4f {
    let p = to_svg(in.pos.xy);
    let y = in.rise.x;
    let top = in.shape.x < 0.5;
    let light = in.shape.y;
    let glass = in.shape.z > 0.5 && in.shape.z < 1.5;
    let free = in.shape.z > 1.5;

    // distance to the face's edges, in pixels
    let pixel = max(fwidth(in.uv), vec2f(1e-5));
    let near = min(in.uv, vec2f(1.0) - in.uv) / pixel;
    let edge = 1.0 - smoothstep(0.5, 1.7, min(near.x, near.y));
    let edge2 = 1.0 - smoothstep(1.6, 3.0, min(near.x, near.y));

    // how much fog lies over this point: the deeper the more, and it rolls
    let roll = cloud(p) - 0.5;
    let sunk = clamp((0.8 - y) / 6.5 + roll * 0.55 * clamp(1.6 - y, 0.0, 1.0), 0.0, 1.0);

    // matte stone with a fine speckle and soft stains
    let grain = 0.935 + 0.06 * noise(in.surf * 47.0) + 0.05 * noise(in.surf * 17.0)
        + 0.15 * noise(in.surf * 2.6 + vec2f(9.0)) - 0.04;
    var col: vec3f;
    if (top) {
        let gleam = (1.0 - in.uv.x) * (1.0 - in.uv.y);
        col = mix(g.mantle.rgb, g.muted.rgb, in.shape.w * (0.82 + 0.3 * gleam));
    } else {
        col = mix(g.base.rgb * 0.4, g.muted.rgb, light * in.shape.w);
        // the light falls off down the side
        col *= mix(0.22, 1.0, smoothstep(-3.0, in.rise.y, y));
    }
    col *= grain;

    var a = 1.0;
    if (!top) {
        a = smoothstep(-7.0, -0.3, y);
    }
    if (free) {
        col = mix(g.mantle.rgb, g.muted.rgb, 0.45 * light) * grain;
        a = select(smoothstep(in.rise.y - 2.0, in.rise.y, y) * 0.55, 0.9, top);
    }
    if (glass) {
        col = mix(g.accent.rgb, g.bright.rgb, 0.35 * light) * grain;
        a *= select(0.20, 0.26, top);
    }

    col = mix(col, mix(abyss(), g.mantle.rgb, clamp(0.55 + roll, 0.0, 1.0)), sunk * 0.92);

    // the Goad edge: a fine line round the top, lit brackets at two of its corners
    let clear = 1.0 - sunk;
    if (top) {
        let corner = max(in.uv.x, in.uv.y) < 0.24 || min(in.uv.x, in.uv.y) > 0.76;
        let line = select(edge * 0.34, edge2, corner && !free);
        col = mix(col, mix(g.bright.rgb, g.ink.rgb, 0.3), line * clear);
        a = max(a, line * clear * 0.9);
    } else {
        let line = edge * select(0.10, 0.34, glass) * clear;
        col = mix(col, g.bright.rgb, line);
        a = max(a, line * smoothstep(-6.0, 0.0, y));
    }
    // the dark closes in towards the edges of the screen
    let r = (p - vec2f(W, H) * 0.5) / (g.view.xy / g.view.w * 0.5);
    col = mix(col, abyss(), 0.72 * smoothstep(0.45, 1.25, length(r)));
    // free plots are only ever seen faintly
    if (free) {
        a *= 1.0 - 0.6 * sunk;
    }
    return vec4f(col, a);
}

// ---- the lights and their trails ----

// where light `i` is at time t; whole numbers of turns in 600 seconds, so the loop closes
fn orb_at(i: f32, t: f32) -> vec2f {
    let a = TAU * t * (9.0 + 2.0 * i) / 600.0 + i * 2.4;
    let b = TAU * t * (16.0 + 3.0 * i) / 600.0 + i * 1.7;
    let room = g.view.xy / g.view.w * 0.5;
    let v = vec2f(
        0.60 * sin(a) + 0.24 * sin(b),
        0.50 * cos(a + 0.9 * i) + 0.26 * sin(b + 2.0 * i),
    );
    return vec2f(W, H) * 0.5 + v * room;
}

fn orb_colour(i: f32) -> vec3f {
    var colours = array<vec3f, 5>(
        g.bright.rgb,
        g.logo_bottom.rgb,
        mix(g.accent.rgb, g.bright.rgb, 0.45),
        g.ink.rgb,
        g.muted.rgb,
    );
    return colours[i32(i)];
}

const LAG: f32 = 0.11; // seconds of flight in each piece of a trail

@vertex
fn vs_lines(@builtin(vertex_index) vi: u32, inst: Inst) -> LineV {
    let i = inst.a.x;
    let k = inst.a.y;
    let t = g.view.z;
    // 1 at the head, 0 at the end of the tail
    let strong = 1.0 - k / inst.a.z;
    let width = 0.7 + 1.9 * strong;
    var o = line_vertex(vi, inst, orb_at(i, t - k * LAG), orb_at(i, t - (k + 1.0) * LAG), 7.0);
    o.b = vec4f(width, strong, 1.0 / inst.a.z, i);
    return o;
}

@fragment
fn fs_lines(in: LineV) -> @location(0) vec4f {
    let d = seg_d(in.p, in.seg.xy, in.seg.zw);
    // fade smoothly along the piece, so the trail has no steps
    let strong = in.b.y - seg_t(in.p, in.seg.xy, in.seg.zw) * in.b.z;
    let a = (cov(d, in.b.x) * 0.85 + exp(-d * d / 14.0) * 0.20) * pow(max(strong, 0.0), 1.5);
    return line_out(orb_colour(in.b.w), a);
}

@fragment
fn fs_front(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = to_svg(frag.xy);
    let t = g.view.z;
    var o = textureLoad(layer, vec2i(frag.xy), 0);
    for (var i: i32 = 0; i < 5; i++) {
        let n = f32(i);
        let d = length(p - orb_at(n, t));
        if (d < 70.0) {
            let beat = breathe(t, 3.0, n * 0.2, 0.15);
            o = over_c(o, orb_colour(n), exp(-d * d / 230.0) * 0.55 * beat);
            o = over_c(o, mix(orb_colour(n), vec3f(1.0), 0.75), cov(d, 7.0));
        }
    }
    return over_pp(o, signature(p));
}
