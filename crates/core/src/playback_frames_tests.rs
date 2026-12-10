//! Playback on a low-end phone, drawn on a GPU (skipped where there is none): a tester's scene
//! (19 rows and 24 pictures on a 1920 × 1080 canvas at 24 fps, a camera zooming in, a storyboard
//! showing a picture of its own on every frame past the page, two groups of rows drawn on twos over
//! still backgrounds) played on the tester's phone's memory and screen, each frame drawn as the
//! canvas draws it, and what each played frame cost counted: the pictures sent, the textures made,
//! the pixels laid and the render passes begun, which a phone's GPU pays for far more than the PC's.

use std::time::Instant;

use tooncraft_engine::easing::Easing;
use tooncraft_engine::geom::Vec2;
use tooncraft_engine::keyframes::{FLOAT, KeyValue, SCALE_X, SCALE_Y};
use tooncraft_engine::project::{AnimationLayer, Drawing, Project};
use tooncraft_engine::projfile::EditState;
use tooncraft_engine::raster::Raster;
use tooncraft_gpu::{Gpu, RenderWork, Renderer, wgpu};

use crate::Session;
use crate::editor::Tool;

const MB: u64 = 1 << 20;
/// The tester's phone: all its memory, what was free, the app's share; its screen in pixels and
/// its pixels a unit.
const TOTAL: u64 = 3642 * MB;
const FREE: u64 = 900 * MB;
const APP: u64 = 512 * MB;
const SCREEN: (u32, u32) = (1080, 2340);
const DENSITY: f32 = 2.57;
/// The scene's canvas and its frames.
const CANVAS: (u32, u32) = (1920, 1080);
const FRAMES: u32 = 48;

/// A `CANVAS` picture painted over `[x0, y0, x1, y1)` in `shade`.
fn painted([x0, y0, x1, y1]: [u32; 4], shade: u8) -> Raster {
    let (w, h) = CANVAS;
    let mut r = Raster::new(w, h);
    let (x1, y1) = (x1.min(w), y1.min(h));
    let (bw, bh) = (x1 - x0, y1 - y0);
    r.paste(x0 as i32, y0 as i32, bw, bh, &[shade, shade / 2, 255 - shade, 255].repeat((bw * bh) as usize));
    r
}

/// A movie's pictures, decoded ahead (as the system's decoder has them ready while playing).
struct Movie {
    pictures: Vec<std::sync::Arc<Raster>>,
}

impl Movie {
    fn new() -> Movie {
        let (w, h) = CANVAS;
        Movie {
            pictures: (0..FRAMES)
                .map(|k| std::sync::Arc::new(painted([0, 0, w, h], 200u8.wrapping_add(k as u8))))
                .collect(),
        }
    }
}

impl tooncraft_engine::video::FrameSource for Movie {
    fn picture(&self, index: u32, _wait: bool) -> Option<(std::sync::Arc<Raster>, bool)> {
        self.pictures.get(index as usize % self.pictures.len().max(1)).map(|p| (p.clone(), true))
    }
}

/// A row of one still drawing over the scene's frames, of `layers` pictures painted over `area`.
fn still_row(p: &mut Project, name: &str, area: [u32; 4], layers: usize, shade: u8) -> AnimationLayer {
    let mut row = p.new_animation_layer(name);
    let mut d = p.new_drawing(1, FRAMES);
    d.layers[0].pixels = painted(area, shade);
    for k in 1..layers {
        let mut more = p.new_drawing_layer("More");
        more.pixels = painted(area, shade.wrapping_add(k as u8 * 17));
        d.layers.insert(0, more);
    }
    row.drawings = vec![d];
    row
}

/// A row drawn on twos (a drawing every two frames, each of two pictures, lines over colours),
/// painted over `area` moved a little each drawing, at `depth` in a group.
fn on_twos(p: &mut Project, name: &str, area: [u32; 4], depth: usize, shade: u8) -> AnimationLayer {
    let mut row = p.new_animation_layer(name);
    row.depth = depth;
    let drawings: Vec<Drawing> = (0..FRAMES / 2)
        .map(|k| {
            let [x0, y0, x1, y1] = area;
            let dx = (k % 6) * 8;
            let at = [x0 + dx, y0, x1 + dx, y1];
            let mut d = p.new_drawing(2 * k + 1, 2);
            d.layers[0].pixels = painted(at, shade.wrapping_add(k as u8));
            let mut lines = p.new_drawing_layer("Lines");
            lines.pixels = painted(at, shade.wrapping_add(k as u8).wrapping_add(90));
            d.layers.insert(0, lines);
            d
        })
        .collect();
    row.drawings = drawings;
    row
}

