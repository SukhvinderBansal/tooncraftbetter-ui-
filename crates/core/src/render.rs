//! The render thread (Android): owns the window's surface and draws a frame whenever what the
//! canvas shows changes, the window's size changes, or it is told to stop; and every 16 ms while
//! a selection's hatching moves.

use std::sync::Arc;
use std::time::Duration;

use ndk::native_window::NativeWindow;
use tooncraft_gpu::{Gpu, Renderer, wgpu};

use crate::Shared;

pub(crate) fn run(shared: Arc<Shared>, window: NativeWindow) {
    let instance = wgpu::Instance::default();
    let surface = match crate::window::create_surface(&instance, &window) {
        Ok(s) => s,
        Err(e) => {
            log::error!("the window's surface: {e}");
            return;
        }
    };
    let gpu = match Gpu::for_surface(instance, &surface) {
        Ok(g) => g,
        Err(e) => {
            log::error!("{e}");
            return;
        }
    };
    let mut renderer: Option<Renderer> = None;
    let mut config: Option<wgpu::SurfaceConfiguration> = None;
    loop {
        let (size, reconfigure) = {
            let mut st = shared.state.lock();
            while !st.stop && !st.reconfigure && st.drawn == st.editor.revision() {
                if st.editor.has_selection() {
                    shared.wake.wait_for(&mut st, Duration::from_millis(16));
                    break;
                }
                shared.wake.wait(&mut st);
            }
            if st.stop {
                break;
            }
            (st.window_size, std::mem::replace(&mut st.reconfigure, false))
        };
        if reconfigure || config.is_none() {
            config = configure(&gpu, &surface, size);
            if let Some(c) = config.as_ref()
                && renderer.as_ref().is_none_or(|r| r.format() != c.format)
            {
                renderer = Some(Renderer::new(&gpu.device, c.format));
            }
        }
        let (Some(c), Some(r)) = (config.as_ref(), renderer.as_mut()) else {
            std::thread::sleep(Duration::from_millis(16));
            continue;
        };
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) => f,
            wgpu::CurrentSurfaceTexture::Suboptimal(f) => {
                shared.state.lock().reconfigure = true;
                f
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                shared.state.lock().reconfigure = true;
                std::thread::sleep(Duration::from_millis(4));
                continue;
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => {
                std::thread::sleep(Duration::from_millis(4));
                continue;
            }
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let commands = {
            let mut st = shared.state.lock();
            if st.window_size != size {
                continue;
            }
            st.drawn = st.editor.revision();
            let time = shared.started.elapsed().as_secs_f32();
            r.set_background_grid(crate::appearance::background_grid(&st));
            crate::draw(&mut st.editor, r, &gpu.device, &gpu.queue, &view, (c.width, c.height), time)
        };
        gpu.queue.submit([commands]);
        gpu.queue.present(frame);
    }
    drop(surface);
    drop(window);
}

/// Sets the surface up for `size` pixels in a format that isn't sRGB (the canvas's colours are
/// sent as they are), or none while the GPU refuses it.
fn configure(gpu: &Gpu, surface: &wgpu::Surface<'_>, size: (u32, u32)) -> Option<wgpu::SurfaceConfiguration> {
    let caps = surface.get_capabilities(&gpu.adapter);
    let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).or_else(|| caps.formats.first().copied())?;
    let mut config = surface.get_default_config(&gpu.adapter, size.0.max(1), size.1.max(1))?;
    config.format = format;
    config.view_formats = Vec::new();
    config.present_mode = wgpu::PresentMode::Fifo;
    if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
        config.alpha_mode = wgpu::CompositeAlphaMode::Opaque;
    }
    surface.configure(&gpu.device, &config);
    Some(config)
}
