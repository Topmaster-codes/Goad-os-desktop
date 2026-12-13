// SPDX-License-Identifier: GPL-3.0-or-later
// The border round the bar's panels and menus: a thin accent line, with a fine
// bright bracket and a faint glow at each lit corner. Under the pointer the line
// turns bright and the glow spreads.
//
// values, as src/theme.rs fills them (corners clockwise from the top left):
//   0: their radii
//   1: 1 for each corner that has a bracket, 0 for the others
//   2: glow (0 to 1), how far drawn in (0 to 1)
//   3: theme accent
//   4: theme bright
// Amane redraws without end for a shader that names its clock, so this one must
// not.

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
    // The weather page is full of borders of its own, so round it this one draws
    // in: shorter, finer brackets and less glow.
    float slim = values[2].y;

    // a bracket is 26 pixels each way, less where two would share a side
    vec4 lights = values[1];
    vec2 arm = vec2(26.0);
    if (lights.x * lights.y * lights.z * lights.w > 0.0) {
        arm = min(arm, max(half_size - vec2(4.0), vec2(8.0)));
    }
    arm = min(arm, vec2(mix(26.0, 14.0, slim)));
    float thick = mix(2.0, 1.4, slim);

    vec2 spots[4] = vec2[4](vec2(0.0), vec2(size.x, 0.0), size, vec2(0.0, size.y));
    float inside = 1.0 - smoothstep(-0.5, 0.5, away);
    float bracket = 0.0;
    float haze = 0.0;
    float spread = mix(3.0, 5.0, hover);
    for (int index = 0; index < 4; index++) {
        if (lights[index] <= 0.0) {
            continue;
        }
        // how far in from each of this corner's two sides
        vec2 local = abs(p - spots[index]);
        vec2 past = local - arm;
        bracket = max(bracket, 1.0 - smoothstep(-0.5, 0.5, max(past.x, past.y)));
        // the glow falls off from the leg along either side, or round the bend
        vec2 off = max(local - vec2(thick), vec2(0.0));
        vec2 beyond = max(past, vec2(0.0));
        float far = min(length(vec2(off.y, beyond.x)), length(vec2(off.x, beyond.y)));
        float bend = picked(values[0], spots[index] - half_size);
        if (local.x < bend && local.y < bend) {
            far = max(-away - thick, 0.0);
        }
        haze = max(haze, exp(-far * far / (2.0 * spread * spread)));
    }
    bracket *= inside * smoothstep(-thick - 0.5, -thick + 0.5, away);
    haze *= inside * mix(0.13, 0.24, hover) * (1.0 - 0.7 * slim);
    float line = inside * smoothstep(-1.5, -0.5, away);

    vec3 accent = values[3].rgb;
    vec3 bright = values[4].rgb;

    // premultiplied: the thin line, the glow over it, then the bracket
    vec3 edge = mix(accent, bright, hover);
    float strength = line * mix(mix(0.45, 0.75, hover), 0.3, slim);
    vec4 laid = vec4(edge, 1.0) * strength;
    laid = vec4(bright, 1.0) * haze + laid * (1.0 - haze);
    laid = vec4(bright, 1.0) * bracket + laid * (1.0 - bracket);

    color = laid.a > 0.0 ? vec4(laid.rgb / laid.a, laid.a) : vec4(0.0);
}
