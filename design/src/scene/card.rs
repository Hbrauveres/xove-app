//! The graphics card's side: `scene.wgsl` draws the background into a picture, and Slint shows it (ADR-0162). Only this
//! file knows about it, and it's the one to look at when Slint is updated.
use super::{
    banner,
    moves::{Moves, PRESSES},
};
use crate::ambilight::Picture;
use slint::{
    Image,
    wgpu_30::wgpu::{self, util::DeviceExt},
};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const GROUND: wgpu::Color = wgpu::Color {
    r: 11.0 / 255.0,
    g: 11.0 / 255.0,
    b: 13.0 / 255.0,
    a: 1.0,
};
/// A square's side on a window 1920 wide, as in `scene.wgsl`.
const CELL: f32 = 8.0;
/// The banner and the room around it, as in `scene.wgsl`, and how many squares it has with the ones past its edges.
const BANNER: [f32; 2] = [440.0 + 28.0, 132.0 + 28.0];
const BANNER_SQUARES: u32 = (109 + 6) * (33 + 6);
/// The banner ends this near the face's middle: 5 past its edge.
const FACE: f32 = 57.0;
/// Where two squares share a pixel they fill it together, and its colour stays as it is.
const APART: wgpu::BlendState = {
    const fn both(operation: wgpu::BlendOperation) -> wgpu::BlendComponent {
        wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation,
        }
    }
    wgpu::BlendState {
        color: both(wgpu::BlendOperation::Max),
        alpha: both(wgpu::BlendOperation::Add),
    }
};
/// How many numbers the ground is made from, across and down.
const NUMBERS: u32 = 256;
/// `Scene` in `scene.wgsl`: these numbers, then the waves.
const NUMBERS_FIRST: usize = 16;
const VALUES: usize = NUMBERS_FIRST + PRESSES * 4;

/// What it draws: each has its own part of the program, and its own picture.
struct Drawing {
    pipeline: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
    clear: wgpu::Color,
    picture: Option<wgpu::Texture>,
}

pub struct Card {
    device: wgpu::Device,
    queue: wgpu::Queue,
    values: wgpu::Buffer,
    tones: wgpu::Texture,
    colours: wgpu::Texture,
    lines: Drawing,
    banner: Drawing,
}

/// The size of what's drawn, in the screen's points, and how many of them one of the drawing's is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub size: [u32; 2],
    pub scale: f32,
}

/// The pictures that are new since the last time: the others are drawn over in their place.
#[derive(Default)]
pub struct New {
    pub lines: Option<Image>,
    pub banner: Option<Image>,
}

impl Card {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, ground: u32) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("scene.wgsl"));
        let pipeline = |entry: &str, paint: &str, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(paint),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: FORMAT,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let values = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("background's values"),
            size: (VALUES * 4) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let read = wgpu::TextureUsages::TEXTURE_BINDING;
        let numbers = device.create_texture_with_data(
            queue,
            &described([NUMBERS, NUMBERS], wgpu::TextureFormat::R32Float, read),
            wgpu::util::TextureDataOrder::default(),
            &numbers(ground)
                .flat_map(|number| (f32::from(number) / 65_535.0).to_le_bytes())
                .collect::<Vec<_>>(),
        );
        let written = |size: [usize; 2]| {
            let usage = read | wgpu::TextureUsages::COPY_DST;
            device.create_texture(&described(size.map(|side| side as u32), FORMAT, usage))
        };
        let (tones, colours) = (written(banner::TONES), written(banner::SQUARES));
        let mixed = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let [numbers, tones_view, colours_view] =
            [&numbers, &tones, &colours].map(|one| one.create_view(&wgpu::TextureViewDescriptor::default()));
        let bound = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let common = [
            bound(0, values.as_entire_binding()),
            bound(1, wgpu::BindingResource::TextureView(&numbers)),
        ];
        // Only what this part of the program uses.
        let drawing = |[entry, paint]: [&str; 2], own: &[wgpu::BindGroupEntry], clear, blend| {
            let pipeline = pipeline(entry, paint, blend);
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(entry),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[&common, own].concat(),
            });
            Drawing {
                pipeline,
                group,
                clear,
                picture: None,
            }
        };
        let lines = drawing(
            ["square", "paint"],
            &[
                bound(2, wgpu::BindingResource::TextureView(&tones_view)),
                bound(3, wgpu::BindingResource::Sampler(&mixed)),
            ],
            GROUND,
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        );
        let banner = drawing(
            ["banner_square", "paint_apart"],
            &[bound(4, wgpu::BindingResource::TextureView(&colours_view))],
            wgpu::Color::TRANSPARENT,
            APART,
        );
        Self {
            device: device.clone(),
            queue: queue.clone(),
            values,
            tones,
            colours,
            lines,
            banner,
        }
    }

    /// The banner's colours, for its squares and for the lines.
    pub fn take_colours(&self, squares: &Picture) {
        for (texture, picture) in [(&self.colours, squares), (&self.tones, &banner::tones(squares))] {
            self.queue.write_texture(
                texture.as_image_copy(),
                picture.as_bytes(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(picture.width() * 4),
                    rows_per_image: None,
                },
                texture.size(),
            );
        }
    }

    /// The banner's picture is let go of. Whether there was one.
    pub fn drop_banner(&mut self) -> bool {
        self.banner.picture.take().is_some()
    }

    /// Draws it all as it is now.
    pub fn draw(&mut self, room: Room, moves: &Moves) -> New {
        let bytes: Vec<u8> = values(room, moves)
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        self.queue.write_buffer(&self.values, 0, &bytes);
        let mut orders = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let mut new = New {
            lines: self
                .lines
                .draw(&self.device, &mut orders, room.size, squares(room)),
            banner: None,
        };
        if moves.banner_came > 0.0 {
            let size = BANNER.map(|side| (side * room.scale).round() as u32);
            new.banner = self.banner.draw(&self.device, &mut orders, size, BANNER_SQUARES);
        }
        self.queue.submit([orders.finish()]);
        new
    }
}

