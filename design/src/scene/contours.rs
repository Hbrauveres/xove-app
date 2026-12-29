//! The lines behind a stage where nobody shares, drawn on the graphics card by `contours.wgsl`.
use super::card::{FORMAT, program};
use slint::{Image, wgpu_30::wgpu};
use std::time::Duration;

/// How long one of the drawing's own seconds takes: they hardly move.
const SLOWER: f32 = 2.0;

pub struct Contours {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    asked: wgpu::Buffer,
    group: wgpu::BindGroup,
    texture: Option<wgpu::Texture>,
}

impl Contours {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let shader = device.create_shader_module(program(include_str!("contours.wgsl")));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("contours"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("whole"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("lines"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(FORMAT.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let asked = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: asked.as_entire_binding(),
            }],
        });
        Self {
            device: device.clone(),
            queue: queue.clone(),
            pipeline,
            asked,
            group,
            texture: None,
        }
    }

    /// As they are after this long, in this many of the screen's points. An image only when it's another one: the last
    /// one is drawn over in its place.
    pub fn draw(&mut self, size: [u32; 2], scale: f32, after: Duration) -> Option<Image> {
        let [width, height] = size.map(|side| side.clamp(1, self.device.limits().max_texture_dimension_2d));
        let fits = |texture: &wgpu::Texture| [texture.width(), texture.height()] == [width, height];
        let new = !self.texture.as_ref().is_some_and(fits);
        if new {
            self.texture = Some(self.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            }));
        }
        let texture = self.texture.as_ref()?;
        let asked = [width as f32, height as f32, scale, after.as_secs_f32() / SLOWER];
        let bytes: Vec<u8> = asked.iter().flat_map(|value| value.to_le_bytes()).collect();
        self.queue.write_buffer(&self.asked, 0, &bytes);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut work = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let mut pass = work.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        self.queue.submit([work.finish()]);
        new.then(|| Image::try_from(texture.clone()).ok()).flatten()
    }

    /// Nobody sees them now: their picture goes.
    pub fn forget(&mut self) {
        self.texture = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_right() {
        let wgpu::ShaderSource::Wgsl(source) = program(include_str!("contours.wgsl")).source else {
            panic!("not in the language it's written in");
        };
        let program = wgpu::naga::front::wgsl::parse_str(&source).unwrap();
        let size = program.global_variables.iter().find_map(|(_, one)| {
            let kind = &program.types[one.ty].inner;
            matches!(kind, wgpu::naga::TypeInner::Struct { .. }).then(|| kind.size(program.to_ctx()))
        });
        assert_eq!(size, Some(16));
    }
}
