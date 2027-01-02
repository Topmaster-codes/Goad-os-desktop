// "shattered": a burnt earth, split open and glowing, with the sun coming up behind it and a belt
// of rock turning round it. The land is the same vector map as `earth` (globe.rs); the rest is
// made here, so there are no pictures. Everything is painted in Lambda Orange's fire and then
// turned to the hue of the theme in use (`themed`). params: 0 to 2 the camera's right, up and forward (towards the
// viewer) in the earth's own axes; 3 is (how far the debris has flown out, how far the cracks have
// run, how much closer the view is, a flare along the cracks): (1, 1, 1, 0) except while intro.wgsl
// is breaking the planet.
//
// The overlay mesh holds three things, told apart by place.w: 0 land (longitude, latitude),
// 1 a corner of a rock (rock number, corner), 2 a corner of the signature.

const CENTRE: vec2f = vec2f(960.0, 540.0);
// rocks before this number are the big ones that drift near the edges of the screen
const BIG: u32 = 7u;
// and from this one on they are puffs of dust
const DUST: u32 = 1300u;

fn radius() -> f32 {
    let seen = g.view.xy / g.view.w;
    return 0.36 * min(seen.x, seen.y);
}

// the intro starts close in on the planet and pulls back
fn pull() -> f32 {
    return max(g.params[3].z, 1.0);
}

// where a point of the scene lands on the screen, that taken into account
fn pulled(p: vec2f) -> vec2f {
    return CENTRE + (p - CENTRE) * pull();
}

fn sun_at() -> vec2f {
    return CENTRE + vec2f(-0.74, -0.74) * radius();
}

// ---- noise ----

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

fn fbm(p: vec3f) -> f32 {
    return noise3(p) * 0.55 + noise3(p * 2.03 + 17.0) * 0.3 + noise3(p * 4.11 + 41.0) * 0.15;
}

// a thin winding line wherever the noise crosses its middle
fn crack(p: vec3f, width: f32) -> f32 {
    return 1.0 - smoothstep(0.0, width, abs(fbm(p) - 0.5));
}

// dark red through orange to nearly white
fn fire(k: f32) -> vec3f {
    let low = mix(vec3f(0.35, 0.03, 0.0), vec3f(1.0, 0.36, 0.03), clamp(k * 1.6, 0.0, 1.0));
    return mix(low, vec3f(1.0, 0.86, 0.5), clamp(k * 1.6 - 0.8, 0.0, 1.0));
}

// ---- the sun ----

// the light it spills; `open` is 0 over the planet, which hides the disc itself
fn glare(p: vec2f, open: f32) -> vec3f {
    let t = g.view.z;
    let r = radius();
    let v = p - sun_at();
    let d = length(v) / r;
    let pulse = 1.0 + 0.05 * osc(t, 10.0, 0.0);
    var c = vec3f(1.0, 0.42, 0.08) * exp(-d * 2.6) * 0.42;
    c += vec3f(1.0, 0.72, 0.36) * exp(-d * 9.0) * 0.9;
    // a long streak across, and a few rays that turn very slowly
    let streak = exp(-abs(v.y) / (r * 0.012)) * exp(-abs(v.x) / (r * 1.1));
    c += vec3f(1.0, 0.6, 0.28) * streak * 0.6;
    let turn = atan2(v.y, v.x);
    let rays = pow(abs(cos(turn * 3.0 + TAU * t / 600.0)), 60.0)
        + 0.5 * pow(abs(cos(turn * 7.0 - TAU * t / 300.0)), 90.0);
    c += vec3f(1.0, 0.64, 0.3) * rays * exp(-d * 2.4) * 0.3;
    c += vec3f(1.0, 0.95, 0.82) * smoothstep(0.17, 0.08, d) * open;
    return c * pulse * mix(0.6, 1.0, open);
}

// ---- the planet ----