/// The tester's scene (see the module): 19 rows, 24 pictures a frame, a new one every frame (the
/// storyboard), seven every second frame (the groups' rows).
pub(crate) fn testers_scene() -> Project {
    let (w, h) = CANVAS;
    let mut p = Project::new("tester", w, h, 24);
    // the camera zooming in over the frames
    let mut camera = p.new_camera_row(CANVAS);
    for channel in [SCALE_X, SCALE_Y] {
        let keys = camera.keyframes.channel_mut(channel, FLOAT).unwrap_or_else(|| panic!("{channel}"));
        keys.set(0, KeyValue::Float(1.0), &Easing::default());
        keys.set(i64::from(FRAMES - 1), KeyValue::Float(0.7), &Easing::default());
    }
    // the storyboard: a movie, a picture of its own each frame, scaled down, above the page
    let video = p.add_video("Storyboard", std::sync::Arc::new(Vec::new()), CANVAS, 24.0, f64::from(FRAMES) / 24.0);
    let video = video.unwrap_or_else(|| panic!("the video"));
    if let Some(v) = p.videos.iter_mut().find(|v| v.id == video) {
        v.source = Some(std::sync::Arc::new(Movie::new()));
    }
    let mut story = p.new_video_row(video, CANVAS);
    if let Some(l) = story.drawings.first_mut().and_then(|d| d.layers.first_mut()) {
        // (its middle a quarter of the page over the page's top edge: most of it past the page)
        l.transform.scale = Vec2::new(0.6, 0.6);
        l.transform.pivot = Some(Vec2::new(w as f32 / 2.0, h as f32 / 2.0));
        l.transform.position = Vec2::new(w as f32 / 2.0, -(h as f32) * 0.25);
    }
    let mut rows = vec![camera, story];
    let tie = p.new_row_group("Tie");
    rows.push(tie);
    for (i, name) in ["Body", "Face", "Arms", "Legs"].into_iter().enumerate() {
        let x = 300 + 40 * i as u32;
        rows.push(on_twos(&mut p, name, [x, 250, x + 420, 900], 1, 40 + 30 * i as u8));
    }
    let gun = p.new_row_group("Gun");
    rows.push(gun);
    for (i, name) in ["Gun", "Hands", "Shot"].into_iter().enumerate() {
        let x = 1100 + 60 * i as u32;
        rows.push(on_twos(&mut p, name, [x, 500, x + 600, 850], 1, 150 + 20 * i as u8));
    }
    for (i, (name, area, layers)) in [
        ("Clouds", [0, 80, w, 360], 1),
        ("Clouds far", [200, 40, w, 300], 1),
        ("Building", [1300, 300, 1600, 620], 1),
        ("Mountains", [0, 420, w, 640], 1),
        ("Water", [0, 600, w, 760], 1),
        ("Ground", [0, 700, w, h], 1),
        ("Shading", [0, 0, w, h], 2),
        ("Sky", [0, 0, w, h], 1),
    ]
    .into_iter()
    .enumerate()
    {
        rows.push(still_row(&mut p, name, area, layers, 30 * i as u8));
    }
    let scene = &mut p.scenes[0];
    scene.layers = rows;
    scene.settle_groups();
    p
}

/// What a played frame cost: the frame shown, the processor's time to gather and send it, the
/// GPU's to draw it (waited for), the textures made, and the GPU's work (see [`RenderWork`]).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Played {
    pub frame: u32,
    pub cpu_ms: f64,
    pub gpu_ms: f64,
    pub made: u64,
    pub turns: usize,
    pub work: RenderWork,
}

