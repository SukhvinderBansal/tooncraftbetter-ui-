//! A frame of the interface drawn without a window, to a PNG, for comparing with the reference:
//! `tooncraft --snapshot out.png [WIDTHxHEIGHT] [SCALE] [fresh|expanded|drawn]`. Sizes in interface
//! units; the picture is SCALE pixels per unit (2 by default).

use tooncraft_core::gpu::{Gpu, Renderer, read_texture, wgpu};
use tooncraft_core::{Phase, PointerEvent, PointerKind, Session};

use crate::ui::{self, UiState};

pub fn run(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("--snapshot needs a file to write")?;
    let (w, h) = args
        .get(1)
        .and_then(|s| s.split_once('x'))
        .and_then(|(a, b)| Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?)))
        .unwrap_or((744.0, 1133.0));
    let scale: f32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(2.0);
    let scene = args.get(3).map_or("fresh", String::as_str);
    let gpu = Gpu::headless()?;
    let session = Session::new();
    let ctx = egui::Context::default();
    ui::install_fonts(&ctx);
    // the drawn scene shows the sliders' labels too
    let mut state = UiState::default();
    state.labels = scene == "drawn" || scene.starts_with("layers") || scene == "properties";
    state.layers_open = scene.starts_with("layers") || scene == "properties";
    state.properties_open = scene == "properties";
    let (pw, ph) = ((w * scale).round() as u32, (h * scale).round() as u32);
    // each frame a second later, so anything fading in has finished
    let clock = std::cell::Cell::new(0.0f64);
    let input = || {
        clock.set(clock.get() + 1.0);
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
            time: Some(clock.get()),
            ..Default::default()
        };
        if let Some(v) = raw.viewports.get_mut(&egui::ViewportId::ROOT) {
            v.native_pixels_per_point = Some(scale);
        }
        raw
    };
    // the first frame lays the interface out (and tells the session its screen)
    let mut textures = egui::TexturesDelta::default();
    textures.append(ctx.run_ui(input(), |ui| ui::editor(ui, &session, &mut state)).textures_delta);
    stage(&session, scene, (pw as f32, ph as f32));
    if scene == "layers-menu" {
        state.layer_menu = Some((0, 175.0));
    }
    let header = h - tooncraft_core::chrome::timeline_height(2, true);
    match scene {
        "rowmenu" => {
            state.popover = Some(crate::ui::Popover::RowMenu);
            state.menu_row = 0;
            state.popover_anchor = egui::pos2(110.0, header + 80.0);
        }
        "drawingmenu" => {
            state.popover = Some(crate::ui::Popover::DrawingMenu);
            state.popover_anchor = egui::pos2(220.0 + 1.0 + 3.0 * 80.0 + 39.5, header + 80.0);
        }
        "scenes" => {
            state.popover = Some(crate::ui::Popover::Scenes);
            state.popover_anchor = egui::pos2(531.0, header);
        }
        _ => {}
    }
    if scene == "colour" {
        session.set_colour_hsv(195.0, 0.6, 0.85);
        state.popover = Some(crate::ui::Popover::Colour);
        state.popover_anchor = egui::pos2(w - 25.0, 75.0);
    }
    if scene == "onion" || scene == "loop" {
        // over the expanded timeline of one layer (and the paper's row)
        let header = h - tooncraft_core::chrome::timeline_height(2, true);
        let x = if scene == "onion" { 173.5 } else { 223.5 };
        state.popover = Some(if scene == "onion" { crate::ui::Popover::Onion } else { crate::ui::Popover::Loop });
        state.popover_anchor = egui::pos2(x, header);
    }
    textures.append(ctx.run_ui(input(), |ui| ui::editor(ui, &session, &mut state)).textures_delta);
    let mut output = ctx.run_ui(input(), |ui| ui::editor(ui, &session, &mut state));
    textures.append(std::mem::take(&mut output.textures_delta));

    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("snapshot"),
        size: wgpu::Extent3d { width: pw, height: ph, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let mut canvas = Renderer::new(&gpu.device, format);
    let canvas_cmds = session.render(&mut canvas, &gpu.device, &gpu.queue, &view, (pw, ph));
    let mut renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
    for (id, deltas) in &textures.set {
        for delta in deltas {
            renderer.update_texture(&gpu.device, &gpu.queue, *id, delta);
        }
    }
    textures.clear();
    let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
    let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: [pw, ph], pixels_per_point: output.pixels_per_point };
    let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("snapshot") });
    let uploads = renderer.update_buffers(&gpu.device, &gpu.queue, &mut encoder, &jobs, &screen);
    {
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("snapshot"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        renderer.render(&mut pass.forget_lifetime(), &jobs, &screen);
    }
    gpu.queue.submit([canvas_cmds].into_iter().chain(uploads).chain([encoder.finish()]));
    let pixels = read_texture(&gpu, &target, pw, ph)?;
    let file = std::fs::File::create(path).map_err(|e| format!("{path}: {e}"))?;
    let mut png = png::Encoder::new(std::io::BufWriter::new(file), pw, ph);
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    let mut writer = png.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&pixels).map_err(|e| e.to_string())?;
    log::info!("snapshot {pw}×{ph} written to {path}");
    Ok(())
}

/// Sets the project up for a scene: `expanded` opens the timeline; `drawn` draws a few frames and
/// turns the onion skin on.
fn stage(session: &Session, scene: &str, screen: (f32, f32)) {
    if scene == "fresh" {
        return;
    }
    session.set_timeline_expanded(true);
    if !["drawn", "onion", "loop", "colour", "rowmenu", "drawingmenu", "scenes"].contains(&scene)
        && !scene.starts_with("layers")
    {
        return;
    }
    let (w, h) = screen;
    let stroke = |x0: f32, y0: f32, x1: f32, y1: f32| {
        for (i, phase) in [Phase::Down, Phase::Move, Phase::Move, Phase::Up].into_iter().enumerate() {
            let t = i as f32 / 3.0;
            let (x, y) = (x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
            session.pointer(PointerEvent {
                id: 1,
                phase,
                kind: PointerKind::Pen,
                x,
                y,
                pressure: 0.8,
                radius: 0.0,
                time: 0.0,
            });
        }
    };
    for i in 0..3 {
        let dx = i as f32 * w * 0.06;
        stroke(w * 0.35 + dx, h * 0.38, w * 0.55 + dx, h * 0.44);
        session.add_drawing();
    }
    stroke(w * 0.5, h * 0.36, w * 0.7, h * 0.45);
    if scene.starts_with("layers") || scene == "properties" {
        session.add_drawing_layer();
        stroke(w * 0.4, h * 0.42, w * 0.6, h * 0.4);
    } else {
        session.set_onion_skin(true);
    }
}
