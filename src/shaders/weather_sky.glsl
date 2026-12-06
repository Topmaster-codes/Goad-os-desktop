// SPDX-License-Identifier: GPL-3.0-or-later
// The weather behind the page's text, drawn as flat shapes in the theme's colors
// over the menu's own panel: sun or moon, stars, clouds, lightning, far rain and
// snow, and fog. Clear everywhere else. What comes near is weather_particles.glsl's.

void stars(vec2 p, float strength) {
    vec2 id = floor(p / 41.0);
    if (hash21(id + vec2(5.0)) < 0.72) {
        return;
    }
    vec2 from = p - (id + vec2(0.2) + 0.6 * hash22(id)) * 41.0;
    float twinkle = 0.6 + 0.4 * sin(values[0].x * (1.1 + 2.0 * hash21(id)) + hash21(id + vec2(9.0)) * 40.0);
    float r = (1.4 + 3.6 * pow(hash21(id + vec2(2.0)), 3.0)) * twinkle;
    // four points, pinched in between
    float away = pow(sqrt(abs(from.x)) + sqrt(abs(from.y)), 2.0) - r;
    lay(theme_pale(), covered(away) * strength * 0.85);
}

// broken rings turning slowly round the sun or moon
void halo_rings(vec2 p, float clear) {
    vec2 from = p - values[2].xy * size;
    float far = length(from);
    if (far < 40.0 || far > 82.0) {
        return;
    }
    float around = atan(from.y, from.x) / 6.28318;
    float inner = covered(abs(far - 46.0) - 0.9) * step(0.3, fract((around + values[0].x * 0.021) * 3.0));
    float outer = covered(abs(far - 57.0) - 0.7) * step(0.78, fract((around - values[0].x * 0.034) * 4.0));
    float ticks = covered(abs(far - 72.0) - 1.8) * step(0.84, fract((around + values[0].x * 0.008) * 48.0));
    lay(theme_bright(), (inner * 0.7 + outer * 0.9 + ticks * 0.3) * clear);
}

void sun_or_moon(vec2 p) {
    vec2 from = p - values[2].xy * size;
    float far = length(from);
    // fog veils it, and rain or snow all but hides it
    float clear = (1.0 - 0.85 * values[1].w) * (1.0 - min(1.35 * max(values[0].y, values[0].w), 0.92));
    if (values[2].z < 0.5) {
        vec3 disc = mix(theme_bright(), theme_accent(), values[1].y * 0.55);
        lay(disc, exp(-far / 120.0) * 0.3 * clear);
        // flat rays, long and short by turns
        float around = atan(from.y, from.x) / 6.28318 + values[0].x * 0.012;
        float turn = fract(around * 12.0) - 0.5;
        float long_one = step(0.5, fract(floor(around * 12.0) * 0.5 + 0.25));
        float reach = 82.0 + 16.0 * long_one;
        float ray = covered(abs(turn) * far * 0.5236 - 2.0) * covered(far - reach) * covered(78.0 - far);
        lay(disc, ray * 0.6 * clear);
        lay(disc, covered(far - 31.0) * clear);
        lay(theme_pale(), covered(far - 22.0) * 0.7 * clear);
    } else {
        float cycle = values[2].w * 6.28318;
        lay(theme_bright(), exp(-far / 80.0) * 0.18 * clear);
        float disc = covered(far - 29.0);
        if (disc > 0.0) {
            // the edge of the lit part runs down the face as half an ellipse
            float across = sqrt(max(29.0 * 29.0 - from.y * from.y, 0.0));
            float edge = across * cos(cycle);
            float lit = values[2].w < 0.5 ? covered(edge - from.x) : covered(from.x + edge);
            lay(theme_accent() * 0.45, disc * clear);
            lay(theme_pale(), disc * lit * clear);
            float pits = covered(length(from - vec2(9.0, -8.0)) - 6.0) + covered(length(from - vec2(-7.0, 9.0)) - 4.5) + covered(length(from - vec2(12.0, 12.0)) - 3.0);
            lay(theme_bright(), pits * disc * lit * 0.45 * clear);
        }
    }
    halo_rings(p, clear);
}

// the signed distance to a cloud of round puffs on a level base
float cloud_shape(vec2 from) {
    float away = length(from - vec2(-34.0, -6.0)) - 20.0;
    away = min(away, length(from - vec2(-4.0, -18.0)) - 29.0);
    away = min(away, length(from - vec2(29.0, -9.0)) - 23.0);
    away = min(away, length(from - vec2(52.0, 3.0)) - 14.0);
    away = min(away, length(from - vec2(-55.0, 4.0)) - 13.0);
    away = min(away, max(abs(from.x) - 55.0, abs(from.y - 6.0) - 11.0));
    return max(away, from.y - 15.0);
}

