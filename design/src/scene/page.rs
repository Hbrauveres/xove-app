//! What moves in squares once Xovê is open: the cloth behind Home, and the ring of someone going live. This says what's
//! there now, `page.wgsl` draws it.
use super::card::{Drawing, FORMAT, Part, described, pipeline, program};
use crate::ambilight::Picture;
use slint::{Color, Image, wgpu_30::wgpu};
use std::time::Duration;

/// Everything here is measured as in the drawing of Home, where a piece is this much bigger than its token.
const DRAWN: f32 = 1.2;
const VALUES: usize = 40 + 3 * 4 * STREAMS;
/// The cloth knows of this many streams at most. A room has fewer.
const STREAMS: usize = 8;
/// How long the ring takes on the card, and in the bar.
const ON_CARD: f32 = 1.0;
const IN_BAR: f32 = 1.0;
/// How far it goes in the bar, and its middle there, from the bar's left.
const BAR_REACH: f32 = 230.0;
const BAR_MIDDLE: f32 = 48.0;
/// A square of the cloth, as in `page.wgsl`, and how often it moves on.
const CELL: f32 = 8.0;
const STEP: f32 = 0.03;
/// How far from what's quiet the cloth is whole again.
const FADES: f32 = 52.0;
/// A wave from one page to the next.
const WAVE: f32 = 1.05;
/// One that goes before a stream on its way back to the stage: it's ahead of its squares all the way.
const WAVE_ALONG: f32 = 0.36;
/// How long the cloth takes to make room for a stage, and its light to come on it.
const OPENS: f32 = 0.6;
const LIGHTS: f32 = 0.8;
/// How much of the cloth is behind a person's page.
const BEHIND_A_PERSON: f32 = 0.4;
/// The middle of LIVE on a card, where the ring always begins.
const LIVE: [f32; 2] = [32.0, 19.0];

/// What the window says of its page, in its own pixels.
#[derive(Clone, Default)]
pub struct PageWanted {
    /// Home is what's shown.
    pub home: bool,
    /// It's behind a person's page, and there's less of it.
    pub person: bool,
    /// `App.part`.
    pub part: f32,
    /// Where the live cards are: left, top, right and bottom. None: nobody is live.
    pub quiet: Option<[f32; 4]>,
    /// How far from there the cloth is whole again. 0: the usual.
    pub fades: f32,
    /// Someone goes live, and their room is in its place.
    pub goes: Option<Goes>,
    /// The bar: left, top, width and height, and how round it is.
    pub bar: [f32; 4],
    pub bar_corner: f32,
    /// The column of people, as the bar.
    pub people: [f32; 4],
    /// The streams of a room, where each one is.
    pub streams: Vec<StreamPlace>,
}

#[derive(Clone, Default)]
pub struct StreamPlace {
    /// Which one it is.
    pub id: String,
    /// Left, top, width and height, and how round it is.
    pub place: [f32; 4],
    pub corner: f32,
    /// Its light shines, and where: the same four.
    pub lit: bool,
    pub light: Option<wgpu::Texture>,
    pub light_place: [f32; 4],
}

#[derive(Clone, Default)]
pub struct Goes {
    /// The size of its card, how round it is, and the new picture on it: left, top, width and height. The card has no
    /// size when it isn't there to see.
    pub card: [f32; 2],
    pub corner: f32,
    pub grows: [f32; 4],
    /// How far down the bar the room's red dot is.
    pub dot: f32,
}

/// The page before this one, as it was, where the press was in the window's pixels, and the wave's colours.
pub(super) struct Wave {
    /// Until the graphics card has it.
    pub before: Option<Picture>,
    pub from: [f32; 2],
    pub tones: [Color; 2],
    pub since: f32,
    /// It goes before a stream.
    along: bool,
    /// The bar isn't left out.
    whole: bool,
}

impl Wave {
    pub fn new(before: Picture, from: [f32; 2], tones: [Color; 2], along: bool, whole: bool) -> Self {
        Self {
            before: Some(before),
            from,
            tones,
            since: 0.0,
            along,
            whole,
        }
    }

    fn lasts(&self) -> f32 {
        if self.along { WAVE_ALONG } else { WAVE }
    }

    pub fn is_over(&self) -> bool {
        self.since >= self.lasts()
    }