// where the three missiles hit, as the camera sees the globe (intro.wgsl aims at the same places)
fn impact(i: i32) -> vec3f {
    var at = array<vec2f, 3>(vec2f(-0.38, 0.22), vec2f(0.34, 0.05), vec2f(-0.05, -0.36));
    let a = at[i];
    return vec3f(a, sqrt(1.0 - dot(a, a)));
}

// how far the cracks have got: x is 1 where they are open, y where one is just splitting
fn broken(n: vec3f, v: vec3f) -> vec2f {
    let spread = g.params[3].y;
    if (spread >= 1.0) {
        return vec2f(1.0, 0.0);
    }
    var d = 9.0;
    for (var i = 0; i < 3; i++) {
        d = min(d, distance(v, impact(i)));
    }
    // a ragged front
    d += (fbm(n * 6.0) - 0.5) * 0.5;
    let front = spread * 2.4 - 0.3;
    let tip = exp(-pow((d - front) / 0.09, 2.0)) * min(spread * 12.0, 1.0) * (1.0 - spread);
    return vec2f(1.0 - smoothstep(front - 0.12, front, d), tip);
}

// the colour of the planet at a point: n on the globe, v the same as the camera sees it
fn surface(n: vec3f, v: vec3f, land: f32) -> vec3f {
    let t = g.view.z;
    let warp = vec3f(noise3(n * 5.0), noise3(n * 5.0 + 9.0), noise3(n * 5.0 + 23.0)) - 0.5;
    // broken edges, not flowing ones
    let jag = vec3f(noise3(n * 24.0), noise3(n * 24.0 + 5.0), noise3(n * 24.0 + 13.0)) - 0.5;
    let q = n + warp * 0.16 + jag * 0.055;

    let grain = fbm(n * 14.0);
    var ground = mix(
        vec3f(0.032, 0.018, 0.018),
        mix(vec3f(0.12, 0.062, 0.042), vec3f(0.23, 0.12, 0.068), grain),
        land,
    );

    // where the planet broke worst
    let heat = smoothstep(0.40, 0.70, fbm(n * 1.7 + 11.0));
    let wide = crack(q * 3.1, 0.018 + 0.028 * heat);
    let fine = crack(q * 8.5 + 5.0, 0.028) * smoothstep(0.25, 0.8, heat);
    let pulse = 0.82 + 0.18 * osc(t, 6.0, noise3(n * 4.0));
    let open = broken(n, v);
    var molten = wide * (0.28 + 0.85 * heat) + fine * 0.5 * (0.4 + 0.6 * land);
    molten *= mix(0.7, 1.0, land) * pulse * open.x;
    // white hot where the ground is giving way
    molten += crack(q * 3.1, 0.045) * open.y * 2.2;
    molten *= 1.0 + 0.9 * g.params[3].w;
    var c = ground + fire(molten) * smoothstep(0.02, 0.55, molten);
    // the ground round an open seam glows too
    c += vec3f(0.55, 0.11, 0.0) * heat * heat * (0.10 + 0.16 * crack(q * 3.1, 0.12)) * pulse * open.x;

    // ash and smoke lying over it
    let drift = vec3f(cos(TAU * t / 600.0), sin(TAU * t / 600.0), 0.0) * 0.35;
    let smoke = smoothstep(0.48, 0.74, fbm(q * 3.4 + drift));
    c = mix(c, vec3f(0.085, 0.052, 0.045), smoke * 0.72 * mix(0.35, 1.0, open.x));

    // lit from behind and above on the left, with a little fill so the near side still reads
    let from_sun = normalize(vec3f(-0.66, 0.66, -0.36));
    let lit = max(dot(v, from_sun), 0.0);
    let fill = max(dot(v, normalize(vec3f(0.45, -0.1, 0.9))), 0.0);
    c *= 0.82 + 0.3 * fill;
    c += (ground * 4.0 + vec3f(0.5, 0.2, 0.06)) * pow(lit, 1.4) * (0.75 + 0.5 * smoke);

    // the thick burning air round the edge
    let rim = pow(1.0 - max(v.z, 0.0), 3.0);
    c += vec3f(1.0, 0.36, 0.07) * rim * (0.16 + 1.5 * lit) * (1.0 + g.params[3].w);
    return c;
}

