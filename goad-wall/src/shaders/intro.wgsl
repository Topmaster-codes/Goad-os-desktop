// What leads up to the hidden wallpaper: three missiles come down on the earth, it goes up in a
// white flash, and the flash clears on the broken planet. Laid over the finished frame of `earth`
// and then of `shattered`, which it may shake and bend; the cracks and the flying rock are the
// latter's own (its params[3]). params[15].x is the time since the start, in seconds, and
// params[0].w the earth's zoom while it is still the one shown. intro.rs holds the same times.

@group(1) @binding(0) var scene: texture_2d<f32>;

const CENTRE: vec2f = vec2f(960.0, 540.0);
// the earth is gone and `shattered` is underneath from here, hidden by the flash
const SWITCH: f32 = 5.8;
const BLAST: f32 = 4.4;
const CLEARING: f32 = 6.3;

// when each missile leaves, and when it arrives
fn launch(i: i32) -> f32 {
    var at = array<f32, 3>(0.6, 1.1, 1.6);
    return at[i];
}

fn arrival(i: i32) -> f32 {
    var at = array<f32, 3>(3.0, 3.5, 4.0);
    return at[i];
}

fn smallest() -> f32 {
    let seen = g.view.xy / g.view.w;
    return min(seen.x, seen.y);
}

// the planet's radius in the frame underneath
fn planet() -> f32 {
    if (g.params[15].x < SWITCH) {
        return 0.41 * smallest() * g.params[0].w;
    }
    return 0.36 * smallest();
}

// the same places as `impact` in shattered.wgsl, with y down
fn target_at(i: i32) -> vec2f {
    var at = array<vec2f, 3>(vec2f(-0.38, -0.22), vec2f(0.34, -0.05), vec2f(-0.05, 0.36));
    return CENTRE + at[i] * planet();
}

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

// from dark red through orange to white, in the theme's hue
fn flame(k: f32) -> vec3f {
    let low = mix(vec3f(0.28, 0.02, 0.0), vec3f(1.0, 0.42, 0.04), clamp(k * 1.7, 0.0, 1.0));
    let c = mix(low, vec3f(1.0, 0.82, 0.38), clamp(k * 2.0 - 0.9, 0.0, 1.0));
    return mix(themed(c), vec3f(1.0, 0.97, 0.9), clamp(k * 3.0 - 2.2, 0.0, 1.0));
}

// ---- the missiles ----

// where missile i is, u of the way along its flight
fn flight(i: i32, u: f32) -> vec2f {
    var side = array<f32, 3>(-0.78, 0.86, 0.22);
    var bend = array<f32, 3>(0.10, -0.06, 0.30);
    let half = g.view.xy / g.view.w * 0.5;
    let start = vec2f(CENTRE.x + side[i] * half.x, CENTRE.y - half.y - 90.0);
    let end = target_at(i);
    let over = vec2f(mix(start.x, end.x, 0.7) + bend[i] * half.x, mix(start.y, end.y, 0.12));
    let v = 1.0 - u;
    return start * v * v + over * 2.0 * v * u + end * u * u;
}

// gathering speed on the way down
fn along(u: f32) -> f32 {
    return u * (0.55 + 0.45 * u);
}

