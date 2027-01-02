// What moves in squares once Xovê is open: the cloth behind Home, and the ring of someone going live, with the picture
// that grows behind it. Everything is measured as in the drawing of Home, `scale` pixels to each.

struct Page {
    size: vec2f,
    scale: f32,
    time: f32,
    // Where the live cards are, from their left and top to their right and bottom: it's calm around them.
    quiet: vec4f,
    // How calm, and how much of the cloth has come.
    calm: f32,
    came: f32,
    // The ring: how long it takes, how long ago it began, where, how far it goes and how big its squares are.
    lasts: f32,
    since: f32,
    middle: vec2f,
    reach: f32,
    cell: f32,
    // What grows behind it: its left and top, and its size. None when it has no size.
    grows: vec4f,
    // How round the corners of what it's on are.
    corner: f32,
    // How far from what's quiet the cloth is whole again.
    fades: f32,
    // How many streams there are.
    many: f32,
    // A square of the cloth, in whole pixels.
    side: f32,
    // The bar, which a wave between two pages leaves alone, as `quiet` is written, and the wave's two colours.
    bar: vec4f,
    one: vec4f,
    other: vec4f,
    // The people beside the streams, as `quiet` is written.
    people: vec4f,
    // Each stream as `quiet` is written, its light as left, top, width and height, and then how round it is, how much of
    // the cloth has made room for it and how much of its light is there.
    streams: array<vec4f, 8>,
    lights: array<vec4f, 8>,
    ways: array<vec4f, 8>,
}

@group(0) @binding(0) var<uniform> page: Page;
// The page before this one, for a wave. For the cloth, its folds.
@group(0) @binding(1) var before: texture_2d<f32>;
@group(0) @binding(2) var mixed: sampler;
@group(0) @binding(3) var light_0: texture_2d<f32>;
@group(0) @binding(4) var light_1: texture_2d<f32>;
@group(0) @binding(5) var light_2: texture_2d<f32>;
@group(0) @binding(6) var light_3: texture_2d<f32>;
@group(0) @binding(7) var light_4: texture_2d<f32>;
@group(0) @binding(8) var light_5: texture_2d<f32>;
@group(0) @binding(9) var light_6: texture_2d<f32>;
@group(0) @binding(10) var light_7: texture_2d<f32>;

@vertex
fn all(@builtin(vertex_index) corner: u32) -> @builtin(position) vec4f {
    let sides = vec2f(f32(corner & 1u), f32(corner >> 1u)) * 2.0 - 1.0;
    return vec4f(sides, 0.0, 1.0);
}

// A square's side in whole pixels, so they're all the same.
fn side_of(cell: f32) -> f32 {
    return max(2.0, round(cell * page.scale));
}

// How much of this pixel is within `reach` pixels of the middle of its square.
fn covered(pixel: vec2f, side: f32, reach: f32) -> f32 {
    let away = abs(pixel - (floor(pixel / side) + 0.5) * side);
    let part = clamp(reach + 0.5 - away, vec2f(0.0), vec2f(1.0));
    return part.x * part.y;
}

// The cloth's light and its grey, one point for each square: they're the same all over it. The light takes two parts, or
// it would change in steps.
const BRIGHTEST = 1.25;

@fragment
fn paint_folds(@builtin(position) cell: vec4f) -> @location(0) vec4f {
    // The same folds whatever the window's size: a bigger one shows more of them.
    let at = cell.xy * 8.0;
    let light = clamp(cloth(at, page.time) / BRIGHTEST, 0.0, 1.0) * 255.0;
    return vec4f(floor(light) / 255.0, fract(light), cloth_grey_at(at, page.time), 1.0);
}

// How far outside this box a place is. Inside, it's less than nothing.
fn beyond(at: vec2f, sides: vec4f, corner: f32) -> f32 {
    let half_size = (sides.zw - sides.xy) * 0.5;
    let past = abs(at - sides.xy - half_size) - half_size + corner;
    return length(max(past, vec2f(0.0))) + min(max(past.x, past.y), 0.0) - corner;
}

fn light_of(stream: i32, at: vec2f) -> vec3f {
    let there = (at - page.lights[stream].xy) / page.lights[stream].zw;
    switch stream {
        case 0: { return textureSampleLevel(light_0, mixed, there, 0.0).rgb; }
        case 1: { return textureSampleLevel(light_1, mixed, there, 0.0).rgb; }
        case 2: { return textureSampleLevel(light_2, mixed, there, 0.0).rgb; }
        case 3: { return textureSampleLevel(light_3, mixed, there, 0.0).rgb; }
        case 4: { return textureSampleLevel(light_4, mixed, there, 0.0).rgb; }
        case 5: { return textureSampleLevel(light_5, mixed, there, 0.0).rgb; }
        case 6: { return textureSampleLevel(light_6, mixed, there, 0.0).rgb; }
        default: { return textureSampleLevel(light_7, mixed, there, 0.0).rgb; }
    }
}