/// A model of the time a frame's work takes the tester's phone's GPU (a Mali-G57 MC2 on LPDDR4X),
/// in ms: the bytes moved through memory (the passes' targets, the copies, the pictures sent,
/// which go through a staging copy: three times their bytes) at `MOVE_RATE`, the pixels laid and
/// the screen's drawn (each a picture's pixel read too) at `LAY_RATE`, and each pass's own cost
/// (`PASS_MS`: a tiler sets up and flushes its tiles' lists).
pub(crate) fn phone_ms(w: &RenderWork) -> f64 {
    const MOVE_RATE: f64 = 8.0e9;
    const LAY_RATE: f64 = 1.0e9;
    const PASS_MS: f64 = 0.05;
    let screen = f64::from(SCREEN.0) * f64::from(SCREEN.1);
    let moved = w.moved as f64 + 3.0 * w.sent as f64 + 4.0 * (w.laid as f64 + screen);
    1000.0 * (moved / MOVE_RATE + (w.laid as f64 + screen) / LAY_RATE) + PASS_MS * w.passes as f64
}

/// A session on the tester's scene on the tester's phone (memory and screen), the transform tool
/// in hand, looping.
fn testers_phone() -> std::sync::Arc<Session> {
    let s = Session::new();
    s.set_memory(TOTAL, FREE, APP);
    s.with(|st| {
        st.editor.open(testers_scene(), &EditState::default());
        st.editor.tap_tool(Tool::Pointer);
        st.editor.looping.enabled = true;
    });
    s.set_viewport(SCREEN.0 as f32, SCREEN.1 as f32, DENSITY, 0.0, 0.0, 0.0, 0.0);
    s
}