    /// How much of its way it has gone. A stream's squares go evenly, and so does the one before them.
    fn gone(&self) -> f32 {
        let gone = (self.since / self.lasts()).min(1.0);
        if self.along {
            gone
        } else if gone < 0.5 {
            2.0 * gone * gone
        } else {
            1.0 - 2.0 * (1.0 - gone) * (1.0 - gone)
        }
    }
}

/// The pictures that are new.
#[derive(Default)]
pub struct PageDrawn {
    pub cloth: Option<Image>,
    pub on_card: Option<Image>,
    pub in_bar: Option<Image>,
    /// The ring has begun: what it's over can be shown.
    pub begun: bool,
    pub wave: Option<Image>,
    /// The last wave has ended.
    pub waved: bool,
}

/// Where it all is now.
#[derive(Default)]
pub(super) struct Page {
    time: f32,
    came: f32,
    /// How much of it is held back: a person's page is in front.
    held: f32,
    calm: f32,
    quiet: Option<[f32; 4]>,
    fades: f32,
    since: Option<f32>,
    /// The streams there are, and those that the cloth is still closing over.
    streams: Vec<Stream>,
}

struct Stream {
    at: StreamPlace,
    /// How much of the cloth has made room for it, and how much of its light is there.
    open: f32,
    lit: f32,
}

impl Page {
    /// Home isn't there any more: next time its cloth comes again.
    pub fn leave(&mut self) {
        *self = Self {
            since: self.since,
            ..Self::default()
        };
    }

    /// Moves it all on. Whether a ring is on its way.
    pub fn advance(&mut self, wanted: &PageWanted, by: Duration, still: bool) -> bool {
        let by = by.as_secs_f32();
        let nearer = |a_second: f32| if still { 1.0 } else { 1.0 - (-by * a_second).exp() };
        if wanted.home {
            if !still {
                self.time += by;
            }
            self.came = if still {
                1.0
            } else {
                (self.came + by * 5.0).min(1.0)
            };
        } else {
            self.came = 0.0;
        }
        let held = f32::from(u8::from(wanted.person));
        // What has just come is as it stays.
        self.held += (held - self.held) * if self.came < 0.5 { 1.0 } else { nearer(6.3) };
        self.calm += (f32::from(u8::from(wanted.quiet.is_some())) - self.calm) * nearer(3.7);
        if let Some(to) = wanted.quiet {
            let last = self.quiet.filter(|_| self.calm > 0.01);
            let from = last.unwrap_or(to);
            let along = nearer(6.3);
            let fades = if last.is_some() { self.fades } else { wanted.fades };
            self.fades = fades + (wanted.fades - fades) * along;
            self.quiet = Some(std::array::from_fn(|side| {
                from[side] + (to[side] - from[side]) * along
            }));
        }
        // A page that has just come has its place already.
        let first = still || self.came < 0.5;
        self.follow(&wanted.streams, by, first);
        self.since = match (&wanted.goes, self.since) {
            (None, _) => None,
            (Some(_), None) => Some(0.0),
            (Some(_), Some(since)) => Some(since + by),
        };
        self.since.is_some()
    }

    /// Never under the usual, also on its way back to it: the cloth would go with it.
    fn fades(&self, part: f32) -> f32 {
        (self.fades * DRAWN / part).max(FADES)
    }

    /// The cloth is still coming, or making room for the cards: that isn't left half way.
    pub fn settles(&self, wanted: &PageWanted) -> bool {
        let calm = f32::from(u8::from(wanted.quiet.is_some()));
        let still_goes = |stream: &Stream| {
            let one = wanted.streams.iter().find(|one| one.id == stream.at.id);
            let to = |on: bool| f32::from(u8::from(on));
            stream.open != to(one.is_some()) || stream.lit != to(one.is_some_and(|one| one.lit))
        };
        wanted.home
            && (self.came < 1.0
                || (self.held - f32::from(u8::from(wanted.person))).abs() > 0.01
                || (self.calm - calm).abs() > 0.01
                || self.streams.iter().any(still_goes))
    }

    /// Behind a wave Home is whole from the start.
    pub fn is_whole(&mut self) {
        self.came = 1.0;
    }
}

