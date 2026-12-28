//! What moves in squares once Xovê is open: the cloth behind Home, and the ring of someone going live. This says what's
//! there now, `page.wgsl` draws it.
use super::card::{Drawing, Part, pipeline};
use slint::{Image, wgpu_30::wgpu};
use std::time::Duration;

/// Everything here is measured as in the drawing of Home, where a piece is this much bigger than its token.
const DRAWN: f32 = 1.2;
const VALUES: usize = 24;
/// How long the ring takes on the card, and in the bar.
const ON_CARD: f32 = 1.4;
const IN_BAR: f32 = 1.6;
/// How far it goes in the bar, and its middle there, from the bar's left.
const BAR_REACH: f32 = 230.0;
const BAR_MIDDLE: f32 = 48.0;
/// The middle of LIVE on a card, where the ring always begins.
const LIVE: [f32; 2] = [32.0, 19.0];

/// What the window says of its page, in its own pixels.
#[derive(Clone, Default)]
pub struct PageWanted {
    /// Home is what's shown.
    pub home: bool,
    /// `App.part`.
    pub part: f32,
    /// Where the live cards are: left, top, right and bottom. None: nobody is live.
    pub quiet: Option<[f32; 4]>,
    /// Someone goes live, and their room is in its place.
    pub goes: Option<Goes>,
}

#[derive(Clone, Default)]
pub struct Goes {
    /// The size of its card, how round it is, and the new picture on it: left, top, width and height. The card has no
    /// size when it isn't there to see.
    pub card: [f32; 2],
    pub corner: f32,
    pub grows: [f32; 4],
    /// The size of the bar, how round it is, and how far down the room's red dot is.
    pub bar: [f32; 2],
    pub bar_corner: f32,
    pub dot: f32,
}

/// The pictures that are new.
#[derive(Default)]
pub struct PageDrawn {
    pub cloth: Option<Image>,
    pub on_card: Option<Image>,
    pub in_bar: Option<Image>,
    /// The ring has begun: what it's over can be shown.
    pub begun: bool,
}

/// Where it all is now.
#[derive(Default)]
pub(super) struct Page {
    time: f32,
    came: f32,
    calm: f32,
    quiet: Option<[f32; 4]>,
    since: Option<f32>,
}

impl Page {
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
                (self.came + by * 1.8).min(1.0)
            };
        } else {
            self.came = 0.0;
        }
        self.calm += (f32::from(u8::from(wanted.quiet.is_some())) - self.calm) * nearer(3.7);
        if let Some(to) = wanted.quiet {
            let from = self.quiet.filter(|_| self.calm > 0.01).unwrap_or(to);
            let along = nearer(6.3);
            self.quiet = Some(std::array::from_fn(|side| {
                from[side] + (to[side] - from[side]) * along
            }));
        }
        self.since = match (&wanted.goes, self.since) {
            (None, _) => None,
            (Some(_), None) => Some(0.0),
            (Some(_), Some(since)) => Some(since + by),
        };
        self.since.is_some()
    }
}

/// The graphics card's side of it.
pub(super) struct PageCard {
    device: wgpu::Device,
    queue: wgpu::Queue,
    cloth: (Part, wgpu::Buffer, Drawing),
    on_card: (Part, wgpu::Buffer, Drawing),
    in_bar: (Part, wgpu::Buffer, Drawing),
}

impl PageCard {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("page.wgsl"));
        let part = |paint| {
            let pipeline = pipeline(device, &shader, "all", paint, wgpu::BlendState::REPLACE);
            let values = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(paint),
                size: (VALUES * 4) as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: values.as_entire_binding(),
                }],
            });
            let drawing = Drawing::new(wgpu::Color::TRANSPARENT);
            (Part { pipeline, group }, values, drawing)
        };
        Self {
            device: device.clone(),
            queue: queue.clone(),
            cloth: part("paint_cloth"),
            on_card: part("paint_ring"),
            in_bar: part("paint_ring"),
        }
    }

    /// Draws what's there now, in a window of this size, with `scale` of the screen's points to each of its pixels.
    pub fn draw(&mut self, size: [u32; 2], scale: f32, wanted: &PageWanted, page: &Page) -> PageDrawn {
        let mut new = PageDrawn::default();
        let mut orders = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        // The window's pixels in the drawing's.
        let drawn = |along: f32| along * DRAWN / wanted.part;
        let first = Values {
            scale: scale * wanted.part / DRAWN,
            time: page.time,
            quiet: page.quiet.unwrap_or_default().map(drawn),
            calm: page.calm,
            came: page.came,
            ..Values::default()
        };
        let mut on =
            |(part, buffer, drawing): &mut (Part, wgpu::Buffer, Drawing), size: [u32; 2], values: Values| {
                let bytes: Vec<u8> = Values {
                    size: size.map(|side| side as f32),
                    ..values
                }
                .all()
                .iter()
                .flat_map(|value| value.to_le_bytes())
                .collect();
                self.queue.write_buffer(buffer, 0, &bytes);
                drawing.draw(&self.device, &mut orders, size, &[(part, 1)])
            };
        if wanted.home {
            new.cloth = on(&mut self.cloth, size, first);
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
                new.on_card = on(&mut self.on_card, points(goes.card), values);
            }
            let values = Values {
                lasts: IN_BAR,
                since,
                middle: [BAR_MIDDLE, drawn(goes.dot)],
                reach: BAR_REACH,
                cell: 5.0,
                corner: drawn(goes.bar_corner),
                ..first
            };
            new.in_bar = on(&mut self.in_bar, points(goes.bar), values);
        }
        self.queue.submit([orders.finish()]);
        new
    }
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
}

impl Values {
    fn all(self) -> [f32; VALUES] {
        let [q0, q1, q2, q3] = self.quiet;
        let [g0, g1, g2, g3] = self.grows;
        [
            self.size[0],
            self.size[1],
            self.scale,
            self.time,
            q0,
            q1,
            q2,
            q3,
            self.calm,
            self.came,
            self.lasts,
            self.since,
            self.middle[0],
            self.middle[1],
            self.reach,
            self.cell,
            g0,
            g1,
            g2,
            g3,
            self.corner,
            0.0,
            0.0,
            0.0,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_right() {
        let program = wgpu::naga::front::wgsl::parse_str(include_str!("page.wgsl")).unwrap();
        let size = program.global_variables.iter().find_map(|(_, one)| {
            let kind = &program.types[one.ty].inner;
            matches!(kind, wgpu::naga::TypeInner::Struct { .. }).then(|| kind.size(program.to_ctx()))
        });
        assert_eq!(size, Some((VALUES * 4) as u32));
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
        assert_eq!(
            page.quiet, wanted.quiet,
            "and the first ones have it where they are"
        );
        for _ in 0..20 {
            page.advance(&wanted, frame, false);
        }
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
