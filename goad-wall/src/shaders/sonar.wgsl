// "sonar": a passive scope off to one side (build.py: sonar). The sweep turns, and what it passes
// lights up and fades again.

@group(1) @binding(0) var layer: texture_2d<f32>;

const SC: vec2f = vec2f(1330.0, 590.0);
const REACH: f32 = 430.0;
const SWEEP: f32 = 12.0; // seconds a turn takes

// bearing, distance, and whether it carries a label ring
var<private> CONTACT: array<vec3f, 6> = array<vec3f, 6>(
    vec3f(34.0, 250.0, 1.0), vec3f(17.0, 365.0, 1.0), vec3f(352.0, 150.0, 0.0),
    vec3f(228.0, 300.0, 1.0), vec3f(121.0, 205.0, 0.0), vec3f(300.0, 388.0, 0.0),
);

fn lead_at(t: f32) -> f32 {
    return fmod(58.0 + 360.0 * cycle(t, SWEEP, 0.0), 360.0);
}

// degrees the sweep has moved on since it passed a bearing
fn behind_of(bear: f32, lead: f32) -> f32 {
    return fmod(lead - bear + 360.0, 360.0);
}

fn at_bearing(bear: f32, radius: f32) -> vec2f {
    let a = radians(bear);
    return SC + radius * vec2f(sin(a), -cos(a));
}

@fragment
fn fs_back(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = to_svg(frag.xy);
    let t = g.view.z;
    let b = g.bright.rgb;
    let a = g.accent.rgb;
    let v = p - SC;
    let r = length(v);
    let bear = bearing(p, SC);
    let lead = lead_at(t);
    let behind = behind_of(bear, lead);

    var c = sea(p);
    c = mix(c, a, glow_a(p, SC, vec2f(720.0, 640.0), 0.33 * breathe(t, 20.0, 0.0, 0.10)));
    c = mix(c, a, glow_a(p, vec2f(W * 0.05, 0.0), vec2f(800.0, 460.0), 0.14 * breathe(t, 24.0, 0.3, 0.12)));
    c = mix(c, b, grid_cov(p, 48.0) * 0.032);

    // the sweep: a wedge that fades behind the leading edge
    let disc = clamp((REACH - r) * g.view.w + 0.5, 0.0, 1.0);
    if (behind < 82.0) {
        c = mix(c, a, 0.32 * pow(1.0 - behind / 82.0, 1.6) * disc);
    }
    c = mix(c, b, cov(seg_d(p, SC, at_bearing(lead, REACH)), 1.6) * 0.9);

    // range rings, bearing lines and the scale round the rim
    let ring = clamp(round(r / 86.0), 1.0, 5.0);
    let on_reach = ring > 4.5;
    c = mix(c, b, cov(abs(r - ring * 86.0), select(1.0, 1.4, on_reach)) * select(0.17, 0.34, on_reach));
    c = mix(c, b, dash_dot_ring(p, SC, REACH + 66.0, 1.0, cycle(t, 300.0, 0.0)) * 0.12);

    let line_idx = round(bear / 30.0);
    let line_d = abs(bear - line_idx * 30.0) * (PI / 180.0) * r;
    c = mix(c, b, cov(line_d, 1.0) * span(r, 30.0, REACH) * 0.09);

    let tick_idx = round(bear / 3.0);
    let tick_d = abs(bear - tick_idx * 3.0) * (PI / 180.0) * r;
    let long = fmod(tick_idx, 5.0) < 0.5;
    let tick_len = select(7.0, 14.0, long);
    let passed = 1.0 + 1.6 * exp(-behind / 25.0);
    c = mix(c, b, cov(tick_d, 1.0) * span(r, REACH, REACH + tick_len) * select(0.25, 0.6, long) * passed);

    // contacts light up as the sweep crosses them and fade as it goes on
    for (var i = 0; i < 6; i++) {
        let k = CONTACT[i];
        let at = at_bearing(k.x, k.y);
        let seen = exp(-behind_of(k.x, lead) / 55.0);
        c = dot_layer(c, p, at, b, mix(2.5, 4.0, seen), mix(9.0, 18.0, seen), mix(0.55, 1.0, seen));
        if (k.z > 0.5) {
            c = mix(c, b, ring_cov(p, at, 13.0, 1.0) * (0.3 + 0.35 * seen));
            let spread = 13.0 + (1.0 - seen) * 26.0;
            c = mix(c, b, ring_cov(p, at, spread, 1.0) * 0.45 * seen * seen);
        }
    }
    c = dot_layer(c, p, SC, b, 3.0, 12.0, 1.0 + 0.4 * osc(t, 6.0, 0.0));

    // the label panel at the left
    let left = 150.0;
    let corners = min(bracket_d(p, vec2f(left, 820.0), 1.0, 1.0), bracket_d(p, vec2f(left + 330.0, 960.0), -1.0, -1.0));
    c = mix(c, b, 0.8 * 0.7 * exp(-pow(corners / 3.5, 2.0)) * 0.5);
    c = mix(c, b, cov(corners, 2.0) * 0.8);
    let scan = fract(cycle(t, 6.0, 0.0) * 1.0);
    let rule = tick_rule(p, left + 28.0, 888.0, 35.0);
    let rule_lit = exp(-pow(((p.x - (left + 28.0)) / 272.0 - scan) / 0.06, 2.0));
    c = mix(c, b, rule * (1.0 + 1.4 * rule_lit));

    return finish(c, frag.xy);
}

// ---- the specks inside the scope, as points: they show when the sweep passes ----

@vertex
fn vs_lines(@builtin(vertex_index) vi: u32, inst: Inst) -> LineV {
    return line_vertex(vi, inst, inst.a.xy, inst.a.zw, 1.0);
}

@fragment
fn fs_lines(in: LineV) -> @location(0) vec4f {
    let t = g.view.z;
    let behind = behind_of(bearing(in.c.xy, SC), lead_at(t));
    let seen = exp(-behind / 90.0);
    let flicker = 0.75 + 0.25 * osc(t, 12.0, in.b.z);
    let d = length(in.p - in.seg.xy);
    let a = cov(d, in.b.w) * in.c.z * (0.35 + 0.9 * seen) * flicker;
    return line_out(g.bright.rgb, a);
}

@fragment
fn fs_front(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = to_svg(frag.xy);
    var o = textureLoad(layer, vec2i(frag.xy), 0);
    o = over_pp(o, text_premul(p));
    return o;
}
