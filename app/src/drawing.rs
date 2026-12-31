//! The graphics card that draws Xovê's windows. All of them share it: what's decoded for one can be shown in another, and
//! a picture belongs to the one that made it.
use slint::wgpu_30::{WGPUConfiguration, wgpu};
use std::sync::OnceLock;

/// It stays until the program ends. Slint lets go of its own at the very end, when the graphics library can't let go of
/// the card any more. A card that Windows takes away ends the program too (`window::open`), and the next one has a new one.
static SHARED: OnceLock<Option<WGPUConfiguration>> = OnceLock::new();

/// As Slint makes its own for each window, only once. None: Slint makes them.
pub fn shared() -> Option<WGPUConfiguration> {
    SHARED.get_or_init(first).clone()
}

fn first() -> Option<WGPUConfiguration> {
    let work = tokio::runtime::Builder::new_current_thread().build().ok()?;
    work.block_on(make())
        .inspect_err(|error| eprintln!("Each window has the graphics card for itself: {error}"))
        .ok()
}

async fn make() -> Result<WGPUConfiguration, Box<dyn std::error::Error>> {
    // Slint's own answers for everything, for a window to be drawn as it would be by itself. Among them, that what's
    // behind a window can show through it.
    let settings = slint::wgpu_30::WGPUSettings::default();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        // Vulkan, which would be the first, stretches a window while it changes size (`window::drawn_by`).
        backends: wgpu::Backends::DX12,
        flags: settings.instance_flags,
        backend_options: settings.backend_options,
        memory_budget_thresholds: settings.instance_memory_budget_thresholds,
        display: None,
    });
    let adapter = wgpu::util::initialize_adapter_from_env_or_default(&instance, None).await?;
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: None,
            required_features: adapter.features() - wgpu::Features::all_experimental_mask(),
            required_limits: adapter.limits(),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: settings.device_memory_hints,
            trace: wgpu::Trace::default(),
        })
        .await?;
    Ok(WGPUConfiguration::Manual {
        instance,
        adapter,
        device,
        queue,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AppWindow;
    use slint::{
        ComponentHandle, PhysicalSize,
        winit_030::{WinitWindowAccessor, winit},
    };
    use std::{
        num::NonZeroIsize,
        ptr::null_mut,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    };

    /// None on a computer without a graphics card.
    fn made() -> Option<(wgpu::Instance, wgpu::Adapter, wgpu::Device, wgpu::Queue)> {
        if !xove_design::has_graphics_card() {
            return None;
        }
        match first()? {
            WGPUConfiguration::Manual {
                instance,
                adapter,
                device,
                queue,
            } => Some((instance, adapter, device, queue)),
            _ => None,
        }
    }

    /// A window that's never shown.
    struct Hidden(isize);

    impl Hidden {
        fn new() -> Self {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            // SAFETY: a window of a class that Windows has, with nothing to keep alive. Nobody shows it.
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                    class.as_ptr(),
                    class.as_ptr(),
                    WS_POPUP,
                    0,
                    0,
                    640,
                    360,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    std::ptr::null(),
                )
            };
            assert!(!hwnd.is_null());
            Self(hwnd as isize)
        }

        fn surface(&self, instance: &wgpu::Instance) -> wgpu::Surface<'static> {
            use winit::raw_window_handle::{
                RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle,
            };
            let handle = Win32WindowHandle::new(NonZeroIsize::new(self.0).unwrap());
            // SAFETY: the window is alive for longer than what draws on it: the tests let go of that first.
            unsafe {
                instance
                    .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                        raw_display_handle: Some(RawDisplayHandle::Windows(WindowsDisplayHandle::new())),
                        raw_window_handle: RawWindowHandle::Win32(handle),
                    })
                    .unwrap()
            }
        }
    }

    impl Drop for Hidden {
        fn drop(&mut self) {
            // SAFETY: our own window, of this thread.
            unsafe { DestroyWindow(self.0 as _) };
        }
    }

    #[test]
    fn whats_behind_a_window_can_show_through_it() {
        let Some((instance, adapter, ..)) = made() else {
            return;
        };
        let window = Hidden::new();
        let can = window.surface(&instance).get_capabilities(&adapter);
        assert!(can.alpha_modes.contains(&wgpu::CompositeAlphaMode::PreMultiplied));
        assert_eq!(adapter.get_info().backend, wgpu::Backend::Dx12);
    }

    fn config(size: [u32; 2]) -> wgpu::SurfaceConfiguration {
        wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: wgpu::TextureFormat::Rgba8Unorm,
            color_space: Default::default(),
            width: size[0],
            height: size[1],
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: wgpu::CompositeAlphaMode::PreMultiplied,
            view_formats: vec![],
        }
    }

    type Drawn = (wgpu::Surface<'static>, wgpu::Device, wgpu::Queue);

    fn frame((surface, device, queue): &Drawn) {
        let texture = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            other => panic!("{other:?}"),
        };
        let view = texture.texture.create_view(&Default::default());
        let mut work = device.create_command_encoder(&Default::default());
        work.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        queue.submit([work.finish()]);
        queue.present(texture);
    }

    fn said(what: &str, mut took: Vec<Duration>) {
        took.sort_unstable();
        let at = |part: f64| took[((took.len() - 1) as f64 * part) as usize].as_secs_f64() * 1000.0;
        println!(
            "{what}: middle {:.2} ms, 95% {:.2} ms, most {:.2} ms",
            at(0.5),
            at(0.95),
            at(1.0)
        );
    }

    /// Two windows that nobody shows, each with a card of its own and then with one for both.
    #[test]
    #[ignore = "numbers to compare, and not something that's right or wrong"]
    fn how_fast_two_windows_are_on_one_card() {
        for (name, one) in [
            ("one each", false),
            ("one for both", true),
            ("one each", false),
            ("one for both", true),
        ] {
            let windows = [Hidden::new(), Hidden::new()];
            let began = Instant::now();
            let first = made().expect("a graphics card");
            let second = if one {
                first.clone()
            } else {
                made().expect("the same")
            };
            let drawn = [(&windows[0], first), (&windows[1], second)]
                .map(|(window, (instance, _, device, queue))| (window.surface(&instance), device, queue));
            println!(
                "{name}: ready in {:.1} ms",
                began.elapsed().as_secs_f64() * 1000.0
            );
            let mut took = Vec::new();
            for step in 0..120 {
                let at = Instant::now();
                drawn[0]
                    .0
                    .configure(&drawn[0].1, &config([1280 + step * 5, 720 + step * 3]));
                drawn[1].0.configure(&drawn[1].1, &config([432, 243]));
                frame(&drawn[0]);
                frame(&drawn[1]);
                took.push(at.elapsed());
            }
            said("  a size", took);
            let mut took = Vec::new();
            for _ in 0..300 {
                let at = Instant::now();
                frame(&drawn[0]);
                frame(&drawn[1]);
                took.push(at.elapsed());
            }
            said("  a frame", took);
        }
    }

    /// The app's window, made and never shown. `XOVE_DRAWING=own`: as it was, with a card that Slint makes for it.
    #[test]
    #[ignore = "numbers to compare, one way at a time"]
    fn how_fast_the_window_starts_and_draws() {
        let own = crate::setting("XOVE_DRAWING").is_some_and(|how| how == "own");
        let mut events = winit::event_loop::EventLoop::with_user_event();
        winit::platform::windows::EventLoopBuilderExtWindows::with_any_thread(&mut events, true);
        let began = Instant::now();
        let selector = slint::BackendSelector::new();
        let selector = if own {
            selector.require_d3d()
        } else {
            selector.require_wgpu_30(shared().expect("a graphics card"))
        };
        selector.with_winit_event_loop_builder(events).select().unwrap();
        let window = AppWindow::new().unwrap();
        let shown = window.as_weak();
        slint::spawn_local(async move {
            let window = shown.upgrade().unwrap();
            let under = window.window().winit_window().await.unwrap();
            assert_eq!(under.is_visible(), Some(false));
            println!(
                "own: {own}. Ready in {:.1} ms",
                began.elapsed().as_secs_f64() * 1000.0
            );
            window.window().take_snapshot().unwrap();
            println!(
                "  first picture in {:.1} ms",
                began.elapsed().as_secs_f64() * 1000.0
            );
            let mut took = Vec::new();
            for step in 0..60 {
                let at = Instant::now();
                window
                    .window()
                    .set_size(PhysicalSize::new(1280 + step * 10, 720 + step * 6));
                window.window().take_snapshot().unwrap();
                took.push(at.elapsed());
            }
            said("  a size", took);
            let mut took = Vec::new();
            for _ in 0..150 {
                let at = Instant::now();
                window.window().take_snapshot().unwrap();
                took.push(at.elapsed());
            }
            said("  a picture", took);
            let _ = slint::quit_event_loop();
        })
        .unwrap();
        slint::run_event_loop_until_quit().unwrap();
    }
}
