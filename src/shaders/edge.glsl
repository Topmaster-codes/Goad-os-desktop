// SPDX-License-Identifier: GPL-3.0-or-later
// The border of the weather page's boxes, as neon() in weather_glass.glsl draws
// it, round the bar's panels and menus: a thin line with a thick bracket
// and a glow at each lit corner. Under the pointer the whole line brightens and a
// spark runs round it.
//
// values, as src/theme.rs fills them (corners clockwise from the top left):
//   0: their radii
//   1: 1 for each corner that has a bracket, 0 for the others
//   2: glow (0 to 1), where the spark is (0 to 1), how far drawn in (0 to 1)
//   3: theme accent
//   4: theme bright
// Amane redraws without end for a shader that names its clock, so this one is
// handed the spark's place instead.

// one of four by corner, for a point measured from the middle
float picked(vec4 corners, vec2 from) {
    if (from.y < 0.0) {
        return from.x < 0.0 ? corners.x : corners.y;
    }
    return from.x < 0.0 ? corners.w : corners.z;
}

void main() {
    vec2 p = uv * size;
    vec2 half_size = size * 0.5;
    vec2 from = p - half_size;
    float r = min(picked(values[0], from), size.y * 0.5);
    vec2 q = abs(from) - half_size + vec2(r);
    // negative inside
    float away = length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - r;
    float hover = values[2].x;

    // the bracket is 34 pixels long on a big box, and shorter on a small one so
    // that it stays at its corner
    float arm = clamp(min(size.x, size.y) * 0.5, 8.0, 34.0);
    // The weather page is full of borders of its own, so round it this one draws
    // in: a finer line, shorter brackets and less glow.
    float slim = values[2].z;
    arm = mix(arm, 14.0, slim);
    float reach = arm * 62.0 / 34.0;
    vec4 lights = values[1];
    vec2 spots[4] = vec2[4](vec2(0.0), vec2(size.x, 0.0), size, vec2(0.0, size.y));
    float corner = 0.0;
    float near = 1000.0;
    for (int index = 0; index < 4; index++) {
        float far = length(p - spots[index]);
        corner += lights[index] * exp(-far / reach);
        if (lights[index] > 0.0) {
            near = min(near, far);
        }
    }
    float around = atan(from.y / half_size.y, from.x / half_size.x) / 6.28318;
    float spark = pow(max(1.0 - abs(fract(around - values[2].y) - 0.5) * 9.0, 0.0), 2.0) * hover;

    // All of it lies inside, so it is as wide as both halves of the weather's
    // line on a big box, and finer on the bar's panels.
    float thick = clamp(size.y * 0.08, 1.8, 4.2);
    float thin = clamp(size.y * 0.04, 1.0, 1.8);
    float wide = mix(near < arm ? thick : thin, near < arm ? 1.5 : 0.8, slim) + 0.3 * hover;
    float inside = 1.0 - smoothstep(-0.5, 0.5, away);
    float line = inside * smoothstep(-wide - 0.5, -wide + 0.5, away);
    float rim = inside * smoothstep(-1.5, -0.5, away);
    float glow = inside * exp(away / (2.5 + 2.0 * hover));

    vec3 accent = values[3].rgb;
    vec3 bright = values[4].rgb;
    vec3 pale = mix(bright, vec3(1.0), 0.68);

    // premultiplied: the box's own thin border, the glow, then the neon line
    vec4 laid = vec4(accent, 1.0) * (rim * mix(0.43, 0.25, slim));
    float haze = glow * min(0.05 + 0.34 * corner + 0.4 * spark + 0.3 * hover, 1.0);
    haze *= 1.0 - 0.7 * slim;
    laid = vec4(bright, 1.0) * haze + laid * (1.0 - haze);
    float solid = line * min(0.2 + 0.9 * corner + spark + 0.6 * hover, 1.0);
    vec3 tint = mix(bright, pale, max(spark, 0.6 * hover));
    laid = vec4(tint, 1.0) * solid + laid * (1.0 - solid);

    color = laid.a > 0.0 ? vec4(laid.rgb / laid.a, laid.a) : vec4(0.0);
}
