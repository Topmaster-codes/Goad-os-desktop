// "earth": the planet from space, turned to face home, lit by the sun where it really is now.
// The land, coasts and cities are the vector map assets/earth.svg (globe.rs). params: 0 to 2 the
// camera's right, up and forward (towards the viewer) in the earth's own axes, params[0].w the
// zoom; 3 the direction of the sun; 4 home, with w = 1 once it is known.

@group(1) @binding(0) var layer: texture_2d<f32>;

fn radius() -> f32 {
    // by what is visible, so a very wide screen does not cut the poles off
    let seen = g.view.xy / g.view.w;
    return 0.41 * min(seen.x, seen.y) * g.params[0].w;
}

// a place in degrees as a point on the unit sphere
fn globe_point(lonlat: vec2f) -> vec3f {
    let r = radians(lonlat);
    return vec3f(cos(r.y) * cos(r.x), cos(r.y) * sin(r.x), sin(r.y));
}

// the same point as the camera sees it: x right, y up, z towards the viewer
fn seen(n: vec3f) -> vec3f {
    return vec3f(dot(n, g.params[0].xyz), dot(n, g.params[1].xyz), dot(n, g.params[2].xyz));
}

fn flat_at(v: vec3f) -> vec2f {
    return vec2f(W, H) * 0.5 + vec2f(v.x, -v.y) * radius();
}

fn clip_at(p: vec2f) -> vec4f {
    let px = (p - vec2f(W, H) * 0.5) * g.view.w + g.view.xy * 0.5;
    return vec4f(px.x / g.view.x * 2.0 - 1.0, 1.0 - px.y / g.view.y * 2.0, 0.0, 1.0);
}

// 0 in the night, 1 in the day, with twilight between
fn daylight(n: vec3f) -> f32 {
    return smoothstep(-0.14, 0.16, dot(n, g.params[3].xyz));
}

@fragment
fn fs_back(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = to_svg(frag.xy);
    let t = g.view.z;
    let r = radius();
    let q = vec2f(p.x - W * 0.5, H * 0.5 - p.y) / r;
    let d = length(q);
    let sun = seen(g.params[3].xyz);

    // space and its stars, the same size on every screen
    var c = mix(g.deep.rgb, FLOOR, clamp(length(p - vec2f(W, H) * 0.5) / 900.0, 0.0, 1.0)) * 0.7;
    let cell = floor(p / 26.0);
    let pick = hash12(cell);
    if (pick > 0.86) {
        let at = (cell + 0.15 + 0.7 * vec2f(hash12(cell + 7.1), hash12(cell + 3.7))) * 26.0;
        let period = 4.0 + floor(hash12(cell + 11.0) * 4.0) * 2.0;
        let shine = (pick - 0.86) / 0.14 * (0.7 + 0.3 * osc(t, period, pick * 13.0));
        c += g.ink.rgb * cov(length(p - at), 1.0 + 1.6 * step(0.985, pick)) * shine * 0.8;
    }

    // the air round the limb, lit on the side the sun is on
    let lit = 0.25 + 0.75 * smoothstep(-0.6, 0.7, dot(normalize(vec3f(q, 0.0) + vec3f(1e-5)), sun));
    let out = max(d - 1.0, 0.0);
    c += g.bright.rgb * exp(-out * 22.0) * 0.34 * lit;
    c += g.accent.rgb * exp(-out * 6.0) * 0.22 * lit;

    let inside = clamp((1.0 - d) * r * g.view.w + 0.5, 0.0, 1.0);
    if (inside > 0.0) {
        let z = sqrt(max(1.0 - d * d, 0.0));
        // back from the camera's axes to the earth's
        let n = g.params[0].xyz * q.x + g.params[1].xyz * q.y + g.params[2].xyz * z;
        let day = daylight(n);
        let sunward = max(dot(n, g.params[3].xyz), 0.0);
        var sea = mix(FLOOR * 0.8 + g.deep.rgb * 0.25, mix(g.base.rgb, g.mantle.rgb, sunward), day);
        // the sun glancing off the water
        let half_way = normalize(g.params[3].xyz + g.params[2].xyz);
        sea += g.bright.rgb * pow(max(dot(n, half_way), 0.0), 60.0) * 0.28 * day;

        // a line every 30 degrees, thin whatever the resolution
        let lon = degrees(atan2(n.y, n.x));
        let lat = degrees(asin(clamp(n.z, -1.0, 1.0)));
        let per_unit = degrees(1.0 / (r * max(z, 0.08)));
        let dlat = abs(fmod(lat + 15.0, 30.0) - 15.0);
        let dlon = abs(fmod(lon + 15.0, 30.0) - 15.0) * max(cos(radians(lat)), 0.02);
        let line = max(cov(dlat / per_unit, 0.8), cov(dlon / per_unit, 0.8));
        sea = mix(sea, g.bright.rgb, line * mix(0.05, 0.10, day));

        c = mix(c, sea, inside);
    }
    return finish(c, frag.xy);
}

