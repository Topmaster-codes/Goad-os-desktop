// SPDX-License-Identifier: GPL-3.0-or-later
// The glowing edge of the bar's panels, buttons and menus, after the one round
// the weather page's boxes: brightest at the lit corners. Under the pointer the
// whole line brightens and a spark runs round it.
//
// values, as src/theme.rs fills them (corners clockwise from the top left):
//   0: their radii
//   1: how much of the corner light each takes
//   2: glow (0 to 1), where the spark is (0 to 1), 1 for a small button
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
    // negative inside the panel
    float away = length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - r;
    float hover = values[2].x;
    float button = values[2].z;

    // a low panel keeps its corner light short, so its sides stay apart from it,
    // and a button shorter still
    float reach = mix(clamp(size.y * 1.4, 30.0, 62.0), size.y * 0.45, button);
    vec4 lights = values[1];
    float corner = 0.0;
    float near = 1000.0;
    vec2 spots[4] = vec2[4](vec2(0.0), vec2(size.x, 0.0), size, vec2(0.0, size.y));
    for (int index = 0; index < 4; index++) {
        float far = length(p - spots[index]);
        corner += lights[index] * exp(-far / reach);
        if (lights[index] > 0.0) {
            near = min(near, far);
        }
    }
    corner = min(corner, 1.0);
    float around = atan(from.y / half_size.y, from.x / half_size.x) / 6.28318;
    float spark = pow(max(1.0 - abs(fract(around - values[2].y) - 0.5) * 9.0, 0.0), 2.0) * hover;

    float swell = 0.9 * (1.0 - smoothstep(reach * 0.35, reach * 0.7, near));
    float thick = 1.0 + mix(swell, swell * 0.5, button) + 0.4 * hover;
    float inside = 1.0 - smoothstep(-0.5, 0.5, away);
    float line = inside * smoothstep(-thick - 0.5, -thick + 0.5, away);
    float glow = inside * exp(away / mix(2.5 + 3.0 * hover, 1.5 + hover, button));

    vec3 accent = values[3].rgb;
    vec3 bright = values[4].rgb;
    vec3 pale = mix(bright, vec3(1.0), 0.68);

    float haze = glow * min(0.04 + 0.26 * corner + 0.3 * hover + 0.4 * spark, 1.0);
    vec3 tint = mix(accent, bright, min(corner + hover, 1.0));
    tint = mix(tint, pale, min(0.45 * hover + spark, 1.0));
    float solid = line * min(0.55 + 0.45 * corner + 0.45 * hover + spark, 1.0);

    // the line over the haze
    float alpha = solid + haze * (1.0 - solid);
    vec3 lit = tint * solid + bright * haze * (1.0 - solid);
    color = alpha > 0.0 ? vec4(lit / alpha, alpha) : vec4(0.0);
}
