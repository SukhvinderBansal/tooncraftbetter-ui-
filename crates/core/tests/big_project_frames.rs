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

/// FNV-1a over `bytes`, from `h`.
fn fnv(mut h: u64, bytes: &[u8]) -> u64 {
    for b in bytes {
        h = (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3);
    }
    h
}

const FNV_START: u64 = 0xcbf2_9ce4_8422_2325;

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
    // the screen read back, hashed (the rows 256-byte aligned: 1920 × 4 is)
    let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: u64::from(w) * u64::from(h) * 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let screen_hash = || {
        let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        enc.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        gpu.queue.submit([enc.finish()]);
        let slice = readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let mapped = slice.get_mapped_range().unwrap();
        let hash = fnv(FNV_START, &mapped);
        drop(mapped);
        readback.unmap();
        hash
    };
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
    let mut held = Vec::new();
    let mut hashes = Vec::new();
    let mut memory = Vec::new();
    let frames: Vec<f64> = (2..=49)
        .map(|frame| {
            s.go_to_frame(frame);
            assert!(wait_for_frame(&s), "frame {frame}");
            let took = draw();
            held.push(s.last_frame_times().held.as_secs_f64() * 1000.0);
            hashes.push(screen_hash());
            memory.push(s.symbol_frames_memory());
            took
        })
        .collect();
    report("frames 2 to 49, one a draw", &frames);
    let each: Vec<String> = frames.iter().map(|t| format!("{t:.0}")).collect();
    println!("  each, ms: {}", each.join(" "));
    report("  of which holding the session", &held);
    let all = hashes.iter().fold(FNV_START, |h, x| fnv(h, &x.to_le_bytes()));
    println!("  the screens' hash, frames 2 to 49: {all:016x}");
    let mb = |b: u64| b as f64 / MB as f64;
    let peak = memory.iter().map(|m| m.peak).max().unwrap_or(0);
    let steady: Vec<f64> = memory.iter().map(|m| mb(m.bytes)).collect();
    let once: Vec<f64> = memory.iter().map(|m| mb(m.once)).collect();
    let (lo, hi) = (steady.iter().copied().fold(f64::MAX, f64::min), steady.iter().copied().fold(0.0, f64::max));
    let (olo, ohi) = (once.iter().copied().fold(f64::MAX, f64::min), once.iter().copied().fold(0.0, f64::max));
    println!(
        "  symbols' frames kept between frames: {lo:.0}–{hi:.0} MB counted ({olo:.0}–{ohi:.0} MB with shared tiles once),          {} frames at most; the most counted while a frame was made: {:.0} MB",
        memory.iter().map(|m| m.frames).max().unwrap_or(0),
        mb(peak)
    );
}

/// The named project's scene drawn on the processor as an export draws it, frame after frame (its
/// symbols' frames kept between frames, as the canvas keeps them), each frame hashed and timed: the
/// same file gives the same hashes while what is drawn doesn't change. `TC_BIG_PROJECT=… cargo
/// test -p tooncraft-core --test big_project_frames -- --ignored --nocapture drawn_alike`.
#[test]
#[ignore]
fn the_named_projects_frames_are_drawn_alike() {
    use tooncraft_engine::effects::render as fx;
    use tooncraft_engine::export::render::{self, Resampling};
    let Ok(path) = std::env::var("TC_BIG_PROJECT") else { return };
    let mut p = tooncraft_engine::projfile::read_path(std::path::Path::new(&path)).unwrap().project;
    let canvas = (p.width, p.height);
    let cap = fx::cap(fx::DEFAULT_QUALITY);
    let mut pictures = p.waiting_pictures();
    let (mut all, mut times) = (FNV_START, Vec::new());
    for frame in 1..=49 {
        let started = Instant::now();
        p.show_symbols(0, None, frame, &mut pictures);
        let px = render::frame(&p.scenes[0], &p.file, frame, canvas, canvas.0, canvas.1, Resampling::Standard, cap);
        times.push(started.elapsed().as_secs_f64() * 1000.0);
        let h = fnv(FNV_START, &px);
        all = fnv(all, &h.to_le_bytes());
        print!("{frame}:{:08x} ", h >> 32);
    }
    println!();
    let (median, slowest, sum) = stats(&times);
    println!(
        "frames 1 to 49 drawn on the processor: median {median:.0} ms, slowest {slowest:.0} ms, {sum:.0} ms in all; hash {all:016x}"
    );
}
