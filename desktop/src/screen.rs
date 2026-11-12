//! The window's surface and its device: each frame egui draws the interface, here only the canvas
//! where the core's session places it.

use std::sync::Arc;
use std::time::Duration;

use tooncraft_core::Session;
use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

/// Around the canvas (a placeholder until the reference is measured).
const SURROUND: egui::Color32 = egui::Color32::from_rgb(0x1C, 0x1C, 0x1E);
/// A new canvas's paper (a placeholder until the reference is measured).
const PAPER: egui::Color32 = egui::Color32::WHITE;

pub struct Screen {
    pub window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    /// None while the window has no size (minimised) or the GPU refused it.
    config: Option<wgpu::SurfaceConfiguration>,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pub egui: egui_winit::State,
    /// Made for the surface's format.
    renderer: egui_wgpu::Renderer,
    format: wgpu::TextureFormat,
}

impl Screen {
    pub fn new(window: Arc<Window>, display: &OwnedDisplayHandle) -> Result<Screen, String> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(Box::new(display.clone())));
        let surface = instance.create_surface(Arc::clone(&window)).map_err(|e| format!("the window's surface: {e}"))?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: Some(&surface),
            apply_limit_buckets: false,
        }))
        .map_err(|e| format!("no GPU: {e}"))?;
        let info = adapter.get_info();
        log::info!("GPU: {} ({:?})", info.name, info.backend);
        let (device, queue) = pollster::block_on(
            adapter.request_device(&wgpu::DeviceDescriptor { label: Some("tooncraft"), ..Default::default() }),
        )
        .map_err(|e| format!("the GPU's device: {e}"))?;
        let size = window.inner_size();
        let config = configure(&adapter, &device, &surface, size.width, size.height);
        let format = config.as_ref().map_or(wgpu::TextureFormat::Bgra8Unorm, |c| c.format);
        let renderer = egui_wgpu::Renderer::new(&device, format, egui_wgpu::RendererOptions::default());
        let egui = egui_winit::State::new(
            egui::Context::default(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            window.theme(),
            usize::try_from(device.limits().max_texture_dimension_2d).ok(),
        );
        Ok(Screen { window, surface, config, adapter, device, queue, egui, renderer, format })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.config = configure(&self.adapter, &self.device, &self.surface, width, height);
        if let Some(format) = self.config.as_ref().map(|c| c.format).filter(|f| *f != self.format) {
            self.format = format;
            self.renderer = egui_wgpu::Renderer::new(&self.device, format, egui_wgpu::RendererOptions::default());
        }
    }

    /// Runs the interface over `session` and shows it.
    pub fn frame(&mut self, session: &Session) {
        let raw = self.egui.take_egui_input(&self.window);
        let output = self.egui.egui_ctx().clone().run_ui(raw, |ui| canvas_screen(ui, session));
        self.draw(output);
    }

    fn draw(&mut self, output: egui::FullOutput) {
        let egui::FullOutput { platform_output, mut textures_delta, shapes, pixels_per_point, viewport_output } =
            output;
        self.egui.handle_platform_output(&self.window, platform_output);
        let (device, queue) = (&self.device, &self.queue);
        for (id, deltas) in std::mem::take(&mut textures_delta.set) {
            for delta in &deltas {
                self.renderer.update_texture(device, queue, id, delta);
            }
        }
        for id in std::mem::take(&mut textures_delta.free) {
            self.renderer.free_texture(&id);
        }
        let Some(config) = self.config.as_ref() else { return };
        let size = (config.width, config.height);
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.resize(size.0, size.1);
                self.window.request_redraw();
                return;
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => return,
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let (device, queue) = (&self.device, &self.queue);
        let jobs = self.egui.egui_ctx().tessellate(shapes, pixels_per_point);
        let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: [size.0, size.1], pixels_per_point };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("interface") });
        let uploads = self.renderer.update_buffers(device, queue, &mut encoder, &jobs, &screen);
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("interface"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.renderer.render(&mut pass.forget_lifetime(), &jobs, &screen);
        }
        queue.submit(uploads.into_iter().chain([encoder.finish()]));
        self.window.pre_present_notify();
        queue.present(frame);
        // the interface asked for another frame at once (an animation running)
        let again = viewport_output.get(&egui::ViewportId::ROOT).is_some_and(|v| v.repaint_delay == Duration::ZERO);
        if again {
            self.window.request_redraw();
        }
    }
}

/// The canvas screen: the surround, and the canvas where the session places it in the window.
fn canvas_screen(ui: &mut egui::Ui, session: &Session) {
    let view = ui.max_rect();
    let painter = ui.painter();
    painter.rect_filled(view, 0, SURROUND);
    let p = session.placement_in(view.width(), view.height());
    let canvas = egui::Rect::from_min_size(view.min + egui::vec2(p.x, p.y), egui::vec2(p.width, p.height));
    painter.rect_filled(canvas, 0, PAPER);
}

/// Sets the surface up for a window of `width` by `height` pixels: none while it has no size.
fn configure(
    adapter: &wgpu::Adapter,
    device: &wgpu::Device,
    surface: &wgpu::Surface<'_>,
    width: u32,
    height: u32,
) -> Option<wgpu::SurfaceConfiguration> {
    if width == 0 || height == 0 {
        return None;
    }
    let caps = surface.get_capabilities(adapter);
    // egui draws in gamma space: a format that isn't sRGB shows its colours as given
    let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).or_else(|| caps.formats.first().copied())?;
    let mut config = surface.get_default_config(adapter, width, height)?;
    config.format = format;
    config.view_formats = Vec::new();
    config.present_mode = wgpu::PresentMode::Fifo;
    surface.configure(device, &config);
    Some(config)
}
