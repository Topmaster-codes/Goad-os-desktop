// SPDX-License-Identifier: GPL-3.0-or-later
// Shared by the weather window's two Vulkan shaders. Amane puts its inputs in
// front of this: #version 450, uv, color, size, time and values.
//
// values, in the order src/weather_app.rs fills them:
//   0: seconds since the window opened, rain, wind (-1 to 1), snow
//   1: daylight, twilight, cloud, fog
//   2: sun or moon x and y (parts of the size), 1 at night, moon cycle
//   3: thunder, number of cards, theme accent red, green
//   4: theme accent blue, theme bright red, green, blue
//   5 and on: the cards as x, y, width, height

// the theme's colors, from its darkest to a near white
vec3 theme_accent() {
    return vec3(values[3].z, values[3].w, values[4].x);
}

vec3 theme_bright() {
    return values[4].yzw;
}

vec3 theme_deep() {
    return theme_accent() * 0.2;
}

vec3 theme_pale() {
    return mix(theme_bright(), vec3(1.0), 0.68);
}

// what rain and standing water are colored
vec3 theme_water() {
    return mix(theme_bright(), vec3(1.0), 0.08);
}

float hash11(float n) {
    n = fract(n * 0.1031);
    n *= n + 33.33;
    n *= n + n;
    return fract(n);
}

float hash21(vec2 p) {
    vec3 q = fract(vec3(p.x, p.y, p.x) * 0.1031);
    q += dot(q, vec3(q.y, q.z, q.x) + 33.33);
    return fract((q.x + q.y) * q.z);
}

vec2 hash22(vec2 p) {
    return vec2(hash21(p), hash21(p + vec2(41.7, 289.3)));
}

float noise(vec2 p) {
    vec2 cell = floor(p);
    vec2 part = fract(p);
    vec2 ease = part * part * (vec2(3.0) - 2.0 * part);
    float top = mix(hash21(cell), hash21(cell + vec2(1.0, 0.0)), ease.x);
    float bottom = mix(hash21(cell + vec2(0.0, 1.0)), hash21(cell + vec2(1.0, 1.0)), ease.x);
    return mix(top, bottom, ease.y);
}

float fbm(vec2 p) {
    float total = 0.0;
    float weight = 0.5;
    for (int octave = 0; octave < 5; octave++) {
        total += weight * noise(p);
        p = p * 2.03 + vec2(17.1, 9.2);
        weight *= 0.5;
    }
    return total / 0.96875;
}

// A lightning strike now and then: x is how bright its flash is, y whether the
// bolt itself shows, z where it comes down (part of the width), w its shape.
vec4 strike() {
    float thunder = values[3].x;
    if (thunder <= 0.0) {
        return vec4(0.0);
    }
    float period = 4.6;
    float clock = values[0].x;
    float turn = floor(clock / period);
    float seed = turn + 11.0;
    // the first one comes soon after the window opens
    bool first = turn < 0.5;
    if (!first && hash11(seed * 17.31) > 0.3 + 0.45 * thunder) {
        return vec4(0.0);
    }
    float start = first ? 0.8 : 0.3 + hash11(seed * 3.17) * (period - 1.5);
    float age = clock - turn * period - start;
    if (age < 0.0 || age > 1.0) {
        return vec4(0.0);
    }
    // two flickers, the second a little weaker, then it dies away
    float flash = exp(-age * 12.0);
    if (age > 0.19) {
        flash += 0.7 * exp(-(age - 0.19) * 8.0);
    }
    float bolt = (age < 0.11 || (age > 0.19 && age < 0.36)) ? 1.0 : 0.0;
    return vec4(min(flash, 1.0), bolt, 0.5 + 0.44 * hash11(seed * 7.77), seed);
}
