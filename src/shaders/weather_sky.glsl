// SPDX-License-Identifier: GPL-3.0-or-later
// Everything behind the weather window's text: the sky with its sun or moon,
// clouds, lightning, falling rain and snow and fog, and the water on the glass
// in front of it all, which bends what lies behind.

// what the water at this pixel does, added up drop by drop
vec2 water_bend = vec2(0.0);
float water_body = 0.0;
float water_rim = 0.0;
float water_shine = 0.0;
float water_wet = 0.0;
float water_shadow = 0.0;

// one drop, `offset` from its middle, with half its width and height in `radius`
void drop(vec2 offset, vec2 radius) {
    vec2 q = offset / radius;
    float far = length(q);
    if (far > 1.5) {
        return;
    }
    // a soft shadow under it
    float below = length((offset - vec2(0.0, radius.y * 0.28)) / radius);
    water_shadow = max(water_shadow, (1.0 - smoothstep(0.85, 1.4, below)) * smoothstep(0.9, 1.05, far));
    if (far >= 1.0) {
        return;
    }
    float soft = 1.3 / max(min(radius.x, radius.y), 1.4);
    float body = 1.0 - smoothstep(1.0 - soft, 1.0, far);
    if (body <= water_body) {
        return;
    }
    water_body = body;
    // a drop is a lens: it shows what lies behind it upside down and shrunk
    water_bend = -q * radius * (2.2 + 5.0 * far * far) * body;
    water_rim = smoothstep(0.5, 0.97, far) * (0.7 - 0.4 * q.y) * body;
    float glint = 1.0 - smoothstep(0.07, 0.3, length(q - vec2(-0.34, -0.44)));
    float pool = 1.0 - smoothstep(0.1, 0.55, length((q - vec2(0.12, 0.52)) * vec2(0.8, 1.7)));
    water_shine = max(glint, pool * 0.45) * body;
}

// drops that land on the glass, sit a while and dry away
void beads(vec2 p, float cell, float smallest, float largest, float chance, float period, float seed) {
    vec2 id = floor(p / cell);
    vec2 own = hash22(id + vec2(seed));
    if (hash21(id + vec2(seed + 3.7)) > chance) {
        return;
    }
    float life = values[0].x / (period * (0.65 + 0.7 * own.x)) + own.y * 9.0;
    float turn = floor(life);
    float age = fract(life);
    vec2 place = hash22(id + vec2(turn * 1.37 + seed, turn * 2.11));
    float room = max(cell - 2.0 * largest - 2.0, 0.0);
    vec2 middle = (id + vec2(0.5)) * cell + (place - vec2(0.5)) * room;
    // it lands a little flat and wide, then draws itself together
    float landing = 1.0 - smoothstep(0.0, 0.05, age);
    float presence = 1.0 - smoothstep(0.72, 1.0, age);
    float r = mix(smallest, largest, hash21(id + vec2(turn, seed))) * presence * (1.0 + 0.45 * landing);
    if (r > 0.5) {
        drop(p - middle, vec2(r, r * (1.07 - 0.25 * landing)));
    }
    // the ring it throws as it lands
    if (age < 0.07 && largest > 3.0) {
        float spread = age / 0.07;
        float ring = abs(length(p - middle) - largest * (1.0 + 1.9 * spread));
        water_shine = max(water_shine, (1.0 - smoothstep(0.0, 1.2, ring)) * (1.0 - spread) * 0.5);
    }
}

