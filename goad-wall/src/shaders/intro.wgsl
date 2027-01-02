// What leads up to the hidden wallpaper. Three rockets like the moon's come down on the earth, it
// tears open, draws in on itself and goes up, and the fire burns back off the broken planet as the
// view pulls away from it. Laid over the finished frame of `earth` and then of `shattered`, which it
// may shake, bend and squeeze; the cracks, the flying rock and the pull-back are the latter's own
// (its params[3]). params[15] is (seconds since the start, that pull-back), and params[0].w the
// earth's zoom while it is still the one shown. intro.rs holds the same times.

@group(1) @binding(0) var scene: texture_2d<f32>;

const CENTRE: vec2f = vec2f(960.0, 540.0);
// the ground splits from here, and everything is drawn in from here
const SPLIT: f32 = 5.0;
const DRAWN: f32 = 7.5;
const BOOM: f32 = 8.2;
// the earth is gone and `shattered` is underneath from here, hidden by the white
const SWITCH: f32 = 9.5;
const BURN: f32 = 9.9;
const LAST: f32 = 15.8;

// when each rocket appears, and when it arrives
fn launch(i: i32) -> f32 {
    var at = array<f32, 3>(0.3, 0.9, 1.5);
    return at[i];
}

fn arrival(i: i32) -> f32 {
    var at = array<f32, 3>(4.1, 4.55, 5.0);
    return at[i];
}

fn smallest() -> f32 {
    let seen = g.view.xy / g.view.w;
    return min(seen.x, seen.y);
}

fn pull() -> f32 {
    return max(g.params[15].y, 1.0);
}

// the planet's radius in the frame underneath
fn planet() -> f32 {
    if (g.params[15].x < SWITCH) {
        return 0.41 * smallest() * g.params[0].w;
    }
    return 0.36 * smallest() * pull();
}

// the same places as `impact` in shattered.wgsl, with y down
fn struck(i: i32) -> vec2f {
    var at = array<vec2f, 3>(vec2f(-0.38, -0.22), vec2f(0.34, -0.05), vec2f(-0.05, 0.36));
    return at[i];
}

fn target_at(i: i32) -> vec2f {
    return CENTRE + struck(i) * planet();
}

// ---- noise and colour ----

fn noise2(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(hash12(i), hash12(i + vec2f(1.0, 0.0)), u.x);
    let b = mix(hash12(i + vec2f(0.0, 1.0)), hash12(i + vec2f(1.0, 1.0)), u.x);
    return mix(a, b, u.y);
}

fn rough(p: vec2f) -> f32 {
    return noise2(p) * 0.65 + noise2(p * 2.17 + 13.0) * 0.35;
}

fn hash13(p: vec3f) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