/// Waits (20 s at most) until the current frame's pictures are unpacked.
fn pictures_ready(s: &Session) {
    let started = Instant::now();
    while !s.frame_pictures_ready() && started.elapsed().as_secs() < 20 {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// `rounds` loops of the scene played on `gpu` from frame 1, a frame a tick, each frame drawn
/// (into a target the phone's screen's size) and waited for, the renderer within `budgets` (the
/// session's when none); what each cost.
pub(crate) fn play_on(gpu: &Gpu, rounds: u32, budgets: Option<tooncraft_gpu::Budgets>) -> Vec<Played> {
    let s = testers_phone();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("screen"),
        size: wgpu::Extent3d { width: SCREEN.0, height: SCREEN.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = Renderer::new(&gpu.device, format);
    let budgets = budgets.unwrap_or_else(|| s.with(|st| st.memory.gpu_budgets()));
    let (sum, room) = s.with(|st| (st.memory.whole_budgets_sum(), st.memory.budgets_room()));
    println!("budgets: {budgets:?}; all budgets whole {} MB, room {:?} MB", sum >> 20, room.map(|r| r >> 20));
    renderer.set_budgets(budgets);
    let mut draw = |frame: u32| {
        let made = renderer.textures_made();
        let started = Instant::now();
        let commands = s.render(&mut renderer, &gpu.device, &gpu.queue, &view, SCREEN);
        gpu.queue.submit([commands]);
        let cpu = started.elapsed();
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        Played {
            frame,
            cpu_ms: cpu.as_secs_f64() * 1000.0,
            gpu_ms: (started.elapsed() - cpu).as_secs_f64() * 1000.0,
            made: renderer.textures_made() - made,
            turns: renderer.turns(),
            work: renderer.work(),
        }
    };
    s.go_to_frame(1);
    pictures_ready(&s);
    draw(1);
    s.with(|st| st.editor.play_pause(0.0));
    let mut out = Vec::new();
    for k in 0..rounds * FRAMES {
        if k > 0 {
            s.with(|st| st.editor.tick(f64::from(k) / 24.0 + 0.001));
        }
        let frame = s.with(|st| st.editor.frame());
        pictures_ready(&s);
        out.push(draw(frame));
    }
    out
}

/// The tester's scene played twice round, each frame's costs printed. A measurement, run by hand in
/// release: `cargo test -p tooncraft-core --release --lib playback_frames_tests -- --ignored
/// --nocapture`.
#[test]
#[ignore = "a measurement, run by hand in release"]
fn the_testers_scene_played_frame_by_frame() {
    let gpu = match Gpu::headless() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("skipped: {e}");
            return;
        }
    };
    // as the session makes the budgets of the phone's memory, and as the phone's log told them
    let logged = tooncraft_gpu::budgets_for(Some(TOTAL), None);
    for (what, budgets) in [("the session's budgets", None), ("the log's budgets", Some(logged))] {
        println!("{what}");
        let played = play_on(&gpu, 2, budgets);
        print_played(&played);
    }
}

/// Each played frame's costs, and the second round's mean.
fn print_played(played: &[Played]) {
    for p in played {
        let w = p.work;
        println!(
            "frame {:2}: cpu {:6.2} ms, gpu {:6.2} ms, sent {:5.1} MB in {:4} writes, {} made, {} turns, laid {:5.1} Mpx,              {:3} passes moving {:6.1} MB; phone {:6.1} ms",
            p.frame,
            p.cpu_ms,
            p.gpu_ms,
            w.sent as f64 / MB as f64,
            w.writes,
            p.made,
            p.turns,
            w.laid as f64 / 1e6,
            w.passes,
            w.moved as f64 / MB as f64,
            phone_ms(&w)
        );
    }
    // the second round's frames (every picture made by then): their mean
    let second = played.get(FRAMES as usize..).unwrap_or_default();
    let mean = |f: &dyn Fn(&Played) -> f64| second.iter().map(f).sum::<f64>() / second.len().max(1) as f64;
    println!(
        "mean of the second round: sent {:.1} MB, laid {:.1} Mpx, {:.1} passes, moving {:.1} MB; phone {:.1} ms",
        mean(&|p| p.work.sent as f64 / MB as f64),
        mean(&|p| p.work.laid as f64 / 1e6),
        mean(&|p| p.work.passes as f64),
        mean(&|p| p.work.moved as f64 / MB as f64),
        mean(&|p| phone_ms(&p.work))
    );
}

/// The bytes of the pictures frame `frame` of the tester's scene shows that the frame before it
/// (round the loop) didn't: their painted tiles, the storyboard's new picture among them.
fn new_bytes(p: &Project, frame: u32) -> u64 {
    let before = if frame <= 1 { FRAMES } else { frame - 1 };
    let tile = u64::from(tooncraft_engine::raster::TILE);
    let tiles = |w: u32, h: u32| u64::from(w).div_ceil(tile) * u64::from(h).div_ceil(tile) * tile * tile * 4;
    let mut sum = 0;
    for row in p.scenes.first().map(|s| s.layers.as_slice()).unwrap_or_default() {
        if row.video.is_some() {
            sum += tiles(CANVAS.0, CANVAS.1);
            continue;
        }
        let at = |f: u32| row.drawings.iter().position(|d| d.covers(f));
        if at(frame) == at(before) {
            continue;
        }
        for l in at(frame).and_then(|i| row.drawings.get(i)).map(|d| d.layers.as_slice()).unwrap_or_default() {
            let b = l.pixels.content_tile_bounds();
            sum += tiles(b.width(), b.height());
        }
    }
    sum
}

/// The tester's scene played on the phone's budgets (as the session makes them): once a round has
/// gone by, each played frame sends only the pictures new to it (the storyboard's and the drawings
/// starting there), lays none of the still rows again, and its work takes the phone's GPU (as
/// [`phone_ms`] models it) less than the time a frame has at 24 fps.
#[test]
fn a_played_frame_sends_and_lays_only_what_changes() {
    let Some(gpu) = Gpu::headless().ok() else { return };
    let played = play_on(&gpu, 2, None);
    let scene = testers_scene();
    let mut failed = Vec::new();
    for p in played.get(FRAMES as usize..).unwrap_or_default() {
        let w = p.work;
        let new = new_bytes(&scene, p.frame);
        let said = format!(
            "frame {}: sent {:.1} MB ({:.1} MB of new pictures), laid {:.1} Mpx, {} passes, moved {:.1} MB, {} turns;              phone {:.1} ms",
            p.frame,
            w.sent as f64 / MB as f64,
            new as f64 / MB as f64,
            w.laid as f64 / 1e6,
            w.passes,
            w.moved as f64 / MB as f64,
            p.turns,
            phone_ms(&w)
        );
        println!("{said}");
        if w.sent > new + new / 10 || w.laid > 8_000_000 || phone_ms(&w) > 1000.0 / 24.0 {
            failed.push(said);
        }
    }
    assert!(
        failed.is_empty(),
        "frames over the bounds:
{}",
        failed.join(
            "
"
        )
    );
}
