// SPDX-License-Identifier: GPL-3.0-or-later
// The glowing edge of the bar's panels and menus, after the one round the weather
// page's boxes: brightest at the two round corners. Under the pointer the whole
// line brightens and a spark runs round it.
//
// values, as src/theme.rs fills them:
//   0: round radius, sharp radius, glow (0 to 1), where the spark is (0 to 1)
//   1: theme accent
//   2: theme bright
// Amane redraws without end for a shader that names its clock, so this one is
// handed the spark's place instead.

void main() {
    vec2 p = uv * size;
    vec2 half_size = size * 0.5;
    vec2 from = p - half_size;
    float radius = min(values[0].x, size.y * 0.5);
    float r = (from.x < 0.0) == (from.y < 0.0) ? radius : values[0].y;
    vec2 q = abs(from) - half_size + vec2(r);
    // negative inside the panel
    float away = length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - r;
    float hover = values[0].z;

    // a low panel keeps its corner light short, so its sides stay apart from it
    float reach = clamp(size.y * 1.4, 30.0, 62.0);
    float first = length(p);
    float last = length(p - size);
    float corner = min(exp(-first / reach) + exp(-last / reach), 1.0);
    float around = atan(from.y / half_size.y, from.x / half_size.x) / 6.28318;
    float spark = pow(max(1.0 - abs(fract(around - values[0].w) - 0.5) * 9.0, 0.0), 2.0) * hover;

    float thick = 1.0 + 0.9 * (1.0 - smoothstep(reach * 0.35, reach * 0.7, min(first, last))) + 0.4 * hover;
    float inside = 1.0 - smoothstep(-0.5, 0.5, away);
    float line = inside * smoothstep(-thick - 0.5, -thick + 0.5, away);
    float glow = inside * exp(away / (2.5 + 3.0 * hover));

    vec3 accent = values[1].rgb;
    vec3 bright = values[2].rgb;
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
