// The cloth behind every screen, for `scene.wgsl` and `page.wgsl`: each is read after this file. It's measured as on a
// screen 1920 wide.

const GROUND = vec3f(11.0, 11.0, 13.0) / 255.0;
// How solid its brightest squares are.
const CLOTH = 0.26;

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
fn cloth(at: vec2f, t: f32) -> f32 {
    let p = at / 300.0;
    let q = p + 0.75 * vec2f(noise(p * 0.8 + vec2f(t * 0.05, 3.0)), noise(p * 0.8 + vec2f(9.0, -t * 0.045)));
    let a = q.x * 1.3 - q.y * 2.7 + 2.6 * noise(q * 0.75 + t * 0.035);
    let fold = smoothstep(0.12, 1.0, 0.5 + 0.5 * sin(a * 1.9));
    return fold * (0.25 + 0.9 * noise(q * 0.9 + vec2f(-t * 0.03, 20.0)));
}

// Its own colour: a grey, a little lighter here and there.
fn cloth_grey(lighter: f32) -> vec3f {
    return mix(vec3f(150.0, 150.0, 160.0), vec3f(205.0, 204.0, 210.0), lighter) / 255.0;
}

fn cloth_grey_at(at: vec2f, t: f32) -> f32 {
    return smoothstep(0.2, 0.8, noise(at / 420.0 + t * 0.02));
}

// None in the title bar, which ends at `title`, and little by little under it.
fn clear_of_title(down: f32, title: f32) -> f32 {
    return smoothstep(title, title + 56.0, down);
}
