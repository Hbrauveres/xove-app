//! The graphics card's side: `scene.wgsl` draws the background into a picture, and Slint shows it (ADR-0162). Only this
//! file knows about it, and it's the one to look at when Slint is updated.
use super::{
    banner,
    moves::{Moves, PRESSES},
};
use crate::ambilight::Picture;
use slint::{Image, wgpu_30::wgpu};

pub(super) const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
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
/// The banner's squares end this far past the face's edge.
const PAST_FACE: f32 = 5.0;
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
/// The cloth, for every program that draws it.
pub(super) const CLOTH: &str = include_str!("cloth.wgsl");
/// `Scene` in `scene.wgsl`: these numbers, then the waves.
const NUMBERS_FIRST: usize = 20;
const VALUES: usize = NUMBERS_FIRST + PRESSES * 4;

/// This computer has a graphics card for Direct3D 12. Without one Windows draws as a card would, on the processor, and a
/// single picture of the window takes a second. `WGPU_ADAPTER_NAME` picks one by its name, as it does for Slint.
///
/// Windows' own drawing says it's software, but not where it stands in for a card whose driver is missing or broken.
#[cfg(windows)]
pub fn has_graphics_card() -> bool {
    use windows::Win32::Graphics::{
        Direct3D::D3D_FEATURE_LEVEL_11_0,
        Direct3D12::{D3D12CreateDevice, ID3D12Device},
        Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1},
    };
    let name = std::env::var("WGPU_ADAPTER_NAME")
        .unwrap_or_default()
        .to_lowercase();
    // SAFETY: it only asks for a new object, which is let go of by itself.
    let Ok(cards) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return false;
    };
    // SAFETY: a number past the last card is an error, and that's where it ends.
    let cards = (0..).map_while(|at| unsafe { cards.EnumAdapters1(at) }.ok());
    cards.into_iter().any(|card| {
        // SAFETY: the card was just given by Windows.
        let Ok(about) = (unsafe { card.GetDesc1() }) else {
            return false;
        };
        let called = String::from_utf16_lossy(&about.Description).to_lowercase();
        let by_hand =
            about.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 || is_windows_own(about.VendorId, &called);
        // SAFETY: with nowhere to put it nothing is made: it only says whether it could be.
        let draws = || unsafe {
            D3D12CreateDevice(
                &card,
                D3D_FEATURE_LEVEL_11_0,
                std::ptr::null_mut::<Option<ID3D12Device>>(),
            )
        };
        !by_hand && called.contains(&name) && draws().is_ok()
    })
}

/// Microsoft makes no graphics cards: what has its number, or this name, is Windows drawing on the processor.
#[cfg(any(windows, test))]
fn is_windows_own(maker: u32, called: &str) -> bool {
    maker == 0x1414 || called.trim_end_matches('\0') == "microsoft basic render driver"
}

/// Only Windows is asked: the app runs nowhere else.
#[cfg(not(windows))]
pub fn has_graphics_card() -> bool {
    true
}

/// A part of the program, and what it reads.
pub(super) struct Part {
    pub pipeline: wgpu::RenderPipeline,
    pub group: wgpu::BindGroup,
}

/// Where something is drawn.
pub(super) struct Drawing {
    clear: wgpu::Color,
    picture: Option<wgpu::Texture>,
}

/// A banner as the card has it: the colours it gives the cloth, its squares' and itself.
struct Banner {
    tones: wgpu::Texture,
    squares: wgpu::Texture,
    whole: wgpu::Texture,
}

pub struct Card {
    device: wgpu::Device,
    queue: wgpu::Queue,
    values: wgpu::Buffer,
    mixed: wgpu::Sampler,
    /// The banner that's shown, and the one before it, while one takes the other's place.
    now: Banner,
    before: Banner,
    cloth: Part,
    /// Which part of it this is.
    part: [f32; 2],
    square: Part,
    whole: Part,
    behind: Drawing,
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
    pub cloth: Option<Image>,
    pub banner: Option<Image>,
}

