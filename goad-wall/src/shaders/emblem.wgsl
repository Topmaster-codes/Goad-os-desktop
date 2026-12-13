// "emblem": the G in a ring of instruments, the default (build.py: emblem)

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

@fragment
fn fs_back(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = to_svg(frag.xy);
    let t = g.view.z;
    let b = g.bright.rgb;
    let a = g.accent.rgb;
    let c0 = vec2f(960.0, 500.0);
    let v = p - c0;
    let r = length(v);
    let ang = atan2(v.y, v.x);

    var c = sea(p);
    c = mix(c, a, glow_a(p, c0, vec2f(620.0, 520.0), 0.30 * breathe(t, 12.0, 0.0, 0.14)));
    c = mix(c, a, glow_a(p, vec2f(960.0, H * 1.12), vec2f(1300.0, 600.0), 0.26 * breathe(t, 20.0, 0.4, 0.10)));

    // a pulse leaves the emblem every nine seconds and lights the grid as it passes
    let k = cycle(t, 10.0, 0.0);
    let front = k * 1300.0;
    let wave = exp(-pow((r - front) / 90.0, 2.0)) * (1.0 - k);
    c = mix(c, b, grid_cov(p, 48.0) * 0.032 * (1.0 + 4.0 * wave));

    // the two lines to the sides, with a packet of light running out of each dot
    for (var side = -1.0; side <= 1.0; side += 2.0) {
        let u = side * (p.x - c0.x) - 372.0;
        let line = cov(abs(p.y - c0.y), 1.0) * span(u, 0.0, 588.0);
        let head = fmod(t * 140.0 + select(0.0, 300.0, side > 0.0), 900.0) - 60.0;
        let behind = head - u;
        let packet = select(0.0, exp(-behind / 60.0) * smoothstep(-6.0, 0.0, -behind + 6.0), behind > -6.0);
        c = mix(c, b, line * (0.14 + 0.62 * packet));

        let x0 = c0.x + side * 520.0 - 100.0;
        let n = clamp(round((p.x - x0 - 0.5) / 8.0), 0.0, 25.0);
        let tx = x0 + n * 8.0 + 0.5;
        let long = fmod(n, 5.0) < 0.5;
        let h = select(4.0, 8.0, long);
        let y1 = c0.y - 10.0;
        let tick = cov(abs(p.x - tx), 1.0) * span(p.y, y1 - h, y1);
        let near = exp(-pow((side * (tx - c0.x) - 372.0 - head) / 50.0, 2.0));
        c = mix(c, b, tick * select(0.28, 0.55, long) * (1.0 + 0.9 * near));

        let at = vec2f(c0.x + side * 372.0, c0.y);
        c = dot_layer(c, p, at, b, 2.5, 9.0, 1.0 + 0.5 * osc(t, 6.0, 0.0));
    }

    // the rings
    c = mix(c, a, ring_cov(p, c0, 212.0, 1.2) * 0.70 * breathe(t, 10.0, 0.0, 0.18));
    c = mix(c, b, dash_ring(p, c0, 228.0, 1.0, 2.0, 10.0, cycle(t, 150.0, 0.0)) * 0.16);

    // 180 ticks, with a bright spot that goes round the dial
    if (r > 258.0 && r < 282.0) {
        let deg = fract(ang / TAU) * 360.0;
        let idx = round(deg / 2.0);
        let da = abs(deg - idx * 2.0) * (PI / 180.0) * r;
        let long = fmod(idx, 15.0) < 0.5;
        let len = select(7.0, 16.0, long);
        let radial = span(r, 262.0, 262.0 + len);
        let scan = fract(cycle(t, 8.0, 0.0) - fract(ang / TAU) + 1.0);
        let lit = exp(-pow(scan / 0.045, 2.0)) + exp(-pow((1.0 - scan) / 0.01, 2.0)) * 0.0;
        c = mix(c, b, cov(da, 1.0) * radial * select(0.22, 0.55, long) * (1.0 + 1.6 * lit));
    }

    c = mix(c, b, ring_cov(p, c0, 312.0, 1.0) * 0.13);
    c = mix(c, b, dash_dot_ring(p, c0, 372.0, 1.0, -cycle(t, 200.0, 0.0)) * 0.10);

    // four lit arcs where a panel would have its corners; they swing a little and breathe
    for (var i = 0; i < 4; i++) {
        let centre = (45.0 + 90.0 * f32(i) + 9.0 * osc(t, 12.0, 0.25 * f32(i))) * (PI / 180.0);
        var d = ang - centre;
        d = d - TAU * round(d / TAU);
        let half = 11.0 * (PI / 180.0);
        let along = span(d, -half, half) ;
        let dr = abs(r - 312.0);
        let lift = 0.85 + 0.15 * osc(t, 6.0, 0.25 * f32(i));
        let halo = 0.7 * 0.42 * exp(-pow(dr / 6.5, 2.0)) * clamp(1.0 - (abs(d) - half) * r / 8.0, 0.0, 1.0);
        c = mix(c, b, halo * select(0.0, 1.0, abs(d) < half + 0.1) * lift);
        let core = cov(dr, 2.5) * clamp((half - abs(d)) * r + 0.5, 0.0, 1.0);
        c = mix(c, b, core * 0.95 * lift);
    }

    // the G: a soft copy behind it, then the two parts with their gradients
    let q = (p - (c0 - vec2f(150.0, 150.0))) / 0.30;
    let da = poly_a(q) * 0.30;
    let db = poly_b(q) * 0.30;
    c = mix(c, b, 0.5 * (1.0 - smoothstep(-2.6, 2.6, da)));
    c = mix(c, a, 0.5 * (1.0 - smoothstep(-2.6, 2.6, db)));

    let ga = vec2f(300.0, 700.0);
    let ta = clamp(dot(q - vec2f(250.0, 150.0), ga) / dot(ga, ga), 0.0, 1.0);
    let gb = vec2f(-200.0, 430.0);
    let tb = clamp(dot(q - vec2f(800.0, 430.0), gb) / dot(gb, gb), 0.0, 1.0);
    var fa = mix(g.logo_top.rgb, g.logo_bottom.rgb, ta);
    var fb = mix(b, a, tb);
    // a band of light crosses the G every ten seconds
    let band = dot(q, normalize(vec2f(1.0, -0.55))) / 900.0;
    let sweep = cycle(t, 10.0, 0.0) * 2.4 - 0.9;
    let shine = exp(-pow((band - sweep) / 0.07, 2.0));
    fa = mix(fa, vec3f(1.0), 0.55 * shine);
    fb = mix(fb, vec3f(1.0), 0.45 * shine);
    c = mix(c, fa, clamp(0.5 - da * g.view.w, 0.0, 1.0));
    c = mix(c, fb, clamp(0.5 - db * g.view.w, 0.0, 1.0));

    c = text_overlay(c, p);
    return finish(c, frag.xy);
}
