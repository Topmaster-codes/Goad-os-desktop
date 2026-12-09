// SPDX-License-Identifier: GPL-3.0-or-later
// What the weather does in front of the weather page's text boxes: water pools
// on their top edges, snow settles on them and lightning catches their edges.
// Clear everywhere else. The drops themselves are weather_particles.glsl's.

// a glowing line round a box, brightest at its round corners, with a spark of
// light travelling round it; the pointer over the menu brightens all of it
void neon(vec2 p, vec4 box, float which) {
    vec2 half_size = box.zw * 0.5;
    vec2 from = p - box.xy - half_size;
    bool even = all_round(box);
    float r = even || (from.x < 0.0) == (from.y < 0.0) ? round_of(box) : SHARP;
    vec2 q = abs(from) - half_size + vec2(r);
    float away = length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - r;
    if (away > 22.0 || away < -9.0) {
        return;
    }
    float first = length(p - box.xy);
    float last = length(p - box.xy - box.zw);
    float corner = exp(-first / 62.0) + exp(-last / 62.0);
    // how far the nearest bracketed corner is
    float near = min(first, last);
    if (even) {
        float right = length(p - box.xy - vec2(box.z, 0.0));
        float left = length(p - box.xy - vec2(0.0, box.w));
        corner += exp(-right / 62.0) + exp(-left / 62.0);
        near = min(near, min(right, left));
    }
    float around = atan(from.y / half_size.y, from.x / half_size.x) / 6.28318;
    float spark = pow(max(1.0 - abs(fract(around - values[0].x * 0.11 + which * 0.27) - 0.5) * 9.0, 0.0), 2.0);
    float hover = values[11].x;
    float thick = (near < 34.0 ? 2.1 : 0.9) + 0.5 * hover;
    float line = 1.0 - smoothstep(thick - 0.5, thick + 0.5, abs(away));
    float glow = exp(-abs(away) / (away > 0.0 ? 5.5 : 2.5));
    // the lightning makes the whole line blaze
    float lit = strike().x;
    lay(theme_bright(), glow * min(0.05 + 0.34 * corner + 0.4 * spark + 0.9 * lit + 0.3 * hover, 1.0));
    lay(mix(theme_bright(), theme_pale(), max(max(spark, lit), 0.6 * hover)), line * min(0.2 + 0.9 * corner + spark + lit + 0.6 * hover, 1.0));
}

// the water lying along a top edge: a flat band with a slow, even swell
void pool_on_top(vec2 p, vec4 box, float which) {
    float rain = values[0].y;
    if (p.x < box.x + 3.0 || p.x > box.x + box.z - 3.0) {
        return;
    }
    float height = top_edge(box, p.x) - p.y;
    if (height < -2.0 || height > 12.0) {
        return;
    }
    float creep = values[0].x * (11.0 + 18.0 * values[0].z);
    float swell = 0.5 + 0.3 * sin((p.x - creep) * 0.071 + which * 7.0) + 0.2 * sin((p.x + creep * 0.7) * 0.163 + which * 3.0);
    float ends = smoothstep(3.0, 18.0, p.x - box.x) * smoothstep(3.0, 18.0, box.x + box.z - p.x);
    float deep = (0.8 + 5.4 * swell * swell) * (0.35 + 0.75 * rain) * ends;
    float inside = covered(height - deep) * covered(-0.8 - height);
    lay(theme_water(), inside * 0.95);
    lay(theme_pale(), covered(abs(height - deep + 0.4) - 0.55) * 0.75 * ends);
}

// snow settling along a top edge in round heaps, deeper the longer the page is open
void snow_cap(vec2 p, vec4 box, float which) {
    float snow = values[0].w;
    if (p.x < box.x + 2.0 || p.x > box.x + box.z - 2.0) {
        return;
    }
    float height = top_edge(box, p.x) - p.y;
    if (height < -6.0 || height > 15.0) {
        return;
    }
    float settled = clamp(0.35 + values[0].x / 14.0, 0.0, 1.0) * min(snow * 1.35, 1.0);
    float ends = smoothstep(2.0, 22.0, p.x - box.x) * smoothstep(2.0, 22.0, box.x + box.z - p.x);
    float heaps = abs(sin(p.x * 0.052 + which * 9.0)) * 4.6 + abs(sin(p.x * 0.131 + which * 4.0)) * 2.0;
    float deep = (2.6 + heaps) * settled * ends;
    float hang = (1.0 + abs(sin(p.x * 0.087 + which)) * 2.6) * settled * ends;
    float inside = covered(height - deep) * covered(-hang - height);
    lay(theme_pale(), inside * 0.97);
    lay(theme_bright(), inside * covered(height + hang - 2.0) * 0.8);
}

void main() {
    vec2 p = uv * size;
    float rain = values[0].y;
    float snow = values[0].w;
    vec4 bolt = strike();
    int count = int(values[3].y);

    for (int index = 0; index < count; index++) {
        vec4 box = values[5 + index];
        if (p.x < box.x - 24.0 || p.x > box.x + box.z + 24.0 || p.y < box.y - 24.0 || p.y > box.y + box.w + 24.0) {
            continue;
        }
        float which = float(index) + 1.0;
        neon(p, box, which);
        if (rain > 0.0) {
            pool_on_top(p, box, which);
        }
        if (snow > 0.0) {
            snow_cap(p, box, which);
        }
        if (bolt.x > 0.0 && p.x > box.x + 3.0 && p.x < box.x + box.z - 3.0) {
            float rim = 1.0 - smoothstep(0.0, 2.6, abs(p.y - top_edge(box, p.x)));
            lay(theme_pale(), rim * bolt.x * 0.95);
        }
    }

    color = laid();
}
