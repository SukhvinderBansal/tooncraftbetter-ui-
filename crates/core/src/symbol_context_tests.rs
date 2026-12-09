//! Editing inside a symbol entered from a big scene: the picture of the scene drawn faintly behind
//! it (made on the processor, the scene's symbols and effects with it) never holds the canvas up,
//! and an edit inside the symbol that it doesn't show never has it made again (#61: zooming and
//! drawing inside a teacher's symbol did nothing a tester could see).

use std::time::{Duration, Instant};

use tooncraft_engine::effects::{Effect, EffectKind, GAUSSIAN_BLUR};
use tooncraft_engine::geom::Vec2;
use tooncraft_engine::project::Project;
use tooncraft_engine::projfile::EditState;
use tooncraft_engine::raster::Raster;

use crate::editor::{Editor, Tool, Viewport};
use crate::touch::{Phase, PointerEvent, PointerKind};
use crate::{Session, gather_away};

/// A picture `w` × `h` with a box of colour `rgb` at `(x, y)`, `bw` × `bh`.
fn boxed(w: u32, h: u32, (x, y, bw, bh): (u32, u32, u32, u32), rgb: [u8; 3]) -> Raster {
    let mut r = Raster::new(w, h);
    r.paste(x as i32, y as i32, bw, bh, &[rgb[0], rgb[1], rgb[2], 255].repeat((bw * bh) as usize));
    r
}

/// A classroom `w` × `h`: the teacher's row on top (a drawing for frames 1 to 24), then `students`
/// symbol layers each showing a clip of three rows of four drawings, every other one blurred,
/// then a background painted whole.
fn classroom(w: u32, h: u32, students: u32) -> Project {
    let mut p = Project::new("class", w, h, 24);
    let mut teacher = p.new_animation_layer("Teacher");
    let mut d = p.new_drawing(1, 24);
    d.layers[0].pixels = boxed(w, h, (w / 3, h / 4, w / 4, h / 2), [40, 60, 160]);
    teacher.drawings = vec![d];
    let mut rows = vec![teacher];
    for k in 0..students {
        let mut parts = Vec::new();
        for r in 0..3u32 {
            let mut row = p.new_animation_layer(&format!("Part {r}"));
            row.drawings = (0..4u32)
                .map(|f| {
                    let mut d = p.new_drawing(1 + 6 * f, 6);
                    let shade = [(40 * k) as u8, (80 * r) as u8, (60 * f) as u8];
                    d.layers[0].pixels = boxed(w, h, (w / 8 + 40 * r, h / 8 + 30 * f, w / 2, h / 2), shade);
                    d
                })
                .collect();
            parts.push(row);
        }
        let clip = p.new_symbol(&format!("Student {k}"), (w, h), 24, parts);
        let mut layer = p.new_symbol_layer(&format!("Student {k}"), clip, Vec2::new(w as f32 / 2.0, h as f32 / 2.0));
        layer.transform.scale = Vec2::new(0.5, 0.5);
        layer.transform.position =
            Vec2::new(w as f32 * (0.15 + 0.7 * k as f32 / students.max(1) as f32), h as f32 * 0.7);
        if k % 2 == 0 {
            let mut blur = Effect::new(p.new_id(), GAUSSIAN_BLUR);
            blur.kind = EffectKind::GaussianBlur { radius: 24.0, clip_to_bounds: false };
            layer.effects.push(blur);
        }
        let mut row = p.new_animation_layer(&format!("Student {k}"));
        let mut d = p.new_drawing(1, 24);
        d.layers = vec![layer];
        row.drawings = vec![d];
        rows.push(row);
    }
    let mut background = p.new_animation_layer("Background");
    let mut d = p.new_drawing(1, 24);
    d.layers[0].pixels = boxed(w, h, (0, 0, w, h), [200, 220, 180]);
    background.drawings = vec![d];
    rows.push(background);
    p.scenes[0].layers = rows;
    p
}

/// The teacher's row made a symbol (Create Symbol on the row) at frame 6, and entered with the
/// Layers panel's Edit Clip.
fn enter_teacher(e: &mut Editor) {
    e.select_layer(0);
    assert!(e.create_symbol_from_rows(0));
    e.go_to_frame(6);
    e.select_layer(0);
    assert!(e.edit_clip(0));
    assert!(e.open_symbol().is_some());
}

/// A short stroke of the brush inside the open symbol, at canvas point `at`.
fn stroke(e: &mut Editor, at: Vec2) {
    let v = e.view().to_screen();
    assert!(e.stroke_begin(v.apply(at), 1.0));
    e.stroke_to(v.apply(at + Vec2::new(12.0, 4.0)), 1.0);
    e.stroke_end();
}