impl Card {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, ground: u32) -> Self {
        let shader = device.create_shader_module(program(include_str!("scene.wgsl")));
        let pipeline = |entry, paint, blend| pipeline(device, &shader, entry, paint, blend);
        let values = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("background's values"),
            size: (VALUES * 4) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mixed = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let [now, before] = [(); 2].map(|()| Banner::empty(device, banner::WHOLE.map(|side| side as u32)));
        let [folds, square, whole] = [
            pipeline("square", "paint", wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            pipeline("banner_square", "paint_apart", APART),
            pipeline("banner_whole", "paint_whole", APART),
        ];
        let [folds, square, whole] =
            [(folds, FOLDS), (square, SQUARE), (whole, WHOLE)].map(|(pipeline, reads)| {
                let group = group(device, &pipeline, reads, &values, &mixed, [&now, &before]);
                Part { pipeline, group }
            });
        Self {
            device: device.clone(),
            queue: queue.clone(),
            values,
            mixed,
            now,
            before,
            cloth: folds,
            part: part_of(ground),
            square,
            whole,
            behind: Drawing::new(GROUND),
            banner: Drawing::new(wgpu::Color::TRANSPARENT),
        }
    }

    /// The banner as it is, and its colours for its squares and for the cloth. With `swaps`, the last one is kept too,
    /// for this one to take its place little by little.
    pub fn take_banner(&mut self, whole: &Picture, squares: &Picture, swaps: bool) {
        if swaps {
            std::mem::swap(&mut self.now, &mut self.before);
        }
        let size = [whole.width(), whole.height()];
        let is_new = [self.now.whole.width(), self.now.whole.height()] != size;
        if is_new {
            self.now = Banner::empty(&self.device, size);
        }
        for (texture, picture) in [
            (&self.now.whole, whole),
            (&self.now.squares, squares),
            (&self.now.tones, &banner::tones(squares)),
        ] {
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
        if swaps || is_new {
            for (part, reads) in [
                (&mut self.cloth, FOLDS),
                (&mut self.square, SQUARE),
                (&mut self.whole, WHOLE),
            ] {
                part.group = group(
                    &self.device,
                    &part.pipeline,
                    reads,
                    &self.values,
                    &self.mixed,
                    [&self.now, &self.before],
                );
            }
        }
    }

    /// The banner's picture is let go of. Whether there was one.
    pub fn drop_banner(&mut self) -> bool {
        self.banner.picture.take().is_some()
    }

    /// Draws it all as it is now.
    pub fn draw(&mut self, room: Room, moves: &Moves) -> New {
        let bytes: Vec<u8> = values(room, self.part, moves)
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        self.queue.write_buffer(&self.values, 0, &bytes);
        let mut orders = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let mut new = New {
            cloth: self.behind.draw(
                &self.device,
                &mut orders,
                room.size,
                &[(&self.cloth, squares(room))],
            ),
            banner: None,
        };
        if moves.banner_came > 0.0 {
            let size = BANNER.map(|side| (side * room.scale).round() as u32);
            // The squares go over the picture.
            let parts = [(&self.whole, 1), (&self.square, BANNER_SQUARES)];
            new.banner = self.banner.draw(&self.device, &mut orders, size, &parts);
        }
        self.queue.submit([orders.finish()]);
        new
    }
}

/// A part of a program: where its corners go, and how it's painted over what's there.
pub(super) fn pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    entry: &str,
    paint: &str,
    blend: wgpu::BlendState,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(entry),
        layout: None,
        vertex: wgpu::VertexState {
            module: shader,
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
            module: shader,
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
}

/// What each part of the program reads besides the values, by the numbers in `scene.wgsl`.
const FOLDS: &[u32] = &[2, 3, 6];
const SQUARE: &[u32] = &[4, 7];
const WHOLE: &[u32] = &[3, 5, 8];

fn group(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    reads: &[u32],
    values: &wgpu::Buffer,
    mixed: &wgpu::Sampler,
    [now, before]: [&Banner; 2],
) -> wgpu::BindGroup {
    let views = [
        &now.tones,
        &now.squares,
        &now.whole,
        &before.tones,
        &before.squares,
        &before.whole,
    ]
    .map(|texture| texture.create_view(&wgpu::TextureViewDescriptor::default()));
    let entry = |binding: u32| {
        let resource = match binding {
            0 => values.as_entire_binding(),
            3 => wgpu::BindingResource::Sampler(mixed),
            2 => wgpu::BindingResource::TextureView(&views[0]),
            other => wgpu::BindingResource::TextureView(&views[other as usize - 3]),
        };
        wgpu::BindGroupEntry { binding, resource }
    };
    let entries: Vec<_> = [0].iter().chain(reads).map(|binding| entry(*binding)).collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    })
}

