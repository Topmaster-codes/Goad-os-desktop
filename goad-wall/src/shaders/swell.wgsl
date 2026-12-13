// "swell": layers of swell rolling in under a thin horizon (build.py: swell). The layers are the
// SVG's own formula, started at the phases its crests were drawn with, and they roll.

@group(1) @binding(0) var layer: texture_2d<f32>;

const HORIZON: f32 = 610.0;
const MOON: vec2f = vec2f(960.0, 410.0);
// one turn of the main wave in 60 seconds, so the sea comes back to where it began every 600
const ROLL: f32 = 0.10471975512;

fn crest(i: i32, x: f32, t: f32) -> vec2f {
    let row = g.params[i];
    let phi = row.w + ROLL * t;
    let y = row.x + row.y * sin(x / row.z + phi)
        + row.y * 0.45 * sin(x / (row.z * 0.43) - phi * 2.1)
        + row.y * 0.16 * sin(x / (row.z * 0.17) + phi * 3.3);
    let slope = row.y * (cos(x / row.z + phi) / row.z
        + 0.45 * cos(x / (row.z * 0.43) - phi * 2.1) / (row.z * 0.43)
        + 0.16 * cos(x / (row.z * 0.17) + phi * 3.3) / (row.z * 0.17));
    return vec2f(y, slope);
}

@fragment
fn fs_back(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = to_svg(frag.xy);
    let t = g.view.z;
    let b = g.bright.rgb;
    let a = g.accent.rgb;

    var c = sea(p);
    c = mix(c, a, glow_a(p, vec2f(960.0, HORIZON), vec2f(1050.0, 330.0), 0.46 * breathe(t, 20.0, 0.0, 0.12)));
    c = mix(c, a, glow_a(p, vec2f(960.0, 0.0), vec2f(900.0, 520.0), 0.10 * breathe(t, 24.0, 0.5, 0.15)));

    // the moon, made of the same rings as the rest, and breathing
    let d = length(p - MOON);
    let pulse = 1.0 + 0.10 * osc(t, 10.0, 0.0);
    c = mix(c, b, 0.22 * pulse * (1.0 - smoothstep(-8.0, 8.0, d - 86.0)));
    let moon_t = clamp((p.y - (MOON.y - 86.0)) / 172.0, 0.0, 1.0);
    c = mix(c, mix(b, a, moon_t), clamp((86.0 - d) * g.view.w + 0.5, 0.0, 1.0) * mix(0.85, 0.15, moon_t));
    c = mix(c, b, ring_cov(p, MOON, 118.0, 1.0) * 0.22 * pulse);
    c = mix(c, b, dash_ring(p, MOON, 152.0, 1.0, 2.0, 10.0, cycle(t, 200.0, 0.0)) * 0.12);

    c = mix(c, b, cov(abs(p.y - HORIZON), 1.0) * 0.5);

    for (var i: i32 = 0; i < 11; i++) {
        let row = g.params[i];
        let near = f32(i) / 10.0;
        let cr = crest(i, p.x, t);
        // distance below the crest, across the line rather than straight down
        let below = (p.y - cr.x) / sqrt(1.0 + cr.y * cr.y);
        let k = clamp((p.y - (row.x - row.y)) / (130.0 + row.y), 0.0, 1.0);
        let fill = clamp(below * g.view.w + 0.5, 0.0, 1.0) * mix(0.93, 1.0, k);
        c = mix(c, mix(g.mantle.rgb, FLOOR, k), fill);
        // light slides along each crest
        let glint = 1.0 + 0.7 * max(0.0, osc(t, 20.0, p.x / (row.z * 6.0) + f32(i) * 0.137));
        let op = (0.18 + 0.34 * (1.0 - abs(near - 0.45))) * glint;
        c = mix(c, b, cov(abs(below), 1.0 + 0.6 * near) * op);
    }
    return finish(c, frag.xy);
}

// ---- stars, which twinkle, and the moon's light on the water, which shimmers ----

@vertex
fn vs_lines(@builtin(vertex_index) vi: u32, inst: Inst) -> LineV {
    var a = inst.a.xy;
    var z = inst.a.zw;
    if (distance(a, z) > 0.5) {
        let sway = vec2f(5.0 * osc(g.view.z, 10.0, inst.b.z), 0.0);
        a += sway;
        z += sway;
    }
    return line_vertex(vi, inst, a, z, 1.0);
}

@fragment
fn fs_lines(in: LineV) -> @location(0) vec4f {
    let t = g.view.z;
    let star = in.seg.x == in.seg.z && in.seg.y == in.seg.w;
    let d = seg_d(in.p, in.seg.xy, in.seg.zw);
    var k = 0.0;
    if (star) {
        let period = 4.0 + floor(in.b.z * 4.0) * 2.0;
        k = 0.55 + 0.45 * osc(t, period, in.b.z * 7.0);
    } else {
        k = 0.65 + 0.35 * osc(t, 8.0, in.b.z * 3.0);
    }
    return line_out(g.bright.rgb, cov(d, in.b.w) * in.c.z * k);
}

@fragment
fn fs_front(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = to_svg(frag.xy);
    var o = textureLoad(layer, vec2i(frag.xy), 0);
    o = over_pp(o, text_premul(p));
    return o;
}
