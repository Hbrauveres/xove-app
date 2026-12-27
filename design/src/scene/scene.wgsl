// The height lines behind the first screens: a square for each place of a grid, bigger and brighter the nearer it is to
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
    // The waves of the last presses: where, how far they've gone, how high they are.
    presses: array<vec4f, 4>,
}

@group(0) @binding(0) var<uniform> scene: Scene;
@group(0) @binding(1) var numbers: texture_2d<f32>;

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
    let shown = (0.88 * smoothstep(0.75, 1.35, away) + 0.12 * smoothstep(0.55, 1.0, away)) * scene.light;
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
    made.colour = vec4f(mix(GREY, RED, red), light * 0.68);
    made.middle = at * scene.scale;
    made.reach = (0.3 + 0.7 * light) * 9.8 * CELL / 12.0 / 2.0 * scene.scale;
    // A pixel more on each side, for the soft edge.
    let sides = vec2f(f32(corner & 1u), f32(corner >> 1u)) * 2.0 - 1.0;
    let pixel = made.middle + sides * (made.reach + 1.0);
    made.place = vec4f(pixel / scene.size * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
    return made;
}

@fragment
fn paint(square: Square) -> @location(0) vec4f {
    // How much of this pixel the square covers, so it moves by parts of a pixel.
    let covered = clamp(square.reach + 0.5 - abs(square.place.xy - square.middle), vec2f(0.0), vec2f(1.0));
    return vec4f(square.colour.rgb, square.colour.a * covered.x * covered.y);
}
