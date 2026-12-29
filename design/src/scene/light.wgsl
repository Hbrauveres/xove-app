// The light around a video, as `ambilight.rs` makes it for a picture that stands still: the picture's own edges stretched
// outward, blurred, and faded with the distance.

struct About {
    // The picture's points, and the light's that are behind it.
    picture: vec2f,
    inside: vec2f,
    // How many of the light's are around it, and how far of those it reaches.
    around: f32,
    reach: f32,
    // The blur, and how round the picture's corners are.
    spread: f32,
    corner: f32,
    // How many of the light's points there are over the picture before the window's own bar: it's gone by there.
    above: f32,
    spare_1: f32,
    spare_2: f32,
    spare_3: f32,
};

@group(0) @binding(0) var<uniform> about: About;
@group(0) @binding(1) var from_: texture_2d<f32>;
@group(0) @binding(2) var mixed: sampler;

// As in `ambilight.rs`.
const STRIP: f32 = 6.0;
const FALLOFF: f32 = 3.4;
const GRAIN: f32 = 1.6;
const TAPS: i32 = 4;

@vertex
fn whole(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    return vec4f(corner * 4.0 - 1.0, 0.0, 1.0);
}

@fragment
fn edges(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let point = floor(at.xy) - about.around;
    let strip = min(STRIP / about.picture, vec2f(1.0));
    let own = clamp(point, vec2f(0.0), about.inside - 1.0);
    var first = own / about.inside;
    var last = (own + 1.0) / about.inside;
    let before = point < vec2f(0.0);
    let after = point >= about.inside;
    first = select(select(first, 1.0 - strip, after), vec2f(0.0), before);
    last = select(select(last, vec2f(1.0), after), strip, before);
    var sum = vec3f(0.0);
    for (var row = 0; row < TAPS; row++) {
        for (var column = 0; column < TAPS; column++) {
            let along = (vec2f(f32(column), f32(row)) + 0.5) / f32(TAPS);
            sum += textureSampleLevel(from_, mixed, mix(first, last, along), 0.0).rgb;
        }
    }
    return vec4f(sum / f32(TAPS * TAPS), 1.0);
}

fn blurred(at: vec2f, next: vec2i) -> vec3f {
    let most = vec2i(textureDimensions(from_)) - 1;
    let reach = i32(ceil(3.0 * about.spread));
    var sum = vec3f(0.0);
    var weights = 0.0;
    for (var far = -reach; far <= reach; far++) {
        let weight = exp(-f32(far * far) / (2.0 * about.spread * about.spread));
        sum += textureLoad(from_, clamp(vec2i(at) + next * far, vec2i(0), most), 0).rgb * weight;
        weights += weight;
    }
    return sum / weights;
}

@fragment
fn across(@builtin(position) at: vec4f) -> @location(0) vec4f {
    return vec4f(blurred(at.xy, vec2i(1, 0)), 1.0);
}

// The same for each point every time, from 0 to 1.
fn grain(at: vec2u) -> f32 {
    var mixed_ = at.x * 1973u + at.y * 9277u + 118u;
    mixed_ = (mixed_ ^ (mixed_ >> 15u)) * 0x2c1b3c6du;
    mixed_ = (mixed_ ^ (mixed_ >> 12u)) * 0x297a2d39u;
    return f32((mixed_ ^ (mixed_ >> 15u)) & 0xffffu) / 65535.0;
}

@fragment
fn light(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let half = about.inside / 2.0;
    let past = max(abs(at.xy - about.around - half) - half + about.corner, vec2f(0.0));
    let far = max(length(past) - about.corner, 0.0) / about.reach;
    if (far >= 1.0) {
        return vec4f(0.0);
    }
    let fade = exp(-FALLOFF * far) * (1.0 - far * far * far);
    let up = smoothstep(0.35 * about.above, about.above, about.around - at.y);
    let left = clamp(fade * (1.0 - up) + (grain(vec2u(at.xy)) - 0.5) * GRAIN / 255.0, 0.0, 1.0);
    return vec4f(blurred(at.xy, vec2i(0, 1)), left);
}