fn noise3(p: vec3f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(hash13(i), hash13(i + vec3f(1.0, 0.0, 0.0)), u.x);
    let b = mix(hash13(i + vec3f(0.0, 1.0, 0.0)), hash13(i + vec3f(1.0, 1.0, 0.0)), u.x);
    let c = mix(hash13(i + vec3f(0.0, 0.0, 1.0)), hash13(i + vec3f(1.0, 0.0, 1.0)), u.x);
    let d = mix(hash13(i + vec3f(0.0, 1.0, 1.0)), hash13(i + vec3f(1.0, 1.0, 1.0)), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

// from dark red through orange to white, in the theme's hue
fn flame(k: f32) -> vec3f {
    let low = mix(vec3f(0.28, 0.02, 0.0), vec3f(1.0, 0.42, 0.04), clamp(k * 1.7, 0.0, 1.0));
    let c = mix(low, vec3f(1.0, 0.82, 0.38), clamp(k * 2.0 - 0.9, 0.0, 1.0));
    return mix(themed(c), vec3f(1.0, 0.97, 0.9), clamp(k * 3.0 - 2.2, 0.0, 1.0));
}

// a ring running outwards: 1 on it, 0 away from it
fn ring(d: f32, at: f32, width: f32) -> f32 {
    return exp(-pow((d - at) / width, 2.0));
}

// ---- the rockets ----

// how far the eye is from the middle of a rocket, in its lengths
const FOCAL: f32 = 2.2;

// where rocket i is, u of the way along, and its heading there (not normalised): each swings out
// wide of the planet and turns in on it, so its side and its fire are both seen
fn flight(i: i32, u: f32) -> vec4f {
    var from_x = array<f32, 3>(-0.42, 0.46, -0.06);
    var wide = array<vec2f, 3>(vec2f(-0.98, 0.12), vec2f(1.00, -0.06), vec2f(0.66, -0.66));
    let half = g.view.xy / g.view.w * 0.5;
    let start = vec2f(CENTRE.x + from_x[i] * half.x, CENTRE.y - half.y - smallest() * 0.10);
    let end = target_at(i);
    let over = CENTRE + wide[i] * half;
    let v = 1.0 - u;
    let at = start * v * v + over * 2.0 * v * u + end * u * u;
    return vec4f(at, (over - start) * v + (end - over) * u);
}

// quick into view, then steadily down
fn along(u: f32) -> f32 {
    return mix(u, 1.0 - (1.0 - u) * (1.0 - u), 0.45);
}

// close to the viewer at first, then falling away towards the earth
fn length_at(s: f32) -> f32 {
    return smallest() * mix(0.70, 0.20, pow(s, 0.9));
}

struct Pose {
    at: vec2f,
    len: f32,
    // the rocket's own axes (a to the nose) as the viewer sees them: x right, y down, z away
    a: vec3f,
    b: vec3f,
    c: vec3f,
}

fn pose(i: i32, t: f32) -> Pose {
    let u = clamp((t - launch(i)) / (arrival(i) - launch(i)), 0.0, 1.0);
    let s = along(u);
    let path = flight(i, s);
    let dir = normalize(path.zw + vec2f(0.0, 1e-4));
    // pointed away into the picture, more so as it goes
    let pitch = mix(0.42, 0.9, s);
    var o: Pose;
    o.len = length_at(s);
    o.at = path.xy - dir * o.len * 0.3 * cos(pitch) * s;
    o.a = vec3f(dir * cos(pitch), sin(pitch));
    let b = normalize(vec3f(-dir.y, dir.x, 0.0));
    let c = cross(o.a, b);
    let roll = f32(i) * 0.9 + 0.35 + t * 0.55;
    o.b = b * cos(roll) + c * sin(roll);
    o.c = c * cos(roll) - b * sin(roll);
    return o;
}

// a point of the rocket on the screen, and how much bigger its depth makes it
fn project(o: Pose, local: vec3f) -> vec3f {
    let v = o.a * local.x + o.b * local.y + o.c * local.z;
    let k = FOCAL / max(FOCAL + v.z, 0.4);
    return vec3f(o.at + v.xy * o.len * k, k);
}

// the body's radius along its length, -0.5 at the engine to 0.5 at the tip
fn hull(x: f32) -> f32 {
    let body = 0.062;
    if (x > 0.14) {
        let k = (x - 0.14) / 0.36;
        return body * max(1.0 - k * k, 0.0);
    }
    if (x < -0.45) {
        return 0.036 + (-0.45 - x) * 0.4;
    }
    if (x < -0.43) {
        return 0.046;
    }
    return body;
}

// the outline of a fin: x along the rocket, y out from its axis
fn fin2d(p: vec2f) -> f32 {
    var v = array<vec2f, 6>(
        vec2f(-0.07, 0.055),
        vec2f(-0.25, 0.185),
        vec2f(-0.47, 0.205),
        vec2f(-0.56, 0.230),
        vec2f(-0.48, 0.115),
        vec2f(-0.43, 0.050),
    );
    var d = dot(p - v[0], p - v[0]);
    var inside = 1.0;
    var j = 5;
    for (var i = 0; i < 6; i++) {
        let e = v[j] - v[i];
        let w = p - v[i];
        let b = w - e * clamp(dot(w, e) / dot(e, e), 0.0, 1.0);
        d = min(d, dot(b, b));
        let above = p.y >= v[i].y;
        let below = p.y < v[j].y;
        let left = e.x * w.y > e.y * w.x;
        let sides = vec3(above, below, left);
        if (all(sides) || all(!sides)) {
            inside = -inside;
        }
        j = i;
    }
    return inside * sqrt(d);
}

// distance to the rocket, and whether it is a fin that is nearest
fn rocket_sdf(q: vec3f) -> vec2f {
    let around = length(q.yz);
    let body = max(around - hull(q.x), max(q.x - 0.5, -0.5 - q.x));
    // four fins, found by folding the cross section
    let a = abs(q.yz);
    let fin = max(fin2d(vec2f(q.x, max(a.x, a.y))), min(a.x, a.y) - 0.007);
    if (fin < body) {
        return vec2f(fin, 1.0);
    }
    return vec2f(body, 0.0);
}

// the paint, as on the moon's rockets: black and white bands, dark fins with a pale panel
fn paint(q: vec3f, fin: bool, which: i32) -> vec3f {
    let x = q.x;
    if (fin) {
        let a = abs(q.yz);
        let s = max(a.x, a.y);
        var c = vec3f(0.17, 0.185, 0.23);
        if (x > -0.33 && x < -0.22) {
            c = vec3f(0.60, 0.60, 0.59);
            // one, two or three bars: the rocket's number
            let across = (s - 0.108) / 0.022 + f32(which) * 0.5;
            if (x > -0.305 && x < -0.245 && across > 0.0 && across < f32(which) + 1.0
                && fract(across) < 0.5) {
                c = vec3f(0.07);
            }
        }
        return c;
    }
    let dark = x > 0.35 || (x > 0.19 && x < 0.235) || (x > 0.04 && x < 0.085)
        || (x > -0.15 && x < -0.075) || x < -0.45;
    var c = select(vec3f(0.74, 0.74, 0.72), vec3f(0.085, 0.09, 0.11), dark);
    // joins between the plates, and a little grime
    c *= 1.0 - 0.28 * (1.0 - smoothstep(0.0, 0.05, abs(fract(x * 13.0) - 0.5)));
    c *= 0.86 + 0.2 * noise3(q * vec3f(34.0, 60.0, 60.0));
    return c;
}

fn rocket(c: vec3f, p: vec2f, i: i32, o: Pose) -> vec3f {
    if (length(p - o.at) > o.len * 0.85) {
        return c;
    }
    let seen = vec3f((p - o.at) / o.len, FOCAL);
    let eye = vec3f(0.0, 0.0, -FOCAL);
    let dir = normalize(seen);
    let ro = vec3f(dot(eye, o.a), dot(eye, o.b), dot(eye, o.c));
    let rd = vec3f(dot(dir, o.a), dot(dir, o.b), dot(dir, o.c));
    // only rays that pass through the ball round it
    let half = dot(ro, rd);
    let disc = half * half - dot(ro, ro) + 0.41;
    if (disc < 0.0) {
        return c;
    }
    var t = -half - sqrt(disc);
    let far = -half + sqrt(disc);
    var closest = 1e3;
    var best = t;
    for (var k = 0; k < 56; k++) {
        let d = rocket_sdf(ro + rd * t).x;
        if (d < closest) {
            closest = d;
            best = t;
        }
        t += max(d * 0.7, 0.0006);
        if (d < 0.0006 || t > far) {
            break;
        }
    }
    // a pixel's width at that distance, for a smooth edge
    let pixel = 1.1 / (o.len * g.view.w);
    let cover = clamp(1.0 - max(closest, 0.0) / pixel, 0.0, 1.0);
    if (cover <= 0.0) {
        return c;
    }
    let q = ro + rd * best;
    let e = vec2f(1.0, -1.0) * 0.0015;
    let n = normalize(
        e.xyy * rocket_sdf(q + e.xyy).x + e.yyx * rocket_sdf(q + e.yyx).x
            + e.yxy * rocket_sdf(q + e.yxy).x + e.xxx * rocket_sdf(q + e.xxx).x,
    );
    let fin = rocket_sdf(q).y > 0.5;
    // the normal as the viewer sees it
    let nv = o.a * n.x + o.b * n.y + o.c * n.z;
    let key = max(dot(nv, normalize(vec3f(-0.55, -0.6, -0.55))), 0.0);
    let fill = max(dot(nv, normalize(vec3f(0.6, 0.35, -0.2))), 0.0);
    var col = paint(q, fin, i) * (0.14 + 1.05 * key + 0.25 * fill);
    let shine = pow(max(dot(reflect(dir, nv), normalize(vec3f(-0.55, -0.6, -0.55))), 0.0), 22.0);
    col += vec3f(0.6) * shine;
    let edge = pow(1.0 - abs(dot(nv, dir)), 3.0);
    col += vec3f(0.30, 0.36, 0.50) * edge * 0.5;
    // the engine lights the tail from behind
    let aft = clamp((-0.16 - q.x) / 0.36, 0.0, 1.0);
    col += flame(0.5) * aft * aft * (0.10 + 0.7 * edge + 0.5 * max(-n.x, 0.0));
    if (fin) {
        let rim = smoothstep(-0.014, 0.0, fin2d(vec2f(q.x, max(abs(q.y), abs(q.z)))));
        col += flame(0.5) * rim * aft * 0.16;
    }
    return mix(c, col, cover);
}

// the smoke behind a rocket, thrown red by the engine near it
fn trail(c: vec3f, p: vec2f, i: i32, t: f32) -> vec3f {
    let done = max(t - arrival(i), 0.0);
    if (t < launch(i) || done > 2.2) {
        return c;
    }
    let reach = along(clamp((t - launch(i)) / (arrival(i) - launch(i)), 0.0, 1.0));
    var nearest = 1e3;
    var age = 0.0;
    var wide = 1.0;
    var a = vec2f(0.0);
    for (var k = 0; k <= 22; k++) {
        let s = reach * f32(k) / 22.0;
        let path = flight(i, s);
        let len = length_at(s);
        let b = path.xy - normalize(path.zw + vec2f(0.0, 1e-4)) * len * 0.62;
        if (k > 0) {
            let ba = b - a;
            let h = clamp(dot(p - a, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
            let old = 1.0 - (f32(k - 1) + h) / 22.0;
            let w = len * (0.05 + 0.20 * old) * (1.0 + done * 0.6);
            // in widths, so the near end of the trail is as round as the far one
            let d = length(p - a - ba * h) / w;
            if (d < nearest) {
                nearest = d;
                age = old;
                wide = w;
            }
        }
        a = b;
    }
    if (nearest > 2.6) {
        return c;
    }
    let scroll = vec2f(t * 0.5 + f32(i) * 9.0, -t * 0.3);
    let grain = smallest() * 0.040;
    let lump = rough(p / grain + scroll);
    let curl = rough(p / (grain * 0.45) - scroll * 2.0);
    let body = 1.0 - smoothstep(0.35, 1.25, nearest + (0.55 - lump) * 1.5 + (0.5 - curl) * 0.6);
    let thick = body * (1.0 - 0.7 * age) * (1.0 - smoothstep(0.4, 2.2, done));
    let lit = exp(-age * 5.5);
    var smoke = mix(vec3f(0.16, 0.155, 0.16), vec3f(0.52, 0.50, 0.49), clamp(lump * 1.6 - 0.35, 0.0, 1.0));
    smoke = mix(smoke, flame(0.34 + 0.3 * lit * curl), lit * 0.85);
    return mix(c, smoke, clamp(thick * 0.92, 0.0, 1.0));
}

// the engine: a white core with rings of shock in it, a torn orange plume and sparks
fn exhaust(c: vec3f, p: vec2f, i: i32, t: f32, o: Pose) -> vec3f {
    let mouth = project(o, vec3f(-0.5, 0.0, 0.0));
    let end = project(o, vec3f(-1.45, 0.0, 0.0));
    let flick = 0.86 + 0.28 * noise2(vec2f(t * 14.0, f32(i) * 7.0));
    let v = p - mouth.xy;
    let away = length(v) / (o.len * mouth.z);
    var col = c + flame(0.55) * exp(-away * 5.5) * 0.75 * flick;
    if (away > 2.4) {
        return col;
    }
    let axis = end.xy - mouth.xy;
    let h = dot(v, axis) / max(dot(axis, axis), 1e-3);
    let along_it = normalize(axis + vec2f(0.0, 1e-4));
    let across = v.x * along_it.y - v.y * along_it.x;
    // wider as it comes towards the viewer
    let w = o.len * (0.048 * mouth.z + 0.15 * clamp(h, 0.0, 1.2) * end.z);
    if (h > -0.15 && h < 1.35) {
        let turb = rough(vec2f(h * 8.0 - t * 13.0 + f32(i) * 3.0, across / w * 1.8));
        let plume = exp(-pow(across / (w * (0.45 + 1.1 * turb)), 2.0))
            * smoothstep(-0.07, 0.02, h) * (1.0 - smoothstep(0.35, 1.25, h + (0.5 - turb) * 0.5));
        col = mix(col, flame(0.80 - 0.55 * h + (turb - 0.5) * 0.5), clamp(plume * 1.25, 0.0, 1.0));
        let core = exp(-pow(across / (w * 0.30), 2.0)) * smoothstep(-0.07, 0.01, h) * exp(-h * 3.4);
        let diamonds = pow(0.5 + 0.5 * cos(h * 44.0), 6.0) * exp(-h * 3.0)
            * exp(-pow(across / (w * 0.42), 2.0)) * step(0.02, h);
        col += vec3f(1.0, 0.96, 0.85) * (core * 1.1 + diamonds * 0.7) * flick;
    }
    // sparks shed from it
    for (var k = 0; k < 14; k++) {
        let f = f32(k) + f32(i) * 20.0;
        let life = fract(t * (1.1 + hash11(f)) + hash11(f + 3.0));
        let head = mouth.xy + axis * life * 1.4
            + vec2f(along_it.y, -along_it.x) * (hash11(f + 5.0) - 0.5) * o.len * 0.75 * life;
        let lit = cov(seg_d(p, head - along_it * o.len * 0.07, head), 1.2 + 2.2 * hash11(f + 7.0));
        if (lit > 0.0) {
            col += flame(0.85 - 0.5 * life) * lit * (1.0 - life);
        }
    }
    return col;
}

// ---- the hits ----

fn hit(c: vec3f, p: vec2f, i: i32, t: f32) -> vec3f {
    let age = t - arrival(i);
    if (age < 0.0 || t >= SWITCH) {
        return c;
    }
    var o = c;
    let r = planet();
    let spot = target_at(i);
    let v = p - spot;
    let d = length(v);
    let way = v / max(d, 1e-3);

    // the ball of fire: billows inside billows, going to black smoke at the edges
    let grown = r * (0.07 + 0.40 * (1.0 - exp(-age * 3.2)) + 0.045 * age);
    if (d < grown * 1.7) {
        let churn = vec2f(age * 0.7, -age * 1.1);
        let big = rough(v * 3.0 / grown + churn + f32(i) * 11.0);
        let small = rough(v * 8.0 / grown - churn * 2.0 + f32(i) * 23.0);
        let edge = grown * (0.52 + 0.75 * big + 0.3 * small);
        let far = d / edge;
        // lit billows: higher where the noise rises towards the top left
        let lift = big - rough((v / grown + vec2f(0.07, 0.07)) * 3.0 + churn + f32(i) * 11.0);
        let cover = (1.0 - smoothstep(0.86, 1.0, far)) * (1.0 - smoothstep(0.7, 1.9, age));
        let heat = sqrt(max(1.0 - far * far, 0.0)) * 0.80 + (small - 0.5) * 0.55 + lift * 1.3
            - 0.22 * age + 0.14;
        let soot = themed(vec3f(0.24, 0.085, 0.035)) * (0.45 + 1.1 * small);
        o = mix(o, mix(soot, flame(clamp(heat, 0.0, 1.0)), smoothstep(0.0, 0.40, heat)), cover);
    }
    // the flash of it, on everything
    o += flame(0.92) * exp(-d / (r * 0.24)) * exp(-age * 6.0) * 1.5;
    o += flame(0.75) * exp(-age * 6.0) * 0.16;
    o += flame(0.5) * exp(-d / (r * 0.45)) * 0.30;
    o += flame(0.9) * ring(d, age * r * 2.3, r * 0.014 + age * r * 0.035) * exp(-age * 1.9);

    // what it throws up
    if (age < 2.2 && d < r * 2.6) {
        for (var k = 0; k < 16; k++) {
            let f = f32(k) + f32(i) * 16.0;
            let turn = TAU * hash11(f + 2.0);
            let out = vec2f(cos(turn), sin(turn));
            let speed = r * (0.35 + 0.95 * hash11(f + 9.0));
            let head = spot + out * speed * age * (1.0 - 0.17 * age);
            let lit = cov(seg_d(p, head - out * speed * 0.13, head), 1.8 + 3.0 * hash11(f + 4.0));
            if (lit > 0.0) {
                o += flame(0.88 - 0.25 * age) * lit * exp(-age * 1.1);
            }
        }
    }
    return o;
}

// ---- the earth tearing open ----

// rents running out from where the rockets hit, with the light from inside coming through
fn fissures(c: vec3f, p: vec2f, t: f32) -> vec3f {
    if (t < SPLIT - 0.6 || t >= SWITCH) {
        return c;
    }
    var o = c;
    let r = planet();
    let q = (p - CENTRE) / r;
    let d = length(q);
    let swell = smoothstep(SPLIT, BOOM - 0.4, t);

    if (d < 1.0) {
        let v = vec3f(q.x, -q.y, sqrt(1.0 - d * d));
        let warp = vec3f(noise3(v * 4.0), noise3(v * 4.0 + 9.0), noise3(v * 4.0 + 23.0)) - 0.5;
        let n = v + warp * 0.28;
        var near = 9.0;
        for (var i = 0; i < 3; i++) {
            let a = struck(i) * vec2f(1.0, -1.0);
            near = min(near, distance(v, vec3f(a, sqrt(1.0 - dot(a, a)))));
        }
        let front = smoothstep(SPLIT - 0.6, BOOM - 0.8, t) * 2.1 - 0.15;
        let open = 1.0 - smoothstep(front - 0.15, front, near + (noise3(v * 9.0) - 0.5) * 0.45);
        let line = abs(noise3(n * 3.2) * 0.68 + noise3(n * 7.1 + 5.0) * 0.32 - 0.5);
        let molten = (1.0 - smoothstep(0.0, 0.007 + 0.034 * swell, line)) * open;
        let halo = (1.0 - smoothstep(0.0, 0.035 + 0.10 * swell, line)) * open;
        o += flame(0.5) * halo * (0.25 + 0.6 * swell);
        o = mix(o, flame(0.62 + 0.4 * molten), smoothstep(0.05, 0.75, molten));
        o += flame(0.45) * open * swell * swell * 0.45;
    }
    // shafts of it get out past the edge
    let way = normalize(q + vec2f(1e-4, 0.0));
    let shaft = pow(rough(way * 11.0 + vec2f(0.0, t * 0.8)), 5.0);
    o += flame(0.72) * shaft * exp(-max(d - 0.5, 0.0) / (0.25 + 1.6 * swell)) * swell * swell * 3.2;
    o += flame(0.55) * exp(-abs(d - 1.0) * 9.0) * swell * 0.6;
    return o;
}

// everything being drawn back into the middle, just before it goes
fn indraw(c: vec3f, p: vec2f, t: f32) -> vec3f {
    if (t < DRAWN || t >= BOOM) {
        return c;
    }
    let k = smoothstep(DRAWN, BOOM - 0.08, t);
    let r = planet();
    let v = p - CENTRE;
    let d = length(v);
    let turn = atan2(v.y, v.x);
    var o = c * (1.0 - 0.92 * k);
    let dash = pow(noise2(vec2f(turn * 26.0, d / 70.0 + t * 16.0)), 7.0);
    o += flame(0.8) * dash * smoothstep(r * 0.12, r * 0.7, d) * exp(-d / (r * 2.0)) * k * 3.5;
    o += flame(1.0) * exp(-d / (r * (0.015 + 0.09 * (1.0 - k)))) * k * 3.0;
    o += flame(0.9) * exp(-abs(v.y) / 3.0) * exp(-abs(v.x) / (r * 1.5 * k + 1.0)) * k * 2.0;
    return o;
}

// ---- the end of the world ----

fn boom(c: vec3f, p: vec2f, t: f32) -> vec3f {
    if (t < BOOM || t >= SWITCH) {
        return c;
    }
    let a = t - BOOM;
    let all = smallest();
    let R = 0.38 * all;
    let v = p - CENTRE;
    let d = length(v);
    let way = v / max(d, 1e-3);
    var o = c;

    let grown = R * (0.15 + 3.3 * (1.0 - exp(-a * 2.3)));
    let big = rough(v * 3.4 / grown - way * a * 2.4 + 3.0);
    let small = rough(v * 9.0 / grown - way * a * 5.0 + 31.0);
    let edge = grown * (0.55 + 0.7 * big + 0.28 * small);
    let cover = 1.0 - smoothstep(edge * 0.72, edge, d);
    let heat = clamp(1.3 - 0.8 * d / edge + (small - 0.5) * 0.9 + (big - 0.5) * 0.4, 0.0, 1.0);
    o = mix(o, flame(heat), cover);

    let rays = pow(rough(way * 12.0 + vec2f(a * 1.6, 0.0)), 4.0);
    o += flame(0.82) * rays * exp(-d / (R * (1.0 + 5.0 * a))) * 5.0 * smoothstep(0.0, 0.12, a);
    // the lens: a long bar of light across, a shorter one down
    o += flame(0.9) * exp(-abs(v.y) / (5.0 + 30.0 * a)) * exp(-abs(v.x) / (all * 1.4))
        * 2.6 * exp(-a * 1.4);
    o += flame(0.85) * exp(-abs(v.x) / (4.0 + 12.0 * a)) * exp(-abs(v.y) / (all * 0.6))
        * 1.6 * exp(-a * 1.8);
    // two shock waves, right off the screen
    o += flame(1.0) * ring(d, a * all * 1.9, 24.0 + 60.0 * a) * exp(-a * 0.9) * 1.3;
    o += flame(0.72) * ring(d, a * all * 1.05, 40.0 + 90.0 * a) * exp(-a * 1.1) * 0.8;
    o += flame(0.95) * exp(-a * 9.0) * 0.8;
    return o;
}

// pieces of the world coming past the viewer
fn chunks(c: vec3f, p: vec2f, t: f32) -> vec3f {
    let a = t - BOOM - 0.08;
    if (a < 0.0 || a > 4.4) {
        return c;
    }
    var o = c;
    let R = 0.38 * smallest();
    let fade = 1.0 - smoothstep(3.4, 4.4, a);
    for (var i = 0; i < 40; i++) {
        let f = f32(i);
        let turn = TAU * hash11(f + 41.0);
        let way = vec2f(cos(turn), sin(turn));
        // bigger and faster apart the nearer it comes
        let near = 1.0 / max(1.0 - a * (0.07 + 0.30 * hash11(f + 47.0)), 0.16);
        let at = CENTRE + way * R * (0.15 + (0.10 + 0.70 * hash11(f + 43.0)) * a) * near;
        let scale = R * (0.014 + 0.070 * pow(hash11(f + 53.0), 2.0)) * near;
        let rel = p - at;
        let far = length(rel);
        let tail = at - way * scale * (3.0 + 4.0 * hash11(f + 59.0));
        let streak = seg_d(p, tail, at);
        if (streak < scale * 1.4) {
            let back = clamp(length(p - tail) / max(length(at - tail), 1.0), 0.0, 1.0);
            o += flame(0.35 + 0.5 * back) * exp(-pow(streak / (scale * (0.25 + 0.55 * back)), 2.0))
                * back * fade * 0.9;
        }
        if (far < scale * 1.5) {
            let spin = turn + a * (hash11(f + 61.0) - 0.5) * 7.0;
            // straight sides between seven corners
            let rim = fract((atan2(rel.y, rel.x) + spin) / TAU) * 7.0;
            let side = floor(rim);
            let here = 0.55 + 0.75 * hash12(vec2f(side, f));
            let next = 0.55 + 0.75 * hash12(vec2f((side + 1.0) % 7.0, f));
            let edge = scale * mix(here, next, fract(rim));
            let cover = clamp((edge - far) * g.view.w + 0.5, 0.0, 1.0);
            if (cover > 0.0) {
                let turned = vec2f(
                    rel.x * cos(spin) - rel.y * sin(spin),
                    rel.x * sin(spin) + rel.y * cos(spin),
                ) / scale;
                let pits = rough(turned * 3.0 + f);
                let face = 0.55 + 0.9 * hash12(vec2f(side + 3.0, f));
                // dark rock, white hot on the side that was towards the blast
                let facing = clamp(dot(rel / edge, -way), 0.0, 1.0);
                var rock = vec3f(0.085, 0.048, 0.038) * (0.4 + 1.4 * pits) * face;
                rock += flame(0.45 + 0.4 * pits) * pow(facing, 2.0) * 1.4;
                rock += flame(0.6) * (1.0 - smoothstep(0.0, 0.08, abs(pits - 0.5))) * 0.8;
                o = mix(o, rock, cover * fade);
            }
        }
    }
    return o;
}

// ---- coming out the other side ----

// where `shattered` has its sun, as the view pulls back
fn sun_seen() -> vec2f {
    return CENTRE + vec2f(-0.74, -0.74) * planet();
}

// the white, then gold, then fire, which burns back from the middle in a ragged ring
fn white(c: vec3f, p: vec2f, t: f32) -> vec3f {
    if (t < BOOM + 0.6) {
        return c;
    }
    let k = clamp((t - BURN) / 2.9, 0.0, 1.0);
    if (k >= 1.0) {
        return c;
    }
    let most = length(g.view.xy / g.view.w) * 0.5;
    let v = p - CENTRE;
    let d = length(v);
    let way = v / max(d, 1e-3);

    // not a blank sheet: light pouring out of the middle, and waves running through it
    var hot = mix(vec3f(1.0, 0.95, 0.84), flame(0.80), smoothstep(9.4, 10.8, t));
    hot = mix(hot, flame(0.50), smoothstep(10.9, 12.2, t));
    let turn = way * 9.0 + vec2f(0.0, d / 900.0 - t * 1.4);
    let shaft = rough(turn) * 0.6 + rough(way * 23.0 + vec2f(t * 0.9, 0.0)) * 0.4;
    let away = smoothstep(0.0, most * 0.55, d);
    hot *= 1.0 - 0.38 * smoothstep(0.62, 0.30, shaft) * away;
    hot = mix(hot, vec3f(1.0, 0.99, 0.95), smoothstep(0.52, 0.80, shaft) * 0.85);
    for (var i = 0; i < 3; i++) {
        let gone = t - (BOOM + 0.95 + f32(i) * 0.55);
        if (gone > 0.0) {
            let at = gone * most * 1.15;
            hot *= 1.0 - 0.30 * ring(d, at - 55.0, 45.0) * exp(-gone * 0.8);
            hot = mix(hot, vec3f(1.0), ring(d, at, 26.0) * exp(-gone * 0.8));
        }
    }
    hot = mix(hot, vec3f(1.0), exp(-d / (smallest() * 0.22)) * (1.0 - k));
    if (t < BURN) {
        return mix(c, hot, smoothstep(BOOM + 0.65, BOOM + 1.15, t));
    }
    let torn = (rough(p * 0.006 + vec2f(t * 0.5, -t * 0.3)) - 0.5) * 520.0
        + (rough(p * 0.022 - vec2f(t, t * 1.7)) - 0.5) * 180.0;
    let front = -320.0 + (most + 1100.0) * pow(k, 1.25);
    let far = d + torn;
    var o = mix(c, hot, smoothstep(front - 300.0, front + 20.0, far));
    // the burning edge of it
    o += flame(0.8) * ring(far, front, 85.0) * (1.0 - smoothstep(0.75, 1.0, k)) * 1.15;
    o += flame(0.6) * (1.0 - k) * (1.0 - k) * 0.22;
    return o;
}

// the sun catching, the last shudder of the planet and the embers left
fn aftermath(c: vec3f, p: vec2f, t: f32) -> vec3f {
    if (t < BURN) {
        return c;
    }
    var o = c;
    let r = planet();
    let v = p - CENTRE;
    let d = length(v);

    let catching = exp(-pow((t - 13.0) / 0.55, 2.0));
    if (catching > 0.002) {
        let s = p - sun_seen();
        let R = 0.36 * smallest();
        o += flame(0.88) * exp(-length(s) / (R * 0.45)) * catching * 1.1;
        o += flame(0.8) * exp(-abs(s.y) / 5.0) * exp(-abs(s.x) / (R * 3.0)) * catching * 1.3;
    }

    let last = t - LAST;
    if (last > 0.0) {
        let fade = 1.0 - smoothstep(1.0, 1.6, last);
        o += flame(0.72) * ring(d, r * (1.0 + last * 2.2), r * (0.03 + 0.08 * last))
            * exp(-last * 1.6) * fade;
        o += flame(0.6) * exp(-pow(last / 0.18, 2.0)) * exp(-d / (r * 1.6)) * 0.4;
    }

    // embers thrown clear
    let age = t - BURN;
    let fade = 1.0 - smoothstep(3.2, 5.2, age);
    if (fade > 0.0) {
        for (var i = 0; i < 60; i++) {
            let f = f32(i);
            let turn = TAU * hash11(f + 2.0);
            let way = vec2f(cos(turn), sin(turn));
            let speed = 0.10 + 0.48 * hash11(f + 9.0);
            let out = r * 0.9 + 0.36 * smallest() * speed * age * (1.5 - 0.13 * age);
            let head = CENTRE + way * out;
            let lit = cov(seg_d(p, head - way * 40.0 * speed, head), 1.8 + 2.8 * hash11(f + 4.0));
            if (lit > 0.0) {
                o += flame(0.72) * lit * fade;
            }
        }
    }
    return o;
}

// ---- the whole of it ----

fn shake(t: f32) -> vec2f {
    var force = 0.0;
    for (var i = 0; i < 3; i++) {
        let age = t - arrival(i);
        if (age >= 0.0) {
            force += 24.0 * exp(-age * 4.0);
        }
    }
    // a rumble that builds, then nothing at all before the blast
    force += smoothstep(SPLIT, DRAWN, t) * 15.0 * (1.0 - smoothstep(DRAWN, DRAWN + 0.3, t));
    if (t >= BOOM) {
        force += 62.0 * exp(-(t - BOOM) * 1.05);
    }
    // the cracks running, and the last of it
    force += 5.0 * smoothstep(11.6, 12.4, t) * (1.0 - smoothstep(14.8, 15.6, t));
    if (t >= LAST) {
        force += 20.0 * exp(-(t - LAST) * 2.8);
    }
    force *= 1.0 - smoothstep(16.6, 17.2, t);
    return force * vec2f(sin(t * 53.0) + 0.5 * sin(t * 97.0), sin(t * 71.0 + 1.0) + 0.5 * sin(t * 113.0)) * 0.7;
}

// how far the shock waves drag the picture at p
fn bend(p: vec2f, t: f32) -> vec2f {
    let r = planet();
    let all = smallest();
    var o = vec2f(0.0);
    let v = p - CENTRE;
    let d = length(v);
    let way = v / max(d, 1e-3);
    if (t < SWITCH) {
        for (var i = 0; i < 3; i++) {
            let age = t - arrival(i);
            if (age >= 0.0) {
                let w = p - target_at(i);
                let far = length(w);
                o -= w / max(far, 1e-3) * ring(far, age * r * 2.3, r * 0.08) * exp(-age * 1.8) * 38.0;
            }
        }
    }
    if (t >= BOOM) {
        let a = t - BOOM;
        o -= way * ring(d, a * all * 1.9, 110.0) * exp(-a * 0.7) * 80.0;
    }
    if (t >= LAST) {
        let a = t - LAST;
        o -= way * ring(d, r * (1.0 + a * 2.2), r * 0.11) * exp(-a * 1.6) * 34.0
            * (1.0 - smoothstep(0.8, 1.4, a));
    }
    return o;
}

// where in the frame underneath p looks: pushed in on as the ground splits, then sucked small
fn lens(p: vec2f, t: f32) -> vec2f {
    if (t >= SWITCH) {
        return p;
    }
    let r = planet();
    let v = p - CENTRE;
    let d = length(v) / r;
    // only round the planet, so the corners and the signature stay put
    let push = 0.16 * smoothstep(SPLIT - 0.5, DRAWN, t) * exp(-pow(d / 2.1, 4.0));
    let draw = smoothstep(DRAWN, BOOM - 0.08, t) * (1.0 - step(BOOM, t));
    let suck = 1.4 * draw * draw * exp(-pow(d / 1.7, 2.0));
    return CENTRE + v * (1.0 + suck) / (1.0 + push);
}

// the frame underneath at a point between its pixels
fn look(at: vec2f) -> vec3f {
    let last = vec2i(g.view.xy) - vec2i(1);
    let q = clamp(at - 0.5, vec2f(0.0), g.view.xy - 1.0);
    let i = vec2i(q);
    let f = fract(q);
    let a = textureLoad(scene, i, 0).rgb;
    let b = textureLoad(scene, min(i + vec2i(1, 0), last), 0).rgb;
    let c = textureLoad(scene, min(i + vec2i(0, 1), last), 0).rgb;
    let d = textureLoad(scene, min(i + vec2i(1, 1), last), 0).rgb;
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

@fragment
fn fs_intro(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = to_svg(frag.xy);
    let t = g.params[15].x;
    let moved = p + shake(t);
    let drag = bend(moved, t);
    let sp = lens(moved + drag, t);
    var c = look(frag.xy + (sp - p) * g.view.w);
    // the big wave splits the colours as it passes
    if (t >= BOOM && length(drag) > 4.0) {
        c.r = look(frag.xy + (sp + drag * 0.18 - p) * g.view.w).r;
        c.b = look(frag.xy + (sp - drag * 0.18 - p) * g.view.w).b;
    }

    c = fissures(c, sp, t);
    for (var i = 0; i < 3; i++) {
        c = trail(c, moved, i, t);
    }
    // the first away is the furthest
    for (var i = 0; i < 3; i++) {
        if (t >= launch(i) && t < arrival(i)) {
            let o = pose(i, t);
            c = rocket(c, moved, i, o);
            c = exhaust(c, moved, i, t, o);
        }
    }
    for (var i = 0; i < 3; i++) {
        c = hit(c, sp, i, t);
    }
    c = indraw(c, moved, t);
    c = boom(c, moved, t);
    c = chunks(c, moved, t);
    c = white(c, moved, t);
    c = aftermath(c, moved, t);
    return vec4f(clamp(c, vec3f(0.0), vec3f(1.0)), 1.0);
}
