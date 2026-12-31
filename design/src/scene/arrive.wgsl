// A stream in squares: covered, or waiting for its picture, and then becoming it. Everything is in the points of its
// place, which starts `off` points into a square, so its squares are on the same lines as the cloth's.

struct Arrive {
    size: vec2f,
    off: vec2f,
    cell: f32,
    // 1: only the cover's colours, one going softly into the next. 0: the picture's own.
    far: f32,
    // There's no cover: the squares are nearly as dark as the room.
    dark: f32,
    // How much of the picture is there, from 0 to 1.
    live: f32,
    // How much of the cloth has made room for it.
    open: f32,
    // The dark behind the words, and their size.
    hole: f32,
    // How big a waiting square is, of the most it can be.
    waits: f32,
    // From one stream to another.
    swap: f32,
    words: vec2f,
    // Where the ripple starts, as a part of the place.
    from_: vec2f,
    // Where the pictures are in the place: left, top, width and height, as parts of it.
    now_at: vec4f,
    old_at: vec4f,
    corner: f32,
    // How much of it has gone: it ended.
    gone: f32,
    // 1: a swap comes out of nothing. 2: it goes into nothing.
    none: f32,
    // How fast a ripple goes, for it to end at the farthest corner.
    reach: f32,
}

@group(0) @binding(0) var<uniform> about: Arrive;
@group(0) @binding(1) var now: texture_2d<f32>;
@group(0) @binding(2) var cover: texture_2d<f32>;
@group(0) @binding(3) var cells: texture_2d<f32>;
@group(0) @binding(4) var old: texture_2d<f32>;
@group(0) @binding(5) var mixed: sampler;

// What a picture doesn't fill of its place, and a stream nobody has a picture of yet.
const PANEL = vec3f(21.0, 21.0, 24.0) / 255.0;
const DARK = vec3f(0.105, 0.105, 0.115);
// The waves are measured on a place this wide.
const WIDE = 52.0;
const TAPS = 4;

@vertex
fn all(@builtin(vertex_index) corner: u32) -> @builtin(position) vec4f {
    let sides = vec2f(f32(corner & 1u), f32(corner >> 1u)) * 2.0 - 1.0;
    return vec4f(sides, 0.0, 1.0);
}

