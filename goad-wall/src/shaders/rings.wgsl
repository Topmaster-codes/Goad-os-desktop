// "rings": the quiet one, a grid and rings in the corner (build.py: rings)

@fragment
fn fs_back(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = to_svg(frag.xy);
    let t = g.view.z;
    let b = g.bright.rgb;
    let a = g.accent.rgb;
    let c0 = vec2f(W - 210.0, H - 130.0);

    var c = sea(p);
    c = mix(c, a, glow_a(p, vec2f(W * 0.72, H * 1.12), vec2f(W * 0.7, H * 0.6), 0.38 * breathe(t, 20.0, 0.0, 0.10)));
    c = mix(c, a, glow_a(p, vec2f(W * 0.12, -H * 0.08), vec2f(W * 0.55, H * 0.45), 0.20 * breathe(t, 24.0, 0.35, 0.12)));

    // a pulse that leaves the rings and lights the grid as it passes
    let r = length(p - c0);
    let k = cycle(t, 12.0, 0.0);
    let front = k * 1500.0;
    let wave = exp(-pow((r - front) / 70.0, 2.0)) * (1.0 - k);
    c = mix(c, b, grid_cov(p, 48.0) * 0.04 * (1.0 + 4.5 * wave));

    // the four rings, each turning a little, and one that follows the pulse
    let lift = 1.0 + 1.5 * exp(-pow((r - front) / 40.0, 2.0)) * (1.0 - k);
    c = mix(c, b, ring_cov(p, c0, 120.0, 1.0) * 0.13 * lift);
    c = mix(c, b, dash_ring(p, c0, 200.0, 1.0, 2.0, 10.0, cycle(t, 120.0, 0.0)) * 0.13 * lift);
    c = mix(c, b, ring_cov(p, c0, 280.0, 1.0) * 0.13 * lift);
    c = mix(c, b, dash_dot_ring(p, c0, 360.0, 1.0, -cycle(t, 200.0, 0.0)) * 0.13 * lift);

    return finish(c, frag.xy);
}