/// An edit inside the symbol made while the frame's pictures are made, which the picture behind
/// doesn't show (the symbol shows once in the scene), leaves that picture taken in: it is made
/// once, not again for every frame an edit comes during (before, each such edit threw the made
/// picture away, and a frame drawn while drawing on made it whole again, each time).
#[test]
fn an_edit_while_the_picture_behind_is_made_keeps_it() {
    let mut e = Editor::new(classroom(480, 270, 2));
    e.set_viewport(Viewport { width: 800.0, height: 600.0, density: 1.0, insets: [0.0; 4] });
    e.tap_tool(Tool::Brush);
    enter_teacher(&mut e);
    assert!(e.context_wanted());
    let mut made = 0;
    for k in 0..5 {
        let mut work = e.frame_work();
        // (the open clip has no symbols nor effects: the frame's pictures are the picture behind)
        made += usize::from(work.makes_pictures());
        stroke(&mut e, Vec2::new(100.0 + 10.0 * k as f32, 100.0));
        work.run();
        let _ = e.frame_after(work);
    }
    println!("the picture behind made {made} times over 5 frames, an edit during each");
    assert_eq!(made, 1, "made once");
    assert!(!e.context_wanted());
    assert!(e.symbol_context_picture().is_some());
}

/// A session on `p`, a 1200 × 900 screen, the brush in hand.
fn session(p: Project) -> std::sync::Arc<Session> {
    let s = Session::new();
    s.with(|st| st.editor.open(p, &EditState::default()));
    s.set_viewport(1200.0, 900.0, 1.0, 0.0, 0.0, 0.0, 0.0);
    s.fit();
    s.with(|st| {
        st.editor.tap_tool(Tool::Brush);
    });
    s
}

/// A frame gathered as the canvas gathers one (its pictures made with the session let go): how
/// long it took.
fn frame(s: &Session) -> Duration {
    let t = Instant::now();
    assert!(gather_away(&s.shared, 0.0, |_| true).is_some());
    t.elapsed()
}

fn touch(s: &Session, id: u64, phase: Phase, x: f32, time: f64) {
    s.pointer(PointerEvent {
        id,
        phase,
        kind: PointerKind::Touch,
        x,
        y: 450.0,
        pressure: 1.0,
        radius: 0.0,
        tilt: 0.0,
        orientation: 0.0,
        time,
    });
}

fn zoom(s: &Session) -> f32 {
    let m = s.view_map();
    m[0].hypot(m[1])
}

/// Entering a symbol of a big scene: the canvas's frames don't wait for the picture of the scene
/// drawn faintly behind it (made on the processor: here several times a frame's time). A pinch
/// shows at once, and the picture comes a moment later, as the canvas drawing it itself makes it.
#[test]
fn the_canvas_never_waits_for_the_picture_behind_an_open_symbol() {
    let (w, h) = (1920, 1080);
    // the picture behind made by the frame itself: how long a frame waits for it
    let held = session(classroom(w, h, 6));
    held.set_symbols_drawn_ahead(false);
    held.with(|st| enter_teacher(&mut st.editor));
    let waited = frame(&held);
    let made = held.with(|st| st.editor.symbol_context_picture().map(|(r, _)| r.read_rect(r.bounds())));
    let made = made.expect("made by the frame");
    println!("a frame making the picture behind: {waited:?}");
    assert!(waited >= Duration::from_millis(60), "the scene makes a slow picture behind ({waited:?})");

    // as the session draws the canvas: on a thread of its own
    let s = session(classroom(w, h, 6));
    s.with(|st| enter_teacher(&mut st.editor));
    let first = frame(&s);
    // a pinch, and the frame showing it
    let before = zoom(&s);
    touch(&s, 11, Phase::Down, 500.0, 50.0);
    touch(&s, 12, Phase::Down, 700.0, 50.01);
    for k in 1..=6 {
        let t = 50.02 + 0.03 * f64::from(k);
        touch(&s, 11, Phase::Move, 500.0 - 30.0 * k as f32, t);
        touch(&s, 12, Phase::Move, 700.0 + 30.0 * k as f32, t);
    }
    touch(&s, 11, Phase::Up, 320.0, 50.5);
    touch(&s, 12, Phase::Up, 880.0, 50.5);
    let pinched = frame(&s);
    let after = zoom(&s);
    println!("away: first frame {first:?}, the pinch's frame {pinched:?}; zoom {before} -> {after}");
    assert!(after > before * 1.5, "zoomed in: {before} -> {after}");
    assert!(first * 3 < waited, "the first frame waits for nothing: {first:?} against {waited:?}");
    assert!(pinched * 3 < waited, "nor the pinch's: {pinched:?} against {waited:?}");
    // the picture comes, the same as the frame made it
    let until = Instant::now() + (waited * 40).max(Duration::from_secs(30));
    let shown = loop {
        frame(&s);
        let shown = s.with(|st| st.editor.symbol_context_picture().map(|(r, _)| r.read_rect(r.bounds())));
        if shown.is_some() || Instant::now() > until {
            break shown;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let shown = shown.expect("the picture behind came");
    assert!(shown == made, "the same picture");
}