fn missile(c: vec3f, p: vec2f, i: i32, t: f32) -> vec3f {
    if (t < launch(i)) {
        return c;
    }
    var o = c;
    let u = clamp((t - launch(i)) / (arrival(i) - launch(i)), 0.0, 1.0);
    let done = max(t - arrival(i), 0.0);
    let reach = along(u);

    // the smoke it leaves, older and wider further back
    var nearest = 1e6;
    var age = 0.0;
    var a = flight(i, 0.0);
    for (var k = 1; k <= 24; k++) {
        let b = flight(i, reach * f32(k) / 24.0);
        let ba = b - a;
        let h = clamp(dot(p - a, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
        let d = length(p - a - ba * h);
        if (d < nearest) {
            nearest = d;
            age = 1.0 - (f32(k - 1) + h) / 24.0;
        }
        a = b;
    }
    let puff = rough(p * 0.07 + vec2f(f32(i) * 9.0, t * 0.6));
    let wide = (3.0 + 24.0 * age) * (0.45 + 1.1 * puff);
    let smoke = exp(-pow(nearest / wide, 2.0)) * (1.0 - 0.75 * age) * exp(-done * 1.8);
    let lit = exp(-age * reach * 22.0);
    o = mix(o, mix(vec3f(0.55, 0.53, 0.52), flame(0.65), lit), smoke * 0.8);

    if (done > 0.0) {
        return o;
    }
    // the missile itself, nearer and so bigger at first
    let tip = flight(i, reach);
    let dir = normalize(tip - flight(i, max(reach - 0.01, 0.0)) + vec2f(0.0, 1e-4));
    let size = mix(3.1, 1.05, u);
    let rel = p - tip;
    let x = dot(rel, dir) / size;
    let y = (rel.x * dir.y - rel.y * dir.x) / size;

    // exhaust, flickering behind the tail at x = -30
    let back = -30.0 - x;
    let flick = 0.75 + 0.5 * noise2(vec2f(t * 30.0, f32(i) * 7.0));
    if (back > -3.0) {
        let jet = exp(-pow(y / (3.0 + back * 0.12), 2.0)) * exp(-max(back, 0.0) / (26.0 * flick));
        o = mix(o, flame(0.55 + 0.5 * jet), clamp(jet * 1.3, 0.0, 1.0));
    }
    o += flame(0.6) * exp(-length(vec2f(x + 34.0, y)) / 16.0) * 0.5 * flick;

    // body, nose and fins, from their distances
    let nose = clamp((x - 6.0) / 24.0, 0.0, 1.0);
    let radius = 7.0 * sqrt(max(1.0 - nose * nose, 0.0));
    let body = max(abs(y) - radius, max(-30.0 - x, x - 30.0));
    let sweep = clamp((-12.0 - x) / 18.0, 0.0, 1.0);
    let fins = max(abs(y) - 7.0 - 10.0 * sweep, max(-31.0 - x, x + 12.0));
    let shade = clamp(0.5 + y / 14.0, 0.0, 1.0);
    var metal = mix(vec3f(0.86, 0.86, 0.85), vec3f(0.24, 0.24, 0.27), shade);
    if (x > 12.0 || (x > -6.0 && x < -1.0)) {
        metal *= themed(vec3f(0.95, 0.35, 0.12));
    }
    o = mix(o, vec3f(0.22, 0.22, 0.25), clamp(0.5 - fins * size * g.view.w, 0.0, 1.0));
    o = mix(o, metal, clamp(0.5 - body * size * g.view.w, 0.0, 1.0));
    return o;
}

// ---- the explosions ----

// a ring running outwards: 1 on it, 0 away from it
fn ring(d: f32, at: f32, width: f32) -> f32 {
    return exp(-pow((d - at) / width, 2.0));
}

fn hit(c: vec3f, p: vec2f, i: i32, t: f32) -> vec3f {
    let age = t - arrival(i);
    if (age < 0.0 || t >= SWITCH) {
        return c;
    }
    var o = c;
    let r = planet();
    let v = p - target_at(i);
    let d = length(v);
    let way = v / max(d, 1e-3);

    // the ball of fire, boiling at its edge
    let size = r * (0.04 + 0.19 * (1.0 - exp(-age * 3.5)) + 0.05 * age);
    // billows, rolling outwards
    let billow = rough(v * 3.2 / size - way * age * 2.2 + f32(i) * 11.0);
    let edge = size * (0.55 + 0.9 * billow);
    let cover = 1.0 - smoothstep(edge * 0.6, edge, d);
    let boil = rough(p * 9.0 / r + way * age * 2.0 + f32(i) * 5.0);
    let heat = 1.15 - 0.7 * d / max(edge, 1.0) - 0.22 * age + (boil - 0.5) * 0.7;
    o = mix(o, flame(clamp(heat, 0.0, 1.0)), cover * clamp(2.6 - age * 0.9, 0.0, 1.0));

    o += flame(0.75) * exp(-d / (r * 0.16)) * exp(-age * 5.0) * 2.2;
    o += flame(0.55) * exp(-d / (r * 0.30)) * 0.35;
    o += flame(0.8) * ring(d, age * r * 1.4, r * 0.012 + age * r * 0.02) * exp(-age * 2.4);
    return o;
}

// the planet giving way: fire and shafts of light out of its middle
fn blast(c: vec3f, p: vec2f, t: f32) -> vec3f {
    if (t < BLAST || t >= SWITCH) {
        return c;
    }
    let k = (t - BLAST) / (SWITCH - BLAST);
    let r = planet();
    let v = p - CENTRE;
    let d = length(v);
    let way = v / max(d, 1e-3);
    var o = c;

    let shafts = pow(rough(way * 9.0 + vec2f(0.0, k * 2.0)), 4.0) * exp(-d / (r * (0.4 + 2.6 * k)));
    o += flame(0.78) * shafts * 4.0 * smoothstep(0.0, 0.35, k);

    let size = r * (0.08 + 2.1 * k * k);
    let billow = rough(v * 4.0 / size - way * t * 2.0 + 3.0);
    let edge = size * (0.5 + 1.0 * billow);
    let cover = 1.0 - smoothstep(edge * 0.65, edge, d);
    let boil = rough(p * 6.0 / r - way * t * 2.5);
    let heat = clamp(1.25 - 0.75 * d / edge + (boil - 0.5) * 0.6 + 0.4 * k, 0.0, 1.0);
    o = mix(o, flame(heat), cover);
    o += flame(0.6) * exp(-d / (r * (0.3 + 1.4 * k))) * k * 1.2;
    return o;
}

// what is still flying as the flash clears
fn aftermath(c: vec3f, p: vec2f, t: f32) -> vec3f {
    if (t < SWITCH) {
        return c;
    }
    var o = c;
    let r = planet();
    let v = p - CENTRE;
    let d = length(v);
    let age = t - SWITCH;
    let fade = 1.0 - smoothstep(3.0, 5.0, age);
    o += flame(0.62) * ring(d, r * (1.0 + age * 0.75), r * (0.03 + 0.03 * age)) * exp(-age * 0.7)
        * fade * 0.8;
    // embers thrown clear
    for (var i = 0; i < 44; i++) {
        let f = f32(i);
        let turn = TAU * hash11(f + 2.0);
        let way = vec2f(cos(turn), sin(turn));
        let speed = 0.12 + 0.5 * hash11(f + 9.0);
        let out = r * (0.9 + speed * age * (1.6 - 0.14 * age));
        let head = CENTRE + way * out;
        let spark = seg_d(p, head - way * r * speed * 0.14, head);
        o += flame(0.72) * cov(spark, 2.0 + 2.5 * hash11(f + 4.0)) * fade;
    }
    return o;
}

// ---- the whole of it ----

fn shake(t: f32) -> vec2f {
    var force = 0.0;
    for (var i = 0; i < 3; i++) {
        let age = t - arrival(i);
        if (age >= 0.0) {
            force += 13.0 * exp(-age * 5.0);
        }
    }
    if (t >= BLAST) {
        force += mix(26.0 * smoothstep(BLAST, SWITCH, t), 14.0 * exp(-(t - SWITCH) * 1.3), step(SWITCH, t));
    }
    return force * vec2f(sin(t * 71.0) + 0.5 * sin(t * 113.0), sin(t * 89.0 + 1.0) + 0.5 * sin(t * 131.0)) * 0.7;
}

// how far a shock bends the picture here
fn bend(p: vec2f, t: f32) -> vec2f {
    let r = planet();
    var o = vec2f(0.0);
    for (var i = 0; i < 3; i++) {
        let age = t - arrival(i);
        if (age >= 0.0 && t < SWITCH) {
            let v = p - target_at(i);
            let d = length(v);
            o -= v / max(d, 1e-3) * ring(d, age * r * 1.4, r * 0.06) * exp(-age * 2.0) * 26.0;
        }
    }
    if (t >= SWITCH) {
        let age = t - SWITCH;
        let v = p - CENTRE;
        let d = length(v);
        o -= v / max(d, 1e-3) * ring(d, r * (1.0 + age * 0.75), r * 0.09) * exp(-age * 0.9) * 22.0;
    }
    return o;
}

// 0 to 1 of white over everything; it clears last where the sun is
fn flash(p: vec2f, t: f32) -> f32 {
    if (t < CLEARING) {
        return smoothstep(4.9, 5.75, t);
    }
    let r = 0.36 * smallest();
    let sun = CENTRE + vec2f(-0.74, -0.74) * r;
    let late = 0.6 * exp(-length(p - sun) / (r * 0.8));
    return 1.0 - smoothstep(0.0, 1.0, (t - CLEARING - late) / 1.8);
}

@fragment
fn fs_intro(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = to_svg(frag.xy);
    let t = g.params[15].x;
    let moved = frag.xy + (shake(t) + bend(p, t)) * g.view.w;
    let last = g.view.xy - vec2f(1.0);
    var c = textureLoad(scene, vec2i(clamp(moved, vec2f(0.0), last)), 0).rgb;

    for (var i = 0; i < 3; i++) {
        c = missile(c, p, i, t);
    }
    for (var i = 0; i < 3; i++) {
        c = hit(c, p, i, t);
    }
    c = blast(c, p, t);
    c = aftermath(c, p, t);
    return vec4f(mix(c, vec3f(1.0, 0.98, 0.94), flash(p, t)), 1.0);
}