// heavier drops that creep and run down the glass, leaving a trail of beads
void sliders(vec2 p, float width, float seed, float chance) {
    float rain = values[0].y;
    float column = floor(p.x / width);
    float own = hash11(column * 1.73 + seed);
    if (hash11(column * 5.29 + seed * 3.1) > chance) {
        return;
    }
    float period = mix(8.0, 3.2, rain) * (0.7 + 0.65 * own);
    float life = values[0].x / period + hash11(column * 9.13 + seed) * 7.0;
    float turn = floor(life);
    float run = hash11(column * 3.11 + turn * 7.7 + seed);
    float gone = fract(life);
    // stick and slip: it never runs back up
    float moved = clamp(gone + 0.028 * sin(gone * 31.0 + run * 6.28), 0.0, 1.0);
    float head = -20.0 + (size.y + 230.0) * pow(moved, 1.65);
    float lane = (column + 0.5 + (run - 0.5) * 0.3) * width;
    float path = lane + sin(p.y * 0.043 + run * 20.0) * 3.4 + sin(p.y * 0.017 + run * 41.0) * 2.8;
    float at_head = lane + sin(head * 0.043 + run * 20.0) * 3.4 + sin(head * 0.017 + run * 41.0) * 2.8;
    float r = (3.6 + 3.4 * run) * (0.82 + 0.35 * rain);

    drop(p - vec2(at_head, head), vec2(r, r * (1.2 + 0.4 * gone)));

    float trail = 75.0 + 160.0 * gone;
    float behind = head - p.y;
    if (behind > r * 0.8 && behind < trail) {
        float fade = 1.0 - behind / trail;
        float half_width = r * 0.66 * (0.35 + 0.65 * fade);
        float aside = abs(p.x - path);
        water_wet = max(water_wet, (1.0 - smoothstep(half_width * 0.55, half_width, aside)) * min(fade * 1.8, 1.0));
        float edge = 1.0 - smoothstep(0.0, 1.1, abs(aside - half_width * 0.86));
        water_shine = max(water_shine, edge * fade * 0.17);
    }
    // the beads it leaves behind
    float spot = floor(p.y / 13.0);
    float jitter = hash21(vec2(spot, column + seed + turn));
    float bead_y = (spot + 0.5) * 13.0 + (jitter - 0.5) * 5.0;
    float back = head - bead_y;
    if (back > r * 1.7 && back < trail) {
        float bead_x = lane + sin(bead_y * 0.043 + run * 20.0) * 3.4 + sin(bead_y * 0.017 + run * 41.0) * 2.8;
        float small = r * (0.14 + 0.3 * jitter) * sqrt(1.0 - back / trail);
        if (small > 0.6) {
            drop(p - vec2(bead_x + (jitter - 0.5) * 3.0, bead_y), vec2(small, small * 1.12));
        }
    }
}

void wet_glass(vec2 p) {
    float rain = values[0].y;
    if (rain <= 0.0) {
        return;
    }
    beads(p, 11.0, 0.8, 2.0, 0.12 + 0.55 * rain, 6.0, 1.0);
    beads(p, 31.0, 2.6, 6.2, 0.08 + 0.45 * rain, mix(7.0, 3.0, rain), 19.0);
    beads(p, 67.0, 5.0, 9.5, 0.4 * rain, mix(9.0, 4.5, rain), 43.0);
    sliders(p, 47.0, 1.0, 0.1 + 0.55 * rain);
    sliders(p + vec2(23.0, 0.0), 83.0, 7.0, 0.65 * rain);
}

vec3 stars(vec2 p, vec3 behind, float strength) {
    vec2 id = floor(p / 17.0);
    if (hash21(id + vec2(5.0)) < 0.9) {
        return behind;
    }
    vec2 middle = (id + vec2(0.15) + 0.7 * hash22(id)) * 17.0;
    float twinkle = 0.65 + 0.35 * sin(values[0].x * (1.1 + 2.0 * hash21(id)) + hash21(id + vec2(9.0)) * 40.0);
    float r = 0.5 + 1.1 * hash21(id + vec2(2.0));
    float star = 1.0 - smoothstep(r * 0.35, r, length(p - middle));
    return behind + vec3(0.85, 0.9, 1.0) * star * twinkle * strength;
}