void clouds(vec2 p) {
    float cover = values[1].z;
    float wind = values[0].z;
    float rain = values[0].y;
    for (int index = 0; index < 9; index++) {
        float key = float(index);
        // the more of the sky is covered, the more of them there are
        if (key + 0.5 > cover * 9.5) {
            break;
        }
        float scale = 0.7 + 0.75 * hash11(key * 7.3 + 1.0);
        float speed = (5.0 + 9.0 * hash11(key * 3.1)) * (0.6 + 2.0 * abs(wind)) * (wind < 0.0 ? -1.0 : 1.0);
        float span = size.x + 300.0;
        float x = mod(hash11(key * 12.9 + 4.0) * span + key * 331.0 + values[0].x * speed, span) - 150.0;
        float y = 62.0 + mod(key * 83.0 + 40.0 * hash11(key * 5.7), 190.0);
        vec2 from = (p - vec2(x, y)) / scale;
        if (abs(from.x) > 74.0 || abs(from.y) > 54.0) {
            continue;
        }
        float away = cloud_shape(from) * scale;
        vec3 body = mix(theme_accent() * 0.55, theme_accent() * 0.9, values[1].x);
        body *= 1.0 - 0.3 * max(rain, values[3].x);
        lay(body, covered(away) * (0.34 + 0.2 * hash11(key * 2.2)));
        // the clouds light up with the flash
        lay(theme_pale(), covered(away) * strike().x * 0.34);
        lay(theme_bright(), covered(abs(away + 0.8) - 0.7) * (0.28 + 0.2 * values[1].x));
    }
}

// where the zigzag of a bolt turns, `turn` corners down from the top
float corner_at(float turn, float seed) {
    float side = mod(turn, 2.0) < 0.5 ? -1.0 : 1.0;
    return side * (8.0 + 26.0 * hash11(seed + turn * 3.7)) + (hash11(seed * 2.0 + turn) - 0.5) * 34.0;
}

void zigzag(vec2 p, float top, float from_y, float to_y, float lean, float wide, float seed, float strength) {
    if (p.y < from_y || p.y > to_y) {
        return;
    }
    float down = (p.y - from_y) / 44.0;
    float turn = floor(down);
    float first = turn < 0.5 ? 0.0 : corner_at(turn, seed);
    float next = corner_at(turn + 1.0, seed);
    float x = top + lean * (p.y - from_y) + mix(first, next, fract(down));
    float slope = lean + (next - first) / 44.0;
    float away = abs(p.x - x) / sqrt(1.0 + slope * slope);
    float thick = wide * (1.0 - 0.8 * (p.y - from_y) / (to_y - from_y));
    // a wide soft glow, then the bolt in three layers
    lay(theme_accent(), exp(-max(away - thick, 0.0) / (5.0 + 3.0 * wide)) * 0.5 * strength);
    lay(theme_accent(), covered(away - thick - 5.0) * 0.9 * strength);
    lay(theme_bright(), covered(away - thick - 1.8) * strength);
    lay(theme_pale(), covered(away - thick * 0.6) * strength);
}

void lightning(vec2 p) {
    vec4 bolt = strike();
    if (bolt.x <= 0.0) {
        return;
    }
    float flash = bolt.x;
    // the flash washes over the whole page, brightest round where the bolt lands
    float top = bolt.z * size.x;
    lay(mix(theme_accent(), theme_pale(), 0.5), (flash * flash * 0.5 + flash * 0.16) * (1.0 - 0.4 * uv.y));
    lay(theme_pale(), exp(-abs(p.x - top) / 150.0) * flash * flash * 0.34 * (1.0 - 0.6 * uv.y));
    if (bolt.y <= 0.0) {
        return;
    }
    float seed = bolt.w;
    float bottom = size.y * (0.62 + 0.34 * hash11(seed * 5.3));
    zigzag(p, top, 0.0, bottom, 0.0, 6.4, seed, 1.0);
    // up to three branches off it, where the bolt turns
    for (int branch = 0; branch < 3; branch++) {
        if (hash11(seed * 3.9 + float(branch) * 8.3) < 0.25) {
            continue;
        }
        float from_y = 44.0 * float(2 + branch);
        float way = hash11(seed * 4.1 + float(branch)) < 0.5 ? -1.0 : 1.0;
        float length_of = 110.0 + 120.0 * hash11(seed * 6.7 + float(branch) * 2.0);
        zigzag(p, top + corner_at(from_y / 44.0, seed), from_y, from_y + length_of, way * (0.55 + 0.5 * hash11(seed + float(branch))), 3.4, seed + 31.0 + float(branch) * 7.0, 0.9);
    }
}

