// SPDX-License-Identifier: GPL-3.0-or-later
// What the weather does in front of the weather window's text boxes: rain
// splashes on their top edges, pools there, runs down their sides and drips off
// their undersides; snow settles on them; lightning catches their edges. Clear
// everywhere else.

// the boxes' corners: round at the top left and bottom right, cut close at the others
const float ROUND = 22.0;
const float SHARP = 4.0;

// everything laid down so far, premultiplied
vec4 layers = vec4(0.0);

void lay(vec3 tint, float alpha) {
    float a = clamp(alpha, 0.0, 1.0);
    layers = vec4(tint * a + layers.rgb * (1.0 - a), a + layers.a * (1.0 - a));
}

// a bead of water seen from the front, `offset` from its middle
void bead(vec2 offset, float r, float stretch, float alpha) {
    if (r < 0.4 || alpha <= 0.0) {
        return;
    }
    vec2 q = offset / vec2(r, r * stretch);
    float far = length(q);
    if (far > 2.1) {
        return;
    }
    lay(theme_bright(), exp(-max(far - 1.0, 0.0) * 3.6) * 0.2 * alpha * smoothstep(0.9, 1.1, far));
    float shadow = 1.0 - smoothstep(0.8, 1.45, length(q - vec2(0.0, 0.32)));
    lay(theme_deep() * 0.25, shadow * 0.3 * alpha * smoothstep(0.85, 1.05, far));
    float body = 1.0 - smoothstep(1.0 - min(1.2 / r, 0.6), 1.0, far);
    if (body <= 0.0) {
        return;
    }
    // clear in the middle, dark round the top edge, bright where light pools below
    vec3 water = mix(theme_water(), theme_deep(), smoothstep(0.45, 1.0, far) * (0.65 - 0.5 * q.y));
    lay(water, body * (0.45 + 0.35 * smoothstep(0.4, 1.0, far)) * alpha);
    float pool = 1.0 - smoothstep(0.1, 0.6, length((q - vec2(0.1, 0.5)) * vec2(0.8, 1.6)));
    lay(theme_pale(), pool * 0.68 * body * alpha);
    float glint = 1.0 - smoothstep(0.08, 0.34, length(q - vec2(-0.34, -0.42)));
    lay(vec3(1.0), glint * 0.95 * body * alpha);
}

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

// the water lying along a top edge, heaped unevenly and creeping with the wind
void pool_on_top(vec2 p, vec4 box, float which) {
    float rain = values[0].y;
    if (p.x < box.x + 3.0 || p.x > box.x + box.z - 3.0) {
        return;
    }
    float edge = top_edge(box, p.x);
    float height = edge - p.y;
    if (height < -2.0 || height > 18.0) {
        return;
    }
    float creep = values[0].x * (4.0 + 14.0 * values[0].z);
    float heap = noise(vec2((p.x - creep) * 0.075, which * 7.0)) * noise(vec2((p.x + creep * 0.4) * 0.19, which * 3.0 + values[0].x * 0.5));
    float deep = (0.7 + 7.5 * heap * heap + 1.6 * heap) * (0.35 + 0.75 * rain);
    float inside = smoothstep(-1.4, -0.4, height) * (1.0 - smoothstep(deep - 0.5, deep + 0.5, height));
    lay(theme_bright(), exp(-max(height - deep, 0.0) / 3.6) * step(deep, height) * (0.16 + 0.3 * heap));
    lay(theme_water(), inside * 0.68);
    float skin = 1.0 - smoothstep(0.0, 1.1, abs(height - deep + 0.5));
    lay(theme_pale(), skin * (0.45 + 0.5 * heap));
}