fn seen(n: vec3f) -> vec3f {
    return vec3f(dot(n, g.params[0].xyz), dot(n, g.params[1].xyz), dot(n, g.params[2].xyz));
}

fn clip_at(p: vec2f) -> vec4f {
    let px = (p - vec2f(W, H) * 0.5) * g.view.w + g.view.xy * 0.5;
    return vec4f(px.x / g.view.x * 2.0 - 1.0, 1.0 - px.y / g.view.y * 2.0, 0.0, 1.0);
}

@fragment
fn fs_back(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = CENTRE + (to_svg(frag.xy) - CENTRE) / pull();
    let t = g.view.z;
    let r = radius();
    let q = vec2f(p.x - CENTRE.x, CENTRE.y - p.y) / r;
    let d = length(q);

    // space: warm black, a smear of old dust and the stars
    var c = vec3f(0.012, 0.008, 0.010);
    let cloud = fbm(vec3f(p / 420.0, 3.0));
    c += vec3f(0.10, 0.035, 0.018) * smoothstep(0.42, 0.85, cloud);
    let cell = floor(p / 22.0);
    let pick = hash12(cell);
    if (pick > 0.84) {
        let at = (cell + 0.15 + 0.7 * vec2f(hash12(cell + 7.1), hash12(cell + 3.7))) * 22.0;
        let period = 4.0 + floor(hash12(cell + 11.0) * 4.0) * 2.0;
        let shine = (pick - 0.84) / 0.16 * (0.7 + 0.3 * osc(t, period, pick * 13.0));
        c += vec3f(1.0, 0.9, 0.8) * cov(length(p - at), 0.9 + 1.5 * step(0.985, pick)) * shine;
    }

    // the air outside the limb, brightest towards the sun
    let towards = max(dot(normalize(q + vec2f(1e-5, 0.0)), vec2f(-0.707, 0.707)), 0.0);
    let out = max(d - 1.0, 0.0);
    c += vec3f(1.0, 0.34, 0.05) * exp(-out * 17.0) * (0.22 + 0.75 * pow(towards, 3.0));
    c += vec3f(0.6, 0.12, 0.02) * exp(-out * 4.5) * (0.10 + 0.20 * towards);

    let inside = clamp((1.0 - d) * r * g.view.w * pull() + 0.5, 0.0, 1.0);
    if (inside > 0.0) {
        let v = vec3f(q, sqrt(max(1.0 - d * d, 0.0)));
        let n = g.params[0].xyz * v.x + g.params[1].xyz * v.y + g.params[2].xyz * v.z;
        c = mix(c, surface(n, v, 0.0), inside);
    }
    c += glare(p, 1.0 - inside);
    return finish(themed(c), frag.xy);
}

// ---- land, rocks and signature ----

struct OverV {
    @builtin(position) pos: vec4f,
    @location(0) n: vec3f,
    // where in the picture, and where across a rock (-1 to 1)
    @location(1) p: vec2f,
    @location(2) local: vec2f,
    // kind, seed, radius in units, depth (-1 far side of the belt to 1 near)
    @location(3) @interpolate(flat) info: vec4f,
};

struct Rock {
    at: vec2f,
    size: f32,
    depth: f32,
    spin: f32,
};

// on its way out from the blast to where it belongs
fn thrown(rock: Rock) -> Rock {
    var o = rock;
    let out = g.params[3].x;
    o.at = mix(CENTRE + (o.at - CENTRE) * 0.2, o.at, out);
    o.size *= mix(0.45, 1.0, out);
    return o;
}

