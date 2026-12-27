//! The graphics card's side: `scene.wgsl` draws the background into a picture, and Slint shows it (ADR-0162). Only this
//! file knows about it, and it's the one to look at when Slint is updated.
use super::moves::{Moves, PRESSES};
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
/// How many numbers the ground is made from, across and down.
const NUMBERS: u32 = 256;
/// `Scene` in `scene.wgsl`: these numbers, then the waves.
const NUMBERS_FIRST: usize = 12;
const VALUES: usize = NUMBERS_FIRST + PRESSES * 4;

pub struct Card {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    values: wgpu::Buffer,
    group: wgpu::BindGroup,
    picture: Option<wgpu::Texture>,
}

impl Card {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("scene.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("background"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("square"),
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
                entry_point: Some("paint"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: FORMAT,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let values = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("background's values"),
            size: (VALUES * 4) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let numbers = device
            .create_texture_with_data(
                queue,
                &described(
                    [NUMBERS, NUMBERS],
                    wgpu::TextureFormat::R32Float,
                    wgpu::TextureUsages::TEXTURE_BINDING,
                ),
                wgpu::util::TextureDataOrder::default(),
                &numbers()
                    .flat_map(|number| (f32::from(number) / 65_535.0).to_le_bytes())
                    .collect::<Vec<_>>(),
            )
            .create_view(&wgpu::TextureViewDescriptor::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("background"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: values.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&numbers),
                },
            ],
        });
        Self {
            device: device.clone(),
            queue: queue.clone(),
            pipeline,
            values,
            group,
            picture: None,
        }
    }

    /// Draws it as it is now. Gives a new picture only when the size changed: the old one is drawn over otherwise.
    pub fn draw(&mut self, size: [u32; 2], scale: f32, moves: &Moves) -> Option<Image> {
        let size = size.map(|side| side.clamp(1, self.device.limits().max_texture_dimension_2d));
        let fits = |picture: &wgpu::Texture| [picture.width(), picture.height()] == size;
        let is_new = !self.picture.as_ref().is_some_and(fits);
        if is_new {
            let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
            self.picture = Some(self.device.create_texture(&described(size, FORMAT, usage)));
        }
        let picture = self.picture.as_ref()?;

        let bytes: Vec<u8> = values(size, scale, moves)
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        self.queue.write_buffer(&self.values, 0, &bytes);
        let view = picture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut orders = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = orders.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("background"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(GROUND),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.group, &[]);
            pass.draw(0..4, 0..squares(size, scale));
        }
        self.queue.submit([orders.finish()]);
        is_new.then(|| Image::try_from(picture.clone()).ok()).flatten()
    }
}

/// As many as fill the window, counted as `scene.wgsl` does.
fn squares(size: [u32; 2], scale: f32) -> u32 {
    let [across, down] = size.map(|side| ((side as f32 / scale / 2.0 / CELL).ceil() as u32 + 1) * 2);
    across * down
}

/// In the order of `Scene` in `scene.wgsl`.
fn values(size: [u32; 2], scale: f32, moves: &Moves) -> [f32; VALUES] {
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

/// The ground's numbers, the same ones every time, so its hills are always the approved ones. The sketch made them in
/// JavaScript, which keeps only the first digits of a number this long, and so does this.
fn numbers() -> impl Iterator<Item = u16> {
    std::iter::successors(Some(9_u32), |last| {
        let long = f64::from(*last) * 1_103_515_245.0 + 12_345.0;
        Some((long as u64 & 0x7fff_ffff) as u32)
    })
    .skip(1)
    .take((NUMBERS * NUMBERS) as usize)
    .map(|number| (number >> 8) as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ground_is_the_approved_one() {
        let made: Vec<u16> = numbers().collect();
        assert_eq!(made[..4], [63730, 37764, 1892, 40388]);
        assert_eq!(made.len(), 65_536);
        assert_eq!(made.last(), Some(&13272));
    }

    #[test]
    fn the_squares_fill_the_window() {
        // 1920 by 1080: 240 by 135, and a line more on each side.
        assert_eq!(squares([1920, 1080], 1.0), 242 * 138);
        assert_eq!(squares([2560, 1440], 4.0 / 3.0), 242 * 138);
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