impl Page {
    /// Each goes on from where it was. One that takes the place of another has its room already.
    fn follow(&mut self, wanted: &[StreamPlace], by: f32, at_once: bool) {
        let wanted = &wanted[..wanted.len().min(STREAMS)];
        let is_wanted = |id: &str| wanted.iter().any(|one| one.id == id);
        for one in wanted {
            let same = self.streams.iter().position(|had| had.at.id == one.id);
            let there = |had: &Stream| {
                let near = |(a, b): (&f32, &f32)| (a - b).abs() < 1.0;
                !is_wanted(&had.at.id) && had.at.place.iter().zip(&one.place).all(near)
            };
            match same.or_else(|| self.streams.iter().position(there)) {
                Some(at) => {
                    let had = &mut self.streams[at].at;
                    // What it's lit by stays while it goes out.
                    let last = had.light.take();
                    *had = one.clone();
                    had.light = had.light.take().or(last);
                }
                None => self.streams.push(Stream {
                    at: one.clone(),
                    open: 0.0,
                    lit: 0.0,
                }),
            }
        }
        for stream in &mut self.streams {
            let there = is_wanted(&stream.at.id);
            let toward = |from: f32, on: bool, takes: f32| {
                let to = f32::from(u8::from(on));
                if at_once {
                    to
                } else {
                    from + (to - from).clamp(-by / takes, by / takes)
                }
            };
            stream.open = toward(stream.open, there, OPENS);
            stream.lit = toward(stream.lit, there && stream.at.lit, LIGHTS);
        }
        self.streams
            .retain(|stream| is_wanted(&stream.at.id) || stream.open > 0.0 || stream.lit > 0.0);
        // The ones that go are the last to have a place.
        self.streams.sort_by_key(|stream| !is_wanted(&stream.at.id));
    }
}

/// How the cloth was when it was last drawn.
struct Folded {
    size: [u32; 2],
    scale: f32,
    time: f32,
    /// How much of it has come, how calm it is, and how far it's open and lit for each stream.
    parts: Vec<f32>,
    /// Places on the page.
    page: Vec<f32>,
}

impl Folded {
    /// It can be seen that it isn't as it was. The window can be drawn many times for each step of the cloth.
    fn differs(&self, last: &Self) -> bool {
        let far = |one: &[f32], other: &[f32], most: f32| {
            one.len() != other.len() || one.iter().zip(other).any(|(a, b)| (a - b).abs() > most)
        };
        self.size != last.size
            || self.scale != last.scale
            || (self.time - last.time).abs() >= STEP
            || far(&self.parts, &last.parts, 0.002)
            || far(&self.page, &last.page, 0.2)
    }
}

/// The graphics card's side of it.
pub(super) struct PageCard {
    device: wgpu::Device,
    queue: wgpu::Queue,
    folds: (Part, wgpu::Buffer, Drawing),
    cloth: (wgpu::RenderPipeline, wgpu::Buffer, Drawing),
    /// What the cloth reads, with whose light, and how it was when it was last drawn.
    folded: Option<(Part, Vec<Option<wgpu::Texture>>, Folded)>,
    mixed: wgpu::Sampler,
    /// For a room without light.
    unlit: wgpu::TextureView,
    on_card: (Part, wgpu::Buffer, Drawing),
    in_bar: (Part, wgpu::Buffer, Drawing),
    wave: (wgpu::RenderPipeline, wgpu::Buffer, Drawing),
    /// What the wave reads, while there's one.
    waves: Option<Part>,
}