fn rock(i: u32) -> Rock {
    let t = g.view.z;
    let f = f32(i);
    let h = vec4f(hash11(f + 1.3), hash11(f + 2.9), hash11(f + 5.1), hash11(f + 8.7));
    let r = radius();
    var o: Rock;
    // whole turns in ten minutes, either way round its own axis
    let turns = floor(2.0 + h.w * 9.0) * select(-1.0, 1.0, h.y > 0.5);
    o.spin = TAU * (h.z + turns * t / 600.0);

    if (i < BIG) {
        // x and y as fractions of what is visible from the middle, and the size
        var spots = array<vec3f, 7>(
            vec3f(-0.82, 0.64, 92.0),
            vec3f(0.80, -0.62, 62.0),
            vec3f(-0.58, -0.70, 24.0),
            vec3f(0.66, 0.46, 44.0),
            vec3f(-0.90, -0.10, 30.0),
            vec3f(0.92, 0.14, 20.0),
            vec3f(-0.30, 0.86, 34.0),
        );
        let spot = spots[i];
        let half = g.view.xy / g.view.w * 0.5;
        let bob = vec2f(osc(t, 60.0, h.x), osc(t, 50.0, h.y)) * 9.0;
        o.at = CENTRE + spot.xy * half + bob;
        o.size = spot.z * clamp(r / 390.0, 0.55, 1.0);
        o.depth = 1.0;
        o.spin = TAU * (h.z + select(-1.0, 1.0, h.y > 0.5) * t / 600.0);
        return thrown(o);
    }

    // a place in the belt: a flat ring, tipped towards the viewer and rolled down to the right
    let dusty = i >= DUST;
    let lane = h.x + h.y - 1.0;
    let out = r * (1.55 + 0.36 * lane);
    let orbit = floor(1.0 + hash11(f + 13.0) * 2.5);
    let a = TAU * (h.z + orbit * t / 600.0);
    let flat_at = vec3f(cos(a) * out, (h.w - 0.5) * r * 0.11, sin(a) * out);
    let tip = 0.27;
    let y = flat_at.y * cos(tip) - flat_at.z * sin(tip);
    let z = flat_at.y * sin(tip) + flat_at.z * cos(tip);
    let roll = -0.25;
    let x = flat_at.x * cos(roll) - y * sin(roll);
    let up = flat_at.x * sin(roll) + y * cos(roll);
    o.at = CENTRE + vec2f(x, -up);
    o.depth = z / out;

    let k = hash11(f + 21.0);
    var size = 1.2 + 3.0 * k + 15.0 * pow(k, 14.0);
    if (dusty) {
        size = 22.0 + 40.0 * k;
    }
    o.size = size * (1.0 + 0.4 * o.depth) * (r / 390.0);
    return thrown(o);
}

@vertex
fn vs_over(@location(0) place: vec4f) -> OverV {
    var o: OverV;
    if (place.w < 0.5) {
        let a = radians(place.xy);
        let n = vec3f(cos(a.y) * cos(a.x), cos(a.y) * sin(a.x), sin(a.y));
        let v = seen(n);
        o.p = CENTRE + vec2f(v.x, -v.y) * radius();
        o.n = n;
        o.info = vec4f(0.0);
        o.pos = clip_at(pulled(o.p));
    } else if (place.w < 1.5) {
        let i = u32(place.x);
        let it = rock(i);
        let seed = hash11(place.x + 31.0);
        o.local = place.yz * 1.25;
        o.p = it.at + o.local * it.size;
        let kind = select(1.0, 3.0, i >= DUST);
        o.info = vec4f(kind, seed, it.size, it.depth);
        // the rock turns under its outline
        o.n = vec3f(cos(it.spin), sin(it.spin), 0.0);
        o.pos = clip_at(pulled(o.p));
    } else {
        // round the corner that `signature` draws in
        let half = g.view.xy / g.view.w * 0.5;
        o.p = CENTRE + half - vec2f(520.0, 200.0) * (vec2f(1.0) - place.xy);
        o.info = vec4f(2.0, 0.0, 0.0, 0.0);
        // the signature stays where it is
        o.pos = clip_at(o.p);
    }
    return o;
}