vec3 sun_or_moon(vec2 p, vec3 behind) {
    vec2 middle = values[2].xy * size;
    float far = length(p - middle);
    // fog veils it, and rain or snow nearly hides it
    float clear = (1.0 - 0.6 * values[1].w) * (1.0 - 0.72 * max(values[0].y, values[0].w));
    if (values[2].z < 0.5) {
        float low = values[1].y;
        vec3 warm = mix(vec3(1.0, 0.9, 0.62), vec3(1.0, 0.56, 0.27), low);
        float glow = exp(-far / 48.0) * 0.55 + exp(-far / 170.0) * 0.26;
        float angle = atan(p.y - middle.y, p.x - middle.x);
        float turn = values[0].x;
        float rays = (0.5 + 0.5 * sin(angle * 12.0 + turn * 0.22)) * (0.5 + 0.5 * sin(angle * 7.0 - turn * 0.15));
        rays *= exp(-far / 120.0) * smoothstep(34.0, 58.0, far);
        behind += warm * (glow + rays * 0.5) * clear;
        float disc = 1.0 - smoothstep(32.0, 34.5, far);
        vec3 face = mix(vec3(1.0, 0.985, 0.9), warm, smoothstep(6.0, 34.0, far));
        return mix(behind, face, disc * clear);
    }
    float cycle = values[2].w * 6.28318;
    float lit_part = 0.5 - 0.5 * cos(cycle);
    behind += vec3(0.5, 0.62, 0.86) * exp(-far / 66.0) * (0.07 + 0.25 * lit_part) * clear;
    vec2 q = (p - middle) / 29.0;
    float out_to = length(q);
    if (out_to >= 1.05) {
        return behind;
    }
    float depth = sqrt(max(1.0 - dot(q, q), 0.0));
    vec3 light = vec3(sin(cycle), 0.0, -cos(cycle));
    float lit = smoothstep(-0.05, 0.14, dot(vec3(q.x, q.y, depth), light));
    float craters = fbm(q * 2.7 + vec2(8.3, 1.9));
    float pits = smoothstep(0.52, 0.7, fbm(q * 6.0 + vec2(2.0, 14.0)));
    vec3 face = vec3(0.95, 0.95, 0.9) * (0.62 + 0.62 * craters - 0.17 * pits) * (0.75 + 0.25 * depth);
    vec3 shaded = behind + vec3(0.035, 0.045, 0.065) * (0.5 + craters);
    float disc = 1.0 - smoothstep(0.95, 1.02, out_to);
    return mix(behind, mix(shaded, face, lit), disc * clear);
}

// lays one drift of cloud over what is behind it
vec3 clouds(vec2 p, vec3 behind, vec2 scale, float speed, float seed, float strength) {
    float cover = values[1].z;
    if (cover <= 0.02) {
        return behind;
    }
    float rain = values[0].y;
    float daylight = values[1].x;
    float drift = values[0].x * speed * (0.5 + 1.6 * abs(values[0].z)) * (values[0].z < 0.0 ? -1.0 : 1.0);
    vec2 at = p / scale + vec2(seed - drift, seed * 0.37);
    float body = fbm(at);
    float edge = mix(0.74, 0.26, cover);
    float dense = smoothstep(edge, edge + 0.27, body);
    dense *= mix(1.0, 0.55, smoothstep(0.45, 1.0, p.y / size.y));
    if (dense <= 0.001) {
        return behind;
    }
    // brighter where the cloud thins out above, which gives it a shape
    float relief = clamp((body - fbm(at + vec2(0.0, -0.17))) * 3.6 + 0.5, 0.0, 1.0);
    vec3 bright = mix(vec3(0.16, 0.19, 0.28), vec3(0.97, 0.98, 1.0), daylight);
    vec3 dim = mix(vec3(0.05, 0.062, 0.1), vec3(0.56, 0.63, 0.74), daylight);
    vec3 shade = mix(dim, bright, relief);
    shade *= 1.0 - 0.55 * max(values[3].x, rain * 0.8);
    shade = mix(shade, vec3(1.0, 0.58, 0.44) * (0.45 + 0.55 * relief), values[1].y * 0.55);
    // a lining of light near the sun or moon
    float near = exp(-length(p - values[2].xy * size) / 90.0);
    shade += mix(vec3(0.25, 0.3, 0.45), vec3(0.45, 0.36, 0.2), daylight) * near * (1.0 - dense) * (1.0 - rain);
    return mix(behind, shade, dense * strength);
}