impl PageCard {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let shader = device.create_shader_module(program(include_str!("page.wgsl")));
        let made = |paint| {
            let pipeline = pipeline(device, &shader, "all", paint, wgpu::BlendState::REPLACE);
            let values = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(paint),
                size: (VALUES * 4) as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            (pipeline, values, Drawing::new(wgpu::Color::TRANSPARENT))
        };
        let part = |paint| {
            let (pipeline, values, drawing) = made(paint);
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: values.as_entire_binding(),
                }],
            });
            (Part { pipeline, group }, values, drawing)
        };
        Self {
            device: device.clone(),
            queue: queue.clone(),
            folds: part("paint_folds"),
            cloth: made("paint_cloth"),
            folded: None,
            mixed: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            unlit: device
                .create_texture(&described([1, 1], FORMAT, wgpu::TextureUsages::TEXTURE_BINDING))
                .create_view(&wgpu::TextureViewDescriptor::default()),
            on_card: part("paint_ring"),
            in_bar: part("paint_ring"),
            wave: made("paint_wave"),
            waves: None,
        }
    }

    /// Xovê closed its page: what a wave had isn't kept for whoever comes next.
    pub fn forget(&mut self) {
        self.waves = None;
        self.wave.2 = Drawing::new(wgpu::Color::TRANSPARENT);
    }

    /// Draws what's there now, in a window of this size, with `scale` of the screen's points to each of its pixels.
    pub fn draw(
        &mut self,
        size: [u32; 2],
        scale: f32,
        wanted: &PageWanted,
        page: &Page,
        wave: Option<&mut Wave>,
    ) -> PageDrawn {
        let mut new = PageDrawn::default();
        let mut orders = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        // The window's pixels in the drawing's.
        let drawn = |along: f32| along * DRAWN / wanted.part;
        let sides = |[left, top, wide, tall]: [f32; 4]| [left, top, left + wide, top + tall].map(drawn);
        let of_each = |what: &dyn Fn(&Stream) -> [f32; 4]| -> [[f32; 4]; STREAMS] {
            std::array::from_fn(|at| page.streams.get(at).map_or([0.0; 4], what))
        };
        let first = Values {
            scale: scale * wanted.part / DRAWN,
            time: page.time,
            quiet: page.quiet.unwrap_or_default().map(drawn),
            calm: page.calm,
            came: page.came * (1.0 - page.held * (1.0 - BEHIND_A_PERSON)),
            fades: page.fades(wanted.part),
            // The cloth begins under the title bar, and so does the bar.
            bar: sides(wanted.bar),
            corner: drawn(wanted.bar_corner),
            people: sides(wanted.people),
            many: page.streams.len().min(STREAMS) as f32,
            side: cloth_side(scale),
            streams: of_each(&|stream| sides(stream.at.place)),
            lights: of_each(&|stream| stream.at.light_place.map(drawn)),
            ways: of_each(&|stream| [drawn(stream.at.corner), stream.open, stream.lit, 0.0]),
            ..Values::default()
        };
        let on = |orders: &mut wgpu::CommandEncoder,
                  (part, buffer, drawing): &mut (Part, wgpu::Buffer, Drawing),
                  size: [u32; 2],
                  values: Values| {
            let values = Values {
                size: size.map(|side| side as f32),
                ..values
            };
            self.queue.write_buffer(buffer, 0, &values.bytes());
            drawing.draw(&self.device, orders, size, &[(part, 1)])
        };
        let folded = Folded {
            size,
            scale: first.scale,
            time: page.time,
            parts: [page.came, page.calm, page.held]
                .into_iter()
                .chain(page.streams.iter().flat_map(|stream| [stream.open, stream.lit]))
                .collect(),
            page: [first.quiet, first.people]
                .into_iter()
                .chain(first.streams)
                .flatten()
                .chain([first.bar[1], first.fades])
                .collect(),
        };
        let last = self.folded.as_ref().map(|(_, _, last)| last);
        if wanted.home && last.is_none_or(|last| folded.differs(last)) {
            let cells = size.map(|along| (along as f32 / first.side).ceil() as u32);
            let is_new = on(&mut orders, &mut self.folds, cells, first).is_some();
            let (pipeline, buffer, drawing) = &mut self.cloth;
            let of = |at: usize| page.streams.get(at).and_then(|stream| stream.at.light.clone());
            let lights: Vec<_> = (0..STREAMS).map(of).collect();
            let same = |(_, its, _): &(_, Vec<_>, _)| !is_new && *its == lights;
            let part = match self.folded.take().filter(same) {
                Some((part, ..)) => Some(part),
                None => self.folds.2.view().map(|folds| Part {
                    group: {
                        let lit = |light: &Option<wgpu::Texture>| {
                            let light = light.as_ref();
                            light.map_or_else(
                                || self.unlit.clone(),
                                |one| one.create_view(&Default::default()),
                            )
                        };
                        let lit: Vec<_> = lights.iter().map(lit).collect();
                        let mut more = vec![(2, wgpu::BindingResource::Sampler(&self.mixed))];
                        more.extend((3..).zip(lit.iter().map(wgpu::BindingResource::TextureView)));
                        group_with(&self.device, pipeline, buffer, &folds, &more)
                    },
                    pipeline: pipeline.clone(),
                }),
            };
            if let Some(part) = part {
                let values = Values {
                    size: size.map(|side| side as f32),
                    ..first
                };
                self.queue.write_buffer(buffer, 0, &values.bytes());
                new.cloth = drawing.draw(&self.device, &mut orders, size, &[(&part, 1)]);
                self.folded = Some((part, lights, folded));
            }
        }
        if let (Some(goes), Some(since)) = (&wanted.goes, page.since) {
            let points = |sides: [f32; 2]| sides.map(|side| (side * scale).round() as u32);
            new.begun = true;
            if goes.card[0] > 0.0 {
                let [wide, tall] = goes.card.map(drawn);
                let values = Values {
                    lasts: ON_CARD,
                    since,
                    middle: LIVE,
                    reach: (wide - LIVE[0]).max(LIVE[0]).hypot((tall - LIVE[1]).max(LIVE[1])),
                    cell: 8.0,
                    grows: goes.grows.map(drawn),
                    corner: drawn(goes.corner),
                    ..first
                };
                new.on_card = on(&mut orders, &mut self.on_card, points(goes.card), values);
            }
            let [_, _, bar @ ..] = wanted.bar;
            let values = Values {
                lasts: IN_BAR,
                since,
                middle: [BAR_MIDDLE, drawn(goes.dot)],
                reach: BAR_REACH,
                cell: 5.0,
                corner: drawn(wanted.bar_corner),
                ..first
            };
            new.in_bar = on(&mut orders, &mut self.in_bar, points(bar), values);
        }
        if let Some(wave) = wave {
            let (pipeline, buffer, drawing) = &mut self.wave;
            if let Some(before) = wave.before.take() {
                // Another picture, even of the same size: what's shown now is the page as it was, and only a new one takes
                // its place.
                *drawing = Drawing::new(wgpu::Color::TRANSPARENT);
                self.waves = Some(Part {
                    group: group_of(&self.device, &self.queue, pipeline, buffer, &before),
                    pipeline: pipeline.clone(),
                });
            }
            if let Some(part) = &self.waves {
                // Out of the window, a bar with no size leaves out nothing. Its top is still where the title bar ends.
                let [left, top, wide, tall] = match wanted.bar {
                    [_, top, ..] if wave.whole => [-100.0, top, 0.0, 0.0],
                    bar => bar,
                };
                let tone = |of: Color| {
                    let [r, g, b] = [of.red(), of.green(), of.blue()].map(|part| f32::from(part) / 255.0);
                    [r, g, b, 1.0]
                };
                let values = Values {
                    size: size.map(|side| side as f32),
                    lasts: 1.0,
                    since: wave.gone(),
                    middle: wave.from.map(drawn),
                    cell: 10.0,
                    corner: if wave.whole { 0.0 } else { drawn(wanted.bar_corner) },
                    bar: [left, top, left + wide, top + tall].map(drawn),
                    tones: wave.tones.map(tone),
                    ..first
                };
                self.queue.write_buffer(buffer, 0, &values.bytes());
                new.wave = drawing.draw(&self.device, &mut orders, size, &[(part, 1)]);
            }
        } else if self.waves.take().is_some() {
            // It's as big as the window: it isn't kept for the next time.
            self.wave.2 = Drawing::new(wgpu::Color::TRANSPARENT);
        }
        self.queue.submit([orders.finish()]);
        new
    }
}

