// "current": evenly spaced streamlines, the deep current itself (build.py: current). The lines
// are the SVG's own, with the lit band drifting over them and pulses running along them.

@group(1) @binding(0) var layer: texture_2d<f32>;

@vertex
fn vs_lines(@builtin(vertex_index) vi: u32, inst: Inst) -> LineV {
    return line_vertex(vi, inst, inst.a.xy, inst.a.zw, 1.0);
}

@fragment
fn fs_back(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = to_svg(frag.xy);
    let t = g.view.z;
    var c = sea(p);
    c = mix(c, g.accent.rgb, glow_a(p, vec2f(W * 0.62, H * 0.66), vec2f(1100.0, 520.0), 0.34 * breathe(t, 20.0, 0.0, 0.12)));
    c = mix(c, g.accent.rgb, glow_a(p, vec2f(W * 0.08, H * 0.02), vec2f(800.0, 480.0), 0.18 * breathe(t, 24.0, 0.4, 0.15)));
    return finish(c, frag.xy);
}

@fragment
fn fs_lines(in: LineV) -> @location(0) vec4f {
    let t = g.view.z;
    let d = seg_d(in.p, in.seg.xy, in.seg.zw);
    let along = mix(in.b.x, in.b.y, seg_t(in.p, in.seg.xy, in.seg.zw));
    let hash = in.b.z;
    let total = in.b.w;
    let mid = in.c.xy;

    // the band the lines are lit along rises across the screen, and swings a little
    let swing = 80.0 * osc(t, 60.0, 0.0);
    let off = mid.y - (H * 0.80 - mid.x * 0.30 + 90.0 * sin(mid.x / 380.0)) - swing;
    let near = exp(-pow(off / 190.0, 2.0));
    var opacity = 0.055 + 0.50 * near;
    let width = 1.0 + 0.7 * near;

    // some lines carry a pulse: a bright head that fades into a tail
    let share = fract(hash * 7.31);
    if (share < 0.5) {
        let period = 12.0 + floor(fract(hash * 3.7) * 4.0) * 4.0;
        let head = cycle(t, period, fract(hash * 13.7)) * (total + 200.0) - 60.0;
        let gone = head - along;
        let pulse = select(0.0, exp(-gone / 60.0) * (1.0 - exp(-gone / 4.0)), gone > 0.0);
        opacity = clamp(opacity + 0.75 * pulse * (0.35 + 0.65 * near), 0.0, 1.0);
    }
    return line_out(line_colour(in.c.w), cov(d, width) * opacity);
}

@fragment
fn fs_front(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = to_svg(frag.xy);
    let t = g.view.z;
    let b = g.bright.rgb;
    var o = textureLoad(layer, vec2i(frag.xy), 0);

    // the lit ends
    let count = i32(g.params[15].x);
    for (var i: i32 = 0; i < count; i++) {
        let at = g.params[i].xy;
        let k = 1.0 + 0.5 * osc(t, 6.0, f32(i) * 0.11);
        let dist = length(p - at);
        o = over_c(o, b, 0.28 * k * exp(-pow(dist / 11.0, 2.0)));
        o = over_c(o, b, cov(dist, 4.8));
    }

    o = over_c(o, b, tick_rule(p, 1856.0 - 168.0 - 8.0 + 8.0 - 0.0, 1024.0 - 24.0, 22.0));
    o = over_pp(o, text_premul(p));
    return o;
}