// repaints a color in the theme's own ramp by how light it is, keeping a little
// of what it was, so a sunset still reads as one
vec3 themed(vec3 seen) {
    float light = dot(seen, vec3(0.3, 0.59, 0.11));
    vec3 ramp = mix(theme_deep() * 0.28, theme_accent() * 0.82, smoothstep(0.0, 0.43, light));
    ramp = mix(ramp, theme_bright() * 0.92, smoothstep(0.38, 0.76, light));
    ramp = mix(ramp, theme_pale(), smoothstep(0.74, 1.0, light));
    return mix(seen, ramp, 0.74);
}

// broken rings turning slowly round the sun or moon
vec3 halo_rings(vec2 p, vec3 behind) {
    vec2 from = p - values[2].xy * size;
    float far = length(from);
    if (far < 40.0 || far > 88.0) {
        return behind;
    }
    float around = atan(from.y, from.x) / 6.28318;
    float clear = (1.0 - 0.7 * values[1].w) * (1.0 - 0.75 * max(values[0].y, values[0].w));
    float inner = (1.0 - smoothstep(0.5, 1.5, abs(far - 46.0))) * step(0.3, fract((around + values[0].x * 0.021) * 3.0));
    float outer = (1.0 - smoothstep(0.3, 1.2, abs(far - 58.0))) * step(0.78, fract((around - values[0].x * 0.034) * 4.0));
    float ticks = (1.0 - smoothstep(1.2, 2.6, abs(far - 74.0))) * step(0.84, fract((around + values[0].x * 0.008) * 48.0));
    return behind + theme_pale() * (inner * 0.55 + outer * 0.7 + ticks * 0.22) * clear;
}

// how far a bolt has wandered sideways by the time it is `y` down
float wander(float y, float seed) {
    return (noise(vec2(y * 0.017, seed)) - 0.5) * 105.0
        + (noise(vec2(y * 0.065, seed + 9.0)) - 0.5) * 30.0
        + (noise(vec2(y * 0.24, seed + 4.0)) - 0.5) * 9.0;
}

vec3 lightning(vec2 p, vec3 behind) {
    vec4 bolt = strike();
    if (bolt.x <= 0.0) {
        return behind;
    }
    float seed = bolt.w;
    float top = bolt.z * size.x;
    // the whole sky lights up, most around the bolt
    float around = exp(-abs(p.x - top) / 250.0);
    float cloudy = fbm(p / vec2(150.0, 90.0) + vec2(seed));
    behind += mix(theme_accent(), theme_bright(), 0.55) * bolt.x * (0.12 + 0.55 * around * cloudy + 0.12 * (1.0 - p.y / size.y));
    if (bolt.y <= 0.0) {
        return behind;
    }
    float bottom = size.y * (0.5 + 0.4 * hash11(seed * 5.3));
    float line = abs(p.x - (top + wander(p.y, seed) - wander(0.0, seed)));
    float reach = 1.0 - smoothstep(bottom - 90.0, bottom, p.y);
    float core = (1.0 - smoothstep(0.5, 2.3, line)) * reach;
    float glow = (exp(-line / 7.0) * 0.55 + exp(-line / 34.0) * 0.2) * reach;
    for (int fork = 0; fork < 3; fork++) {
        float id = seed + float(fork) * 13.7;
        float from = 45.0 + 70.0 * float(fork) + 40.0 * hash11(id);
        float length_down = 70.0 + 120.0 * hash11(id * 2.3);
        float below = p.y - from;
        if (below > 0.0 && below < length_down) {
            float lean = (hash11(id * 4.1) < 0.5 ? -1.0 : 1.0) * (0.45 + 0.75 * hash11(id * 6.7));
            float start = top + wander(from, seed) - wander(0.0, seed);
            float branch = abs(p.x - (start + lean * below + (noise(vec2(below * 0.11, id)) - 0.5) * 28.0 * min(below / 20.0, 1.0)));
            float thin = 1.0 - below / length_down;
            core = max(core, (1.0 - smoothstep(0.25, 1.3, branch)) * thin);
            glow = max(glow, exp(-branch / 6.0) * 0.35 * thin);
        }
    }
    return behind + theme_bright() * glow * 1.25 + theme_pale() * core * 1.15;
}

