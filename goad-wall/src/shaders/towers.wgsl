// "towers": a field of glass towers in the dark, one for every 16 GB stored, taller the more
// there is (live.rs: towers). The camera circles them once every five minutes, and a few lights
// wander above. All of it is computed, so it is as sharp as the screen.

const ACROSS: i32 = 8;
const HALF: f32 = 0.29; // half a tower's width; plots are 1 apart

struct Camera {
    at: vec3f,
    right: vec3f,
    up: vec3f,
    forward: vec3f,
};

// how far the camera's picture plane is, in SVG units: less on a tall or very wide screen,
// where part of the 1920x1080 space is cut off, so the whole field stays in view
fn focal() -> f32 {
    let seen = g.view.xy / g.view.w;
    return 1800.0 * min(min(seen.x / 1600.0, seen.y / 1080.0), 1.0);
}

fn camera() -> Camera {
    let t = g.view.z;
    let turn = TAU * t / 300.0 + 0.6;
    let at = vec3f(15.0 * sin(turn), 8.4 + 0.7 * osc(t, 120.0, 0.0), 15.0 * cos(turn));
    var c: Camera;
    c.at = at;
    c.forward = normalize(vec3f(0.0, 1.4, 0.0) - at);
    c.right = normalize(cross(c.forward, vec3f(0.0, 1.0, 0.0)));
    c.up = cross(c.right, c.forward);
    return c;
}

fn height_of(plot: i32) -> f32 {
    return g.params[plot / 4][plot % 4];
}

fn plot_at(ix: i32, iz: i32) -> vec2f {
    return vec2f(f32(ix), f32(iz)) - vec2f(3.5);
}

// a world point in the picture, in SVG units, and how deep it is
fn project(c: Camera, p: vec3f) -> vec3f {
    let v = p - c.at;
    let z = dot(v, c.forward);
    let s = vec2f(dot(v, c.right), -dot(v, c.up)) * focal() / max(z, 0.1);
    return vec3f(s + vec2f(W, H) * 0.5, z);
}

fn orb_at(i: f32, t: f32) -> vec3f {
    // whole numbers of turns in 600 seconds, so the loop has no jump
    let a = TAU * (t * (7.0 + 2.0 * i) / 600.0 + i * 0.2);
    let r = 3.2 + 1.3 * sin(TAU * (t * (11.0 + i) / 600.0) + i);
    let y = 4.6 + 1.1 * sin(TAU * (t * (13.0 + 3.0 * i) / 600.0) + 2.0 * i);
    return vec3f(r * cos(a), y, r * sin(a));
}

@fragment
fn fs_back(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = to_svg(frag.xy);
    let t = g.view.z;
    let c = camera();
    let s = (p - vec2f(W, H) * 0.5) / focal();
    let ray = normalize(c.forward + c.right * s.x - c.up * s.y);

    var col = mix(FLOOR, g.deep.rgb, clamp(1.0 - p.y / H, 0.0, 1.0));
    col = mix(col, g.accent.rgb, glow_a(p, vec2f(W * 0.5, H * 0.42), vec2f(W * 0.55, H * 0.5), 0.22 * breathe(t, 20.0, 0.0, 0.12)));

    // slow banks of fog
    let fog = sin(p.x / 310.0 + TAU * t / 60.0) * sin(p.y / 170.0 - TAU * t / 100.0 + p.x / 900.0);
    col = mix(col, g.mantle.rgb, max(fog, 0.0) * 0.22);

    // the floor: a fine grid that fades out, and a pool of light under every tower
    if (ray.y < -0.001) {
        let hit = c.at + ray * (-c.at.y / ray.y);
        let away = length(hit.xz);
        let fade = exp(-away * away / 90.0);
        let cell = abs(fract(hit.xz) - vec2f(0.5));
        let pixel = fwidth(hit.xz);
        let line = max(
            1.0 - smoothstep(0.0, 1.5, (0.5 - cell.x) / max(pixel.x, 1e-4)),
            1.0 - smoothstep(0.0, 1.5, (0.5 - cell.y) / max(pixel.y, 1e-4)),
        );
        col = mix(col, g.bright.rgb, line * 0.16 * fade);
        let q = floor(hit.xz + vec2f(4.0));
        if (q.x >= 0.0 && q.x < 8.0 && q.y >= 0.0 && q.y < 8.0) {
            let h = height_of(i32(q.x) + ACROSS * i32(q.y));
            if (h > 0.0) {
                let d = length(hit.xz - plot_at(i32(q.x), i32(q.y)));
                col = mix(col, g.accent.rgb, 0.75 * exp(-d * d * 7.0));
            }
        }
    }

    // the wandering lights, each with a short tail
    for (var i: i32 = 0; i < 5; i++) {
        let n = f32(i);
        for (var k: i32 = 0; k < 10; k++) {
            let lag = f32(k) * 0.22;
            let at = project(c, orb_at(n, t - lag));
            let d = length(p - at.xy);
            let fade = 1.0 - f32(k) / 10.0;
            let size = (26.0 * fade + 6.0) * 12.0 / at.z;
            col += g.bright.rgb * exp(-pow(d / size, 2.0)) * 0.16 * fade * fade;
            if (k == 0) {
                col += g.ink.rgb * exp(-pow(d / (size * 0.22), 2.0)) * 0.8;
            }
        }
    }

    return finish(col, frag.xy);
}