@fragment
fn paint_cloth(@builtin(position) place: vec4f) -> @location(0) vec4f {
    let side = page.side;
    let cell = floor(place.xy / side);
    let at = (cell + 0.5) * side / page.scale;
    let folds = textureLoad(before, vec2i(cell), 0);
    // Each stream takes the cloth from under it, and those that are near light it together, the nearest the most.
    var under = 0.0;
    var near = 0.0;
    var quiet = 0.0;
    var its = vec3f(0.0);
    var all_of_it = 0.0;
    for (var stream = 0; stream < i32(page.many); stream++) {
        let way = page.ways[stream];
        let from_it = beyond(at, page.streams[stream], way.x);
        if from_it < 0.0 { under = max(under, smoothstep(0.0, 1.0, way.y)); }
        let lit = way.z * exp(-max(from_it, 0.0) / 95.0);
        near = max(near, lit);
        quiet = max(quiet, max(way.z, 0.5 * way.y));
        if lit > 0.002 {
            its += lit * lit * light_of(stream, at);
            all_of_it += lit * lit;
        }
    }
    var bright = max((folds.r * 255.0 + folds.g) / 255.0 * BRIGHTEST, 0.22 * near);
    bright *= 1.0 - under;
    if bright < 0.05 { return vec4f(GROUND, 1.0); }
    let square = covered(place.xy, side, side * 0.5 * (0.14 + 0.66 * sqrt(min(bright, 1.0))));
    let top = smoothstep(0.0, 0.25, at.y * page.scale / page.size.y) * 0.55 + 0.45;
    let below = clear_of_title(at.y, page.bar.y);
    let past = length(max(max(page.quiet.xy - at, at - page.quiet.zw), vec2f(0.0)));
    let calm = mix(1.0, smoothstep(6.0, page.fades, past), page.calm);
    // The streams light the room: the cloth goes quiet, most of all at the foot, and takes a little of their colours.
    let foot = smoothstep(page.size.y / page.scale - 150.0, page.size.y / page.scale - 10.0, at.y);
    let dim = (1.0 - 0.66 * quiet) * (1.0 - 0.5 * quiet * foot);
    var solid = (0.1 + 0.9 * bright) * square * top * below * calm * page.came * (CLOTH * dim + 0.17 * near);
    // Behind the glass of the bar and of the people there's little of it.
    let point = place.xy / page.scale;
    let glass = min(beyond(point, page.bar, page.corner), beyond(point, page.people, page.corner));
    solid = clamp(solid * mix(0.4, 1.0, clamp(glass, 0.0, 1.0)), 0.0, 1.0);
    var colour = cloth_grey(folds.b);
    if all_of_it > 0.0 { colour = mix(colour, its / all_of_it, min(1.0, near * 1.5)); }
    return vec4f(mix(GROUND, colour, solid), 1.0);
}

// As the squares of an LED screen: five reds, and no glow around them.
const REDS = array(
    vec3f(214.0, 59.0, 68.0) / 255.0,
    vec3f(191.0, 42.0, 53.0) / 255.0,
    vec3f(152.0, 30.0, 43.0) / 255.0,
    vec3f(110.0, 22.0, 32.0) / 255.0,
    vec3f(71.0, 13.0, 21.0) / 255.0,
);
const MOST = 0.888;

// When the ring gets this far, as a part of the time it takes.
fn arrives(far: f32) -> f32 {
    return 1.0 - pow(1.0 - min(1.0, far), 1.0 / 1.35);
}

fn ring(pixel: vec2f) -> vec4f {
    let along = page.since / page.lasts;
    if along >= 1.0 { return vec4f(0.0); }
    let side = side_of(page.cell);
    let cell = floor(pixel / side);
    let band = max(16.0, page.reach * 0.075);
    let gone = (1.0 - pow(1.0 - along, 1.35)) * (page.reach + 40.0) - 10.0;
    let far = distance((cell + 0.5) * side / page.scale, page.middle) + (noise(cell * 0.3) - 0.5) * band * 1.1;
    let from_ring = (far - gone) / band;
    let light = exp(-from_ring * from_ring) * min(1.0, along * 8.0) * min(1.0, (1.0 - along) * 3.5);
    if light < 0.04 { return vec4f(0.0); }
    // Each changes a little, nine times a second.
    let own = noise(cell * vec2f(7.3, 5.1) + vec2f(1.0 + floor(page.since * 9.0) * 0.37, 2.0));
    let red = i32(clamp(floor((1.0 - light) * 3.2 + own * 3.4 - 0.7), 0.0, 4.0));
    let square = covered(pixel, side, side * 0.5 * (0.18 + 0.62 * sqrt(light)));
    return vec4f(REDS[red], min(MOST, (0.18 + light * 0.85) * MOST / 0.92) * square);
}

