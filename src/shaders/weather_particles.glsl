// SPDX-License-Identifier: GPL-3.0-or-later
// The weather page's particles, moved on the GPU: rain that lands on the boxes,
// splashes, runs along them, down their sides and off; snow that drifts and
// settles; and motes that float when the sky is dry. The pointer pushes them
// out of its way, sweeps them along as it moves, and a click scatters them.
//
// Amane runs this once for each particle every frame and draws what it leaves
// (vendor/amane, gpu/particles.rs). It reads the values weather_common.glsl
// lists, and two rows after the five cards:
//   10: pointer x and y, its speed along x and y in pixels a second
//   11: how much the pointer counts (0 to 1), the last click's x and y, and its
//       age in seconds
//
// What a particle keeps: place is its head and the way to the end of its tail;
// shape is radius, star points, the star's turn or the card it rests on, and how
// stirred up it still is; memory is its speed, seconds left and kind.

const float NONE = 0.0;
const float RAIN = 1.0;
// thrown up or knocked about: falls under gravity and bounces
const float BEAD = 2.0;
// running along the top of a card, then down its side
const float ALONG = 3.0;
const float DOWN = 4.0;
const float FLAKE = 5.0;
const float SETTLED = 6.0;
const float MOTE = 7.0;

// how close the pointer has to come, and how far a click reaches
const float REACH = 96.0;
const float BLAST = 190.0;

// a number from 0 to 1 that is a particle's own for good
float trait(float id, float which) {
    return hash11(id * 0.7137 + which * 19.19 + 0.31);
}

// one that is new every time it is asked for in another frame
float chance(float id, float which) {
    return hash21(vec2(id * 0.173 + which * 7.31, fract(time * 0.1317) * 911.0 + which));
}

// how the pointer pushes something here, moving like this, in pixels a second squared
vec2 shoved(vec2 at, vec2 speed) {
    vec2 push = vec2(0.0);
    float counts = values[11].x;
    vec2 from = at - values[10].xy;
    float far = length(from);
    if (counts > 0.0 && far < REACH) {
        float close = 1.0 - far / REACH;
        vec2 away = far > 0.5 ? from / far : vec2(0.0, -1.0);
        vec2 hand = values[10].zw;
        float sweeping = min(length(hand) / 260.0, 1.0);
        push += (away * 5600.0 * close * close + (hand - speed) * 16.0 * close * sweeping) * counts;
    }
    float age = values[11].w;
    vec2 out_of = at - values[11].yz;
    float off = length(out_of);
    if (age < 0.14 && off < BLAST) {
        vec2 away = off > 0.5 ? out_of / off : vec2(0.0, -1.0);
        push += away * 12000.0 * (1.0 - off / BLAST);
    }
    return push;
}

// the card a falling particle came down on this frame, or -1
int landed_on(vec2 before, vec2 after, float radius) {
    int count = int(values[3].y);
    for (int index = 0; index < count; index++) {
        vec4 box = values[5 + index];
        if (after.x < box.x + 2.0 || after.x > box.x + box.z - 2.0) {
            continue;
        }
        float top = top_edge(box, after.x) - radius * 0.6;
        if (before.y <= top + 1.5 && after.y >= top) {
            return index;
        }
    }
    return -1;
}

// whether a particle is passing in front of a card's text
bool over_a_card(vec2 at) {
    int count = int(values[3].y);
    for (int index = 0; index < count; index++) {
        vec4 box = values[5 + index];
        if (at.x > box.x + 3.0 && at.x < box.x + box.z - 3.0 && at.y > box.y + 4.0 && at.y < box.y + box.w - 3.0) {
            return true;
        }
    }
    return false;
}

// A new particle of whatever this one is to be in this weather, or none. The
// first time round they are spread out, so the page doesn't start empty.
Particle born(float id, bool first) {
    Particle p = Particle(vec4(0.0), vec4(0.0), vec4(0.0), vec4(0.0));
    float rain = values[0].y;
    float snow = values[0].w;
    float wet = max(rain, snow);
    if (wet > 0.0) {
        if (trait(id, 1.0) > 0.16 + 0.84 * wet) {
            return p;
        }
        if (trait(id, 2.0) < snow / (rain + snow)) {
            float x = chance(id, 1.0) * (size.x + 120.0) - 60.0;
            float y = first ? chance(id, 2.0) * size.y - 40.0 : -8.0 - chance(id, 2.0) * 60.0;
            p.place.xy = vec2(x, y);
            p.memory = vec4(0.0, 40.0, 40.0, FLAKE);
        } else {
            float slant = 0.09 + values[0].z * 0.3;
            float speed = 430.0 + 270.0 * chance(id, 3.0) + 130.0 * rain;
            float x = chance(id, 1.0) * (size.x + 160.0) - 80.0 - slant * size.y * 0.5;
            float y = -12.0 - chance(id, 2.0) * size.y;
            p.place.xy = vec2(x, y);
            p.memory = vec4(speed * slant, speed, 12.0, RAIN);
        }
    } else {
        if (trait(id, 1.0) > 0.17) {
            return p;
        }
        p.place.xy = vec2(chance(id, 1.0) * size.x, chance(id, 2.0) * size.y);
        p.memory = vec4(0.0, 0.0, 9.0 + 8.0 * trait(id, 3.0), MOTE);
    }
    return p;
}

