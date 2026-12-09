// SPDX-License-Identifier: GPL-3.0-or-later
// Shared by the weather page's Vulkan shaders. Amane puts its inputs in front of
// this: #version 450, size, time and values, with uv and color for the two that
// draw and the particles for the one that moves them.
//
// values, in the order src/weather_app.rs fills them:
//   0: seconds since the page opened, rain, wind (-1 to 1), snow
//   1: daylight, twilight, cloud, fog
//   2: sun or moon x and y (parts of the size), 1 at night, moon cycle
//   3: thunder, number of cards, theme accent red, green
//   4: theme accent blue, theme bright red, green, blue
//   5 to 9: the cards as x, y, width, height
//   10: the lightning, see strike() below
//   11, for the glass only: x is how lit the edges are under the pointer
//   11 and 12, for the particles only: the pointer, see weather_particles.glsl

// the theme's colors; the page's effects are flat shapes in them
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

// rain in the air: the theme's dark blue or red
vec3 theme_rain() {
    return theme_accent();
}

// water on the boxes, a shade lighter so that it shows against them
vec3 theme_water() {
    return mix(theme_accent(), theme_bright(), 0.42);
}

// everything laid down so far, premultiplied
vec4 layers = vec4(0.0);

void lay(vec3 tint, float alpha) {
    float a = clamp(alpha, 0.0, 1.0);
    layers = vec4(tint * a + layers.rgb * (1.0 - a), a + layers.a * (1.0 - a));
}

// what was laid down, as the shader gives it out
vec4 laid() {
    return layers.a > 0.0 ? vec4(layers.rgb / layers.a, layers.a) : vec4(0.0);
}

// how much of a pixel a shape covers, from its signed distance in pixels
float covered(float away) {
    return 1.0 - smoothstep(-0.6, 0.6, away);
}

// the corners of the page's boxes: round at the top left and bottom right, cut
// close at the others, except the temperature box, which is round at all four
const float ROUND = 22.0;
const float SHARP = 4.0;

// the radius of a box's top left corner; a low box has no room for the full one
float round_of(vec4 box) {
    return min(ROUND, box.w * 0.5);
}

// whether this is the temperature box, the first of the cards
bool all_round(vec4 box) {
    return box.x == values[5].x && box.z == values[5].z;
}

// how high a box's top edge is at x, following its corners
float top_edge(vec4 box, float x) {
    bool left = x - box.x < box.z * 0.5;
    float r = left || all_round(box) ? round_of(box) : SHARP;
    float into = clamp(left ? r - (x - box.x) : r - (box.x + box.z - x), 0.0, r);
    return box.y + r - sqrt(r * r - into * into);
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

// The lightning, worked out in src/weather_scene.rs so that the text can flicker
// with it: x is how bright its flash is, y whether the bolt itself shows, z where
// it comes down (part of the width) and w its shape.
vec4 strike() {
    return values[10];
}
