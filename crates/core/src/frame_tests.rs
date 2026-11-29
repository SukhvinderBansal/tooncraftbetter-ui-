//! Frames on a real device (skipped where there is none): the session is held only while a frame
//! is gathered, never while its pictures are sent and drawn.

use std::time::{Duration, Instant};

use tooncraft_engine::project::{Drawing, Project};
use tooncraft_engine::projfile::EditState;
use tooncraft_engine::raster::Raster;
use tooncraft_gpu::{Gpu, Renderer, wgpu};

use crate::{Session, gather, paint};

/// A whole layer of one colour.
fn painted(side: u32, shade: u8) -> Raster {
    let mut r = Raster::new(side, side);
    let (cols, rows) = r.grid();
    for ty in 0..rows {
        for tx in 0..cols {
            if let Some(t) = r.tile_mut(tx, ty) {
                for px in t.px.as_chunks_mut::<4>().0 {
                    px.copy_from_slice(&[shade, shade / 2, 0, 255]);
                }
            }
        }
    }
    r
}

/// A `side`² project of `rows` rows, each with a drawing of a whole painted layer on frames 1 and 2.
fn project(side: u32, rows: u8) -> Project {
    let mut p = Project::new("frames", side, side, 24);
    let mut made = Vec::new();
    for i in 0..rows {
        let mut row = p.new_animation_layer(&format!("Row {i}"));
        let drawings: Vec<Drawing> = (1..=2u8)
            .map(|frame| {
                let mut d = p.new_drawing(u32::from(frame), 1);
                d.layers[0].pixels = painted(side, 40 * i + 20 * frame);
                d
            })
            .collect();
        row.drawings = drawings;
        made.push(row);
    }
    p.scenes[0].layers = made;
    p
}

fn target(gpu: &Gpu, side: u32) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test target"),
        size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}

/// The longest the session kept a question from another thread waiting while `paint` ran on
/// this one, and how long `paint` took.
fn waits_while(s: &Session, paint: impl FnOnce()) -> (Duration, Duration) {
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        let asker = scope.spawn(|| {
            let mut longest = Duration::ZERO;
            while !done.load(std::sync::atomic::Ordering::Acquire) {
                let asked = Instant::now();
                let _ = s.revision();
                longest = longest.max(asked.elapsed());
                std::thread::sleep(Duration::from_micros(200));
            }
            longest
        });
        // the asker under way first
        std::thread::sleep(Duration::from_millis(5));
        let started = Instant::now();
        paint();
        let took = started.elapsed();
        done.store(true, std::sync::atomic::Ordering::Release);
        (asker.join().unwrap_or(Duration::MAX), took)
    })
}

/// Going to a frame of new drawings sends whole layers to the GPU (four 2048² ones, 64 MB). Drawn
/// with the session held, as the render thread did, the app's thread waited for all of it; now it
/// waits only for the frame to be gathered.
#[test]
fn a_frame_holds_the_session_to_gather_its_pictures_not_to_send_them() {
    let gpu = match Gpu::headless() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("skipped: {e}");
            return;
        }
    };
    let side = 2048;
    let s = Session::new();
    s.with(|st| st.editor.open(project(side, 4), &EditState::default()));
    let mut r = Renderer::new(&gpu.device, wgpu::TextureFormat::Rgba8Unorm);
    let out = target(&gpu, 1024);
    let view = out.create_view(&wgpu::TextureViewDescriptor::default());
    let draw = |r: &mut Renderer, held: bool| {
        let g = gather(&mut s.shared.state.lock(), 0.0);
        let gathered_in = g.took;
        let (longest, took) = waits_while(&s, || {
            // before: the session held through the whole frame
            let _held = held.then(|| s.shared.state.lock());
            let commands = paint(&g, r, &gpu.device, &gpu.queue, &view, (1024, 1024));
            gpu.queue.submit([commands]);
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        });
        (gathered_in, longest, took, g.pictures())
    };
    // frame 1 first: the pipelines made, its layers sent
    s.edit(|e| e.go_to_frame(1));
    draw(&mut r, false);
    // frame 2's new layers, held as before, then frame 1's again as now
    s.edit(|e| e.go_to_frame(2));
    let (_, before, before_took, pictures) = draw(&mut r, true);
    s.edit(|e| e.go_to_frame(1));
    let mut fresh = Renderer::new(&gpu.device, wgpu::TextureFormat::Rgba8Unorm);
    draw(&mut fresh, false);
    s.edit(|e| e.go_to_frame(2));
    let (gathered_in, after, after_took, _) = draw(&mut fresh, false);
    println!(
        "{pictures} pictures of {side}²: gathered in {} µs; the app's thread waited up to {} ms while the frame was \
         sent and drawn ({} ms) holding the session, {} µs not holding it ({} ms)",
        gathered_in.as_micros(),
        before.as_millis(),
        before_took.as_millis(),
        after.as_micros(),
        after_took.as_millis()
    );
    assert_eq!(pictures, 4);
    assert!(gathered_in < Duration::from_millis(20), "{gathered_in:?}");
    // held, it waited for most of the frame; let go, for no more than a sliver of it
    assert!(before >= before_took / 2, "{before:?} of {before_took:?}");
    assert!(after * 3 < before.max(Duration::from_millis(30)), "{after:?} against {before:?}");
}