// The dark that's still over a picture: it opens in squares, right behind the ring.
fn dark(pixel: vec2f) -> f32 {
    let at = pixel / page.scale - page.grows.xy;
    if any(at < vec2f(0.0)) || any(at > page.grows.zw) { return 0.0; }
    let side = side_of(10.0);
    let cell = floor(pixel / side);
    let far = distance((cell + 0.5) * side / page.scale, page.middle);
    let behind = page.since - page.lasts * (0.08 + arrives((far + 10.0) / (page.reach + 40.0)));
    let open = smoothstep(0.0, 1.0, behind * 2.6 / page.lasts - noise(cell * 0.16) * 0.4);
    if open < 0.02 { return 1.0; }
    if open > 0.99 { return 0.0; }
    return 1.0 - covered(pixel, side, side * 0.5 * (0.15 + 0.85 * open)) * min(1.0, open * 1.6);
}

@fragment
fn paint_ring(@builtin(position) place: vec4f) -> @location(0) vec4f {
    let half_size = page.size / 2.0;
    let corner = page.corner * page.scale;
    let past = abs(place.xy - half_size) - half_size + corner;
    let inside = clamp(0.5 + corner - length(max(past, vec2f(0.0))), 0.0, 1.0);
    let red = ring(place.xy);
    let under = dark(place.xy);
    let solid = red.a + under * (1.0 - red.a);
    if solid * inside < 0.002 { return vec4f(0.0); }
    // Slint dims the colours by how solid they are, so here they're as they are.
    return vec4f((red.rgb * red.a + GROUND * under * (1.0 - red.a)) / solid, solid * inside);
}

fn soft(at: f32) -> f32 {
    return smoothstep(0.0, 1.0, at);
}

// How far under the title bar both the wave and the page before it have their whole squares.
const EDGE = 64.0;

// Going to another page: the one before it is still there, and a wave of squares takes it away from where the press was.
@fragment
fn paint_wave(@builtin(position) place: vec4f) -> @location(0) vec4f {
    let window = page.size / page.scale;
    let point = place.xy / page.scale;
    // The title bar, above the bar on the left, stays clean, and its name is the new one already.
    if point.y < page.bar.y { return vec4f(0.0); }
    let half_bar = (page.bar.zw - page.bar.xy) / 2.0;
    let past = abs(point - page.bar.xy - half_bar) - half_bar + page.corner;
    let outside = length(max(past, vec2f(0.0))) + min(max(past.x, past.y), 0.0) - page.corner;
    let seen = clamp(0.5 + outside * page.scale, 0.0, 1.0);
    if seen <= 0.0 { return vec4f(0.0); }

    let side = side_of(page.cell);
    let cell = floor(place.xy / side);
    let front = page.since * (length(window) + 140.0) - 60.0;
    let far = (distance((cell + 0.5) * side / page.scale, page.middle) - front + (noise(cell * 0.22) - 0.5) * 56.0) / 74.0;
    let light = exp(-far * far);
    // Towards the title bar its squares shrink to nothing instead of being cut, and so do those of the page before, unless
    // the wave is still far from them.
    let near = smoothstep(page.bar.y, page.bar.y + EDGE, (cell.y + 0.5) * side / page.scale);
    let kept = near + (1.0 - near) * far / 0.9;
    var under = vec4f(0.0);
    // A window that has grown since then has more than that page did.
    let there = vec2u(place.xy) < textureDimensions(before);
    if far >= 0.0 && there.x && there.y { under = vec4f(textureLoad(before, vec2i(place.xy), 0).rgb, 1.0); }
    if kept < 1.0 { under.a *= covered(place.xy, side, side * 0.5 * max(kept, 0.0)) * step(1.0, side * kept); }
    if light < 0.03 { return vec4f(under.rgb, under.a * seen); }
    let tone = mix(page.one.rgb, page.other.rgb, soft(clamp(noise(cell * 0.05) * 2.0 - 0.5, 0.0, 1.0)))
        * (0.62 + 0.3 * noise(cell * 0.3 + vec2f(9.0, 0.0)));
    let reach = side * 0.5 * (0.14 + 0.72 * sqrt(light)) * near;
    let square = covered(place.xy, side, reach) * step(0.5, reach) * min(0.85, 0.1 + light);
    let solid = square + under.a * (1.0 - square);
    if solid < 0.002 { return vec4f(0.0); }
    return vec4f((tone * square + under.rgb * under.a * (1.0 - square)) / solid, solid * seen);
}