// drops coming down on a top edge, and what they throw up when they land
void splashes(vec2 p, vec4 box, float which) {
    float rain = values[0].y;
    if (p.y < box.y - 52.0 || p.y > box.y + 18.0) {
        return;
    }
    float slant = 0.07 + values[0].z * 0.3;
    float width = 21.0;
    float here = floor(p.x / width);
    for (int step_along = -1; step_along <= 1; step_along++) {
        float column = here + float(step_along);
        float key = column + which * 131.0;
        float period = mix(1.6, 0.44, rain) * (0.72 + 0.56 * hash11(key * 1.7));
        float life = values[0].x / period + hash11(key * 4.3) * 5.0;
        float turn = floor(life);
        float age = fract(life) * period;
        float busy = 0.2 + 0.72 * rain;

        if (hash21(vec2(key, turn)) < busy && age < 0.46) {
            float x = (column + 0.12 + 0.76 * hash21(vec2(key, turn + 0.5))) * width;
            if (x > box.x + 4.0 && x < box.x + box.z - 4.0) {
                vec2 landed = vec2(x, top_edge(box, x) - 1.0);
                for (int piece = 0; piece < 5; piece++) {
                    vec2 own = hash22(vec2(key + float(piece) * 7.13, turn));
                    vec2 thrown = vec2((own.x - 0.5) * 125.0 + values[0].z * 45.0, -(42.0 + 100.0 * own.y) * (0.65 + 0.45 * rain));
                    vec2 fall = vec2(0.0, 540.0);
                    vec2 spot = landed + thrown * age + 0.5 * fall * age * age;
                    if (spot.y > landed.y + 2.0) {
                        continue;
                    }
                    vec2 going = normalize(thrown + fall * age);
                    vec2 rel = p - spot;
                    float r = (0.75 + 1.05 * hash11(own.x * 91.0)) * (1.0 - age * 0.9);
                    float smear = length(vec2(dot(rel, going) / (r * 2.1), dot(rel, vec2(-going.y, going.x)) / r));
                    float fading = 1.0 - age / 0.46;
                    lay(theme_bright(), exp(-max(smear - 0.8, 0.0) * 2.4) * 0.3 * fading);
                    lay(mix(theme_water(), theme_pale(), 0.45), (1.0 - smoothstep(0.65, 1.2, smear)) * fading);
                }
                if (age < 0.2) {
                    float spread = age / 0.2;
                    vec2 q = (p - landed) / vec2(3.0 + 13.0 * spread, 1.4 + 3.2 * spread);
                    float ring = 1.0 - smoothstep(0.0, 0.34, abs(length(q) - 1.0));
                    lay(theme_pale(), ring * (1.0 - spread) * 0.9);
                }
            }
        }

        // the one about to land next, still on its way down
        float left = period - age;
        if (left < 0.1 && hash21(vec2(key, turn + 1.0)) < busy) {
            float x = (column + 0.12 + 0.76 * hash21(vec2(key, turn + 1.5))) * width;
            if (x > box.x + 4.0 && x < box.x + box.z - 4.0) {
                vec2 target = vec2(x, top_edge(box, x) - 1.0);
                float above = target.y - left * 520.0 - p.y;
                if (above > 0.0 && above < 19.0) {
                    float aside = abs(p.x - (target.x - left * 520.0 * slant - above * slant));
                    lay(theme_bright(), exp(-aside / 1.9) * (1.0 - above / 19.0) * 0.3);
                    lay(theme_water(), (1.0 - smoothstep(0.35, 1.15, aside)) * (1.0 - above / 19.0) * 0.95);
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
        if (abs(p.x - wall) > 36.0) {
            continue;
        }
        for (int stream = 0; stream < 2; stream++) {
            float key = which * 17.0 + float(side) * 5.0 + float(stream) * 2.3 + 1.0;
            float period = mix(4.6, 1.7, rain) * (0.75 + 0.55 * hash11(key));
            float life = values[0].x / period + hash11(key * 3.7);
            float part = fract(life);
            float own = hash11(key + floor(life) * 9.1);
            float top = box.y + 9.0;
            float foot = box.y + box.w - 9.0;
            float r = 2.3 + 1.6 * own;
            if (part < 0.3) {
                // gathering at the corner
                bead(p - vec2(wall + outward * 0.5, top - 3.0), r * smoothstep(0.0, 0.3, part), 1.1, 1.0);
            } else if (part < 0.74) {
                float run = (part - 0.3) / 0.44;
                float y = mix(top - 3.0, foot, run * run);
                float x = wall + outward * 0.5 + sin(y * 0.12 + own * 20.0) * 0.8;
                float behind = y - p.y;
                if (behind > 0.0 && behind < 75.0 && p.y > top - 5.0) {
                    float streak = 1.0 - smoothstep(0.5, 1.9, abs(p.x - (wall + outward * 0.5 + sin(p.y * 0.12 + own * 20.0) * 0.8)));
                    lay(theme_water(), streak * (1.0 - behind / 75.0) * 0.85);
                }
                bead(p - vec2(x, y), r, 1.2 + 0.7 * run, 1.0);
            } else {
                // it leaves the box at the speed it ran down at, and gravity takes over
                float since = (part - 0.74) * period;
                float speed = 2.0 * (foot - top) / (0.44 * period);
                float y = foot + speed * since + 260.0 * since * since;
                float x = wall + outward * (0.5 + 13.0 * since) + values[0].z * 40.0 * since * since;
                float seen = 1.0 - smoothstep(0.2, 0.55, since);
                bead(p - vec2(x, y), r * 0.92, min(1.5 + since * 3.0, 2.6), seen);
                bead(p - vec2(x - outward * 1.5, y - 13.0 - 30.0 * since), r * 0.38, 1.4, seen);
            }
        }
    }
}

// drops swelling under a box until they are too heavy to hang on
void drips(vec2 p, vec4 box, float which) {
    float rain = values[0].y;
    float foot = box.y + box.w;
    if (p.y < foot - 4.0 || p.y > foot + 115.0) {
        return;
    }
    float width = 57.0;
    float column = floor(p.x / width);
    float key = column + which * 53.0;
    if (hash11(key * 2.9) > 0.22 + 0.55 * rain) {
        return;
    }
    float x = (column + 0.2 + 0.6 * hash11(key * 6.1)) * width;
    if (x < box.x + ROUND || x > box.x + box.z - ROUND) {
        return;
    }
    float period = mix(5.5, 1.9, rain) * (0.7 + 0.6 * hash11(key * 8.3));
    float life = values[0].x / period + hash11(key * 11.7) * 3.0;
    float part = fract(life);
    float own = hash11(key + floor(life) * 4.7);
    float r = 2.0 + 1.9 * own;
    if (part < 0.72) {
        float swell = part / 0.72;
        float now = 0.9 + (r - 0.9) * swell;
        float stretch = 1.0 + 0.65 * swell * swell * swell;
        bead(p - vec2(x, foot + now * stretch * 0.75), now, stretch, 1.0);
        // the film it hangs from
        float film = (1.0 - smoothstep(0.0, 1.6, abs(p.y - foot - 0.4))) * (1.0 - smoothstep(now, now * 3.2, abs(p.x - x)));
        lay(theme_water(), film * 0.85);
    } else {
        float since = (part - 0.72) * period;
        float y = foot + r * 1.3 + 360.0 * since * since;
        float seen = 1.0 - smoothstep(0.25, 0.52, since);
        bead(p - vec2(x + values[0].z * 45.0 * since * since, y), r, min(1.5 + since * 3.5, 2.7), seen);
        // what stays behind on the edge
        bead(p - vec2(x, foot + 0.8), r * 0.45 * (1.0 - since), 0.8, 0.9);
    }
}

// a few drops on the faces of the boxes, kept faint so the text stays readable
void on_the_face(vec2 p, vec4 box, float which) {
    float rain = values[0].y;
    vec2 local = p - box.xy;
    if (local.x < 7.0 || local.y < 8.0 || local.x > box.z - 7.0 || local.y > box.w - 8.0) {
        return;
    }
    float cell = 37.0;
    vec2 id = floor(local / cell);
    vec2 key = id + vec2(which * 29.0, which * 13.0);
    if (hash21(key) < 0.08 + 0.24 * rain) {
        float life = values[0].x / (4.0 + 6.0 * hash21(key + vec2(2.0))) + hash21(key + vec2(5.0)) * 7.0;
        float part = fract(life);
        vec2 middle = (id + vec2(0.2) + 0.6 * hash22(key + vec2(floor(life) * 3.1))) * cell;
        float landing = 1.0 - smoothstep(0.0, 0.05, part);
        float r = (1.2 + 2.3 * hash21(key + vec2(floor(life)))) * (1.0 + 0.6 * landing);
        bead(local - middle, r, 1.08, 0.62 * (1.0 - smoothstep(0.7, 1.0, part)));
    }
    // now and then one runs down the face
    float lane = floor(local.x / 118.0);
    float seed = lane + which * 41.0;
    if (hash11(seed * 3.3) < 0.25 + 0.55 * rain) {
        float period = mix(9.0, 4.0, rain) * (0.7 + 0.6 * hash11(seed));
        float life = values[0].x / period + hash11(seed * 5.9) * 4.0;
        float gone = fract(life);
        float own = hash11(seed + floor(life) * 6.7);
        float moved = clamp(gone + 0.03 * sin(gone * 29.0 + own * 6.0), 0.0, 1.0);
        float y = pow(moved, 1.7) * (box.w + 40.0);
        float across = (lane + 0.25 + 0.5 * own) * 118.0;
        float x = across + sin(y * 0.09 + own * 30.0) * 2.4;
        float behind = y - local.y;
        if (behind > 2.0 && behind < 55.0) {
            float track = across + sin(local.y * 0.09 + own * 30.0) * 2.4;
            float streak = 1.0 - smoothstep(0.4, 1.8, abs(local.x - track));
            lay(theme_water(), streak * (1.0 - behind / 55.0) * 0.36);
        }
        bead(local - vec2(x, y), 2.2 + 1.3 * own, 1.3, 0.66);
    }
}

// snow settling along a top edge, deeper the longer the window is open
void snow_cap(vec2 p, vec4 box, float which) {
    float snow = values[0].w;
    if (p.x < box.x + 2.0 || p.x > box.x + box.z - 2.0) {
        return;
    }
    float edge = top_edge(box, p.x);
    float height = edge - p.y;
    if (height < -5.0 || height > 16.0) {
        return;
    }
    float settled = clamp(0.35 + values[0].x / 14.0, 0.0, 1.0) * min(snow * 1.35, 1.0);
    float ends = smoothstep(2.0, 22.0, p.x - box.x) * smoothstep(2.0, 22.0, box.x + box.z - p.x);
    float deep = (2.6 + 7.5 * noise(vec2(p.x * 0.035, which * 9.0)) + 2.0 * noise(vec2(p.x * 0.17, which))) * settled * ends;
    float hang = 1.0 + 3.0 * noise(vec2(p.x * 0.11, which * 4.0 + 7.0)) * settled * ends;
    float inside = smoothstep(-hang - 0.6, -hang + 0.6, height) * (1.0 - smoothstep(deep - 0.7, deep + 0.7, height));
    vec3 white = mix(mix(theme_bright(), vec3(1.0), 0.45), mix(theme_pale(), vec3(1.0), 0.8), clamp((height + hang) / max(deep + hang, 1.0), 0.0, 1.0));
    lay(white, inside * 0.96);
}

void main() {
    vec2 p = uv * size;
    float rain = values[0].y;
    float snow = values[0].w;
    vec4 bolt = strike();
    int count = int(values[3].y);

    for (int index = 0; index < count; index++) {
        vec4 box = values[5 + index];
        if (p.x < box.x - 38.0 || p.x > box.x + box.z + 38.0 || p.y < box.y - 54.0 || p.y > box.y + box.w + 116.0) {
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

    // a thin curtain of rain passing in front of everything
    if (rain > 0.0) {
        float slant = 0.07 + values[0].z * 0.3;
        float x = p.x - p.y * slant;
        float column = floor(x / 34.0);
        float own = hash11(column * 2.17 + 400.0);
        float y = p.y - values[0].x * (1050.0 + 350.0 * own) + own * 1900.0;
        float turn = floor(y / 330.0);
        float along = y - turn * 330.0;
        if (hash21(vec2(column, turn + 77.0)) < rain * 0.45 && along < 54.0) {
            float aside = abs(x - (column + 0.5) * 34.0);
            lay(theme_bright(), exp(-aside / 2.4) * along / 54.0 * 0.14);
            lay(theme_water(), (1.0 - smoothstep(0.4, 1.4, aside)) * along / 54.0 * 0.42);
        }
    }

    color = layers.a > 0.0 ? vec4(layers.rgb / layers.a, layers.a) : vec4(0.0);
}