// one particle, one frame on
Particle advance(Particle p, float id) {
    float rain = values[0].y;
    float snow = values[0].w;
    float wind = values[0].z;
    float fog = values[1].w;
    float kind = p.memory.w;
    p.memory.z -= delta;

    bool gone = kind == NONE || p.memory.z <= 0.0;
    // the weather changed under it
    gone = gone || (kind >= RAIN && kind <= DOWN && rain <= 0.0);
    gone = gone || ((kind == FLAKE || kind == SETTLED) && snow <= 0.0);
    gone = gone || (kind == MOTE && max(rain, snow) > 0.0);
    // or it has left the page
    gone = gone || (kind != MOTE && (p.place.y > size.y + 40.0 || p.place.x < -260.0 || p.place.x > size.x + 260.0 || p.place.y < -size.y - 80.0));
    if (gone) {
        p = born(id, dot(p.place, p.place) == 0.0);
        kind = p.memory.w;
        if (kind == NONE) {
            return p;
        }
    }

    vec2 at = p.place.xy;
    vec2 speed = p.memory.xy;
    float stirred = max(p.shape.w - delta * 1.7, 0.0);
    int resting = clamp(int(p.shape.z + 0.5), 0, 4);

    vec2 push = shoved(at, speed);
    float shove = length(push);
    if (shove > 260.0) {
        stirred = 1.0;
        // anything clinging to a card comes loose
        if (kind == RAIN || kind == ALONG || kind == DOWN) {
            kind = BEAD;
            p.memory.z = 1.1 + chance(id, 4.0);
        } else if (kind == SETTLED) {
            kind = FLAKE;
            p.memory.z = 14.0;
        }
    }
    speed += push * delta;

    if (kind == BEAD) {
        speed.y += 900.0 * delta;
        speed *= exp(-0.7 * delta);
    } else if (kind == FLAKE) {
        float own = trait(id, 4.0);
        vec2 drift = vec2(wind * 85.0 + sin(time * (0.8 + own) + own * 30.0) * 24.0, 28.0 + 46.0 * own);
        speed += (drift - speed) * min(1.8 * delta, 1.0);
    } else if (kind == MOTE) {
        float own = trait(id, 4.0);
        vec2 drift = vec2(wind * 34.0 + sin(time * 0.47 + own * 20.0) * 16.0, cos(time * 0.37 + trait(id, 5.0) * 17.0) * 13.0 - 5.0);
        speed += (drift - speed) * min(1.3 * delta, 1.0);
    }
    float fast = length(speed);
    if (fast > 1500.0) {
        speed *= 1500.0 / fast;
    }

    if (kind == ALONG) {
        vec4 box = values[5 + resting];
        at.x += speed.x * delta;
        if (at.x <= box.x + 3.0 || at.x >= box.x + box.z - 3.0) {
            at.x = speed.x < 0.0 ? box.x - 1.0 : box.x + box.z + 1.0;
            at.y = top_edge(box, at.x) + 3.0;
            speed = vec2(0.0, 30.0);
            kind = DOWN;
            p.memory.z = max(p.memory.z, 1.6);
        } else {
            at.y = top_edge(box, at.x) - 1.6;
        }
    } else if (kind == DOWN) {
        vec4 box = values[5 + resting];
        speed.y = min(speed.y + 460.0 * delta, 360.0);
        at.y += speed.y * delta;
        at.x = at.x < box.x + box.z * 0.5 ? box.x - 1.0 : box.x + box.z + 1.0;
        if (at.y >= box.y + box.w - 7.0) {
            speed.x = at.x < box.x + box.z * 0.5 ? -24.0 : 24.0;
            kind = BEAD;
            p.memory.z = 1.4;
        }
    } else if (kind == SETTLED) {
        vec4 box = values[5 + resting];
        speed = vec2(0.0);
        at.y = top_edge(box, at.x) - 2.0;
    } else {
        vec2 next = at + speed * delta;
        int card = kind != MOTE && speed.y > 0.0 ? landed_on(at, next, 2.0) : -1;
        if (card >= 0) {
            vec4 box = values[5 + card];
            next.y = top_edge(box, next.x) - 1.6;
            resting = card;
            if (kind == FLAKE) {
                kind = SETTLED;
                speed = vec2(0.0);
                p.memory.z = 2.0 + 4.0 * chance(id, 5.0);
            } else if (kind == RAIN && chance(id, 6.0) > 0.07) {
                // most drops burst into a bead thrown back up
                kind = BEAD;
                speed = vec2((chance(id, 7.0) - 0.5) * 270.0 + wind * 70.0, -60.0 - 190.0 * chance(id, 8.0));
                p.memory.z = 0.45 + 0.75 * chance(id, 9.0);
            } else if (kind == BEAD && speed.y > 150.0) {
                speed = vec2(speed.x * 0.75, -speed.y * 0.34);
            } else if (kind == BEAD && chance(id, 6.0) > 0.12) {
                // a spent bead is gone, and rain comes down afresh in its place
                kind = NONE;
                p.memory.z = 0.0;
            } else {
                // a few stay on and run for the nearer end, unless the wind says otherwise
                float way = next.x - box.x < box.z * 0.5 ? -1.0 : 1.0;
                if (abs(wind) > 0.3) {
                    way = sign(wind);
                }
                kind = ALONG;
                speed = vec2(way * (30.0 + 80.0 * chance(id, 10.0)), 0.0);
                p.memory.z = 2.4 + 2.5 * chance(id, 11.0);
            }
        }
        at = next;
    }

    if (kind == MOTE) {
        at = mod(at + vec2(12.0), size + vec2(24.0)) - vec2(12.0);
    }

    // how it looks now
    float own = trait(id, 6.0);
    float left = p.memory.z;
    vec3 tint = theme_water();
    float alpha = 0.9;
    float radius = 1.0;
    float points = 0.0;
    float turn = float(resting);
    vec2 tail = vec2(0.0);
    if (kind == RAIN) {
        tint = mix(theme_rain(), theme_bright(), 0.35 + 0.45 * own);
        radius = 0.8 + 0.7 * own;
        tail = -speed * 0.03;
    } else if (kind == BEAD) {
        tint = mix(theme_water(), theme_bright(), 0.45);
        radius = 1.2 + 1.1 * own;
        alpha = smoothstep(0.0, 0.25, left);
        float moving = length(speed);
        tail = -speed * 0.016 * max(1.0 - 150.0 / max(moving, 1.0), 0.0);
    } else if (kind == ALONG) {
        radius = 1.6 + 0.8 * own;
        tint = mix(theme_water(), theme_pale(), 0.2);
        tail = vec2(-speed.x * 0.07, 0.0);
        alpha = smoothstep(0.0, 0.3, left);
    } else if (kind == DOWN) {
        radius = 1.6 + 0.8 * own;
        tint = mix(theme_water(), theme_pale(), 0.2);
        tail = vec2(0.0, -min(speed.y * 0.08, 22.0));
    } else if (kind == FLAKE || kind == SETTLED) {
        tint = theme_pale();
        if (own > 0.6) {
            points = 6.0;
            radius = 3.2 + 6.0 * (own - 0.6);
        } else {
            radius = 1.3 + 1.7 * own;
        }
        alpha = 0.88 * (kind == SETTLED ? smoothstep(0.0, 1.0, left) : 1.0);
    } else {
        float haze = step(0.3, fog);
        float lasts = 9.0 + 8.0 * trait(id, 3.0);
        float twinkle = 0.65 + 0.35 * sin(time * (0.9 + 1.7 * own) + own * 40.0);
        tint = mix(theme_bright(), theme_pale(), trait(id, 7.0) * 0.7);
        radius = mix(0.9 + 2.1 * own * own, 3.5 + 5.0 * own, haze);
        alpha = mix(0.72, 0.17, haze) * twinkle * smoothstep(0.0, 1.2, left) * smoothstep(0.0, 1.2, lasts - left);
        tail = -speed * 0.035 * max(1.0 - 70.0 / max(length(speed), 1.0), 0.0);
    }
    // what the pointer stirs up lights up for a moment
    tint = mix(tint, theme_pale(), stirred * 0.65);
    alpha = min(alpha * (1.0 + 0.6 * stirred), 1.0);
    radius *= 1.0 + 0.35 * stirred;
    tint = mix(tint, vec3(1.0), strike().x * 0.5);
    if (kind != DOWN && over_a_card(at)) {
        alpha *= 0.34;
    }

    if (kind == FLAKE || kind == SETTLED) {
        // a star turns slowly; a resting one keeps the card in place of the turn
        if (kind == FLAKE) {
            turn = time * (own - 0.8) * 3.0 + own * 6.0;
        } else {
            points = 0.0;
            radius = min(radius, 2.6);
        }
    }

    if (kind == NONE) {
        radius = 0.0;
    }

    p.place = vec4(at, tail);
    p.color = vec4(tint, alpha);
    p.shape = vec4(radius, points, turn, stirred);
    p.memory = vec4(speed, p.memory.z, kind);
    return p;
}

void main() {
    uint index = gl_GlobalInvocationID.x;
    if (index >= uint(population)) {
        return;
    }
    particles[index] = advance(particles[index], float(index));
}