/// It goes with the screen and never with the window: while one is resized all of the squares would jump to another size.
fn cloth_side(scale: f32) -> f32 {
    (CELL * scale).round().max(2.0)
}

/// What the wave reads: its values, and the page before this one.
fn group_of(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pipeline: &wgpu::RenderPipeline,
    values: &wgpu::Buffer,
    before: &Picture,
) -> wgpu::BindGroup {
    let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
    let texture = device.create_texture(&described([before.width(), before.height()], FORMAT, usage));
    queue.write_texture(
        texture.as_image_copy(),
        before.as_bytes(),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(before.width() * 4),
            rows_per_image: None,
        },
        texture.size(),
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    group_with(device, pipeline, values, &view, &[])
}

fn group_with(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    values: &wgpu::Buffer,
    read: &wgpu::TextureView,
    more: &[(u32, wgpu::BindingResource<'_>)],
) -> wgpu::BindGroup {
    let mut entries = vec![
        wgpu::BindGroupEntry {
            binding: 0,
            resource: values.as_entire_binding(),
        },
        wgpu::BindGroupEntry {
            binding: 1,
            resource: wgpu::BindingResource::TextureView(read),
        },
    ];
    entries.extend(more.iter().map(|(binding, resource)| wgpu::BindGroupEntry {
        binding: *binding,
        resource: resource.clone(),
    }));
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    })
}

