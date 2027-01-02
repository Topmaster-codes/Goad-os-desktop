// The hidden wallpaper and what leads up to it are painted in Lambda Orange's fire and then turned
// to the hue of the theme in use.

// Lambda Orange's accent, d96b27: the colour all the others here are picked against
const PAINTED: vec3f = vec3f(0.851, 0.420, 0.153);

// hue (in turns), saturation and value
fn to_hsv(c: vec3f) -> vec3f {
    let top = max(c.r, max(c.g, c.b));
    let spread = top - min(c.r, min(c.g, c.b));
    var h = 0.0;
    if (spread > 1e-6) {
        if (top == c.r) {
            h = (c.g - c.b) / spread;
        } else if (top == c.g) {
            h = (c.b - c.r) / spread + 2.0;
        } else {
            h = (c.r - c.g) / spread + 4.0;
        }
    }
    return vec3f(fract(h / 6.0), spread / max(top, 1e-6), top);
}

fn from_hsv(c: vec3f) -> vec3f {
    let k = abs(fract(c.x + vec3f(1.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0);
    return c.z * mix(vec3f(1.0), clamp(k - 1.0, vec3f(0.0), vec3f(1.0)), c.y);
}

// the same light and shade, as far round the colour wheel as the theme's accent is from orange;
// under Lambda Orange nothing changes, and a theme fading in carries the scene with it
fn themed(c: vec3f) -> vec3f {
    var hsv = to_hsv(clamp(c, vec3f(0.0), vec3f(1.0)));
    hsv.x = fract(hsv.x + to_hsv(g.accent.rgb).x - to_hsv(PAINTED).x);
    return from_hsv(hsv);
}