// ---- the land, triangles bent round the sphere ----

struct LandV {
    @builtin(position) pos: vec4f,
    @location(0) n: vec3f,
};

@vertex
fn vs_over(@location(0) place: vec4f) -> LandV {
    let n = globe_point(place.xy);
    var o: LandV;
    o.pos = clip_at(flat_at(seen(n)));
    o.n = n;
    return o;
}

@fragment
fn fs_over(in: LandV) -> @location(0) vec4f {
    let n = normalize(in.n);
    let facing = dot(n, g.params[2].xyz);
    // the far side of the planet
    if (facing < 0.0) {
        discard;
    }
    let day = daylight(n);
    let sunward = max(dot(n, g.params[3].xyz), 0.0);
    var lit = mix(g.accent.rgb * 0.62, mix(g.accent.rgb, g.muted.rgb, 0.55), sunward);
    // ice towards the poles
    let ice = smoothstep(0.90, 0.95, abs(n.z));
    lit = mix(lit, g.ink.rgb * (0.6 + 0.4 * sunward), ice);
    let dark = mix(g.base.rgb, g.mantle.rgb * 0.8, ice);
    var c = mix(dark, lit, day);
    // darker towards the edge, where the air is thickest
    c *= mix(0.62, 1.0, smoothstep(0.0, 0.55, facing));
    c = mix(c, g.bright.rgb, pow(1.0 - facing, 4.0) * 0.5 * day);
    return vec4f(c, 1.0);
}

// ---- coasts, and the cities that come on at night ----

@vertex
fn vs_lines(@builtin(vertex_index) vi: u32, inst: Inst) -> LineV {
    let a = seen(globe_point(inst.a.xy));
    let z = seen(globe_point(inst.a.zw));
    // a city's glow needs room around it, or its quad shows as a square
    let reach = inst.b.w * select(1.0, 2.5, inst.b.z > 0.5);
    var o = line_vertex(vi, inst, flat_at(a), flat_at(z), reach);
    // x: how far round the near side, y: daylight here
    o.c = vec4f(min(a.z, z.z), daylight(globe_point(inst.a.xy)), inst.c.z, inst.b.z);
    if (min(a.z, z.z) < 0.0) {
        o.pos = vec4f(0.0, 0.0, 0.0, 1.0);
    }
    return o;
}

@fragment
fn fs_lines(in: LineV) -> @location(0) vec4f {
    let facing = in.c.x;
    let day = in.c.y;
    let d = seg_d(in.p, in.seg.xy, in.seg.zw);
    let edge = smoothstep(0.0, 0.35, facing);
    if (in.c.w > 0.5) {
        // a city: a hard point in a soft glow, only after dark
        let size = in.b.w;
        let glow = cov(d, size) + 0.3 * exp(-pow(d / (size * 0.9), 2.0));
        let warm = mix(g.ink.rgb, g.logo_bottom.rgb, 0.35);
        return line_out(warm, min(glow, 1.0) * 0.9 * (1.0 - day) * (0.35 + 0.65 * edge));
    }
    let colour = mix(g.accent.rgb, mix(g.bright.rgb, g.ink.rgb, 0.3), day);
    return line_out(colour, cov(d, in.b.w) * in.c.z * mix(0.8, 1.0, day) * (0.3 + 0.7 * edge));
}

@fragment
fn fs_front(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let p = to_svg(frag.xy);
    let t = g.view.z;
    var o = textureLoad(layer, vec2i(frag.xy), 0);

    // home: a point with rings leaving it
    let home = seen(g.params[4].xyz);
    if (g.params[4].w > 0.5 && home.z > 0.0) {
        let d = length(p - flat_at(home));
        let k = cycle(t, 4.0, 0.0);
        o = over_c(o, g.ink.rgb, cov(abs(d - 6.0 - 26.0 * k), 1.6) * (1.0 - k) * 0.9);
        o = over_c(o, g.bright.rgb, exp(-d * d / 90.0) * 0.6);
        o = over_c(o, g.ink.rgb, cov(d, 7.0));
    }
    return over_pp(o, signature(p));
}
