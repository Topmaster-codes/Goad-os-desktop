// "trench": a chart of the sea floor drawn as depth contours (build.py: trench). The contours are
// the SVG's own pieces; they breathe, and a sounding goes out from the deepest point.

@group(1) @binding(0) var layer: texture_2d<f32>;

fn warp(p: vec2f) -> vec2f {
    let t = g.view.z;
    return p + vec2f(2.4 * osc(t, 24.0, p.y / 700.0), 2.4 * osc(t, 30.0, p.x / 900.0));
}

@vertex
fn vs_lines(@builtin(vertex_index) vi: u32, inst: Inst) -> LineV {
    return line_vertex(vi, inst, warp(inst.a.xy), warp(inst.a.zw), 1.0);
}

@fragment
fn fs_back(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = to_svg(frag.xy);
    let t = g.view.z;
    var c = sea(p);
    c = mix(c, g.accent.rgb, glow_a(p, vec2f(W * 0.68, H * 0.60), vec2f(760.0, 520.0), 0.36 * breathe(t, 12.0, 0.0, 0.14)));
    c = mix(c, g.accent.rgb, glow_a(p, vec2f(W * 0.05, H * 1.05), vec2f(900.0, 500.0), 0.16 * breathe(t, 20.0, 0.3, 0.15)));
    c = mix(c, g.bright.rgb, grid_cov(p, 96.0) * 0.03);
    return finish(c, frag.xy);
}

@fragment
fn fs_lines(in: LineV) -> @location(0) vec4f {
    let t = g.view.z;
    let d = seg_d(in.p, in.seg.xy, in.seg.zw);
    let level = in.b.z;
    let mark = g.params[0].xy;
    let r = length(in.p - mark);

    // a sounding leaves the deepest point every twelve seconds and lights the contours it crosses
    let k = cycle(t, 12.0, 0.0);
    let boost = exp(-pow((r - k * 1500.0) / 55.0, 2.0)) * (1.0 - k);
    // the depths take turns to brighten, like a tide
    let tide = 1.0 + 0.3 * osc(t, 20.0, level * 2.0);
    let opacity = clamp(in.c.z * tide * (1.0 + 3.0 * boost), 0.0, 1.0);
    let colour = mix(line_colour(in.c.w), g.bright.rgb, clamp(boost * 1.5, 0.0, 1.0));
    return line_out(colour, cov(d, in.b.w) * opacity);
}

@fragment
fn fs_front(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = to_svg(frag.xy);
    let t = g.view.z;
    let b = g.bright.rgb;
    let m = g.params[0].xy;
    var o = textureLoad(layer, vec2i(frag.xy), 0);

    // the mark on the deepest point
    let r = length(p - m);
    o = over_c(o, b, cov(abs(r - 26.0), 1.0) * 0.8);
    o = over_c(o, b, dash_ring(p, m, 44.0, 1.0, 2.0, 9.0, cycle(t, 60.0, 0.0)) * 0.35);
    let v = abs(p - m);
    let arm = max(
        cov(v.y, 1.0) * span(v.x, 34.0, 64.0),
        cov(v.x, 1.0) * span(v.y, 34.0, 64.0),
    );
    o = over_c(o, b, arm * 0.7);
    o = over_c(o, b, 0.28 * (1.0 + 0.5 * osc(t, 6.0, 0.0)) * exp(-pow(r / 11.0, 2.0)));
    o = over_c(o, b, cov(r, 7.0));

    // a clear patch so no contour runs through the words, the line to it, and the words
    let panel = rbox_d(p, m + vec2f(88.0, -120.0), m + vec2f(260.0, -62.0), 8.0);
    o = over_c(o, g.deep.rgb, clamp(0.5 - panel * g.view.w, 0.0, 1.0) * 0.82);
    let leader = min(
        seg_d(p, m + vec2f(40.0, -40.0), m + vec2f(90.0, -90.0)),
        seg_d(p, m + vec2f(90.0, -90.0), m + vec2f(250.0, -90.0)),
    );
    o = over_c(o, b, cov(leader, 1.0) * 0.6);
    o = over_pp(o, text_premul(p));

    // the crosses of the chart's grid
    let cell = vec2f(384.0, 384.0);
    let n = clamp(round((p - vec2f(192.0, 192.0)) / cell), vec2f(0.0, 0.0), vec2f(4.0, 2.0));
    let cross_at = vec2f(192.0, 192.0) + n * cell;
    let dv = abs(p - cross_at);
    let cross = max(cov(dv.y, 1.0) * span(dv.x, -7.0, 7.0), cov(dv.x, 1.0) * span(dv.y, -7.0, 7.0));
    o = over_c(o, b, cross * 0.45);
    return o;
}