/// `Page` in `page.wgsl`.
#[derive(Clone, Copy, Default)]
struct Values {
    size: [f32; 2],
    scale: f32,
    time: f32,
    quiet: [f32; 4],
    calm: f32,
    came: f32,
    lasts: f32,
    since: f32,
    middle: [f32; 2],
    reach: f32,
    cell: f32,
    grows: [f32; 4],
    corner: f32,
    fades: f32,
    bar: [f32; 4],
    tones: [[f32; 4]; 2],
    many: f32,
    /// A square of the cloth, in the screen's points.
    side: f32,
    people: [f32; 4],
    streams: [[f32; 4]; STREAMS],
    lights: [[f32; 4]; STREAMS],
    ways: [[f32; 4]; STREAMS],
}

impl Values {
    fn bytes(self) -> Vec<u8> {
        self.all().iter().flat_map(|value| value.to_le_bytes()).collect()
    }

    fn all(self) -> [f32; VALUES] {
        let mut all = [0.0; VALUES];
        let parts: [&[f32]; 9] = [
            &self.size,
            &[self.scale, self.time],
            &self.quiet,
            &[self.calm, self.came, self.lasts, self.since],
            &self.middle,
            &[self.reach, self.cell],
            &self.grows,
            // The bar after it starts on a whole four.
            &[self.corner, self.fades, self.many, self.side],
            &self.bar,
        ];
        let first = parts.concat();
        all[..first.len()].copy_from_slice(&first);
        let rest: [&[f32]; 5] = [
            self.tones.as_flattened(),
            &self.people,
            self.streams.as_flattened(),
            self.lights.as_flattened(),
            self.ways.as_flattened(),
        ];
        let rest = rest.concat();
        all[first.len()..first.len() + rest.len()].copy_from_slice(&rest);
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As `EDGE` in the shader.
    const EDGE_TALL: usize = 64;

    #[test]
    fn the_program_is_right() {
        let program = wgpu::naga::front::wgsl::parse_str(
            &[super::super::card::CLOTH, include_str!("page.wgsl")].concat(),
        )
        .unwrap();
        let size = program.global_variables.iter().find_map(|(_, one)| {
            let kind = &program.types[one.ty].inner;
            matches!(kind, wgpu::naga::TypeInner::Struct { .. }).then(|| kind.size(program.to_ctx()))
        });
        assert_eq!(size, Some((VALUES * 4) as u32));
    }

    /// Nothing of the page before is left where the squares of a stream that comes back have been. The numbers are
    /// `paint_wave`'s and `paint_swap`'s.
    #[test]
    fn the_wave_before_a_stream_is_ahead_of_it_until_both_have_been_everywhere() {
        let black = Color::from_rgb_u8(0, 0, 0);
        let mut wave = Wave::new(Picture::new(1, 1), [0.0; 2], [black; 2], true, false);
        // The window, and the stage in it.
        for [wide, tall] in [[1920.0_f32, 1080.0], [1280.0, 720.0], [2560.0, 1360.0]] {
            let stage = [wide * 0.2, tall * 0.09, wide * 0.78, tall * 0.78];
            for [x, y] in [[0.9, 0.86], [0.5, 0.5], [0.1, 0.1], [0.9, 0.1]] {
                let from = [x * wide, y * tall];
                let ends = |[left, top, wide, tall]: [f32; 4]| {
                    [
                        [left, top],
                        [left + wide, top],
                        [left, top + tall],
                        [left + wide, top + tall],
                    ]
                    .map(|[x, y]| (x - from[0]).hypot(y - from[1]))
                    .into_iter()
                    .fold(0.0, f32::max)
                };
                let (all, far) = (ends([0.0, 0.0, wide, tall]), ends(stage));
                for step in 0..=38 {
                    wave.since = step as f32 / 100.0;
                    let front = wave.gone() * (wide.hypot(tall) + 140.0) - 60.0 - 28.0;
                    let reach = (1.08 / (far / stage[2] + 0.03)).min(1.2);
                    let squares = ((wave.since / 0.38 * 1.5 - 0.21) / reach + 0.03) * stage[2];
                    assert!(
                        front >= squares.min(far),
                        "{wide} {from:?} {step}: {front} {squares}"
                    );
                }
                wave.since = WAVE_ALONG - 0.001;
                assert!(wave.gone() * (wide.hypot(tall) + 140.0) - 88.0 >= all.min(wide.hypot(tall)) - 40.0);
            }
        }
        wave.since = WAVE_ALONG;
        assert!(wave.is_over());
    }

    #[test]
    fn the_calm_goes_with_the_cards_and_the_ring_starts_from_nothing() {
        let frame = Duration::from_millis(16);
        let mut page = Page::default();
        let mut wanted = PageWanted {
            home: true,
            quiet: Some([0.0, 0.0, 100.0, 50.0]),
            ..PageWanted::default()
        };
        assert!(!page.advance(&wanted, frame, false));
        assert!(page.calm > 0.0 && page.calm < 0.2, "little by little");
        assert!(page.settles(&wanted));
        assert_eq!(
            page.quiet, wanted.quiet,
            "and the first ones have it where they are"
        );
        for _ in 0..20 {
            page.advance(&wanted, frame, false);
        }
        assert_eq!(page.came, 1.0, "a fifth of a second");
        wanted.quiet = Some([0.0, 0.0, 100.0, 250.0]);
        wanted.goes = Some(Goes::default());
        assert!(page.advance(&wanted, frame, false));
        let bottom = page.quiet.unwrap()[3];
        assert!(bottom > 50.0 && bottom < 100.0, "{bottom}");
        assert_eq!(page.since, Some(0.0));
        page.advance(&wanted, frame, false);
        assert!(page.since > Some(0.0));
        wanted.goes = None;
        page.advance(&wanted, frame, false);
        assert_eq!(page.since, None);
    }

    /// Windows' own drawing, by the processor: every computer has it, and it always draws the same.
    fn by_processor() -> (wgpu::Device, wgpu::Queue) {
        fn now<T>(what: impl Future<Output = T>) -> T {
            let mut what = std::pin::pin!(what);
            let mut all = std::task::Context::from_waker(std::task::Waker::noop());
            loop {
                if let std::task::Poll::Ready(done) = what.as_mut().poll(&mut all) {
                    return done;
                }
                std::thread::yield_now();
            }
        }
        let mut about = wgpu::InstanceDescriptor::new_without_display_handle();
        about.backends = wgpu::Backends::DX12;
        now(async {
            let card = wgpu::Instance::new(about)
                .request_adapter(&wgpu::RequestAdapterOptions {
                    force_fallback_adapter: true,
                    ..Default::default()
                })
                .await
                .unwrap();
            card.request_device(&wgpu::DeviceDescriptor::default())
                .await
                .unwrap()
        })
    }

    /// How much of each row of the window is covered.
    fn rows(device: &wgpu::Device, queue: &wgpu::Queue, from: &wgpu::Texture) -> Vec<f32> {
        let (wide, tall) = (from.width(), from.height());
        let row = (wide * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let to = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * tall),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut orders = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(row),
            rows_per_image: None,
        };
        let buffer = wgpu::TexelCopyBufferInfo { buffer: &to, layout };
        orders.copy_texture_to_buffer(from.as_image_copy(), buffer, from.size());
        queue.submit([orders.finish()]);
        to.slice(..).map_async(wgpu::MapMode::Read, |done| done.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let bytes = to.slice(..).get_mapped_range().unwrap();
        let covered = |line: &[u8]| {
            let all: u32 = line[..wide as usize * 4]
                .iter()
                .skip(3)
                .step_by(4)
                .map(|solid| u32::from(*solid))
                .sum();
            all as f32 / (wide * 255) as f32
        };
        bytes.chunks_exact(row as usize).map(covered).collect()
    }

    #[test]
    fn a_wave_shrinks_to_nothing_under_the_title_bar_and_is_never_cut_there() {
        const TITLE: usize = 36;
        const STEPS: u8 = 120;
        let (device, queue) = by_processor();
        let wanted = PageWanted {
            part: DRAWN,
            bar: [-9.0, TITLE as f32, 1.0, 300.0],
            ..PageWanted::default()
        };
        // One square wide, so a row is a square.
        let size = [10, 360];
        // How much of the first row of squares under the title is covered as it passes, and of the first whole one.
        let passes = |before: Picture| -> Vec<[f32; 2]> {
            let mut card = PageCard::new(&device, &queue);
            let red = Color::from_rgb_u8(255, 0, 0);
            let mut wave = Wave::new(before, [5.0, 350.0], [red; 2], false, false);
            let steps = (0..STEPS).map(|step| {
                wave.since = f32::from(step) * WAVE / f32::from(STEPS);
                card.draw(size, 1.0, &wanted, &Page::default(), Some(&mut wave));
                let rows = rows(&device, &queue, card.wave.2.picture().unwrap());
                assert!(
                    rows[..TITLE].iter().all(|row| *row == 0.0),
                    "the title bar stays clean"
                );
                let square = |from: usize| rows[from..from + 10].iter().sum::<f32>() / 10.0;
                [square(40), square(TITLE + EDGE_TALL)]
            });
            steps.collect()
        };
        // Nothing of the page before: only the wave.
        let most = passes(Picture::new(1, 1))
            .into_iter()
            .reduce(|most, now| [most[0].max(now[0]), most[1].max(now[1])])
            .unwrap();
        assert!(most[0] < 0.02 && most[1] > 0.5, "{most:?}");
        let mut before = Picture::new(size[0], size[1]);
        before
            .make_mut_slice()
            .fill(slint::Rgba8Pixel::new(200, 200, 200, 255));
        let first: Vec<_> = passes(before).into_iter().map(|now| now[0]).collect();
        assert!(
            first[0] > 0.99 && first[STEPS as usize / 3] > 0.99,
            "solid until the wave comes"
        );
        assert!(first.windows(2).all(|two| two[1] <= two[0] + 0.02), "{first:?}");
        let on_its_way = first.iter().filter(|now| (0.1..0.9).contains(*now)).count();
        assert!(on_its_way >= 3, "its squares shrink: {first:?}");
        assert!(*first.last().unwrap() < 0.01);
    }

    #[test]
    fn behind_a_person_theres_less_of_the_cloth() {
        let frame = Duration::from_millis(16);
        let mut page = Page::default();
        let mut wanted = PageWanted {
            home: true,
            person: true,
            ..PageWanted::default()
        };
        page.advance(&wanted, frame, false);
        assert_eq!(page.held, 1.0, "it comes as it stays");
        page.is_whole();
        wanted.person = false;
        page.advance(&wanted, frame, false);
        assert!(page.held > 0.8 && page.held < 1.0, "and goes on little by little");
        assert!(page.settles(&wanted));
    }

    #[test]
    fn the_cloth_never_fades_nearer_than_the_usual() {
        let mut wanted = PageWanted {
            home: true,
            part: DRAWN,
            quiet: Some([0.0; 4]),
            fades: 300.0,
            ..PageWanted::default()
        };
        let mut page = Page::default();
        assert_eq!(page.fades(wanted.part), FADES);
        page.advance(&wanted, Duration::from_millis(16), false);
        assert_eq!(page.fades(wanted.part), 300.0, "the first has its own at once");
        wanted.fades = 0.0;
        for _ in 0..200 {
            page.advance(&wanted, Duration::from_millis(16), false);
            assert!(page.fades(wanted.part) >= FADES);
        }
        assert_eq!(page.fades(wanted.part), FADES);
    }

    #[test]
    fn each_stream_has_its_own_room_in_the_cloth_and_one_can_take_anothers() {
        let one = |id: &str, left: f32| StreamPlace {
            id: id.into(),
            place: [left, 0.0, 100.0, 50.0],
            lit: true,
            ..StreamPlace::default()
        };
        let mut wanted = PageWanted {
            home: true,
            streams: vec![one("a", 0.0)],
            ..PageWanted::default()
        };
        let mut page = Page::default();
        page.advance(&wanted, Duration::from_secs(1), true);
        let parts = |page: &Page| -> Vec<(String, f32)> {
            let one = |stream: &Stream| (stream.at.id.clone(), stream.open);
            page.streams.iter().map(one).collect()
        };
        assert_eq!(parts(&page), [("a".into(), 1.0)], "the first is there at once");
        wanted.streams.push(one("b", 200.0));
        page.advance(&wanted, Duration::from_millis(60), false);
        assert_eq!(page.streams[0].open, 1.0);
        assert!(page.streams[1].open < 0.2 && page.settles(&wanted));
        wanted.streams = vec![one("c", 0.0)];
        page.advance(&wanted, Duration::from_millis(16), false);
        assert_eq!(parts(&page)[0], ("c".into(), 1.0), "in the place of the first");
        page.advance(&wanted, Duration::from_secs(2), false);
        assert_eq!(page.streams.len(), 1);
        assert!(!page.settles(&wanted));
    }

    #[test]
    fn it_stands_still_when_windows_shows_no_animations() {
        let mut page = Page::default();
        let wanted = PageWanted {
            home: true,
            quiet: Some([0.0; 4]),
            ..PageWanted::default()
        };
        page.advance(&wanted, Duration::from_secs(1), true);
        assert_eq!((page.time, page.came, page.calm), (0.0, 1.0, 1.0));
    }
}
