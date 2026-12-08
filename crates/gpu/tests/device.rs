//! The device's watch on a real device (skipped where there is no GPU): errors counted, never a
//! panic; a loss told, and a new device drawing the same frame (the pictures live on the CPU).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use tooncraft_engine::brush::BlendMode;
use tooncraft_engine::layered::Layered;
use tooncraft_engine::raster::{Raster, TILE};
use tooncraft_gpu::{ERRORS_TOLD, Frame, FrameLayer, Gpu, Renderer, UNMOVED, error_told, wgpu};

fn gpu() -> Option<Gpu> {
    match Gpu::headless() {
        Ok(g) => Some(g),
        Err(e) => {
            eprintln!("skipped: {e}");
            None
        }
    }
}

fn target(gpu: &Gpu, w: u32, h: u32) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test target"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

fn inked(w: u32, h: u32) -> Raster {
    let mut r = Raster::new(w, h);
    for y in 10..40 {
        for x in 20..70 {
            let tile = r.tile_mut(x / TILE, y / TILE).unwrap();
            let at = (((y % TILE) * TILE + x % TILE) * 4) as usize;
            tile.px[at..at + 4].copy_from_slice(&[200, 0, 0, 255]);
        }
    }
    r
}

fn frame(ink: &Raster) -> Frame<'_> {
    Frame {
        canvas: (ink.width(), ink.height()),
        paper: Some([1.0, 1.0, 1.0]),
        paper_infinite: false,
        layers: vec![Layered::One(FrameLayer {
            nested: None,
            id: 7,
            pixels: ink,
            opacity: 1.0,
            tint: None,
            transform: UNMOVED,
            nearest: false,
            blend: BlendMode::Normal,
        })],
        selection: None,
        revision: 1,
    }
}

/// Draws `ink` with a renderer of its own on `gpu` and reads the composite back.
fn drawn(gpu: &Gpu, ink: &Raster) -> Vec<u8> {
    let (w, h) = (ink.width(), ink.height());
    let mut r = Renderer::new(&gpu.device, wgpu::TextureFormat::Rgba8Unorm);
    let out = target(gpu, w, h);
    let view = out.create_view(&wgpu::TextureViewDescriptor::default());
    let cmds = r.render(&gpu.device, &gpu.queue, &frame(ink), &view, (w, h), UNMOVED, [0.0, 0.0, 0.0, 1.0]);
    gpu.queue.submit([cmds]);
    r.read_canvas(gpu).unwrap()
}

#[test]
fn a_devices_errors_are_counted_and_logged_never_a_panic() {
    let Some(gpu) = gpu() else { return };
    assert_eq!(gpu.watch.errors(), 0);
    // a texture past the device's largest: wgpu's own handler would panic here
    let side = gpu.device.limits().max_texture_dimension_2d + 1;
    for _ in 0..3 {
        let _ = target(&gpu, side, 4);
    }
    assert_eq!(gpu.watch.errors(), 3);
    assert!(!gpu.watch.is_lost());
    // the device still draws
    let ink = inked(96, 64);
    let px = drawn(&gpu, &ink);
    assert_eq!(&px[(20 * 96 + 30) * 4..][..4], &[200, 0, 0, 255]);
    assert_eq!(gpu.watch.errors(), 3);
}

#[test]
fn a_lost_device_is_told_and_a_new_one_draws_the_same_frame() {
    let Some(first) = gpu() else { return };
    let ink = inked(96, 64);
    let before = drawn(&first, &ink);
    let mut r = Renderer::new(&first.device, wgpu::TextureFormat::Rgba8Unorm);
    first.device.destroy();
    // the loss comes once the device has been looked at
    let _ = first.device.poll(wgpu::PollType::Poll);
    assert!(first.watch.is_lost());
    // drawing on it after is errors (logged), not a panic
    let out = target(&first, 96, 64);
    let view = out.create_view(&wgpu::TextureViewDescriptor::default());
    let cmds = r.render(&first.device, &first.queue, &frame(&ink), &view, (96, 64), UNMOVED, [0.0, 0.0, 0.0, 1.0]);
    first.queue.submit([cmds]);
    println!("{} errors drawing on the lost device", first.watch.errors());
    // a new device and renderer: every tile sent again, the same pixels
    let Some(second) = gpu() else { return };
    assert!(!second.watch.is_lost());
    assert_eq!(drawn(&second, &ink), before);
}

#[test]
fn the_first_errors_are_logged_one_by_one_then_at_each_doubling() {
    let told: Vec<u64> = (1..=300).filter(|&n| error_told(n)).collect();
    let mut wanted: Vec<u64> = (1..=ERRORS_TOLD).collect();
    wanted.extend([32, 64, 128, 256]);
    assert_eq!(told, wanted);
}

/// Headless devices made on threads of their own, as a test binary's tests and the app's exports
/// make theirs, and those threads ended: each made within a minute on the first's backend, and each
/// thread ended within a minute. Where Vulkan, Direct3D 12 or Metal has a GPU, the instance holds
/// no OpenGL: a thread that had NVIDIA's OpenGL driver loaded now and then never ended (the driver,
/// told of the thread's end, waited on a thread of its own), and a test run waiting on it hung.
#[test]
fn headless_devices_on_threads_that_end_hold_no_opengl_beside_another_backend() {
    use std::time::{Duration, Instant};
    let Some(first) = gpu() else { return };
    let backend = first.adapter.get_info().backend;
    if backend != wgpu::Backend::Gl {
        let gl = pollster::block_on(first.instance.enumerate_adapters(wgpu::Backends::GL));
        let names: Vec<String> = gl.iter().map(|a| a.get_info().name).collect();
        assert!(names.is_empty(), "a device on {backend:?} made beside OpenGL ({names:?})");
    }
    let started = Instant::now();
    let deadline = started + Duration::from_secs(60);
    let left = || deadline.saturating_duration_since(Instant::now());
    let (made_tx, made) = std::sync::mpsc::channel();
    let threads: Vec<_> = (0..16)
        .map(|_| {
            let tx = made_tx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(Gpu::headless().map(|g| g.adapter.get_info().backend));
            })
        })
        .collect();
    drop(made_tx);
    for n in 0..16 {
        let got = made.recv_timeout(left()).unwrap_or_else(|e| panic!("{n} of 16 made in a minute: {e}"));
        assert_eq!(got.unwrap(), backend);
    }
    // each thread ended (joined aside: a thread that never ends would hold this one for good)
    let (ended_tx, ended) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for t in threads {
            let _ = t.join();
        }
        let _ = ended_tx.send(());
    });
    assert!(ended.recv_timeout(left()).is_ok(), "the 16 threads didn't all end within a minute");
    eprintln!("16 headless devices on threads that ended, on {backend:?}: {:?}", started.elapsed());
}
