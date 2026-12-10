//! The transform tool on a phone short of memory (a tester's: 3.6 GB, 0.8 GB free, the app meant
//! to take 512 MB, which leaves 29 MB for unpacked pictures): a 1080 × 1080 scene whose frame
//! shows more pictures than that budget holds, the layer in hand a symbol (a rig's part) or shapes.
//! Its pivot dragged after a pinch, as the canvas takes a finger's events: no event holds the
//! interface's thread, and no picture is unpacked again and again on the way. (Drawn on a GPU,
//! as the canvas is; skipped where there is none.)
//!
//! Its own test binary: the budget of memory for unpacked pictures is the process's.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::time::{Duration, Instant};

use tooncraft_core::touch::{Phase, PointerKind};
use tooncraft_core::{PointerSample, Session, Tool, TransformAction};
use tooncraft_engine::geom::Vec2;
use tooncraft_engine::project::Project;
use tooncraft_engine::projfile::{self, EditState};
use tooncraft_engine::raster::{self, Raster};
use tooncraft_engine::unpack;
use tooncraft_engine::vector::VectorShape;
use tooncraft_gpu::{Gpu, Renderer, wgpu};

const MB: u64 = 1 << 20;
/// The tester's phone: all its memory, what was free as the app started, and the app's share.
const TOTAL: u64 = 3642 * MB;
const FREE: u64 = 813 * MB;
const APP: u64 = 512 * MB;
/// Its screen (pixels) and how many of them make an interface unit.
const SCREEN: (u32, u32) = (720, 1604);
const DENSITY: f32 = 1.75;
const CANVAS: (u32, u32) = (1080, 1080);
const FRAMES: u32 = 50;
/// Rows of a whole picture each under the layer in hand: with it, more than the budget holds.
const BACK: u32 = 7;
/// The longest any one event may hold the interface's thread.
const MOST: Duration = Duration::from_millis(250);

/// A picture of the canvas's size, a disc of whole tiles on it placed and coloured by `seed`
/// (every tile's pixels its own); `whole`: every tile painted.
fn painted(seed: u32, whole: bool) -> Raster {
    let (w, h) = CANVAS;
    let mut r = Raster::new(w, h);
    let (cx, cy) = (w as f32 * (0.4 + 0.002 * (seed % 100) as f32), h as f32 * (0.45 + 0.001 * (seed % 97) as f32));
    let radius = h as f32 * 0.3;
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

/// What the transform tool has in hand.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    /// A symbol layer, a rig's part (a clip of three rows), two more parts on the row under it.
    Symbol,
    /// A layer of shapes.
    Shapes,
}

/// A symbol layer showing a new clip of three rows of a picture each, turned about `pivot`.
fn part(p: &mut Project, name: &str, seed: u32, pivot: Vec2) -> tooncraft_engine::project::DrawingLayer {
    let mut rows = Vec::new();
    for k in 0..3 {
        let mut row = p.new_animation_layer("Part");
        let mut d = p.new_drawing(1, FRAMES);
        d.layers[0].pixels = painted(seed + 31 * k, false);
        row.drawings = vec![d];
        rows.push(row);
    }
    let clip = p.new_symbol(name, CANVAS, 24, rows);
    p.new_symbol_layer(name, clip, pivot)
}

