//! The display check before a device's first frame (see `Renderer::check_display`), on this
//! machine's GPU and on OpenGL (ES) where it is to be had: the canvas shows, the frames after the
//! check are drawn as they would be without it, and a display made to draw nothing is found.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::sync::Arc;
use std::time::Duration;

use tooncraft_engine::brush::BlendMode;
use tooncraft_engine::layered::Layered;
use tooncraft_engine::raster::{Raster, TILE};
use tooncraft_gpu::{DisplayCheck, Frame, FrameLayer, Gpu, Renderer, UNMOVED, read_texture, wgpu};

mod opengl_thread;

/// The longest the check may take on a PC's GPU (a first frame waits on it once a device).
const CHECK_TAKES_AT_MOST: Duration = Duration::from_millis(500);

fn fill(r: &mut Raster, x0: u32, y0: u32, x1: u32, y1: u32, px: [u8; 4]) {
    for y in y0..y1 {
        for x in x0..x1 {
            let tile = r.tile_mut(x / TILE, y / TILE).unwrap();
            let at = (((y % TILE) * TILE + x % TILE) * 4) as usize;
            tile.px[at..at + 4].copy_from_slice(&px);
        }
    }
}

/// A frame of a project (white paper, a black square on it) drawn with `r` onto a target of its
/// format, 80 × 60, the canvas shown at its own size from (10, 5): the target read back.
fn drawn(gpu: &Gpu, r: &mut Renderer, ink: &Raster) -> Vec<u8> {
    let frame = Frame {
        canvas: (ink.width(), ink.height()),
        paper: Some([1.0, 1.0, 1.0]),
        paper_infinite: false,
        layers: vec![Layered::One(FrameLayer {
            nested: None,
            id: 1,
            pixels: ink,
            opacity: 1.0,
            tint: None,
            transform: UNMOVED,
            nearest: false,
            blend: BlendMode::Normal,
        })],
        selection: None,
        revision: 1,
    };
    let (w, h) = (80, 60);
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: r.format(),
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let view_map = [1.0, 0.0, 0.0, 1.0, 10.0, 5.0];
    let commands = r.render(&gpu.device, &gpu.queue, &frame, &view, (w, h), view_map, [0.2, 0.2, 0.2, 1.0]);
    gpu.queue.submit([commands]);
    read_texture(gpu, &target, w, h).unwrap()
}

/// On `gpu`, for each format a window takes that it can draw into: the check finds the canvas
/// shown, quickly; the frame after it is the frame a renderer that never checked draws; and a
/// display made to draw nothing is found blank, the frames still drawn.
fn checks_on(gpu: &Gpu) {
    let info = gpu.adapter.get_info();
    let mut ink = Raster::new(40, 30);
    fill(&mut ink, 5, 5, 15, 15, [0, 0, 0, 255]);
    for format in [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Bgra8Unorm] {
        let features = gpu.adapter.get_texture_format_features(format);
        if !features.allowed_usages.contains(wgpu::TextureUsages::RENDER_ATTACHMENT) {
            eprintln!("{:?} ({}): {format:?} isn't drawn into here", info.backend, info.name);
            continue;
        }
        let mut checked = Renderer::new(&gpu.device, format);
        let (check, took) = checked.check_display(gpu);
        println!("{:?} ({}), {format:?}: {check:?} in {:.1} ms", info.backend, info.name, took.as_secs_f64() * 1e3);
        assert_eq!(check, DisplayCheck::Shows, "{format:?} on {:?}", info.backend);
        assert!(took <= CHECK_TAKES_AT_MOST, "the check took {took:?}");
        // the first real frame after the check, as one never checked draws it
        let after = drawn(gpu, &mut checked, &ink);
        let unchecked = drawn(gpu, &mut Renderer::new(&gpu.device, format), &ink);
        assert!(after == unchecked, "the frame after the check differs ({format:?} on {:?})", info.backend);
        // (the ink black and the paper white where the frame puts them, the surround round it)
        let px = |x: u32, y: u32| after[((y * 80 + x) * 4) as usize..][..4].to_vec();
        assert_eq!(px(20, 15)[..3], [0, 0, 0], "the ink");
        assert_eq!(px(40, 25)[..3], [255, 255, 255], "the paper");
        assert_eq!(px(70, 50)[..3], [51, 51, 51], "the surround");
        // a display that draws nothing, found so; the check again after, the canvas shown
        checked.emulate_blank_display(true);
        assert_eq!(checked.check_display(gpu).0, DisplayCheck::Blank);
        assert!(drawn(gpu, &mut checked, &ink) == unchecked, "frames drawn as before");
        checked.emulate_blank_display(false);
        assert_eq!(checked.check_display(gpu).0, DisplayCheck::Shows);
    }
}

#[test]
fn the_display_check_finds_the_canvas_shown_and_changes_no_frame() {
    let gpu = match Gpu::headless() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("skipped: {e}");
            return;
        }
    };
    gpu.device.on_uncaptured_error(Arc::new(|e| panic!("GPU error: {e}")));
    checks_on(&gpu);
}

/// The same on OpenGL (ES), the way a phone's canvas falls back to (see the core's
/// `canvas_trouble`), on the lasting thread of [`opengl_thread`].
#[test]
fn the_display_check_on_opengl_finds_the_canvas_shown_and_changes_no_frame() {
    opengl_thread::on_lasting_thread(|| {
        let gl = match Gpu::headless_on(wgpu::Backends::GL) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("skipped: no OpenGL ({e})");
                return;
            }
        };
        gl.device.on_uncaptured_error(Arc::new(|e| panic!("GPU error on OpenGL: {e}")));
        assert_eq!(gl.adapter.get_info().backend, wgpu::Backend::Gl);
        checks_on(&gl);
    });
}
