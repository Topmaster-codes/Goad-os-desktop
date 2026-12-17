// "wind": slow ribbons of light across the dark, with motes blown along by the real wind: its
// direction steers them and its speed sets their pace (live.rs). params[0] is the distance they
// have been carried (x, y), the ribbons' phase and the strength 0 to 1; params[1].xy points
// where the wind blows.

// the height of ribbon `i` at x; phase is only ever taken whole times, so it can wrap
fn ribbon(i: f32, x: f32) -> f32 {
    let phase = g.params[0].z;
    let lift = 55.0 + 85.0 * g.params[0].w;
    return 600.0 + 34.0 * i
        + lift * sin(x / (330.0 + 40.0 * i) - phase + i * 1.3)
        + 0.45 * lift * sin(x / (150.0 + 17.0 * i) + 2.0 * phase + i * 2.9)
        + 0.2 * lift * sin(x / 71.0 - 3.0 * phase + i);
}

@fragment
fn fs_back(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = to_svg(frag.xy);
    let t = g.view.z;
    let b = g.bright.rgb;
    let a = g.accent.rgb;

    var c = mix(g.mantle.rgb, FLOOR, smoothstep(0.0, 1.0, abs(p.y / H - 0.56) * 1.9));
    c = mix(c, a, glow_a(p, vec2f(W * 0.5, H * 0.58), vec2f(W * 0.75, H * 0.45), 0.30 * breathe(t, 20.0, 0.0, 0.10)));

    for (var k: i32 = 0; k < 5; k++) {
        let i = f32(k);
        let top = ribbon(i, p.x);
        let bottom = ribbon(i + 0.6, p.x + 130.0) + 70.0;
        let lo = min(top, bottom);
        let hi = max(top, bottom);
        // a sheet of light between the two edges, brightest just under the upper one
        let inside = smoothstep(lo - 2.0, lo + 2.0, p.y) * (1.0 - smoothstep(hi - 40.0, hi + 6.0, p.y));
        let depth = clamp((p.y - lo) / max(hi - lo, 1.0), 0.0, 1.0);
        c += mix(b, a, depth) * inside * 0.075 * (1.0 - depth * 0.7);
        let slope = (ribbon(i, p.x + 2.0) - top) / 2.0;
        let d = abs(p.y - top) / sqrt(1.0 + slope * slope);
        c += b * (cov(d, 1.2) * 0.30 + exp(-d * d / 90.0) * 0.07);
    }
    let mark = signature(p);
    return finish(c * (1.0 - mark.a) + mark.rgb, frag.xy);
}

// ---- the motes ----

struct Mote {
    @builtin(position) pos: vec4f,
    // along and across the streak, in SVG units
    @location(0) at: vec2f,
    @location(1) @interpolate(flat) shape: vec3f, // half length, radius, brightness
};

@vertex
fn vs_over(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> Mote {
    let n = f32(ii);
    let seed = vec2f(hash11(n + 1.7), hash11(n + 31.3));
    // nearer motes are bigger and faster; a whole number of 64ths keeps the loop seamless
    let near = hash11(n + 77.1);
    let pace = (32.0 + floor(near * 64.0)) / 64.0;
    let travel = g.params[0].xy;
    let room = vec2f(W, H) + vec2f(240.0);
    var p = fract(seed + travel * pace) * room - vec2f(120.0);
    // each also drifts on its own little eddy
    let t = g.view.z;
    p += 14.0 * vec2f(
        osc(t, 12.0, hash11(n + 5.0)),
        osc(t, 8.0, hash11(n + 9.0)),
    );

    let strength = g.params[0].w;
    let big = step(0.965, hash11(n + 13.0));
    let radius = mix(0.9, 2.6, near * near) + 7.0 * big;
    // a strong wind draws them out into streaks
    let half = radius * (strength * 9.0 * near) * (1.0 - big);
    // brighter close to the ribbons
    let d = (p.y - ribbon(2.0, p.x)) / 190.0;
    let twinkle = 0.7 + 0.3 * osc(t, 5.0, hash11(n + 21.0));
    let light = (0.20 + 0.80 * exp(-d * d)) * twinkle * mix(0.45, 1.0, near) * mix(1.0, 0.28, big);

    let along = g.params[1].xy;
    let across = vec2f(-along.y, along.x);
    var corner = array<vec2f, 6>(
        vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(-1.0, 1.0),
        vec2f(-1.0, 1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
    );
    let k = corner[vi];
    let pad = radius * 2.6 + 1.0 / g.view.w;
    let local = vec2f(k.x * (half + pad), k.y * pad);
    let world = p + along * local.x + across * local.y;
    let px = (world - vec2f(W, H) * 0.5) * g.view.w + g.view.xy * 0.5;
    var o: Mote;
    o.pos = vec4f(px.x / g.view.x * 2.0 - 1.0, 1.0 - px.y / g.view.y * 2.0, 0.0, 1.0);
    o.at = local;
    o.shape = vec3f(half, radius, light);
    return o;
}

@fragment
fn fs_over(in: Mote) -> @location(0) vec4f {
    let half = in.shape.x;
    let r = in.shape.y;
    let d = length(vec2f(max(abs(in.at.x) - half, 0.0), in.at.y));
    let core = clamp((r - d) * g.view.w + 0.5, 0.0, 1.0);
    let halo = exp(-pow(d / (r * 1.4), 2.0)) * 0.35;
    // a streak fades towards its tail
    let tail = 1.0 - 0.7 * clamp((half - in.at.x) / max(2.0 * half, 1.0), 0.0, 1.0) * step(0.5, half);
    let colour = mix(g.bright.rgb, g.ink.rgb, core * 0.6);
    return vec4f(colour, max(core, halo) * in.shape.z * tail);
}