/// The scene: the layer in hand on the top row, over [`BACK`] rows of a whole picture each, every
/// drawing held all through.
fn project(held: Held) -> Project {
    let mut p = Project::new("pivot", CANVAS.0, CANVAS.1, 24);
    let mut top = p.new_animation_layer("In hand");
    let mut d = p.new_drawing(1, FRAMES);
    let mut rows = Vec::new();
    match held {
        Held::Symbol => {
            d.layers = vec![part(&mut p, "Arm", 500, Vec2::new(540.0, 540.0))];
            let mut others = p.new_animation_layer("Parts");
            let mut od = p.new_drawing(1, FRAMES);
            od.layers = vec![
                part(&mut p, "Leg", 620, Vec2::new(500.0, 560.0)),
                part(&mut p, "Head", 740, Vec2::new(560.0, 500.0)),
            ];
            others.drawings = vec![od];
            rows.push(others);
        }
        Held::Shapes => {
            let mut l = p.new_vector_layer("Shapes");
            let ring = |cx: f32, cy: f32, r: f32| -> Vec<Vec2> {
                (0..48)
                    .map(|i| i as f32 * std::f32::consts::TAU / 48.0)
                    .map(|a| Vec2::new(cx + r * a.cos(), cy + r * a.sin()))
                    .collect()
            };
            let colour = tooncraft_engine::colour::Rgba { r: 0.8, g: 0.2, b: 0.3, a: 1.0 };
            if let Some(art) = l.vector.as_mut() {
                for k in 0..40 {
                    let k = k as f32;
                    art.shapes.push(VectorShape::filled(&[ring(300.0 + 12.0 * k, 400.0 + 6.0 * k, 90.0)], colour));
                }
            }
            l.redraw();
            d.layers = vec![l];
        }
    }
    top.drawings = vec![d];
    rows.insert(0, top);
    for k in 0..BACK {
        let mut row = p.new_animation_layer(&format!("Back {k}"));
        let mut d = p.new_drawing(1, FRAMES);
        d.layers[0].pixels = painted(k, true);
        row.drawings = vec![d];
        rows.push(row);
    }
    p.scenes[0].layers = rows;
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

/// The phone's screen drawn by a session, within the phone's budgets on the GPU.
struct Screen {
    renderer: Renderer,
    target: wgpu::Texture,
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
        let mut renderer = Renderer::new(&gpu.device, format);
        renderer.set_budgets(tooncraft_gpu::budgets_for(Some(TOTAL), Some(FREE)));
        Screen { renderer, target }
    }

    /// One frame drawn, as the canvas's thread draws one.
    fn draw(&mut self, gpu: &Gpu, s: &Session) {
        let view = self.target.create_view(&wgpu::TextureViewDescriptor::default());
        let commands = s.render(&mut self.renderer, &gpu.device, &gpu.queue, &view, SCREEN);
        gpu.queue.submit([commands]);
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    }

    /// Drawn until the frame shows everything (100 draws at most).
    fn settle(&mut self, gpu: &Gpu, s: &Session) {
        for _ in 0..100 {
            assert!(wait_for_frame(s));
            self.draw(gpu, s);
            if s.frame_drawn_whole() && s.frame_pictures_ready() {
                break;
            }
        }
    }
}

/// What a step of the gesture took: its slowest call, and the pictures unpacked and let go of
/// during it.
#[derive(Debug)]
struct Step {
    what: &'static str,
    slowest: Duration,
    unpacked: u64,
    let_go: u64,
}

/// A step under way: its calls timed, the pictures unpacked and let go of counted from its start.
struct Timed {
    step: Step,
    counts: (u64, u64),
}

impl Timed {
    fn begin(what: &'static str) -> Timed {
        let counts = (raster::unpacked_count(), unpack::let_go_count());
        Timed { step: Step { what, slowest: Duration::ZERO, unpacked: 0, let_go: 0 }, counts }
    }

    /// `call` run and timed.
    fn call(&mut self, call: impl FnOnce()) {
        let t = Instant::now();
        call();
        self.step.slowest = self.step.slowest.max(t.elapsed());
    }

    fn end(mut self, steps: &mut Vec<Step>) {
        self.step.unpacked = raster::unpacked_count() - self.counts.0;
        self.step.let_go = unpack::let_go_count() - self.counts.1;
        steps.push(self.step);
    }
}

fn finger(s: &Session, id: u64, phase: Phase, at: (f32, f32)) {
    let _ = s.pointer_now(id, phase, PointerKind::Touch, at.0, at.1, 1.0, 0.0, 0.0, 0.0, 0.0);
}

fn moved(s: &Session, id: u64, at: (f32, f32)) {
    let sample = PointerSample { x: at.0, y: at.1, pressure: 1.0, radius: 0.0, tilt: 0.0, orientation: 0.0, ago: 0.0 };
    s.pointer_moves(id, PointerKind::Touch, vec![sample]);
}

/// The pivot of what the transform tool holds, on the screen (pixels).
fn pivot(s: &Session) -> (f32, f32) {
    let gizmo = s.transform_gizmo().expect("a box round the layer");
    let p = gizmo.pivot.expect("its pivot shown");
    (p.x * DENSITY, p.y * DENSITY)
}

