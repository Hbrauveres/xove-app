//! A stream in squares: covered while I only look into its room, waiting for its picture, and becoming it. The app says
//! how far along it is; `arrive.wgsl` draws it.
use super::card::{Drawing, FORMAT, Part, described, pipeline};
use slint::{Image, wgpu_30::wgpu};

const VALUES: usize = 28;

pub struct Arrivals {
    device: wgpu::Device,
    queue: wgpu::Queue,
    mixed: wgpu::Sampler,
    cells: wgpu::RenderPipeline,
    squares: wgpu::RenderPipeline,
    swap: wgpu::RenderPipeline,
    /// For what isn't there.
    none: wgpu::TextureView,
}

/// What one place has of its own.
pub struct Arriving {
    values: wgpu::Buffer,
    cells: Drawing,
    squares: Drawing,
}

/// A picture on the card, and how big it is as it's sent.
#[derive(Clone, Debug)]
pub struct Seen {
    pub picture: wgpu::Texture,
    pub size: [u32; 2],
}

/// Whether a ripple has a stream on both of its sides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Nothing {
    #[default]
    Never,
    /// It comes where nothing was.
    Before,
    /// It goes, and leaves nothing.
    After,
}

/// Everything is in the screen's points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Along {
    pub size: [u32; 2],
    /// Where the place is in the window.
    pub at: [f32; 2],
    pub cell: f32,
    pub far: f32,
    pub live: f32,
    pub open: f32,
    pub hole: f32,
    pub waits: f32,
    /// None: it isn't coming in another one's place.
    pub swap: Option<f32>,
    pub nothing: Nothing,
    pub words: [f32; 2],
    pub from: [f32; 2],
    /// How round the place's corners are: what clips it in the window would keep an old picture of it.
    pub corner: f32,
    /// How much of it has gone.
    pub gone: f32,
    /// It played already: with no cover either, its squares have its own colours from the start.
    pub plays: bool,
    /// The picture fills the place, and what doesn't fit in it is cut away.
    pub fills: bool,
}

impl Arrivals {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(include_str!("arrive.wgsl").into()),
        });
        let made = |paint| pipeline(device, &shader, "all", paint, wgpu::BlendState::REPLACE);
        let none = texture(device, [1, 1]);
        Self {
            cells: made("paint_cells"),
            squares: made("paint_squares"),
            swap: made("paint_swap"),
            mixed: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            none: none.create_view(&wgpu::TextureViewDescriptor::default()),
            device: device.clone(),
            queue: queue.clone(),
        }
    }

    /// A cover on the card: `colours` are red, green and blue, row by row.
    pub fn cover(&self, colours: &[u8], [wide, tall]: [u32; 2]) -> wgpu::Texture {
        let made = texture(&self.device, [wide, tall]);
        let whole = colours.as_chunks().0.iter();
        let points: Vec<u8> = whole.flat_map(|[r, g, b]| [*r, *g, *b, 255]).collect();
        self.queue.write_texture(
            made.as_image_copy(),
            &points,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(wide * 4),
                rows_per_image: None,
            },
            made.size(),
        );
        made
    }

    /// Draws it as it is now. The picture comes back only when it's another one: otherwise it's drawn over in its place.
    pub fn draw(
        &self,
        place: &mut Option<Arriving>,
        along: &Along,
        cover: Option<&wgpu::Texture>,
        now: Option<&Seen>,
        old: Option<&Seen>,
    ) -> Option<Image> {
        let Arriving {
            values,
            cells,
            squares,
        } = place.get_or_insert_with(|| Arriving {
            values: self.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: (VALUES * 4) as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            cells: Drawing::new(wgpu::Color::TRANSPARENT),
            squares: Drawing::new(wgpu::Color::TRANSPARENT),
        });
        // Whole points, or the gaps across wouldn't be as wide as the ones down.
        let off = along.at.map(|side| side.rem_euclid(along.cell).round());
        let view = |of: Option<&wgpu::Texture>| {
            of.map_or_else(
                || self.none.clone(),
                |of| of.create_view(&wgpu::TextureViewDescriptor::default()),
            )
        };
        let (now_view, old_view) = (
            view(now.map(|now| &now.picture)),
            view(old.map(|old| &old.picture)),
        );
        let bytes: Vec<u8> = along
            .values(off, cover.is_some(), now, old)
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        self.queue.write_buffer(values, 0, &bytes);
        let part = |pipeline: &wgpu::RenderPipeline, reads: &[(u32, &wgpu::TextureView)]| {
            let mut entries = vec![
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: values.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&self.mixed),
                },
            ];
            entries.extend(reads.iter().map(|(binding, view)| wgpu::BindGroupEntry {
                binding: *binding,
                resource: wgpu::BindingResource::TextureView(view),
            }));
            Part {
                group: self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &pipeline.get_bind_group_layout(0),
                    entries: &entries,
                }),
                pipeline: pipeline.clone(),
            }
        };
        let mut orders = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let new = if along.swap.is_some() {
            let swap = part(&self.swap, &[(1, &now_view), (4, &old_view)]);
            squares.draw(&self.device, &mut orders, along.size, &[(&swap, 1)])
        } else {
            let count = [0, 1].map(|side| ((along.size[side] as f32 + off[side]) / along.cell).ceil() as u32);
            let first = part(&self.cells, &[(1, &now_view), (2, &view(cover))]);
            cells.draw(
                &self.device,
                &mut orders,
                count.map(|side| side.max(1)),
                &[(&first, 1)],
            );
            let then = part(&self.squares, &[(1, &now_view), (3, &cells.view()?)]);
            squares.draw(&self.device, &mut orders, along.size, &[(&then, 1)])
        };
        self.queue.submit([orders.finish()]);
        new
    }
}

