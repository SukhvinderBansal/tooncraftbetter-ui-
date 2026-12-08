//! What a project takes of an 8 GB tablet's memory as it is worked on, and what is left of it once
//! the app is out of sight: a 1920 × 1080 project of four rows over 200 frames (251 pictures, one
//! row blurred, a minute of sound) is opened as the tablet would open it, stepped through, drawn
//! on, saved and exported, the heap and the GPU's textures counted at each step; then the app
//! leaves the screen (its renderer goes, the system says it is short of memory) and what it holds
//! must come down to a small share, nothing lost: back in front the same frames are drawn the
//! same, the strokes can be undone, and a second session opening the file (the app ended by the
//! system and started again) finds the work and the frame it was left on.
//!
//! Its own test binary: the heap is counted by an allocator of its own (off Android, where the
//! app counts it itself), every thread's. `-- --nocapture` prints the table.

// The counting allocator hands each request to the system's.
#![allow(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::time::{Duration, Instant};

use tooncraft_core::memory_held::MemoryHeld;
use tooncraft_core::touch::{Phase, PointerEvent, PointerKind};
use tooncraft_core::{ExportControl, ExportJobKind, ExportTab, Session};
use tooncraft_engine::audio::{Pcm, Sound, SoundType, wav};
use tooncraft_engine::effects::{self, Effect};
use tooncraft_engine::project::Project;
use tooncraft_engine::projfile::{self, EditState};
use tooncraft_engine::raster::Raster;
use tooncraft_gpu::{Gpu, Renderer, wgpu};

#[cfg(not(target_os = "android"))]
mod counted_heap {
    use std::alloc::{GlobalAlloc, Layout, System};

    struct Counted;

    // SAFETY: each call is the system allocator's own, with the caller's arguments; only a count
    // is kept beside it.
    unsafe impl GlobalAlloc for Counted {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            // SAFETY: as the caller promises for `layout`.
            let p = unsafe { System.alloc(layout) };
            if !p.is_null() {
                tooncraft_engine::memory::heap_took(layout.size());
            }
            p
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            // SAFETY: as the caller promises for `layout`.
            let p = unsafe { System.alloc_zeroed(layout) };
            if !p.is_null() {
                tooncraft_engine::memory::heap_took(layout.size());
            }
            p
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            // SAFETY: `ptr` came from this allocator with `layout`, as the caller promises.
            unsafe { System.dealloc(ptr, layout) };
            tooncraft_engine::memory::heap_gave(layout.size());
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            // SAFETY: as the caller promises for `ptr`, `layout` and `new_size`.
            let p = unsafe { System.realloc(ptr, layout, new_size) };
            if !p.is_null() {
                tooncraft_engine::memory::heap_gave(layout.size());
                tooncraft_engine::memory::heap_took(new_size);
            }
            p
        }
    }

    #[global_allocator]
    static COUNTED: Counted = Counted;
}

const MB: u64 = 1 << 20;
/// The tablet the system ended the app on: all its memory, what was free, and what the app is
/// meant to take.
const TOTAL: u64 = 7686 * MB;
const FREE: u64 = 3400 * MB;
const APP: u64 = 512 * MB;
/// The screen, in pixels (its rows 256-byte aligned for the readback).
const SCREEN: (u32, u32) = (1920, 1200);
const CANVAS: (u32, u32) = (1920, 1080);
const FRAMES: u32 = 200;
/// The strokes drawn, each on another frame.
const STROKES: u32 = 40;
/// The frames exported as a movie.
const EXPORTED: u32 = 48;
/// The frames exported as pictures.
const PICTURES: u32 = 8;
/// The most the session's heap may hold in the background beside what must stay.
const OTHER_LEFT: u64 = 64 * MB;
/// The most picture tiles may take in the background: those drawn on this session are backed by
/// the save's packed bytes and let go of like the file's own (87 MB stayed before).
const DRAWN_LEFT: u64 = 16 * MB;
/// The most an export may leave the GPU holding once it is over, beyond what it held before.
const EXPORT_LEFT: u64 = 16 * MB;
/// How long the project is played, seconds.
const PLAYED: u64 = 5;

