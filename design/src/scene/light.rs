//! The light around a video, made on the graphics card from each picture: `light.wgsl` draws it small, and the window
//! stretches it. The colours go to the new ones little by little, so a cut in the video isn't a flash on the wall.
use super::card::{FORMAT, Part, program};
use crate::ambilight::{Grid, POINTS};
use slint::{Image, wgpu_30::wgpu};
use std::time::Duration;

/// Its colours are kept in more steps than a screen has: going little by little, the last ones would never arrive.
const FINE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// How long it takes to go most of the way to new colours, and the least it goes each time.
const EASES: f32 = 0.12;
const LEAST: f32 = 0.12;
/// The blur over the stretched edges, as a part of the reach, as in `ambilight.rs`.
const BLUR: f32 = 3.0 / 16.0;
/// A picture as wide as a screen has this many cells, and the light goes this many past it.
const COLUMNS: f32 = 64.0;
const ROWS: f32 = 36.0;
pub const REACH: usize = 16;

/// The grid of the light around a picture of this shape.
pub fn grid_around([width, height]: [u32; 2]) -> Grid {
    let shape = width.max(1) as f32 / height.max(1) as f32;
    let (columns, rows) = if shape >= COLUMNS / ROWS {
        (COLUMNS, COLUMNS / shape)
    } else {
        (ROWS * shape, ROWS)
    };
    Grid {
        columns: (columns.round() as usize).max(1),
        rows: (rows.round() as usize).max(1),
        reach: REACH,
        corner: 0.7,
    }
}

pub struct Lights {
    device: wgpu::Device,
    queue: wgpu::Queue,
    mixed: wgpu::Sampler,
    edges: wgpu::RenderPipeline,
    across: wgpu::RenderPipeline,
    light: wgpu::RenderPipeline,
}

/// The light of one place where videos are shown.
pub struct Lit {
    grid: Grid,
    about: wgpu::Buffer,
    edges: wgpu::TextureView,
    halfway: wgpu::TextureView,
    whole: wgpu::Texture,
    across: Part,
    light: Part,
    begun: bool,
}

impl Lit {
    /// As the window has it.
    pub fn picture(&self) -> Option<Image> {
        Image::try_from(self.whole.clone()).ok()
    }
}