/// The scene with `held` in hand opened on the phone, the transform tool taken up with pivot
/// editing on, a pinch, then the pivot dragged: what each step took.
fn dragged(gpu: &Gpu, held: Held) -> Vec<Step> {
    let dir = std::env::temp_dir().join(format!("tooncraft-pivot-drag-{}-{held:?}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Pivot.tsproj");
    std::fs::write(&path, projfile::write(&project(held), &EditState::default(), 1_700_000_000).unwrap()).unwrap();

    let s = Session::new();
    s.set_memory(TOTAL, FREE, APP);
    s.set_viewport(SCREEN.0 as f32, SCREEN.1 as f32, DENSITY, 0.0, 0.0, 0.0, 0.0);
    s.set_undo_folder(dir.join("undo").to_string_lossy().into_owned());
    s.open_project(path.to_string_lossy().into_owned()).unwrap();
    let mut screen = Screen::new(gpu);
    s.go_to_frame(FRAMES - 1);
    s.select_layer(0);
    screen.settle(gpu, &s);
    println!(
        "{held:?} in hand: {} MB of pictures unpacked of {} MB, {} unpacked so far",
        unpack::held_bytes() / MB,
        unpack::limit() / MB,
        raster::unpacked_count()
    );

    let mut steps = Vec::new();
    let gizmo = |s: &Session| {
        let _ = s.transform_gizmo();
    };
    let mut t = Timed::begin("the tool taken up");
    t.call(|| {
        let _ = s.tap_tool(Tool::Pointer);
    });
    if !s.transform_options().pivot_editing {
        t.call(|| {
            let _ = s.transform_action(TransformAction::TogglePivotEditing);
        });
    }
    t.call(|| gizmo(&s));
    t.end(&mut steps);
    assert!(s.transform_options().pivot_editing);
    screen.settle(gpu, &s);
    let at = pivot(&s);

    // a pinch first: one finger on the pivot, a second calls its drag off and zooms the canvas
    let mut t = Timed::begin("a pinch");
    t.call(|| finger(&s, 1, Phase::Down, at));
    std::thread::sleep(Duration::from_millis(15));
    t.call(|| finger(&s, 2, Phase::Down, (at.0 + 200.0, at.1)));
    for i in 1..=10 {
        std::thread::sleep(Duration::from_millis(8));
        t.call(|| moved(&s, 2, (at.0 + 200.0 + 8.0 * i as f32, at.1)));
        t.call(|| gizmo(&s));
    }
    t.call(|| finger(&s, 2, Phase::Up, (at.0 + 280.0, at.1)));
    t.call(|| finger(&s, 1, Phase::Up, at));
    t.end(&mut steps);
    screen.settle(gpu, &s);
    let mut t = Timed::begin("the box asked for after it");
    t.call(|| gizmo(&s));
    t.end(&mut steps);
    let at = pivot(&s);

    // the pivot dragged: a finger's stroke begins with its first move
    let undo_before = s.tool_state().can_undo;
    let mut t = Timed::begin("the pivot's press");
    t.call(|| finger(&s, 3, Phase::Down, at));
    std::thread::sleep(Duration::from_millis(50));
    t.call(|| moved(&s, 3, (at.0 + 6.0, at.1 + 3.0)));
    t.end(&mut steps);
    let mut t = Timed::begin("the pivot's drag");
    for i in 2..=20 {
        std::thread::sleep(Duration::from_millis(8));
        t.call(|| moved(&s, 3, (at.0 + 6.0 * i as f32, at.1 + 3.0 * i as f32)));
        t.call(|| gizmo(&s));
        if i % 4 == 0 {
            screen.draw(gpu, &s);
        }
    }
    t.end(&mut steps);
    let mut t = Timed::begin("the pivot's lift");
    t.call(|| finger(&s, 3, Phase::Up, (at.0 + 120.0, at.1 + 60.0)));
    t.call(|| gizmo(&s));
    t.end(&mut steps);
    screen.settle(gpu, &s);
    let moved_pivot = pivot(&s);
    assert!(!undo_before && s.tool_state().can_undo, "the pivot's drag is a step to undo");
    assert!((moved_pivot.0 - at.0).abs() > 60.0, "the pivot went with the finger: {at:?} to {moved_pivot:?}");
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
    steps
}

/// The pivot dragged on the phone, whatever the tool holds: every event of the gesture is taken
/// in at once, and no step unpacks pictures over and over.
#[test]
fn dragging_a_pivot_on_a_phone_short_of_memory_holds_no_event() {
    let gpu = match Gpu::headless() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("skipped: {e}");
            return;
        }
    };
    let mut trouble = Vec::new();
    for held in [Held::Symbol, Held::Shapes] {
        let steps = dragged(&gpu, held);
        for st in &steps {
            println!(
                "  {:<28} slowest call {:>9.2} ms, {:>4} pictures unpacked, {:>4} let go of",
                st.what,
                st.slowest.as_secs_f64() * 1000.0,
                st.unpacked,
                st.let_go
            );
            // (the frame's own pictures and the layer's, each once or twice: never once a tile)
            if st.slowest >= MOST || st.unpacked > 40 {
                trouble.push(format!("{held:?}, {}: {:?}, {} pictures unpacked", st.what, st.slowest, st.unpacked));
            }
        }
    }
    assert!(trouble.is_empty(), "{trouble:#?}");
}
