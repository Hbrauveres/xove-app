// Slow lines like a map's, behind a stage where nobody shares: the web app's `StageEmpty`, drawn at the screen's own
// points. Its sides fade.

struct Asked {
    size: vec2f,
    // How many of the screen's points one of the drawing's is, and the time in the drawing's own measure.
    scale: f32,
    time: f32,
};

@group(0) @binding(0) var<uniform> asked: Asked;

@vertex
fn whole(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    return vec4f(corner * 4.0 - 1.0, 0.0, 1.0);
}

fn one_of_eight(at: vec2i) -> u32 {
    var mixed = u32(at.x) * 0x9e3779b1u ^ u32(at.y) * 0x85ebca77u;
    mixed = (mixed ^ (mixed >> 15u)) * 0x2c1b3c6du;
    mixed = (mixed ^ (mixed >> 12u)) * 0x297a2d39u;
    return (mixed ^ (mixed >> 15u)) & 7u;
}

// A slope in one of eight directions at each corner: about -1 to 1.
fn slope(at: vec2i, from_: vec2f) -> f32 {
    let turn = (f32(one_of_eight(at)) + 0.5) * 0.7853981634;
    return dot(vec2f(cos(turn), sin(turn)), from_);
}

fn hills(at: vec2f) -> f32 {
    let corner = floor(at);
    let part = at - corner;
    let way = part * part * part * (part * (part * 6.0 - 15.0) + 10.0);
    let first = vec2i(corner);
    let top = mix(slope(first, part), slope(first + vec2i(1, 0), part - vec2f(1.0, 0.0)), way.x);
    let foot = mix(slope(first + vec2i(0, 1), part - vec2f(0.0, 1.0)), slope(first + vec2i(1, 1), part - vec2f(1.0, 1.0)), way.x);
    return mix(top, foot, way.y) * 1.98;
}

fn height(at: vec2f) -> f32 {
    let time = asked.time;
    return hills(at * 0.0038 + vec2f(time * 0.05, -time * 0.035)) * 0.82
        + hills(at * 0.007 + vec2f(-time * 0.06, time * 0.05)) * 0.18;
}

const LOWEST: f32 = -0.44;
const HIGHEST: f32 = 0.66;
const STEP: f32 = 0.22;

@fragment
fn lines(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let place = at.xy / asked.scale;
    let here = height(place);
    // How much it rises from one point to the next: a line is as thick on a steep side as on a flat one.
    let next = 0.5 / asked.scale;
    let rises = vec2f(height(place + vec2f(next, 0.0)) - here, height(place + vec2f(0.0, next)) - here) * 2.0;
    let level = clamp(round((here - LOWEST) / STEP) * STEP + LOWEST, LOWEST, HIGHEST);
    let away = abs(here - level) / max(length(rises), 0.00001);
    let line = clamp(asked.scale * 0.5 + 0.5 - away, 0.0, 1.0);
    let top = (level - LOWEST) / (HIGHEST - LOWEST);
    let along = at.xy / asked.size;
    let sides = smoothstep(vec2f(0.0), vec2f(0.16, 0.14), along) * smoothstep(vec2f(0.0), vec2f(0.16, 0.14), 1.0 - along);
    // The words in the middle stay clear of them.
    let middle = length((along - 0.5) / vec2f(0.34, 0.32));
    let clear = clamp((middle - 0.4) / 0.6, 0.0, 1.0);
    let strength = line * (0.06 + 0.3 * top * top) * sides.x * sides.y * clear;
    return vec4f(vec3f(1.0), strength);
}