impl Lights {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let shader = device.create_shader_module(program(include_str!("light.wgsl")));
        let pipeline = |entry, format, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: None,
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("whole"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let part_way = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Constant,
            dst_factor: wgpu::BlendFactor::OneMinusConstant,
            operation: wgpu::BlendOperation::Add,
        };
        let part_way = wgpu::BlendState {
            color: part_way,
            alpha: part_way,
        };
        Self {
            edges: pipeline("edges", FINE, Some(part_way)),
            across: pipeline("across", FINE, None),
            light: pipeline("light", FORMAT, None),
            mixed: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            device: device.clone(),
            queue: queue.clone(),
        }
    }

    fn group(
        &self,
        of: &wgpu::RenderPipeline,
        about: &wgpu::Buffer,
        from: &wgpu::TextureView,
        mixed: bool,
    ) -> wgpu::BindGroup {
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: about.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(from),
            },
        ];
        if mixed {
            entries.push(wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&self.mixed),
            });
        }
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &of.get_bind_group_layout(0),
            entries: &entries,
        })
    }

    fn place(&self, grid: Grid) -> Lit {
        let (width, height) = grid.size();
        let texture = |format| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: width as u32,
                    height: height as u32,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        };
        let view = |texture: &wgpu::Texture| texture.create_view(&wgpu::TextureViewDescriptor::default());
        let (edges, halfway) = (view(&texture(FINE)), view(&texture(FINE)));
        let about = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let part = |pipeline: &wgpu::RenderPipeline, from| Part {
            pipeline: pipeline.clone(),
            group: self.group(pipeline, &about, from, false),
        };
        Lit {
            across: part(&self.across, &edges),
            light: part(&self.light, &halfway),
            whole: texture(FORMAT),
            grid,
            about,
            edges,
            halfway,
            begun: false,
        }
    }

    /// The light around this picture, this long after the last one. `lit` is its place's own, made when it needs to be.
    /// `above` is how far over the picture the window's own bar is, as a part of the picture's width.
    pub fn draw(
        &self,
        lit: &mut Option<Lit>,
        from: &wgpu::Texture,
        above: f32,
        since: Duration,
        still: bool,
    ) -> Option<Image> {
        let size = [from.width(), from.height()];
        let grid = grid_around(size);
        let fits = |lit: &Lit| (lit.grid.columns, lit.grid.rows) == (grid.columns, grid.rows);
        if !lit.as_ref().is_some_and(fits) {
            *lit = Some(self.place(grid));
        }
        let lit = lit.as_mut()?;
        let points = POINTS as f32;
        let reach = grid.reach as f32 * points;
        let about = [
            size[0] as f32,
            size[1] as f32,
            grid.columns as f32 * points,
            grid.rows as f32 * points,
            grid.around() as f32,
            reach,
            BLUR * reach,
            grid.corner * points,
            (above * grid.columns as f32 * points).max(1.0),
            0.0,
            0.0,
            0.0,
        ];
        let bytes: Vec<u8> = about.iter().flat_map(|value: &f32| value.to_le_bytes()).collect();
        self.queue.write_buffer(&lit.about, 0, &bytes);
        let along = if lit.begun { eased(since, still) } else { 1.0 };
        let view = from.create_view(&wgpu::TextureViewDescriptor::default());
        let edges = self.group(&self.edges, &lit.about, &view, true);
        let whole = lit.whole.create_view(&wgpu::TextureViewDescriptor::default());
        let mut work = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let mut pass =
            |to: &wgpu::TextureView, pipeline: &wgpu::RenderPipeline, group: &wgpu::BindGroup, load| {
                let mut pass = work.begin_render_pass(&wgpu::RenderPassDescriptor {
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: to,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, group, &[]);
                let along = f64::from(along);
                pass.set_blend_constant(wgpu::Color {
                    r: along,
                    g: along,
                    b: along,
                    a: along,
                });
                pass.draw(0..3, 0..1);
            };
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        pass(
            &lit.edges,
            &self.edges,
            &edges,
            if lit.begun { wgpu::LoadOp::Load } else { clear },
        );
        pass(&lit.halfway, &lit.across.pipeline, &lit.across.group, clear);
        pass(&whole, &lit.light.pipeline, &lit.light.group, clear);
        self.queue.submit([work.finish()]);
        let new = !std::mem::replace(&mut lit.begun, true);
        // The window has it already, and it's drawn over in its place.
        new.then(|| lit.picture()).flatten()
    }
}

/// How much of the way it goes in this time. When Windows shows no animations it hardly moves.
fn eased(since: Duration, still: bool) -> f32 {
    if still {
        return 0.3;
    }
    (1.0 - (-since.as_secs_f32() / EASES).exp()).max(LEAST)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_right() {
        let program = wgpu::naga::front::wgsl::parse_str(include_str!("light.wgsl")).unwrap();
        let size = program.global_variables.iter().find_map(|(_, one)| {
            let kind = &program.types[one.ty].inner;
            matches!(kind, wgpu::naga::TypeInner::Struct { .. }).then(|| kind.size(program.to_ctx()))
        });
        assert_eq!(size, Some(48));
    }

    #[test]
    fn the_grid_has_the_picture_s_shape() {
        let cells = |size| {
            let grid = grid_around(size);
            [grid.columns, grid.rows]
        };
        assert_eq!(cells([1920, 1080]), [64, 36]);
        assert_eq!(cells([1080, 1920]), [20, 36]);
        assert_eq!(cells([3440, 1440]), [64, 27]);
        assert_eq!(cells([8000, 2]), [64, 1]);
    }

    #[test]
    fn it_goes_little_by_little() {
        assert_eq!(eased(Duration::ZERO, false), LEAST);
        assert!(eased(Duration::from_millis(120), false) > 0.6);
        assert!(eased(Duration::from_secs(5), false) > 0.99);
    }
}
