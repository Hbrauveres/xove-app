// What's behind and around the words of the first screens. First the height lines: a square for each place of a grid, bigger and brighter the nearer it is to
// a line. Everything is measured as on a screen 1920 wide, `scale` pixels to each.

struct Scene {
    size: vec2f,
    scale: f32,
    time: f32,
    // Half the quiet area around the words, across and down.
    quiet: vec2f,
    // How many lines there are, and how bright.
    lines: f32,
    light: f32,
    red: f32,
    // The ground under the mouse: less than 0 when it sinks.
    under_mouse: f32,
    mouse: vec2f,
    // How much of the lines' colour is the person's own, from their banner.
    person: f32,
    // The banner: how many of its picture's points one of its own is, how much of it has come, how near the face it gets.
    banner_scale: f32,
    banner_came: f32,
    face: f32,
    // How much of the banner is in squares. The rest is the picture itself.
    squares: f32,
    // How much of a new banner has taken the place of the one before it.
    swapped: f32,
    spare_2: f32,
    spare_3: f32,
    // The waves of the last presses: where, how far they've gone, how high they are.
    presses: array<vec4f, 4>,
}

@group(0) @binding(0) var<uniform> scene: Scene;
@group(0) @binding(1) var numbers: texture_2d<f32>;
@group(0) @binding(2) var tones: texture_2d<f32>;
@group(0) @binding(3) var mixed: sampler;
@group(0) @binding(4) var colours: texture_2d<f32>;

@group(0) @binding(5) var whole_banner: texture_2d<f32>;
// The same of the banner before this one.
@group(0) @binding(6) var tones_before: texture_2d<f32>;
@group(0) @binding(7) var colours_before: texture_2d<f32>;
@group(0) @binding(8) var whole_before: texture_2d<f32>;

const CELL = 8.0;
const GROUND = vec3f(11.0, 11.0, 13.0) / 255.0;
const GREY = vec3f(153.0, 150.0, 161.0) / 255.0;
const RED = vec3f(230.0, 79.0, 79.0) / 255.0;

fn number(at: vec2i) -> f32 {
    return textureLoad(numbers, at & vec2i(255), 0).r;
}

fn noise(at: vec2f) -> f32 {
    let corner = vec2i(floor(at));
    let part = fract(at);
    let soft = part * part * (3.0 - 2.0 * part);
    return mix(
        mix(number(corner), number(corner + vec2i(1, 0)), soft.x),
        mix(number(corner + vec2i(0, 1)), number(corner + vec2i(1, 1)), soft.x),
        soft.y,
    );
}

fn ground(at: vec2f) -> f32 {
    return 0.6 * noise(at) + 0.28 * noise(at * 2.1 + 9.0) + 0.12 * noise(at * 4.2 + 5.0);
}

struct Square {
    @builtin(position) place: vec4f,
    @location(0) @interpolate(flat) middle: vec2f,
    @location(1) @interpolate(flat) reach: f32,
    @location(2) @interpolate(flat) colour: vec4f,
}