// flat slanted strokes of rain further off, which the pointer can't reach
void falling_rain(vec2 p) {
    float rain = values[0].y;
    if (rain <= 0.0) {
        return;
    }
    float slant = 0.09 + values[0].z * 0.3;
    for (int layer = 0; layer < 2; layer++) {
        float near = float(layer) * 0.5;
        float width = 15.0 + 8.0 * near;
        float x = p.x - p.y * slant + float(layer) * 311.0;
        float column = floor(x / width);
        float own = hash11(column * 1.31 + float(layer) * 57.0);
        float period = 105.0 + 75.0 * near;
        float y = p.y - values[0].x * (390.0 + 390.0 * near) * (0.88 + 0.24 * own) + own * 900.0;
        float turn = floor(y / period);
        if (hash21(vec2(column, turn)) > 0.1 + rain * 0.62) {
            continue;
        }
        float long_by = 9.0 + 15.0 * near + 9.0 * rain;
        float thick = 0.8 + 0.9 * near;
        float along = y - turn * period - thick - 1.0;
        float aside = x - (column + 0.25 + 0.5 * hash21(vec2(turn, column))) * width;
        float away = length(vec2(aside, along - clamp(along, 0.0, long_by))) - thick;
        vec3 tint = theme_rain() * (0.66 + 0.34 * near);
        // each stroke thins out toward its tail
        float body = 0.35 + 0.65 * clamp(along / long_by, 0.0, 1.0);
        lay(tint, covered(away) * body * (0.7 + 0.3 * near));
    }
}

void falling_snow(vec2 p) {
    float snow = values[0].w;
    if (snow <= 0.0) {
        return;
    }
    for (int layer = 0; layer < 2; layer++) {
        float depth = float(layer);
        float cell = 31.0 + 21.0 * depth;
        vec2 q = p;
        q.x -= values[0].x * values[0].z * (22.0 + 14.0 * depth);
        q.y -= values[0].x * (24.0 + 17.0 * depth);
        vec2 id = floor(q / cell);
        if (hash21(id + vec2(depth * 31.0)) > snow * 0.72) {
            continue;
        }
        vec2 own = hash22(id + vec2(depth * 7.0));
        vec2 middle = (id + vec2(0.35) + 0.3 * own) * cell;
        middle.x += sin(values[0].x * (0.7 + own.x) + own.y * 30.0) * cell * 0.14;
        vec2 from = q - middle;
        float r = 1.1 + 0.8 * depth + own.x;
        float away = length(from) - r;
        lay(theme_pale(), covered(away) * (0.45 + 0.2 * depth));
    }
}

// long rounded bars of haze drifting past each other
void fog_bars(vec2 p) {
    float fog = values[1].w;
    if (fog <= 0.0) {
        return;
    }
    float row = floor(p.y / 34.0);
    float way = mod(row, 2.0) < 0.5 ? 1.0 : -1.0;
    float period = 260.0 + 190.0 * hash11(row * 3.3);
    float x = mod(p.x + way * values[0].x * (9.0 + 14.0 * hash11(row)) + hash11(row * 7.1) * period, period);
    float long_by = period * (0.45 + 0.3 * hash11(row * 5.9));
    float thick = 6.0 + 7.0 * hash11(row * 2.7);
    vec2 from = vec2(x - clamp(x, thick, long_by), mod(p.y, 34.0) - 17.0);
    vec3 tint = mix(theme_accent(), theme_bright(), 0.25 + 0.5 * values[1].x);
    lay(tint, fog * 0.1);
    lay(tint, covered(length(from) - thick) * fog * 0.3);
}

void main() {
    vec2 p = uv * size;
    float daylight = values[1].x;
    float cover = values[1].z;
    // a low glow at dawn and dusk
    lay(theme_accent(), values[1].y * pow(uv.y, 2.0) * 0.4);
    if (daylight < 0.7) {
        stars(p, (1.0 - daylight / 0.7) * clamp(1.0 - cover * 1.25, 0.0, 1.0) * (1.0 - values[1].w));
    }
    sun_or_moon(p);
    clouds(p);
    lightning(p);
    falling_rain(p);
    falling_snow(p);
    fog_bars(p);
    color = laid();
}