/// A picture of the canvas's size with a disc of whole tiles on it, placed and coloured by `seed`
/// (every tile's pixels its own); `whole`: every tile painted.
fn painted(seed: u32, whole: bool) -> Raster {
    let (w, h) = CANVAS;
    let mut r = Raster::new(w, h);
    let (cx, cy) = (w as f32 * (0.25 + 0.005 * (seed % 100) as f32), h as f32 * (0.3 + 0.004 * (seed % 97) as f32));
    let radius = h as f32 * 0.33;
    let (cols, rows) = r.grid();
    for ty in 0..rows {
        for tx in 0..cols {
            let (x, y) = ((tx * 64 + 32) as f32, (ty * 64 + 32) as f32);
            if !whole && ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() > radius {
                continue;
            }
            let Some(t) = r.tile_mut(tx, ty) else { continue };
            let (a, b) = ((seed * 47 + tx * 13) as u8, (seed * 91 + ty * 29) as u8);
            for (i, px) in t.px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                *px = [a, b, (i % 251) as u8, 255];
            }
        }
    }
    r.drop_clear_tiles();
    r
}

/// The project: a background held all through, two rows of a picture every two frames, a blurred
/// row of a picture every four, and a minute of sound.
fn project() -> Project {
    let mut p = Project::new("memory", CANVAS.0, CANVAS.1, 24);
    let mut rows = Vec::new();
    let mut seed = 0;
    for (name, each, blurred) in [("Blurred", 4, true), ("Line B", 2, false), ("Line A", 2, false)] {
        let mut row = p.new_animation_layer(name);
        let mut drawings = Vec::new();
        for start in (1..=FRAMES).step_by(each as usize) {
            let mut d = p.new_drawing(start, each);
            seed += 1;
            d.layers[0].pixels = painted(seed, false);
            drawings.push(d);
        }
        row.drawings = drawings;
        if blurred {
            row.effects.push(Effect::new(p.new_id(), effects::GAUSSIAN_BLUR));
        }
        rows.push(row);
    }
    let mut back = p.new_animation_layer("Background");
    let mut d = p.new_drawing(1, FRAMES);
    d.layers[0].pixels = painted(1000, true);
    back.drawings = vec![d];
    rows.push(back);
    p.scenes[0].layers = rows;
    let samples: Vec<i16> = (0..44_100u64 * 2 * 60).map(|i| ((i * 7919) % 20_011) as i16 - 10_005).collect();
    let song = wav::encode(&Pcm::new(44_100, 2, samples));
    let id = p.new_id();
    p.sounds.push(Sound::new(id, "Song", SoundType::Wav, song));
    p
}

