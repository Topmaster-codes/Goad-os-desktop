// changed for Goad-OS: draws what a particle shader left in its buffer, see
// particles.rs. positions and sizes are logical pixels inside the rectangle

struct Placement {
    // x, y, width and height of the rectangle before the transform
    rect: vec4<f32>,

    // the transform's two rows: sx, kx, tx and ky, sy, ty
    row_x: vec4<f32>,
    row_y: vec4<f32>,

    // the canvas width and height in real pixels
    canvas: vec4<f32>,
}

struct Particle {
    // where its head is, then the way from there to the end of its tail
    place: vec4<f32>,

    // plain, not premultiplied
    color: vec4<f32>,

    // its radius (0 draws nothing), how many points a star has (0 for a dot or a
    // streak) and how far the star is turned
    shape: vec4<f32>,

    // the particle shader's own
    memory: vec4<f32>,
}

@group(0) @binding(2) var<uniform> placement: Placement;
@group(0) @binding(4) var<storage, read> particles: array<Particle>;

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) from_head: vec2<f32>,
    @location(1) @interpolate(flat) tail: vec2<f32>,
    @location(2) @interpolate(flat) color: vec4<f32>,
    @location(3) @interpolate(flat) shape: vec3<f32>,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32, @builtin(instance_index) which: u32) -> Corner {
    // two triangles that make up the rectangle round one particle
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );

    let particle = particles[which];

    let head = particle.place.xy;
    let tail = particle.place.zw;
    let radius = particle.shape.x;

    let reach = vec2<f32>(radius + 1.0);

    let least = min(vec2<f32>(0.0), tail) - reach;
    let most = max(vec2<f32>(0.0), tail) + reach;

    var from_head = mix(least, most, corners[index]);

    // all six corners in one spot cover no pixels
    if radius <= 0.0 || particle.color.a <= 0.0 {
        from_head = vec2<f32>(0.0);
    }

    let local = placement.rect.xy + head + from_head;

    let x = dot(placement.row_x.xyz, vec3<f32>(local, 1.0));
    let y = dot(placement.row_y.xyz, vec3<f32>(local, 1.0));

    let gpu_x = x / placement.canvas.x * 2.0 - 1.0;
    let gpu_y = 1.0 - y / placement.canvas.y * 2.0;

    return Corner(
        vec4<f32>(gpu_x, gpu_y, 0.0, 1.0),
        from_head,
        tail,
        particle.color,
        particle.shape.xyz,
    );
}

@fragment
fn fragment(corner: Corner) -> @location(0) vec4<f32> {
    let point = corner.from_head;
    let radius = corner.shape.x;
    let spokes = corner.shape.y;

    var along = 0.0;
    let long = dot(corner.tail, corner.tail);

    if long > 0.0001 {
        along = clamp(dot(point, corner.tail) / long, 0.0, 1.0);
    }

    // as wide all the way along: only its color thins out toward the tail
    var away = length(point - corner.tail * along) - radius;

    if spokes > 0.5 {
        let far = length(point);
        let sector = 6.2831853 / spokes;
        let turn = atan2(point.y, point.x) + corner.shape.z;
        let arm = abs(fract(turn / sector) - 0.5) * sector;

        away = min(far - radius * 0.4, max(far * sin(arm) - 0.75, far - radius));
    }

    let covered = 1.0 - smoothstep(-0.6, 0.6, away);
    let faded = 1.0 - 0.8 * along;

    return vec4<f32>(corner.color.rgb, corner.color.a * covered * faded);
}