fn texture(device: &wgpu::Device, size: [u32; 2]) -> wgpu::Texture {
    let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
    device.create_texture(&described(size, FORMAT, usage))
}

/// Where a picture of this shape is in its place, whole, or as small as it can be to fill it: left, top, width and height, as parts of the place.
fn where_in(place: [u32; 2], size: Option<[u32; 2]>, fills: bool) -> [f32; 4] {
    let Some(size) = size else {
        return [0.0, 0.0, 1.0, 1.0];
    };
    let shape = |[wide, tall]: [u32; 2]| wide.max(1) as f32 / tall.max(1) as f32;
    let part = shape(size) / shape(place);
    let sides = [part, 1.0 / part];
    let [wide, tall] = sides.map(|side| if fills { side.max(1.0) } else { side.min(1.0) });
    [(1.0 - wide) / 2.0, (1.0 - tall) / 2.0, wide, tall]
}

impl Along {
    /// How far the ripple is behind at the other end of the place: so that it has been everywhere when its time is up,
    /// also from a corner, and in one that's taller than it's wide.
    fn reach(&self) -> f32 {
        let tall = self.size[1] as f32 / self.size[0].max(1) as f32;
        let ends = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
        let far = ends.map(|[x, y]: [f32; 2]| (x - self.from[0]).hypot((y - self.from[1]) * tall));
        (1.08 / (far.into_iter().fold(0.0, f32::max) + 0.03)).min(1.2)
    }

    fn values(&self, off: [f32; 2], covered: bool, now: Option<&Seen>, old: Option<&Seen>) -> [f32; VALUES] {
        let mut all = [0.0; VALUES];
        let none = match self.nothing {
            Nothing::Never => 0.0,
            Nothing::Before => 1.0,
            Nothing::After => 2.0,
        };
        let parts: [&[f32]; 8] = [
            &self.size.map(|side| side as f32),
            &off,
            &[
                self.cell,
                // Of nothing there are only the dark ones.
                if now.is_none() { 1.0 } else { self.far },
                f32::from(u8::from(!covered && !self.plays)),
                self.live,
            ],
            &[self.open, self.hole, self.waits, self.swap.unwrap_or_default()],
            &[self.words, self.from].concat(),
            &where_in(self.size, now.map(|now| now.size), self.fills),
            &where_in(self.size, old.map(|old| old.size), self.fills),
            &[self.corner, self.gone, none, self.reach()],
        ];
        let parts = parts.concat();
        all[..parts.len()].copy_from_slice(&parts);
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_right() {
        let program = wgpu::naga::front::wgsl::parse_str(include_str!("arrive.wgsl")).unwrap();
        let size = program.global_variables.iter().find_map(|(_, one)| {
            let kind = &program.types[one.ty].inner;
            matches!(kind, wgpu::naga::TypeInner::Struct { .. }).then(|| kind.size(program.to_ctx()))
        });
        assert_eq!(size, Some((VALUES * 4) as u32));
        assert_eq!(Along::default().values([0.0; 2], true, None, None).len(), VALUES);
    }

    #[test]
    fn a_ripple_has_been_everywhere_when_its_time_is_up() {
        for size in [[1502, 845], [46, 88], [320, 1080]] {
            for from in [[0.5, 0.5], [0.0, 0.0], [1.0, 0.3], [0.5, 1.0]] {
                let along = Along {
                    size,
                    from,
                    ..Along::default()
                };
                let tall = size[1] as f32 / size[0] as f32;
                for [x, y] in [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0_f32]] {
                    // The furthest one, with the most the waves hold it back, as the program has it at the end.
                    let far = (x - from[0]).hypot((y - from[1]) * tall) + 0.03;
                    assert!(
                        (1.5 - far * along.reach()) / 0.42 >= 0.999,
                        "{size:?} from {from:?}"
                    );
                }
                assert!(along.reach() <= 1.2);
            }
        }
    }

    #[test]
    fn a_picture_is_whole_in_its_place_or_fills_it() {
        let wide = Some([1920, 1080]);
        assert_eq!(where_in([90, 90], wide, false), [0.0, 0.21875, 1.0, 0.5625]);
        let [left, top, across, down] = where_in([90, 90], wide, true);
        assert_eq!((top, down), (0.0, 1.0));
        assert!((across - 16.0 / 9.0).abs() < 1e-5 && (left + (across - 1.0) / 2.0).abs() < 1e-5);
    }
}