fn rough(at: vec2f) -> f32 {
    var q = fract(vec3f(at.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn waves(at: vec2f) -> f32 {
    let i = floor(at);
    let part = fract(at);
    let soft = part * part * (3.0 - 2.0 * part);
    return mix(
        mix(rough(i), rough(i + vec2f(1.0, 0.0)), soft.x),
        mix(rough(i + vec2f(0.0, 1.0)), rough(i + vec2f(1.0, 1.0)), soft.x),
        soft.y,
    );
}

// How much of this point is in the place, whose corners are round.
fn within(at: vec2f) -> f32 {
    let past = abs(at - about.size * 0.5) - about.size * 0.5 + about.corner;
    return clamp(about.corner - length(max(past, vec2f(0.0))) - min(max(past.x, past.y), 0.0) + 0.5, 0.0, 1.0);
}

fn middle_of(cell: vec2f) -> vec2f {
    return (cell + 0.5) * about.cell - about.off;
}

fn picture(of_: texture_2d<f32>, where_: vec4f, at: vec2f) -> vec3f {
    let there = (at / about.size - where_.xy) / where_.zw;
    if any(there < vec2f(0.0)) || any(there > vec2f(1.0)) { return PANEL; }
    return textureSampleLevel(of_, mixed, there, 0.0).rgb;
}

// One point for each square: its colour while it waits.
@fragment
fn paint_cells(@builtin(position) place: vec4f) -> @location(0) vec4f {
    let middle = middle_of(floor(place.xy));
    let far = textureSampleLevel(cover, mixed, middle / about.size, 0.0).rgb;
    if about.far >= 1.0 { return vec4f(far, 1.0); }
    var sum = vec3f(0.0);
    for (var row = 0; row < TAPS; row++) {
        for (var column = 0; column < TAPS; column++) {
            let along = (vec2f(f32(column), f32(row)) + 0.5) / f32(TAPS) - 0.5;
            sum += picture(now, about.now_at, clamp(middle + along * about.cell, vec2f(0.0), about.size));
        }
    }
    return vec4f(mix(sum / f32(TAPS * TAPS), far, about.far), 1.0);
}

// The waves are only a map: they say which squares become the picture first, and are never seen themselves.
@fragment
fn paint_squares(@builtin(position) place: vec4f) -> @location(0) vec4f {
    let cell = floor((place.xy + about.off) / about.cell);
    let middle = middle_of(cell);
    let w = middle / about.size.x * WIDE;
    let map = smoothstep(0.12, 0.88, waves(w * 0.11 + vec2f(4.0, 0.0)) * 0.8 + waves(w * 0.27 + vec2f(9.0, 3.0)) * 0.2);
    let along = clamp(about.live * 1.45 - map, 0.0, 0.45) / 0.45;
    let turned = along * along * (3.0 - 2.0 * along);

    // Before joining, the squares get smaller and darker towards the words, in the words' own shape.
    let half_words = about.words * 0.5 / about.size.x;
    let corner = 0.7 * min(half_words.x, half_words.y);
    let past = abs(middle - about.size * 0.5) / about.size.x - half_words + corner;
    let beyond = length(max(past, vec2f(0.0))) + min(max(past.x, past.y), 0.0) - corner;
    let clear = mix(1.0, smoothstep(0.004, 0.122, beyond), about.hole);

    let opened = clamp(about.open * 1.6 - waves(w * 0.09 + vec2f(4.0, 0.0)) * 0.6, 0.0, 1.0);
    let here = opened * opened * (3.0 - 2.0 * opened);
    let left = clamp(about.gone * 1.5 - map * 0.5, 0.0, 1.0);
    let bye = left * left * (3.0 - 2.0 * left);
    let grown = clamp(mix(about.waits, 1.02, turned), 0.0, 1.0) * clear * (0.12 + 0.88 * here) * (1.0 - bye);

    let own = mix(textureLoad(cells, vec2i(cell), 0).rgb, DARK, about.dark * (1.0 - smoothstep(0.0, 0.5, turned)));
    let whole = picture(now, about.now_at, place.xy);
    var colour = mix(own, whole, smoothstep(0.5, 0.62, grown) * step(0.0001, turned));
    colour = mix(colour * 0.94 + 0.035 * (1.0 - about.dark), colour, turned) * mix(0.72, 1.0, turned) * mix(0.3, 1.0, clear);

    let side = about.cell * (0.15 + 0.85 * grown);
    let near = clamp(side * 0.5 - abs(place.xy - middle) + 0.5, vec2f(0.0), vec2f(1.0));
    let square = select(near.x * near.y * min(1.0, grown * 1.6), 1.0, grown >= 1.0);
    return vec4f(colour, square * smoothstep(0.0, 0.35, here) * (1.0 - smoothstep(0.8, 1.0, bye)) * within(place.xy));
}

// From one stream to another, out of nothing or into nothing: one quick ripple from the one that was pressed.
@fragment
fn paint_swap(@builtin(position) place: vec4f) -> @location(0) vec4f {
    let middle = middle_of(floor((place.xy + about.off) / about.cell));
    let far = length((middle - about.from_ * about.size) / about.size.x) + (waves(middle / about.size.x * 14.0) - 0.5) * 0.06;
    let along = clamp((about.swap * 1.5 - far * about.reach) / 0.42, 0.0, 1.0);
    let dip = 1.0 - 0.5 * sin(3.14159 * along);
    var colour = picture(old, about.old_at, place.xy);
    if along > 0.5 { colour = picture(now, about.now_at, place.xy); }
    let near = clamp(about.cell * dip * 0.5 - abs(place.xy - middle) + 0.5, vec2f(0.0), vec2f(1.0));
    let empty = (about.none == 1.0 && along <= 0.5) || (about.none == 2.0 && along > 0.5);
    let square = select(near.x * near.y, 1.0, dip > 0.995);
    return vec4f(colour, select(square, 0.0, empty) * within(place.xy));
}