impl Drawing {
    /// Its picture, when it had to be a new one: the first, or of another size.
    fn draw(
        &mut self,
        device: &wgpu::Device,
        orders: &mut wgpu::CommandEncoder,
        size: [u32; 2],
        squares: u32,
    ) -> Option<Image> {
        let size = size.map(|side| side.clamp(1, device.limits().max_texture_dimension_2d));
        let fits = |picture: &wgpu::Texture| [picture.width(), picture.height()] == size;
        let is_new = !self.picture.as_ref().is_some_and(fits);
        if is_new {
            let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
            self.picture = Some(device.create_texture(&described(size, FORMAT, usage)));
        }
        let picture = self.picture.as_ref()?;
        let view = picture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut pass = orders.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("background"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(self.clear),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.draw(0..4, 0..squares);
        drop(pass);
        is_new.then(|| Image::try_from(picture.clone()).ok()).flatten()
    }
}

/// As many as fill the window, counted as `scene.wgsl` does.
fn squares(Room { size, scale }: Room) -> u32 {
    let [across, down] = size.map(|side| ((side as f32 / scale / 2.0 / CELL).ceil() as u32 + 1) * 2);
    across * down
}

/// In the order of `Scene` in `scene.wgsl`.
fn values(Room { size, scale }: Room, moves: &Moves) -> [f32; VALUES] {
    let look = &moves.look;
    let mut values = [0.0; VALUES];
    values[..NUMBERS_FIRST].copy_from_slice(&[
        size[0] as f32,
        size[1] as f32,
        scale,
        moves.time,
        look.quiet[0],
        look.quiet[1],
        look.lines,
        look.light,
        look.red,
        moves.under_mouse,
        moves.mouse[0],
        moves.mouse[1],
        look.person,
        // The picture is a whole number of points, so its scale is too.
        (BANNER[0] * scale).round() / BANNER[0],
        moves.banner_came,
        FACE,
    ]);
    values[NUMBERS_FIRST..].copy_from_slice(moves.waves().as_flattened());
    values
}

fn described(
    [width, height]: [u32; 2],
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::TextureDescriptor<'static> {
    wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    }
}

/// The ground's numbers. Each `ground` has its own hills, all of the same kind.
fn numbers(ground: u32) -> impl Iterator<Item = u16> {
    std::iter::successors(Some(ground), |last| {
        Some(last.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7fff_ffff)
    })
    .skip(1)
    .take((NUMBERS * NUMBERS) as usize)
    .map(|number| (number >> 8) as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_ground_has_its_own_hills_of_the_same_kind() {
        let made = |ground| numbers(ground).collect::<Vec<u16>>();
        assert_eq!(made(9), made(9));
        assert_ne!(made(9), made(10));
        for ground in [0, 9, 10, 77_777, u32::MAX] {
            let made = made(ground);
            assert_eq!(made.len(), 65_536);
            // As many low places as high ones.
            for quarter in 0..4 {
                let within = made.iter().filter(|number| **number / 16_384 == quarter).count();
                assert!((15_000..18_000).contains(&within), "{ground}: {within}");
            }
        }
    }

    #[test]
    fn the_squares_fill_the_window() {
        // 1920 by 1080: 240 by 135, and a line more on each side.
        for (size, scale) in [([1920, 1080], 1.0), ([2560, 1440], 4.0 / 3.0)] {
            assert_eq!(squares(Room { size, scale }), 242 * 138);
        }
    }

    #[test]
    fn the_program_is_right() {
        let program = wgpu::naga::front::wgsl::parse_str(include_str!("scene.wgsl")).unwrap();
        let size = program.global_variables.iter().find_map(|(_, one)| {
            let kind = &program.types[one.ty].inner;
            matches!(kind, wgpu::naga::TypeInner::Struct { .. }).then(|| kind.size(program.to_ctx()))
        });
        assert_eq!(
            size,
            Some((VALUES * 4) as u32),
            "Rust and the program count the same values"
        );
    }
}