/// Waits (60 s at most) until the current frame's pictures are all there to draw it whole.
fn wait_for_frame(s: &Session) -> bool {
    let started = Instant::now();
    while !s.frame_pictures_ready() {
        if started.elapsed() > Duration::from_secs(60) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    true
}

/// FNV-1a over `bytes`.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// One screen drawn by a session: its renderer (within the tablet's budgets), target and a buffer
/// to read it back in.
struct Screen {
    renderer: Renderer,
    target: wgpu::Texture,
    readback: wgpu::Buffer,
}

impl Screen {
    fn new(gpu: &Gpu) -> Screen {
        let (w, h) = SCREEN;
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
        let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: u64::from(w) * u64::from(h) * 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut renderer = Renderer::new(&gpu.device, format);
        renderer.set_budgets(tooncraft_gpu::budgets_for(Some(TOTAL), Some(FREE)));
        Screen { renderer, target, readback }
    }

    /// `s`'s canvas at `frame`, drawn until it shows everything, read back and hashed.
    fn frame(&mut self, gpu: &Gpu, s: &Session, frame: u32) -> u64 {
        s.go_to_frame(frame);
        assert!(wait_for_frame(s), "frame {frame}");
        let mut out = self.draw(gpu, s);
        // (100 draws at most)
        for _ in 0..100 {
            if s.frame_drawn_whole() && s.frame_pictures_ready() {
                break;
            }
            assert!(wait_for_frame(s), "frame {frame}");
            out = self.draw(gpu, s);
        }
        out
    }

    fn draw(&mut self, gpu: &Gpu, s: &Session) -> u64 {
        let (w, h) = SCREEN;
        let view = self.target.create_view(&wgpu::TextureViewDescriptor::default());
        let commands = s.render(&mut self.renderer, &gpu.device, &gpu.queue, &view, SCREEN);
        let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        enc.copy_texture_to_buffer(
            self.target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        gpu.queue.submit([commands, enc.finish()]);
        let slice = self.readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let hash = fnv(&slice.get_mapped_range().unwrap());
        self.readback.unmap();
        hash
    }
}

/// What the GPU holds: the renderer's textures, and all its allocator gave out and set aside
/// (where it tells), bytes.
#[derive(Clone, Copy, Debug, Default)]
struct OnGpu {
    textures: u64,
    taken: Option<u64>,
    set_aside: Option<u64>,
}

fn on_gpu(gpu: &Gpu, screen: Option<&Screen>) -> OnGpu {
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let report = gpu.device.generate_allocator_report();
    OnGpu {
        textures: screen.map_or(0, |s| s.renderer.texture_bytes().total()),
        taken: report.as_ref().map(|r| r.total_allocated_bytes),
        set_aside: report.as_ref().map(|r| r.total_reserved_bytes),
    }
}

/// The process's memory as the system counts it, bytes: what of it is in memory now (resident),
/// and what is its own (not files', nor shared). Windows' count here; elsewhere the session's own
/// line says (see `MemoryHeld::resident`).
#[cfg(windows)]
fn process_memory() -> Option<(u64, u64)> {
    // (the system's own layout: most of it isn't read here)
    #[repr(C)]
    #[derive(Default)]
    #[allow(dead_code)]
    struct Counters {
        size: u32,
        page_faults: u32,
        peak_working_set: usize,
        working_set: usize,
        peak_paged_pool: usize,
        paged_pool: usize,
        peak_non_paged_pool: usize,
        non_paged_pool: usize,
        pagefile: usize,
        peak_pagefile: usize,
        private: usize,
    }
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn K32GetProcessMemoryInfo(process: *mut std::ffi::c_void, counters: *mut Counters, size: u32) -> i32;
    }
    let mut c = Counters { size: size_of::<Counters>() as u32, ..Counters::default() };
    // SAFETY: the counters are ours, of the size told; the process's handle is its own.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &raw mut c, c.size) };
    (ok != 0).then_some((c.working_set as u64, c.private as u64))
}

#[cfg(not(windows))]
fn process_memory() -> Option<(u64, u64)> {
    None
}

/// What a step counted: the session's own count, the GPU's, the session's heap (the heap less
/// what the test held before the session) and the process's resident memory.
#[derive(Clone, Copy, Debug)]
struct Step {
    held: MemoryHeld,
    gpu: OnGpu,
    heap: u64,
    resident: Option<u64>,
}

impl Step {
    /// The session's heap and what the GPU gave out (where it tells; else the renderer's textures).
    fn taken(&self) -> u64 {
        self.heap + self.gpu.taken.unwrap_or(self.gpu.textures)
    }
}

/// The heap the test held before its session was made.
static BASE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A step's line of the table; what it counted.
fn told(step: &str, s: &Session, gpu: &Gpu, screen: Option<&Screen>) -> Step {
    let (held, g) = (s.memory_held(), on_gpu(gpu, screen));
    let process = process_memory();
    let resident = process.map(|(resident, _)| resident).or(held.resident);
    let mb = |b: Option<u64>| b.map_or("?".to_owned(), |b| (b / MB).to_string());
    println!(
        "{step:<36} resident {} MB ({} MB its own); GPU: textures {} MB, {} MB taken of {} MB set aside; {}",
        mb(resident),
        mb(process.map(|(_, own)| own).or(held.resident_own)),
        g.textures / MB,
        mb(g.taken),
        mb(g.set_aside),
        held.line()
    );
    let base = BASE.load(std::sync::atomic::Ordering::Relaxed);
    Step { held, gpu: g, heap: held.heap.unwrap_or(0).saturating_sub(base), resident }
}

/// Waits (10 s at most) until the GPU has given out no more than `most` bytes; what it has then.
fn gpu_settled(gpu: &Gpu, screen: Option<&Screen>, most: u64) -> OnGpu {
    let started = Instant::now();
    loop {
        let g = on_gpu(gpu, screen);
        if g.taken.is_none_or(|t| t <= most) || started.elapsed() > Duration::from_secs(10) {
            return g;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A stroke across the canvas, from the left to the right at `y` (screen pixels).
fn stroke(s: &Session, y: f32) {
    let points = (0..=12).map(|i| 300.0 + 110.0 * i as f32);
    for (i, x) in points.enumerate() {
        let phase = match i {
            0 => Phase::Down,
            12 => Phase::Up,
            _ => Phase::Move,
        };
        s.pointer(PointerEvent {
            id: 1,
            phase,
            kind: PointerKind::Pen,
            x,
            y: y + 20.0 * (i % 3) as f32,
            pressure: 0.6,
            radius: 0.0,
            tilt: 0.0,
            orientation: 0.0,
            time: i as f64 * 0.01,
        });
    }
}

/// A movie of the first [`EXPORTED`] frames made as the system's encoder takes them, then called
/// off (as the app ends one whose encoder is done with it); what the GPU held as its last frame
/// was made, and how many of its frames were smoothed there.
fn export(s: &Session, gpu: &Gpu, screen: &Screen, dir: &std::path::Path) -> (OnGpu, u64) {
    s.export_open();
    s.set_export_tab(ExportTab::Video);
    s.export_choose(ExportControl::FileType, 0);
    // (every frame smoothed, as a project with turned or scaled layers has them)
    s.export_choose(ExportControl::AaMode, 1);
    s.export_text(ExportControl::FirstFrame, "1".into());
    s.export_text(ExportControl::LastFrame, EXPORTED.to_string());
    let info = s.export_start(dir.join("exports").to_string_lossy().into_owned()).unwrap();
    assert!(matches!(info.kind, ExportJobKind::Video));
    for i in 0..info.steps {
        std::hint::black_box(s.export_video_frame(i, true).unwrap());
    }
    let during = on_gpu(gpu, Some(screen));
    s.export_cancel();
    s.export_close();
    (during, s.export_smoothed_on_gpu())
}

/// The first [`PICTURES`] frames exported as pictures, to the export's own end; what the GPU held
/// as the last was made, and how many were smoothed there.
fn export_pictures(s: &Session, gpu: &Gpu, screen: &Screen, dir: &std::path::Path) -> (OnGpu, u64) {
    s.export_open();
    s.set_export_tab(ExportTab::ImageSequence);
    s.export_choose(ExportControl::FileType, 0);
    s.export_choose(ExportControl::AaMode, 1);
    s.export_text(ExportControl::FirstFrame, "1".into());
    s.export_text(ExportControl::LastFrame, PICTURES.to_string());
    let info = s.export_start(dir.join("pictures").to_string_lossy().into_owned()).unwrap();
    assert!(matches!(info.kind, ExportJobKind::Files));
    loop {
        let p = s.export_step().unwrap();
        if p.done >= p.steps {
            break;
        }
    }
    let during = on_gpu(gpu, Some(screen));
    s.export_finish().unwrap();
    s.export_close();
    (during, s.export_smoothed_on_gpu())
}

/// The session a tablet of [`TOTAL`] bytes makes, the project at `path` open in it.
fn opened(path: &std::path::Path, dir: &std::path::Path) -> std::sync::Arc<Session> {
    let s = Session::new();
    s.set_memory(TOTAL, FREE, APP);
    let (w, h) = SCREEN;
    s.set_viewport(w as f32, h as f32, 1.0, 0.0, 0.0, 0.0, 0.0);
    s.set_undo_folder(dir.join("undo").to_string_lossy().into_owned());
    s.open_project(path.to_string_lossy().into_owned()).unwrap();
    assert!(wait_for_frame(&s));
    s
}

#[test]
fn a_project_left_in_the_background_shrinks_and_comes_back_whole() {
    let gpu = match Gpu::headless() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("skipped: {e}");
            return;
        }
    };
    let dir = std::env::temp_dir().join(format!("tooncraft-memory-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("memory.tsproj");
    {
        let bytes = projfile::write(&project(), &EditState::default(), 1_700_000_000).unwrap();
        println!("the project's file: {} MB", bytes.len() as u64 / MB);
        std::fs::write(&path, bytes).unwrap();
    }
    let base = tooncraft_engine::memory::heap().unwrap_or(0);
    BASE.store(base, std::sync::atomic::Ordering::Relaxed);
    println!("the heap before the session: {} MB", base / MB);
    let s = opened(&path, &dir);
    let mut screen = Screen::new(&gpu);
    screen.frame(&gpu, &s, 1);
    let at_rest = told("opened, its first frame drawn", &s, &gpu, Some(&screen));

    // stepped through, every frame drawn
    let mut before: Vec<u64> = Vec::new();
    for frame in 1..=FRAMES {
        before.push(screen.frame(&gpu, &s, frame));
    }
    let stepped = told("every frame stepped to and drawn", &s, &gpu, Some(&screen));

    // played from the first frame, each frame drawn as the clock brings it: the most it took
    s.go_to_frame(1);
    s.play_pause();
    let started = Instant::now();
    let (mut played, mut most_heap, mut most_resident) = (0u32, 0u64, 0u64);
    while started.elapsed() < Duration::from_secs(PLAYED) {
        s.tick();
        screen.draw(&gpu, &s);
        played += 1;
        most_heap = most_heap.max(tooncraft_engine::memory::heap().unwrap_or(0).saturating_sub(base));
        most_resident = most_resident.max(process_memory().map_or(0, |(resident, _)| resident));
    }
    let playing = told("playing, five seconds on", &s, &gpu, Some(&screen));
    println!(
        "  {played} draws, on frame {}; the most while playing: the session's heap {} MB, resident {} MB",
        s.timeline().frame,
        most_heap / MB,
        most_resident / MB
    );
    if s.is_playing() {
        s.play_pause();
    } else {
        println!("  (it had stopped playing by itself)");
    }

    // drawn on: a stroke on each of forty frames of the top row
    s.select_layer(0);
    for k in 0..STROKES {
        screen.frame(&gpu, &s, 1 + k * 4);
        stroke(&s, 300.0 + 12.0 * k as f32);
        screen.draw(&gpu, &s);
    }
    // and one more on the first of them: that picture as its first stroke left it is the undo
    // history's alone (the file never packed it), so it is what moves to a file out of sight
    screen.frame(&gpu, &s, 1);
    stroke(&s, 820.0);
    screen.draw(&gpu, &s);
    let drawn_on = told("forty strokes drawn", &s, &gpu, Some(&screen));
    assert!(drawn_on.held.undo > 0, "the strokes left nothing to undo");
    assert!(s.save().unwrap());
    told("saved", &s, &gpu, Some(&screen));

    // the frames as they show now (the strokes on them), to compare after coming back
    let shown: Vec<u64> = (1..=FRAMES).map(|frame| screen.frame(&gpu, &s, frame)).collect();
    assert_ne!(shown[0], before[0], "the first stroke shows on frame 1");
    assert_eq!(shown[199], before[199], "frame 200 has no stroke on it (the last is drawn on frame 157's picture)");
    // exported: a movie called off after its last frame, then pictures to the export's own end.
    // Each smooths its frames in textures of its own on the canvas's GPU: once it is over the GPU
    // holds what it held before it.
    let unexported = told("before the exports", &s, &gpu, Some(&screen));
    let settled = unexported.gpu.taken.unwrap_or(0) + EXPORT_LEFT;
    let (movie_during, movie_smoothed) = export(&s, &gpu, &screen, &dir);
    let movie_after = gpu_settled(&gpu, Some(&screen), settled);
    let exported = told("a movie of 48 frames exported", &s, &gpu, Some(&screen));
    let (pictures_during, pictures_smoothed) = export_pictures(&s, &gpu, &screen, &dir);
    let pictures_after = gpu_settled(&gpu, Some(&screen), settled);
    told("8 pictures exported", &s, &gpu, Some(&screen));
    let mb = |g: OnGpu| g.taken.map_or("?".to_owned(), |b| (b / MB).to_string());
    println!(
        "the GPU: {} MB taken before the exports; {} MB as the movie's last frame was made ({movie_smoothed} frames smoothed on it), {} MB once it was called off; {} MB as the last picture was made ({pictures_smoothed} smoothed on it), {} MB once the export ended",
        mb(unexported.gpu),
        mb(movie_during),
        mb(movie_after),
        mb(pictures_during),
        mb(pictures_after)
    );
    let left_on = 77;
    screen.frame(&gpu, &s, left_on);
    let full = told("back on the canvas, on frame 77", &s, &gpu, Some(&screen));
    let full_gpu = full.gpu;

    // short of memory as an app in front is told (level 10): what is kept only to draw quicker
    // goes, the pictures on the screen stay. (Before, an app out of sight let go of no more.)
    s.trim_memory(10);
    let freed = screen.renderer.trim();
    let hidden = told("short of memory in front (level 10)", &s, &gpu, Some(&screen));
    let hidden_gpu = hidden.gpu;
    println!("  the renderer let go of {} MB", freed / MB);
    // out of sight: the window's surface goes and the renderer with it, the project is saved (as
    // the app's leaving saves it), and the system says the interface is hidden (level 20)
    drop(screen);
    s.save().unwrap();
    s.trim_memory(20);
    let away = told("out of sight (level 20)", &s, &gpu, None);
    let (background, background_gpu) = (away.held, away.gpu);
    s.trim_memory(40);
    told("in the background (level 40)", &s, &gpu, None);

    let (full_heap, hidden_heap, background_heap) = (full.heap, hidden.heap, away.heap);
    // what can't be let go of: the pictures as the file packed them and the sound's file
    let floor = background.packed + background.sound_files;
    println!(
        "the session's heap: {} MB in front, {} MB short of memory in front (as out of sight before), {} MB out of sight ({} MB of it the packed pictures and the sound file); the GPU's textures {} MB in front, {} MB short of memory, {} MB out of sight ({} MB set aside then)",
        full_heap / MB,
        hidden_heap / MB,
        background_heap / MB,
        floor / MB,
        full_gpu.textures / MB,
        hidden_gpu.textures / MB,
        background_gpu.textures / MB,
        background_gpu.set_aside.unwrap_or(0) / MB,
    );

    // back in front: a new renderer; every frame drawn as it was, and the strokes undone one by one
    let mut screen = Screen::new(&gpu);
    let back: Vec<u64> = (1..=FRAMES).map(|frame| screen.frame(&gpu, &s, frame)).collect();
    let differ = back.iter().zip(&shown).filter(|(a, b)| a != b).count();
    told("back in front, every frame drawn", &s, &gpu, Some(&screen));
    println!("frames drawn otherwise after coming back: {differ} of {FRAMES}");
    let mut undone = 0;
    while s.undo() {
        undone += 1;
    }
    println!("strokes undone after coming back: {undone} of {}", STROKES + 1);
    let unstroked = screen.frame(&gpu, &s, 1);
    for _ in 0..undone {
        assert!(s.redo());
    }
    let restroked = screen.frame(&gpu, &s, 1);
    screen.frame(&gpu, &s, left_on);
    assert!(s.save().is_ok());

    // the system ended the app in the background: a new session opening the file finds the work
    // as the last save left it, on the frame it was left on
    drop(screen);
    drop(s);
    let again = opened(&path, &dir);
    let mut screen = Screen::new(&gpu);
    let reopened_on = again.timeline().frame;
    let reopened: Vec<u64> = [1, 2, left_on].iter().map(|f| screen.frame(&gpu, &again, *f)).collect();
    told("opened again after being ended", &again, &gpu, Some(&screen));
    drop(screen);
    drop(again);
    let _ = std::fs::remove_dir_all(&dir);

    // the bounds
    let mut failed: Vec<String> = Vec::new();
    let mut bound = |ok: bool, what: String| {
        println!("{} {what}", if ok { "ok: " } else { "FAILED:" });
        if !ok {
            failed.push(what);
        }
    };
    // what stays for now: the pictures as the file and the last save packed them, the sound (its
    // file and its samples) and whatever tiles are left
    let stays = floor + background.sound_samples + background.tiles + background.save_packs;
    bound(
        background_heap <= stays + OTHER_LEFT,
        format!(
            "in the background the session's heap is what must stay ({} MB) and {} MB at most: {} MB",
            stays / MB,
            OTHER_LEFT / MB,
            background_heap / MB
        ),
    );
    let let_go = full.held.unpacked + full.held.effects + full.held.undo;
    bound(
        full_heap.saturating_sub(background_heap) * 5 >= let_go * 4,
        format!(
            "out of sight the heap falls by what the unpacked pictures, the effects' and the undo history's took in \
             front ({} MB), within a fifth: from {} to {} MB",
            let_go / MB,
            full_heap / MB,
            background_heap / MB
        ),
    );
    bound(
        background_heap < hidden_heap,
        format!(
            "and it holds less than letting go as before left: {} against {} MB",
            background_heap / MB,
            hidden_heap / MB
        ),
    );
    bound(
        background.unpacked == 0 && background.undo == 0 && background.effects == 0 && background.undo_files > 0,
        format!(
            "in the background no picture is unpacked ({} MB), the undo history's are in files ({} MB in memory, {} MB in files) and no effect's picture is kept ({} MB)",
            background.unpacked / MB,
            background.undo / MB,
            background.undo_files / MB,
            background.effects / MB
        ),
    );
    // (the pictures drawn on this session, 41 here, backed by what the save packed)
    bound(
        background.tiles <= DRAWN_LEFT,
        format!(
            "in the background the pictures' tiles (those drawn on this session among them) take {} MB at most: {} MB",
            DRAWN_LEFT / MB,
            background.tiles / MB
        ),
    );
    bound(
        background_gpu.taken.unwrap_or(0) <= 16 * MB,
        format!("in the background the GPU holds 16 MB at most: {} MB", background_gpu.taken.unwrap_or(0) / MB),
    );
    // the exports' own textures
    bound(
        movie_smoothed > 0 && pictures_smoothed > 0,
        format!(
            "the exports' frames are smoothed on the GPU: {movie_smoothed} of {EXPORTED}, {pictures_smoothed} of {PICTURES}"
        ),
    );
    if let (Some(was), Some(during), Some(called_off), Some(ended)) =
        (unexported.gpu.taken, movie_during.taken, movie_after.taken, pictures_after.taken)
    {
        bound(
            during >= was + 2 * EXPORT_LEFT,
            format!(
                "an export smooths in textures of its own (the test would see them kept): {} MB taken against {} MB before it",
                during / MB,
                was / MB
            ),
        );
        bound(
            called_off <= was + EXPORT_LEFT,
            format!(
                "an export called off leaves the GPU what it held before, within {} MB: {} MB against {} MB",
                EXPORT_LEFT / MB,
                called_off / MB,
                was / MB
            ),
        );
        bound(
            ended <= was + EXPORT_LEFT,
            format!(
                "an export that ended leaves the GPU what it held before, within {} MB: {} MB against {} MB",
                EXPORT_LEFT / MB,
                ended / MB,
                was / MB
            ),
        );
    } else {
        println!(" (this GPU doesn't tell what it gave out: the exports' textures aren't bounded here)");
    }
    // in front: all the session takes, heap and GPU, within the room its budgets are fitted to
    // (half of what the tablet had free)
    for (step, what) in [
        (&at_rest, "at rest"),
        (&stepped, "every frame stepped to"),
        (&playing, "playing"),
        (&drawn_on, "drawn on"),
        (&exported, "after an export"),
        (&full, "back on the canvas"),
    ] {
        bound(
            step.taken() <= FREE / 2,
            format!(
                "{what}, the session's heap and the GPU's textures keep within half of what was free: {} MB + {} MB of {} MB (resident {} MB)",
                step.heap / MB,
                step.gpu.taken.unwrap_or(step.gpu.textures) / MB,
                FREE / 2 / MB,
                step.resident.unwrap_or(0) / MB
            ),
        );
    }
    bound(
        most_heap <= FREE / 2,
        format!("the most the session's heap took while playing: {} MB of {} MB", most_heap / MB, FREE / 2 / MB),
    );
    bound(differ == 0, format!("back in front every frame is drawn as before: {differ} of {FRAMES} differ"));
    bound(undone == STROKES + 1, format!("back in front every stroke can be undone: {undone} of {}", STROKES + 1));
    bound(
        unstroked == before[0] && restroked == shown[0],
        "undone, frame 1 shows as before its stroke, and redone as after".to_owned(),
    );
    bound(reopened_on == left_on, format!("opened again, the project is on the frame it was left on: {reopened_on}"));
    bound(
        reopened == [shown[0], shown[1], shown[left_on as usize - 1]],
        "opened again, the frames show the strokes as they were saved".to_owned(),
    );
    if std::env::var_os("TC_MEMORY_MEASURE").is_none() {
        assert!(failed.is_empty(), "{failed:#?}");
    }
}