// rain still in the air, far behind the glass
vec3 falling_rain(vec2 p, vec3 behind) {
    float rain = values[0].y;
    if (rain <= 0.0) {
        return behind;
    }
    float slant = 0.07 + values[0].z * 0.3;
    for (int layer = 0; layer < 2; layer++) {
        float depth = float(layer);
        float width = 8.0 + 5.0 * depth;
        float x = p.x - p.y * slant + depth * 311.0;
        float column = floor(x / width);
        float own = hash11(column * 1.31 + depth * 57.0);
        float y = p.y - values[0].x * (620.0 + 300.0 * depth) * (0.85 + 0.3 * own) + own * 900.0;
        float turn = floor(y / 150.0);
        if (hash21(vec2(column, turn)) > rain * 0.62) {
            continue;
        }
        float along = y - turn * 150.0;
        float long_by = 17.0 + 22.0 * depth + 18.0 * rain;
        if (along < long_by) {
            float aside = abs(x - (column + 0.5) * width);
            float fade = along / long_by;
            float streak = fade * (1.0 - smoothstep(0.35, 1.0, aside));
            float glow = fade * fade * exp(-aside / 1.6);
            behind += theme_water() * (streak * (0.34 + 0.2 * depth) + glow * 0.14);
        }
    }
    return behind;
}

vec3 falling_snow(vec2 p, vec3 behind) {
    float snow = values[0].w;
    if (snow <= 0.0) {
        return behind;
    }
    for (int layer = 0; layer < 3; layer++) {
        float depth = float(layer);
        float cell = 27.0 + 19.0 * depth;
        vec2 q = p;
        q.x -= values[0].x * values[0].z * (22.0 + 14.0 * depth);
        q.y -= values[0].x * (24.0 + 17.0 * depth);
        vec2 id = floor(q / cell);
        if (hash21(id + vec2(depth * 31.0)) > snow * 0.75) {
            continue;
        }
        vec2 own = hash22(id + vec2(depth * 7.0));
        vec2 middle = (id + vec2(0.3) + 0.4 * own) * cell;
        middle.x += sin(values[0].x * (0.7 + own.x) + own.y * 30.0) * cell * 0.17;
        float r = 1.1 + 0.9 * depth + own.x;
        float flake = 1.0 - smoothstep(r * 0.4, r * 1.25, length(q - middle));
        behind = mix(behind, mix(vec3(1.0), theme_pale(), 0.55), flake * (0.45 + 0.2 * depth));
    }
    return behind;
}