// ---- the towers, drawn far to near so the nearer glass lies over the farther ----

struct TowerV {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
    // world height of this point, and the tower's
    @location(1) rise: vec2f,
    @location(2) @interpolate(flat) face: u32,
};

@vertex
fn vs_over(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> TowerV {
    let c = camera();
    // walk the plots starting from the far corner
    var ix = i32(ii) % ACROSS;
    var iz = i32(ii) / ACROSS;
    if (c.at.x < 0.0) { ix = ACROSS - 1 - ix; }
    if (c.at.z < 0.0) { iz = ACROSS - 1 - iz; }
    let h = height_of(ix + ACROSS * iz);
    let base = plot_at(ix, iz);

    // three faces: the top, and the side towards the camera along x and along z
    let face = vi / 6u;
    var corner = array<vec2f, 6>(
        vec2f(0.0, 0.0), vec2f(1.0, 0.0), vec2f(0.0, 1.0),
        vec2f(0.0, 1.0), vec2f(1.0, 0.0), vec2f(1.0, 1.0),
    );
    let k = corner[vi % 6u];
    let toward = vec2f(select(-1.0, 1.0, c.at.x > base.x), select(-1.0, 1.0, c.at.z > base.y));
    var p: vec3f;
    if (face == 0u) {
        p = vec3f(base.x + (k.x * 2.0 - 1.0) * HALF, h, base.y + (k.y * 2.0 - 1.0) * HALF);
    } else if (face == 1u) {
        p = vec3f(base.x + toward.x * HALF, k.y * h, base.y + (k.x * 2.0 - 1.0) * HALF);
    } else {
        p = vec3f(base.x + (k.x * 2.0 - 1.0) * HALF, k.y * h, base.y + toward.y * HALF);
    }

    let at = project(c, p);
    let px = (at.xy - vec2f(W, H) * 0.5) * g.view.w + g.view.xy * 0.5;
    let ndc = vec2f(px.x / g.view.x * 2.0 - 1.0, 1.0 - px.y / g.view.y * 2.0);
    var o: TowerV;
    // w carries the depth, so uv stays true across a face seen at a slant
    o.pos = vec4f(ndc * at.z, 0.5 * at.z, at.z);
    if (h <= 0.0) {
        o.pos = vec4f(0.0, 0.0, 0.0, 1.0);
    }
    o.uv = k;
    o.rise = vec2f(p.y, h);
    o.face = face;
    return o;
}

@fragment
fn fs_over(in: TowerV) -> @location(0) vec4f {
    let t = g.view.z;
    // distance to the face's edge, in pixels
    let pixel = max(fwidth(in.uv), vec2f(1e-5));
    let near = min(in.uv, vec2f(1.0) - in.uv) / pixel;
    let edge = 1.0 - smoothstep(0.4, 1.6, min(near.x, near.y));
    let up = in.rise.x / max(in.rise.y, 0.01);

    var col: vec3f;
    var a: f32;
    if (in.face == 0u) {
        col = mix(g.bright.rgb, g.ink.rgb, 0.25);
        a = 0.78;
    } else {
        col = mix(g.mantle.rgb, g.accent.rgb, up);
        if (in.face == 2u) {
            col *= 0.7;
        }
        a = mix(0.35, 0.72, up);
        col = mix(col, g.bright.rgb, pow(up, 6.0) * 0.6);
        // light climbs each tower, a thin band every so often
        let band = fract(in.rise.x * 0.5 - t / 6.0);
        col = mix(col, g.bright.rgb, smoothstep(0.93, 1.0, band) * 0.45);
    }
    col = mix(col, mix(g.bright.rgb, g.ink.rgb, up * 0.6), edge);
    a = mix(a, 0.35 + 0.6 * up, edge);
    return vec4f(col, a);
}
