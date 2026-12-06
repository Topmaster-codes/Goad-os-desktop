// SPDX-License-Identifier: GPL-3.0-or-later
// What the weather does in front of the weather page's text boxes: rain
// splashes on their top edges, pools there, runs down their sides and drips off
// their undersides; snow settles on them; lightning catches their edges. Clear
// everywhere else.

// the boxes' corners: round at the top left and bottom right, cut close at the others
const float ROUND = 22.0;
const float SHARP = 4.0;

// the radius of a box's top left corner; a low box has no room for the full one
float round_of(vec4 box) {
    return min(ROUND, box.w * 0.5);
}

// how high a box's top edge is at x, following its corners
float top_edge(vec4 box, float x) {
    bool left = x - box.x < box.z * 0.5;
    float r = left ? round_of(box) : SHARP;
    float into = clamp(left ? r - (x - box.x) : r - (box.x + box.z - x), 0.0, r);
    return box.y + r - sqrt(r * r - into * into);
}

// a glowing line round a box, brightest at its round corners, with a spark of
// light travelling round it
void neon(vec2 p, vec4 box, float which) {
    vec2 half_size = box.zw * 0.5;
    vec2 from = p - box.xy - half_size;
    float r = (from.x < 0.0) == (from.y < 0.0) ? round_of(box) : SHARP;
    vec2 q = abs(from) - half_size + vec2(r);
    float away = length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - r;
    if (away > 22.0 || away < -9.0) {
        return;
    }
    float first = length(p - box.xy);
    float last = length(p - box.xy - box.zw);
    float corner = exp(-first / 62.0) + exp(-last / 62.0);
    float around = atan(from.y / half_size.y, from.x / half_size.x) / 6.28318;
    float spark = pow(max(1.0 - abs(fract(around - values[0].x * 0.11 + which * 0.27) - 0.5) * 9.0, 0.0), 2.0);
    float thick = first < 34.0 || last < 34.0 ? 2.1 : 0.9;
    float line = 1.0 - smoothstep(thick - 0.5, thick + 0.5, abs(away));
    float glow = exp(-abs(away) / (away > 0.0 ? 5.5 : 2.5));
    lay(theme_bright(), glow * min(0.05 + 0.34 * corner + 0.4 * spark, 0.8));
    lay(mix(theme_bright(), theme_pale(), spark), line * min(0.2 + 0.9 * corner + spark, 1.0));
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

// strokes coming down on a top edge, and the flat spray they throw up
void splashes(vec2 p, vec4 box, float which) {
    float rain = values[0].y;
    if (p.y < box.y - 46.0 || p.y > box.y + 18.0) {
        return;
    }
    float slant = 0.09 + values[0].z * 0.3;
    float width = 27.0;
    float here = floor(p.x / width);
    for (int step_along = -1; step_along <= 1; step_along++) {
        float column = here + float(step_along);
        float key = column + which * 131.0;
        float period = mix(1.6, 0.5, rain) * (0.72 + 0.56 * hash11(key * 1.7));
        float life = values[0].x / period + hash11(key * 4.3) * 5.0;
        float turn = floor(life);
        float age = fract(life) * period;
        float busy = 0.2 + 0.72 * rain;

        if (hash21(vec2(key, turn)) < busy && age < 0.36) {
            float x = (column + 0.2 + 0.6 * hash21(vec2(key, turn + 0.5))) * width;
            if (x > box.x + 6.0 && x < box.x + box.z - 6.0) {
                vec2 landed = vec2(x, top_edge(box, x) - 1.0);
                float fading = 1.0 - age / 0.36;
                // three beads thrown out in a crown
                for (int piece = 0; piece < 3; piece++) {
                    float lean = float(piece) - 1.0;
                    float own = hash11(key + float(piece) * 7.13 + turn * 1.9);
                    vec2 thrown = vec2(lean * (34.0 + 30.0 * own) + values[0].z * 35.0, -(66.0 + 46.0 * own - abs(lean) * 14.0));
                    vec2 spot = landed + thrown * age + vec2(0.0, 270.0) * age * age;
                    float r = (1.5 + 0.9 * own) * (0.4 + 0.6 * fading);
                    lay(mix(theme_water(), theme_bright(), 0.5), covered(length(p - spot) - r));
                }
                // and two short strokes kicked out along the edge
                if (age < 0.17) {
                    float spread = age / 0.17;
                    vec2 from = vec2(abs(p.x - landed.x), p.y - landed.y);
                    vec2 way = normalize(vec2(1.0, -0.42));
                    float along = clamp(dot(from, way), 3.0 + 9.0 * spread, 7.0 + 12.0 * spread);
                    lay(theme_pale(), covered(length(from - way * along) - 0.85) * (1.0 - spread));
                }
            }
        }

        // the one about to land next, still on its way down
        float left = period - age;
        if (left < 0.09 && hash21(vec2(key, turn + 1.0)) < busy) {
            float x = (column + 0.2 + 0.6 * hash21(vec2(key, turn + 1.5))) * width;
            if (x > box.x + 6.0 && x < box.x + box.z - 6.0) {
                vec2 target = vec2(x, top_edge(box, x) - 1.0);
                float above = target.y - left * 480.0 - p.y;
                if (above > -2.0 && above < 22.0) {
                    float aside = p.x - (target.x - left * 480.0 * slant - above * slant);
                    float away = length(vec2(aside, above - clamp(above, 0.0, 19.0))) - 1.5;
                    lay(theme_water(), covered(away) * (1.0 - above / 30.0));
                }
            }
        }
    }
}

// water spilling round a top corner, running down the side and falling away
void runoff(vec2 p, vec4 box, float which) {
    float rain = values[0].y;
    for (int side = 0; side < 2; side++) {
        float wall = side == 0 ? box.x : box.x + box.z;
        float outward = side == 0 ? -1.0 : 1.0;
        if (abs(p.x - wall) > 30.0) {
            continue;
        }
        float key = which * 17.0 + float(side) * 5.0 + 1.0;
        float period = mix(3.8, 1.4, rain) * (0.75 + 0.55 * hash11(key));
        float life = values[0].x / period + hash11(key * 3.7);
        float part = fract(life);
        float own = hash11(key + floor(life) * 9.1);
        float top = box.y + 11.0;
        float foot = box.y + box.w - 9.0;
        float r = 2.6 + 1.4 * own;
        float x = wall + outward * 1.0;
        if (part < 0.3) {
            // gathering at the corner
            droplet(p - vec2(x, top), r * smoothstep(0.0, 0.3, part), 1.0, theme_water(), 1.0);
        } else if (part < 0.74) {
            float run = (part - 0.3) / 0.44;
            float y = mix(top, foot, run * run);
            float behind = y - p.y;
            if (behind > 0.0 && behind < 64.0 && p.y > top - 5.0) {
                float thin = 1.0 - behind / 64.0;
                lay(theme_water(), covered(abs(p.x - x) - 1.7 * thin) * thin);
            }
            droplet(p - vec2(x, y), r, 1.6 + run, theme_water(), 1.0);
        } else {
            // it leaves the box at the speed it ran down at, and gravity takes over
            float since = (part - 0.74) * period;
            float speed = 2.0 * (foot - top) / (0.44 * period);
            float y = foot + speed * since + 260.0 * since * since;
            float seen = 1.0 - smoothstep(0.2, 0.5, since);
            droplet(p - vec2(x + outward * 14.0 * since, y), r, 2.6, theme_water(), seen);
        }
    }
}

// drops swelling under a box until they are too heavy to hang on
void drips(vec2 p, vec4 box, float which) {
    float rain = values[0].y;
    float foot = box.y + box.w;
    if (p.y < foot - 4.0 || p.y > foot + 110.0) {
        return;
    }
    float width = 71.0;
    float column = floor(p.x / width);
    float key = column + which * 53.0;
    if (hash11(key * 2.9) > 0.25 + 0.55 * rain) {
        return;
    }
    float x = (column + 0.2 + 0.6 * hash11(key * 6.1)) * width;
    if (x < box.x + ROUND || x > box.x + box.z - ROUND) {
        return;
    }
    float period = mix(5.0, 1.8, rain) * (0.7 + 0.6 * hash11(key * 8.3));
    float life = values[0].x / period + hash11(key * 11.7) * 3.0;
    float part = fract(life);
    float r = 2.2 + 1.6 * hash11(key + floor(life) * 4.7);
    if (part < 0.72) {
        float swell = part / 0.72;
        float now = 1.0 + (r - 1.0) * swell;
        float tail = 1.0 + 0.8 * swell * swell;
        droplet(p - vec2(x, foot + now * tail * 0.8), now, tail, theme_water(), 1.0);
    } else {
        float since = (part - 0.72) * period;
        float y = foot + r * 1.5 + 360.0 * since * since;
        float seen = 1.0 - smoothstep(0.25, 0.5, since);
        droplet(p - vec2(x + values[0].z * 45.0 * since * since, y), r, 1.8 + since * 3.0, theme_water(), seen);
    }
}

// now and then a drop runs down a box's face, faint so the text stays readable
void on_the_face(vec2 p, vec4 box, float which) {
    float rain = values[0].y;
    vec2 local = p - box.xy;
    if (local.x < 7.0 || local.y < 8.0 || local.x > box.z - 7.0 || local.y > box.w - 8.0) {
        return;
    }
    float lane = floor(local.x / 149.0);
    float seed = lane + which * 41.0;
    if (hash11(seed * 3.3) < 0.25 + 0.5 * rain) {
        float period = mix(8.0, 3.6, rain) * (0.7 + 0.6 * hash11(seed));
        float life = values[0].x / period + hash11(seed * 5.9) * 4.0;
        float own = hash11(seed + floor(life) * 6.7);
        float y = pow(fract(life), 1.7) * (box.w + 40.0);
        float across = (lane + 0.2 + 0.6 * own) * 149.0;
        float behind = y - local.y;
        if (behind > 6.0 && behind < 46.0) {
            float dash = step(fract(behind / 15.0), 0.55);
            lay(theme_water(), covered(abs(local.x - across) - 0.9) * dash * (1.0 - behind / 46.0) * 0.55);
        }
        droplet(local - vec2(across, y), 2.2 + 1.2 * own, 1.8, theme_water(), 0.6);
    }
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
        if (p.x < box.x - 38.0 || p.x > box.x + box.z + 38.0 || p.y < box.y - 48.0 || p.y > box.y + box.w + 112.0) {
            continue;
        }
        float which = float(index) + 1.0;
        neon(p, box, which);
        if (rain > 0.0) {
            on_the_face(p, box, which);
            pool_on_top(p, box, which);
            drips(p, box, which);
            runoff(p, box, which);
            splashes(p, box, which);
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
