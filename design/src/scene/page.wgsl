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
    spare_1: f32,
    spare_2: f32,
    spare_3: f32,
    // The bar, which a wave between two pages leaves alone, as `quiet` is written, and the wave's two colours.
    bar: vec4f,
    one: vec4f,
    other: vec4f,
}

@group(0) @binding(0) var<uniform> page: Page;
@group(0) @binding(1) var before: texture_2d<f32>;

const GROUND = vec3f(11.0, 11.0, 13.0) / 255.0;

@vertex
fn all(@builtin(vertex_index) corner: u32) -> @builtin(position) vec4f {
    let sides = vec2f(f32(corner & 1u), f32(corner >> 1u)) * 2.0 - 1.0;
    return vec4f(sides, 0.0, 1.0);
}

fn number(at: vec2f) -> f32 {
    var p = fract(at * vec2f(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

fn noise(at: vec2f) -> f32 {
    let i = floor(at);
    let part = fract(at);
    let soft = part * part * part * (part * (part * 6.0 - 15.0) + 10.0);
    return mix(
        mix(number(i), number(i + vec2f(1.0, 0.0)), soft.x),
        mix(number(i + vec2f(0.0, 1.0)), number(i + vec2f(1.0, 1.0)), soft.x),
        soft.y,
    );
}

// Folds of light, slowly on their way.
fn cloth(at: vec2f) -> f32 {
    let p = at / 300.0;
    let t = page.time;
    let q = p + 0.75 * vec2f(noise(p * 0.8 + vec2f(t * 0.05, 3.0)), noise(p * 0.8 + vec2f(9.0, -t * 0.045)));
    let a = q.x * 1.3 - q.y * 2.7 + 2.6 * noise(q * 0.75 + t * 0.035);
    let fold = smoothstep(0.12, 1.0, 0.5 + 0.5 * sin(a * 1.9));
    return fold * (0.25 + 0.9 * noise(q * 0.9 + vec2f(-t * 0.03, 20.0)));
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

@fragment
fn paint_cloth(@builtin(position) place: vec4f) -> @location(0) vec4f {
    let side = side_of(8.0);
    let at = (floor(place.xy / side) + 0.5) * side / page.scale;
    let light = cloth(at);
    if light < 0.05 { return vec4f(GROUND, 1.0); }
    let square = covered(place.xy, side, side * 0.5 * (0.14 + 0.66 * sqrt(min(light, 1.0))));
    let top = smoothstep(0.0, 0.25, at.y * page.scale / page.size.y) * 0.55 + 0.45;
    let past = length(max(max(page.quiet.xy - at, at - page.quiet.zw), vec2f(0.0)));
    let calm = mix(1.0, smoothstep(6.0, 52.0, past), page.calm);
    let grey = mix(
        vec3f(150.0, 150.0, 160.0),
        vec3f(205.0, 204.0, 210.0),
        smoothstep(0.2, 0.8, noise(at / 420.0 + page.time * 0.02)),
    ) / 255.0;
    let solid = clamp((0.1 + 0.9 * light) * square * top * calm * page.came * 0.26, 0.0, 1.0);
    return vec4f(mix(GROUND, grey, solid), 1.0);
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

// Going to another page: the one before it is still there, and a wave of squares takes it away from where the press was.
@fragment
fn paint_wave(@builtin(position) place: vec4f) -> @location(0) vec4f {
    let window = page.size / page.scale;
    let point = place.xy / page.scale;
    let half_bar = (page.bar.zw - page.bar.xy) / 2.0;
    let past = abs(point - page.bar.xy - half_bar) - half_bar + page.corner;
    let outside = length(max(past, vec2f(0.0))) + min(max(past.x, past.y), 0.0) - page.corner;
    let seen = clamp(0.5 + outside * page.scale, 0.0, 1.0);
    if seen <= 0.0 { return vec4f(0.0); }

    let side = side_of(page.cell);
    let cell = floor(place.xy / side);
    let along = min(1.0, page.since / page.lasts);
    let eased = select(1.0 - 2.0 * (1.0 - along) * (1.0 - along), 2.0 * along * along, along < 0.5);
    let front = eased * (length(window) + 140.0) - 60.0;
    let far = (distance((cell + 0.5) * side / page.scale, page.middle) - front + (noise(cell * 0.22) - 0.5) * 56.0) / 74.0;
    let light = exp(-far * far);
    var under = vec4f(0.0);
    // Not in the title bar, above the bar on the left: its name is the new one already.
    if far >= 0.0 && point.y >= page.bar.y { under = vec4f(textureLoad(before, vec2i(place.xy), 0).rgb, 1.0); }
    if light < 0.03 { return vec4f(under.rgb, under.a * seen); }
    let tone = mix(page.one.rgb, page.other.rgb, soft(clamp(noise(cell * 0.05) * 2.0 - 0.5, 0.0, 1.0)))
        * (0.62 + 0.3 * noise(cell * 0.3 + vec2f(9.0, 0.0)));
    let square = covered(place.xy, side, side * 0.5 * (0.14 + 0.72 * sqrt(light))) * min(0.85, 0.1 + light);
    let solid = square + under.a * (1.0 - square);
    if solid < 0.002 { return vec4f(0.0); }
    return vec4f((tone * square + under.rgb * under.a * (1.0 - square)) / solid, solid * seen);
}