vec3 scene(vec2 p) {
    vec2 at = clamp(p / size, vec2(0.0), vec2(1.0));
    float daylight = values[1].x;
    float twilight = values[1].y;
    float cover = values[1].z;
    float fog = values[1].w;
    float rain = values[0].y;

    vec3 day = mix(vec3(0.12, 0.35, 0.72), vec3(0.55, 0.77, 0.95), at.y);
    vec3 night = mix(vec3(0.012, 0.02, 0.058), vec3(0.058, 0.094, 0.19), at.y);
    vec3 sky = mix(night, day, daylight);
    sky = mix(sky, vec3(0.99, 0.52, 0.31), twilight * smoothstep(0.1, 0.95, at.y) * 0.85);
    sky = mix(sky, vec3(0.27, 0.2, 0.47), twilight * (1.0 - at.y) * 0.55);

    float heavy = clamp(cover * 0.55 + rain * 0.55 + values[0].w * 0.3, 0.0, 1.0);
    vec3 grey = mix(vec3(0.07, 0.082, 0.115), vec3(0.45, 0.52, 0.6), daylight);
    grey *= 1.0 - 0.45 * max(values[3].x, rain * 0.65);
    sky = mix(sky, grey * (1.15 - 0.35 * at.y), heavy * heavy * 0.9);

    if (daylight < 0.7) {
        sky = stars(p, sky, (1.0 - daylight / 0.7) * clamp(1.0 - cover * 1.25, 0.0, 1.0) * (1.0 - fog));
    }
    sky = sun_or_moon(p, sky);
    sky = clouds(p, sky, vec2(250.0, 140.0), 0.014, 3.0, 0.9);
    sky = clouds(p, sky, vec2(150.0, 92.0), 0.027, 31.0, 0.58);
    sky = themed(sky);
    // the theme glows up from the bottom, in two slow swells
    float swell = 0.55 + 0.45 * fbm(vec2(p.x / 210.0 + values[0].x * 0.045, values[0].x * 0.03));
    sky += theme_accent() * pow(at.y, 3.0) * swell * 0.42;
    // an overcast dims the day, so that the colored rain stands out against it
    sky *= 1.0 - 0.34 * min(rain * 1.5, 1.0) * daylight;
    sky = halo_rings(p, sky);
    sky = lightning(p, sky);
    sky = falling_rain(p, sky);
    sky = falling_snow(p, sky);

    if (fog > 0.0) {
        float bank = fbm(vec2(p.x / 270.0 - values[0].x * 0.035, p.y / 95.0));
        float thin = fbm(vec2(p.x / 160.0 + values[0].x * 0.05, p.y / 60.0 + 20.0));
        vec3 haze = themed(mix(vec3(0.17, 0.19, 0.23), vec3(0.74, 0.77, 0.8), daylight));
        sky = mix(sky, haze, clamp(fog * (0.2 + 0.65 * bank + 0.35 * thin) * (0.55 + 0.45 * at.y), 0.0, 0.95));
    }
    return sky;
}

void main() {
    vec2 p = uv * size;
    wet_glass(p);
    vec3 seen = scene(p + water_bend);

    float rain = values[0].y;
    if (rain > 0.0) {
        // the dry glass is misted over, and water wipes it clear
        float dry = 1.0 - max(water_wet, water_body);
        float mist = dry * (0.05 + 0.1 * rain) * (0.7 + 0.6 * noise(p / 3.0));
        seen = mix(seen, mix(theme_accent() * 0.55, theme_bright(), values[1].x), mist);
        seen += theme_accent() * water_wet * (1.0 - water_body) * 0.13;
        seen *= 1.0 - 0.27 * water_shadow * (1.0 - water_body);
        // drops carry the theme: tinted through, dark at the rim, lit at the foot
        seen = mix(seen, seen * 0.82 + theme_water() * 0.34, water_body * 0.82);
        seen = mix(seen, theme_deep() * 0.45, water_rim * 0.68);
        seen += mix(theme_bright(), theme_pale(), 0.55) * water_shine * (0.62 + 0.3 * values[1].x);
    }

    vec2 from_middle = uv - vec2(0.5);
    seen *= 1.0 - 0.28 * dot(from_middle, from_middle);
    color = vec4(clamp(seen, vec3(0.0), vec3(1.0)), 1.0);
}
