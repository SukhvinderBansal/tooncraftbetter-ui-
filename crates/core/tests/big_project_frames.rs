//! A large project drawn as the canvas draws it (on a GPU; skipped where there is none): moved,
//! zoomed and turned a step at a draw, and its frames stepped through, each draw timed.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::time::{Duration, Instant};

use tooncraft_core::Session;
use tooncraft_gpu::{Gpu, Renderer, wgpu};

const MB: u64 = 1 << 20;
/// The tester's tablet: all its memory, what was free, and what the app is meant to take.
const TOTAL: u64 = 3891 * MB;
const FREE: u64 = 1638 * MB;
const APP: u64 = 512 * MB;
/// The screen, in pixels.
const SCREEN: (u32, u32) = (1920, 1200);

/// The log's slow frames (what each took where), printed as they come.
struct SlowFrames;

impl log::Log for SlowFrames {
    fn enabled(&self, m: &log::Metadata<'_>) -> bool {
        m.level() <= log::Level::Warn
    }

    fn log(&self, r: &log::Record<'_>) {
        if self.enabled(r.metadata()) {
            println!("  [{}] {}", r.target(), r.args());
        }
    }

    fn flush(&self) {}
}

static SLOW: SlowFrames = SlowFrames;

/// Waits (10 s at most) until the current frame's pictures are all unpacked.
fn wait_for_frame(s: &Session) -> bool {
    let started = Instant::now();
    while !s.frame_pictures_ready() {
        if started.elapsed() > Duration::from_secs(10) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    true
}

/// The times' median and slowest, and their sum, ms.
fn stats(times: &[f64]) -> (f64, f64, f64) {
    let mut sorted = times.to_vec();
    sorted.sort_by(f64::total_cmp);
    let median = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
    (median, sorted.last().copied().unwrap_or(0.0), times.iter().sum())
}

/// The project file `TC_BIG_PROJECT` names (one kept outside the repository: a tester's own work)
/// opened as the tester's tablet would, then drawn as the canvas is: once, then moved, zoomed and
/// turned a step at each draw, then its first 48 frames one at a time (each frame's pictures
/// waited for, then drawn); each draw's time (gathered, made, sent and drawn on the GPU, waited
/// for) printed as the median and the slowest. `TC_BIG_PROJECT=… cargo test -p tooncraft-core
/// --test big_project_frames -- --ignored --nocapture`.
#[test]
#[ignore]
fn the_named_project_draws_in_time() {
    let Ok(path) = std::env::var("TC_BIG_PROJECT") else { return };
    let gpu = match Gpu::headless() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("skipped: {e}");
            return;
        }
    };
    let _ = log::set_logger(&SLOW).map(|()| log::set_max_level(log::LevelFilter::Warn));
    let s = Session::new();
    s.set_memory(TOTAL, FREE, APP);
    let (w, h) = SCREEN;
    s.set_viewport(w as f32, h as f32, 2.0, 100.0, 100.0, 100.0, 120.0);
    let started = Instant::now();
    s.open_project(path).unwrap();
    assert!(wait_for_frame(&s));
    println!("opened in {:.1} s", started.elapsed().as_secs_f64());
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("screen"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = Renderer::new(&gpu.device, format);
    let mut draw = || {
        let started = Instant::now();
        let commands = s.render(&mut renderer, &gpu.device, &gpu.queue, &view, SCREEN);
        gpu.queue.submit([commands]);
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        started.elapsed().as_secs_f64() * 1000.0
    };
    let first = draw();
    let again = draw();
    println!("the first draw: {first:.1} ms; the same again: {again:.1} ms");
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let report = |what: &str, times: &[f64]| {
        let (median, slowest, sum) = stats(times);
        println!("{what}: {} draws, median {median:.1} ms, slowest {slowest:.1} ms, {sum:.0} ms in all", times.len());
    };
    let moved: Vec<f64> = (0..60)
        .map(|_| {
            s.move_view(cx, cy, 9.0, 4.0, 1.0, 0.0);
            draw()
        })
        .collect();
    report("moved 10 pixels a draw", &moved);
    let zoomed: Vec<f64> = (0..60)
        .map(|i| {
            s.move_view(cx, cy, 0.0, 0.0, if i < 30 { 1.03 } else { 1.0 / 1.03 }, 0.0);
            draw()
        })
        .collect();
    report("zoomed 3 % a draw", &zoomed);
    let turned: Vec<f64> = (0..60)
        .map(|_| {
            s.move_view(cx, cy, 0.0, 0.0, 1.0, 0.02);
            draw()
        })
        .collect();
    report("turned 1.1° a draw", &turned);
    let frames: Vec<f64> = (2..=49)
        .map(|frame| {
            s.go_to_frame(frame);
            assert!(wait_for_frame(&s), "frame {frame}");
            draw()
        })
        .collect();
    report("frames 2 to 49, one a draw", &frames);
    let each: Vec<String> = frames.iter().map(|t| format!("{t:.0}")).collect();
    println!("  each, ms: {}", each.join(" "));
}