// A pixel more on each side, for the soft edge.
fn placed(made: Square, corner: u32, size: vec2f) -> vec4f {
    let sides = vec2f(f32(corner & 1u), f32(corner >> 1u)) * 2.0 - 1.0;
    let pixel = made.middle + sides * (made.reach + 1.0);
    return vec4f(pixel / size * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
}

@vertex
fn square(@builtin(vertex_index) corner: u32, @builtin(instance_index) index: u32) -> Square {
    var made: Square;
    made.place = vec4f(2.0, 2.0, 0.0, 1.0);

    let window = scene.size / scene.scale;
    // The grid is held at the window's middle, so nothing slides while it's resized.
    let half_grid = vec2i(ceil(window / 2.0 / CELL)) + 1;
    let across = u32(half_grid.x * 2);
    let cell = vec2i(vec2u(index % across, index / across)) - half_grid;
    let from_middle = (vec2f(cell) + 0.5) * CELL;
    let at = from_middle + window / 2.0;

    let away = length((from_middle - vec2f(0.0, 18.0)) / scene.quiet);
    // Quiet too under Xovê's name and under the window's buttons.
    let name = smoothstep(0.75, 1.35, length((at - vec2f(100.0, 81.0)) / vec2f(119.0, 81.0)));
    let buttons = smoothstep(0.75, 1.35, length((at - vec2f(window.x - 67.0, 16.0)) / vec2f(96.0, 54.0)));
    let shown = (0.88 * smoothstep(0.75, 1.35, away) + 0.12 * smoothstep(0.55, 1.0, away)) * scene.light * name * buttons;
    if shown < 0.035 { return made; }

    let drawn = from_middle + vec2f(960.0, 540.0);
    let drift = vec2f(0.03, 0.02) / 6.0 * (scene.time - 8.0);
    var height = ground(drawn / vec2f(540.0, 514.0) + 20.0 + drift) * scene.lines;
    let to_mouse = dot(at - scene.mouse, at - scene.mouse);
    let hole = scene.under_mouse * exp(-to_mouse / 62000.0);
    height += 1.35 * hole;
    let deep = 1.0 + 0.5 * hole * exp(-to_mouse / 62000.0);
    for (var one = 0; one < 4; one++) {
        let press = scene.presses[one];
        let far = distance(at, press.xy) - press.z;
        height += press.w * exp(-far * far / 9000.0);
    }

    let line = round(height);
    let near = max(0.0, 1.0 - abs(height - line) * 5.2);
    let light = min(1.0, near * (near * 0.35 + 0.65) * shown * deep);
    if light < 0.035 { return made; }

    // One height in four is red.
    let red = select(0.0, scene.red, (i32(line) + 2) % 4 == 0);
    let own = mix(
        textureSampleLevel(tones_before, mixed, at / window, 0.0).rgb,
        textureSampleLevel(tones, mixed, at / window, 0.0).rgb,
        scene.swapped,
    );
    made.colour = vec4f(mix(mix(GREY, RED, red), own, scene.person), light * 0.68);
    made.middle = at * scene.scale;
    made.reach = (0.3 + 0.7 * light) * 9.8 * CELL / 12.0 / 2.0 * scene.scale;
    made.place = placed(made, corner, scene.size);
    return made;
}

@fragment
fn paint(square: Square) -> @location(0) vec4f {
    // How much of this pixel the square covers, so it moves by parts of a pixel.
    let solid = solid_at(square);
    return vec4f(square.colour.rgb * solid, solid);
}

// The same on a picture that isn't solid. Slint dims its colours by how solid they are, so here they're as they are.
@fragment
fn paint_apart(square: Square) -> @location(0) vec4f {
    let solid = solid_at(square);
    return vec4f(select(vec3f(0.0), square.colour.rgb, solid > 0.0), solid);
}

fn solid_at(square: Square) -> f32 {
    let covered = clamp(square.reach + 0.5 - abs(square.place.xy - square.middle), vec2f(0.0), vec2f(1.0));
    return square.colour.a * covered.x * covered.y;
}

// A person's banner in smaller squares. They shrink and fade at its edges, and twice as fast around the face, which is
// over its lower edge.
const BANNER = vec2f(440.0, 132.0);
const SIDE = 4.0;
const SQUARES = vec2i(109, 33);
const MORE = 3;
// The picture's own room around the banner, on each side.
const ROOM = 14.0;

@vertex
fn banner_square(@builtin(vertex_index) corner: u32, @builtin(instance_index) index: u32) -> Square {
    var made: Square;
    made.place = vec4f(2.0, 2.0, 0.0, 1.0);

    let across = u32(SQUARES.x + 2 * MORE);
    let cell = vec2i(vec2u(index % across, index / across)) - MORE;
    // From the banner's middle.
    let at = (vec2f(cell - SQUARES / 2)) * SIDE;
    let from_face = distance(at, vec2f(0.0, 64.0));
    let past = abs(at) - vec2f(184.0, 30.0);
    let outside = length(max(past, vec2f(0.0))) + min(max(past.x, past.y), 0.0) - 36.0;
    let whole = min(1.0, min((11.0 - outside) / 24.0, (from_face - scene.face + 6.0) / 12.0));
    if whole < 0.04 { return made; }
    let full = whole * (whole * 0.35 + 0.65);
    // It comes from the face outwards.
    var came = smoothstep(0.0, 1.0, scene.banner_came * 2.0 - from_face / 260.0);
    if came < 0.02 { return made; }
    came *= 1.0 - melted(from_face);
    if came < 0.01 { return made; }

    let breath = noise(at / 46.0 + 20.0 + vec2f(0.35, -0.22) * scene.time);
    let place = clamp(cell, vec2i(0), SQUARES - 1);
    let colour = mix(textureLoad(colours_before, place, 0).rgb, textureLoad(colours, place, 0).rgb, scene.swapped);
    made.colour = vec4f(min(colour * 1.12, vec3f(1.0)), came * full);
    made.middle = (at + BANNER / 2.0 + ROOM) * scene.banner_scale;
    made.reach = SIDE * (0.3 + 0.7 * full) * (0.84 + 0.06 * breath) * came / 2.0 * scene.banner_scale;
    made.place = placed(made, corner, (BANNER + 2.0 * ROOM) * scene.banner_scale);
    return made;
}

// How much of the squares has melted into the picture, this far from the face: it starts at the edges.
fn melted(from_face: f32) -> f32 {
    return 1.0 - smoothstep(0.0, 1.0, scene.squares * 1.7 - from_face / 370.0);
}

// The banner as it is, with round corners and the same gap all around the face.
const CORNER = 20.0;

struct Whole {
    @builtin(position) place: vec4f,
    // From the banner's middle.
    @location(0) at: vec2f,
}

@vertex
fn banner_whole(@builtin(vertex_index) corner: u32) -> Whole {
    let sides = vec2f(f32(corner & 1u), f32(corner >> 1u)) * 2.0 - 1.0;
    var made: Whole;
    made.at = sides * (BANNER / 2.0 + 1.0);
    let whole = BANNER + 2.0 * ROOM;
    made.place = vec4f(made.at / whole * vec2f(2.0, -2.0), 0.0, 1.0);
    return made;
}

@fragment
fn paint_whole(whole: Whole) -> @location(0) vec4f {
    let past = abs(whole.at) - (BANNER / 2.0 - CORNER);
    let outside = length(max(past, vec2f(0.0))) + min(max(past.x, past.y), 0.0) - CORNER;
    let from_face = distance(whole.at, vec2f(0.0, 64.0));
    // The gap is 5 around a small face, 64 across, and 8 around a big one.
    let gap = scene.face + 3.0 * clamp((scene.face - 37.0) / 20.0, 0.0, 1.0);
    let inside = clamp(0.5 - outside * scene.banner_scale, 0.0, 1.0)
        * clamp(0.5 + (from_face - gap) * scene.banner_scale, 0.0, 1.0);
    let place = whole.at / BANNER + 0.5;
    let colour = mix(
        textureSampleLevel(whole_before, mixed, place, 0.0).rgb,
        textureSampleLevel(whole_banner, mixed, place, 0.0).rgb,
        scene.swapped,
    );
    let solid = inside * melted(from_face) * smoothstep(0.5, 1.0, scene.banner_came);
    return vec4f(select(vec3f(0.0), colour, solid > 0.0), solid);
}