@fragment
fn fs_over(in: OverV) -> @location(0) vec4f {
    let kind = in.info.x;
    let p = in.p;
    let r = radius();

    if (kind < 0.5) {
        let n = normalize(in.n);
        let v = seen(n);
        // the far side of the planet
        if (v.z < 0.0) {
            discard;
        }
        return vec4f(themed(surface(n, v, 1.0) + glare(p, 0.0)), 1.0);
    }

    if (kind > 1.5 && kind < 2.5) {
        let s = signature(p);
        return vec4f(s.rgb / max(s.a, 1e-4), s.a);
    }

    let seed = in.info.y;
    let size = in.info.z;
    let depth = in.info.w;
    // the planet hides the far half of the belt
    let hidden = depth < 0.0 && length(p - CENTRE) < r;
    if (hidden) {
        discard;
    }
    let to_sun = sun_at() - p;
    let near_sun = exp(-length(to_sun) / (r * 0.9));

    if (kind > 2.5) {
        let soft = max(1.0 - length(in.local), 0.0);
        let dust = mix(vec3f(0.30, 0.13, 0.07), vec3f(1.0, 0.55, 0.2), near_sun);
        return vec4f(themed(dust), soft * soft * (0.035 + 0.05 * near_sun));
    }

    // turned with the rock
    let turn = in.n.xy;
    let u = vec2f(
        in.local.x * turn.x + in.local.y * turn.y,
        in.local.y * turn.x - in.local.x * turn.y,
    );
    let around = normalize(u + vec2f(1e-5, 0.0));
    let edge = 0.66 + 0.56 * noise3(vec3f(around * 1.9, seed * 57.0));
    let len = length(u);
    let cover = clamp((edge - len) * size * g.view.w * pull() + 0.5, 0.0, 1.0);
    if (cover <= 0.0) {
        discard;
    }

    // a lumpy ball, lit from where the sun is
    let k = min(len / edge, 1.0);
    let lumps = vec2f(
        noise3(vec3f(u * 3.2, seed * 91.0)),
        noise3(vec3f(u * 3.2 + 7.0, seed * 91.0)),
    ) - 0.5;
    let face = in.local / max(edge, 0.1);
    let normal = normalize(vec3f(face + lumps * 1.5, sqrt(max(1.0 - k * k, 0.0)) + 0.15));
    let light = normalize(vec3f(normalize(to_sun), -0.18));
    let lit = max(dot(normal, light), 0.0);
    // ridges and pits; the small rocks are too small to show any
    let pits = fbm(vec3f(u * 5.0, seed * 23.0));
    let ridge = 1.0 - smoothstep(0.0, 0.07, abs(noise3(vec3f(u * 4.0, seed * 47.0)) - 0.5));
    var c = vec3f(0.050, 0.032, 0.028) * (0.25 + 1.7 * pits * pits + 0.5 * ridge);
    c += vec3f(1.0, 0.50, 0.17) * pow(lit, 1.6) * (0.38 + 1.0 * near_sun) * (0.6 + 0.8 * pits);
    // a faint glow back off the planet
    let to_planet = normalize(vec3f(CENTRE - p, 0.25 * r));
    c += vec3f(0.35, 0.09, 0.02) * max(dot(normal, to_planet), 0.0) * 0.35;
    // the far side of the belt sits back in the haze
    c = mix(c, vec3f(0.10, 0.04, 0.025), clamp(-depth, 0.0, 1.0) * 0.4);
    return vec4f(themed(c + glare(p, 0.0) * 0.25), cover);
}