impl Banner {
    fn empty(device: &wgpu::Device, whole: [u32; 2]) -> Self {
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
        let written = |size| device.create_texture(&described(size, FORMAT, usage));
        Self {
            tones: written(banner::TONES.map(|side| side as u32)),
            squares: written(banner::SQUARES.map(|side| side as u32)),
            whole: written(whole),
        }
    }
}

impl Drawing {
    pub fn new(clear: wgpu::Color) -> Self {
        Self { clear, picture: None }
    }

    /// What's drawn, for another part to read.
    pub fn view(&self) -> Option<wgpu::TextureView> {
        let view = |picture: &wgpu::Texture| picture.create_view(&wgpu::TextureViewDescriptor::default());
        self.picture.as_ref().map(view)
    }

    /// Its picture, when it had to be a new one: the first, or of another size.
    #[cfg(test)]
    pub fn picture(&self) -> Option<&wgpu::Texture> {
        self.picture.as_ref()
    }

    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        orders: &mut wgpu::CommandEncoder,
        size: [u32; 2],
        parts: &[(&Part, u32)],
    ) -> Option<Image> {
        let size = size.map(|side| side.clamp(1, device.limits().max_texture_dimension_2d));
        let fits = |picture: &wgpu::Texture| [picture.width(), picture.height()] == size;
        let is_new = !self.picture.as_ref().is_some_and(fits);
        if is_new {
            let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
            // Only the tests read one back.
            usage.set(wgpu::TextureUsages::COPY_SRC, cfg!(test));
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
        for (part, times) in parts {
            pass.set_pipeline(&part.pipeline);
            pass.set_bind_group(0, &part.group, &[]);
            pass.draw(0..4, 0..*times);
        }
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
fn values(Room { size, scale }: Room, part: [f32; 2], moves: &Moves) -> [f32; VALUES] {
    let look = &moves.look;
    let mut values = [0.0; VALUES];
    values[..NUMBERS_FIRST].copy_from_slice(&[
        size[0] as f32,
        size[1] as f32,
        scale,
        moves.time,
        look.quiet[0],
        look.quiet[1],
        part[0],
        part[1],
        look.light,
        moves.under_mouse,
        moves.mouse[0],
        moves.mouse[1],
        look.person,
        // The picture is a whole number of points, so its scale is too.
        (BANNER[0] * scale).round() / BANNER[0],
        moves.banner_came,
        moves.face / 2.0 + PAST_FACE,
        moves.squares,
        moves.swapped(),
        // The waves after these start on a whole four.
        0.0,
        0.0,
    ]);
    values[NUMBERS_FIRST..].copy_from_slice(moves.waves().as_flattened());
    values
}

pub(super) fn described(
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

/// `cloth.wgsl`, and what's drawn with it.
pub(super) fn program(what: &str) -> wgpu::ShaderModuleDescriptor<'static> {
    wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl([CLOTH, what].concat().into()),
    }
}

/// Which part of the cloth is behind the first screens, by a number: far enough from the others to look like another.
fn part_of(ground: u32) -> [f32; 2] {
    [ground % 97, ground / 97 % 89].map(|along| along as f32 * 300.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_own_drawing_is_no_graphics_card() {
        assert!(is_windows_own(0x1414, "any"));
        // The name comes with the empty places after it.
        assert!(is_windows_own(0, "microsoft basic render driver\0\0"));
        assert!(!is_windows_own(0x1002, "amd radeon rx 9070 xt\0"));
    }

    #[test]
    fn each_time_its_another_part_of_the_cloth() {
        assert_ne!(part_of(9), part_of(10));
        for ground in [0, 9, 77_777, u32::MAX] {
            assert!(
                part_of(ground)
                    .iter()
                    .all(|along| (0.0..30_000.0).contains(along))
            );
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
        let program =
            wgpu::naga::front::wgsl::parse_str(&[CLOTH, include_str!("scene.wgsl")].concat()).unwrap();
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
