//! Pointer events reaching the session: a move never waits on a frame holding the session, and a
//! pointer's moves come in one go (the transform tool takes the last of them alone).

use std::time::{Duration, Instant};

use tooncraft_engine::geom::Vec2;
use tooncraft_engine::project::Project;
use tooncraft_engine::projfile::EditState;

use crate::editor::Tool;
use crate::settings::Pref;
use crate::touch::{Phase, PointerEvent, PointerKind, TouchOutcome};
use crate::{PointerSample, Session, SettingsControl};

/// A session on a 400 × 300 canvas with a square painted at (150..250, 100..200), fitted to a
/// 1000 × 800 screen, the transform tool in hand moving the layer itself (not its pixels).
fn session() -> std::sync::Arc<Session> {
    let s = Session::new();
    let mut p = Project::new("p", 400, 300, 24);
    p.scenes[0].layers[0].drawings[0].layers[0].pixels.paste(150, 100, 100, 100, &[0, 0, 0, 255].repeat(100 * 100));
    s.with(|st| st.editor.open(p, &EditState::default()));
    s.set_viewport(1000.0, 800.0, 1.0, 0.0, 0.0, 0.0, 0.0);
    s.fit();
    s.settings_toggle(SettingsControl::Pref { pref: Pref::PixelEditSwitching }, false);
    s.tap_tool(Tool::Pointer);
    s.set_transform_snapping(false);
    s
}

/// Canvas point `at` on the screen.
fn on_screen(s: &Session, at: (f32, f32)) -> (f32, f32) {
    let m = s.view_map();
    let [a, b, c, d, e, f] = [m[0], m[1], m[2], m[3], m[4], m[5]];
    (a * at.0 + c * at.1 + e, b * at.0 + d * at.1 + f)
}

fn event(phase: Phase, at: (f32, f32)) -> PointerEvent {
    PointerEvent {
        id: 1,
        phase,
        kind: PointerKind::Mouse,
        x: at.0,
        y: at.1,
        pressure: 1.0,
        radius: 0.0,
        tilt: 0.0,
        orientation: 0.0,
        time: 0.0,
    }
}

fn sample(at: (f32, f32)) -> PointerSample {
    PointerSample { x: at.0, y: at.1, pressure: 1.0, radius: 0.0, tilt: 0.0, orientation: 0.0, ago: 0.0 }
}

/// Where the layer's transform puts the square's middle (canvas units; (200, 150) unmoved).
fn place(s: &Session) -> Vec2 {
    s.edit(|e| {
        e.current_drawing()
            .and_then(|d| d.layers.first())
            .map_or(Vec2::ZERO, |l| l.transform.matrix().apply(Vec2::new(200.0, 150.0)))
    })
}

/// While a frame holds the session (here held for 300 ms), the moves of a transform drag return
/// at once and wait beside it; the next to hold the session takes them in, the last alone, and
/// the layer is where the pointer went.
#[test]
fn a_move_while_a_frame_holds_the_session_waits_beside_it_and_is_taken_in_next() {
    let s = session();
    let start = place(&s);
    let from = on_screen(&s, (200.0, 150.0));
    let to = on_screen(&s, (260.0, 190.0));
    s.pointer(event(Phase::Down, from));
    let before = s.revision();
    let longest = std::thread::scope(|scope| {
        let held = s.shared.state.lock();
        let mover = scope.spawn(|| {
            let mut longest = Duration::ZERO;
            for k in 1..=20 {
                let f = k as f32 / 20.0;
                let at = (from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f);
                let t = Instant::now();
                s.pointer(event(Phase::Move, at));
                s.pointer_moves(1, PointerKind::Mouse, vec![sample(at)]);
                s.pointer_predicted(
                    1,
                    PointerKind::Mouse,
                    vec![crate::PredictedPoint { x: at.0, y: at.1, pressure: 1.0 }],
                );
                let _ = s.touch_due();
                longest = longest.max(t.elapsed());
            }
            longest
        });
        std::thread::sleep(Duration::from_millis(300));
        drop(held);
        mover.join().unwrap()
    });
    println!("the longest a move waited while a frame held the session: {longest:?}");
    assert!(longest < Duration::from_millis(50), "{longest:?}");
    // taken in by the next to hold the session: one move (the last) for the transform tool
    let after = s.revision();
    assert!(after.wrapping_sub(before) <= 2, "{before} then {after}");
    let moved = place(&s) - start;
    assert!((moved.x - 60.0).abs() < 0.01 && (moved.y - 40.0).abs() < 0.01, "{moved:?}");
    s.pointer(event(Phase::Up, to));
    assert!((place(&s).x - start.x - 60.0).abs() < 0.01);
    // one undo step
    s.edit(|e| e.undo());
    assert_eq!(place(&s), start);
}

/// A pointer's moves in one go: the transform tool takes the last alone (the session's revision
/// moves on once for ten places), a brush every place (a stroke round a corner passes through it).
#[test]
fn a_pointers_moves_in_one_go_take_the_last_alone_for_the_transform_tool_and_every_one_for_a_stroke() {
    let s = session();
    let start = place(&s);
    let from = on_screen(&s, (200.0, 150.0));
    s.pointer(event(Phase::Down, from));
    s.pointer(event(Phase::Move, on_screen(&s, (205.0, 150.0))));
    let before = s.revision();
    let samples: Vec<PointerSample> =
        (1..=10).map(|k| sample(on_screen(&s, (205.0 + 5.0 * k as f32, 150.0)))).collect();
    s.pointer_moves(1, PointerKind::Mouse, samples);
    let after = s.revision();
    assert_eq!(after.wrapping_sub(before), 1, "{before} then {after}");
    assert!((place(&s).x - start.x - 55.0).abs() < 0.01);
    s.pointer(event(Phase::Up, on_screen(&s, (255.0, 150.0))));
    // a brush (on a layer not moved): through the corner at (350, 50)
    let s = session();
    s.tap_tool(Tool::Brush);
    let corner = (350.0, 50.0);
    s.pointer(event(Phase::Down, on_screen(&s, (300.0, 50.0))));
    s.pointer_moves(
        1,
        PointerKind::Mouse,
        [(320.0, 50.0), (340.0, 50.0), corner, (350.0, 70.0), (350.0, 90.0)].map(|p| sample(on_screen(&s, p))).to_vec(),
    );
    s.pointer(event(Phase::Up, on_screen(&s, (350.0, 100.0))));
    let at_corner =
        s.edit(|e| e.current_drawing().and_then(|d| d.layers.first()).map_or([0; 4], |l| l.pixels.pixel_at(349, 51)));
    assert!(at_corner[3] > 0, "the stroke missed the corner: {at_corner:?}");
}

/// A two-finger event's sample: each finger's place, and how long before now it was taken.
type PinchStep = ((f32, f32), (f32, f32), f32);

/// Two fingers' places, as the interface hands over a two-finger event's samples: a place of
/// each in turn, in the order they happened, each with how long before now it was.
fn pinch_moves(s: &Session, steps: &[PinchStep]) {
    for &(a, b, ago) in steps {
        s.pointer_moves(1, PointerKind::Touch, vec![PointerSample { ago, ..sample(a) }]);
        s.pointer_moves(2, PointerKind::Touch, vec![PointerSample { ago, ..sample(b) }]);
    }
}

/// A slow pinch in whose samples come in together after the interface's thread stalled (a
/// tester's canvas glided back to the fit: every sample was stamped when it was handed over, so the
/// stalled 0.3 s of pinching counted as one sixtieth's step, shrinking the canvas below 0.85
/// in it, and the pinch was taken for a quick one): each sample keeps its own time, so the
/// canvas stays where the pinch left it. A pinch that is quick (half its spread in a step)
/// still fits the canvas, however late its samples come.
#[test]
fn a_slow_pinchs_samples_that_come_in_late_keep_their_own_times_and_fit_nothing() {
    let pinch = |ages: bool, steps: u32, each: f32| {
        let s = session();
        s.move_view(500.0, 400.0, 0.0, 0.0, 2.0, 0.0);
        let (y, mid) = (400.0, 500.0);
        let half = |k: u32| 200.0 * each.powi(k as i32);
        let age = |k: u32| if ages { (steps - k) as f32 / 60.0 } else { 0.0 };
        let down = if ages { (steps as f32 + 1.0) / 60.0 } else { 0.0 };
        assert!(s.pointer_now(1, Phase::Down, PointerKind::Touch, mid - 200.0, y, 1.0, 0.0, 0.0, 0.0, down).is_none());
        assert!(s.pointer_now(2, Phase::Down, PointerKind::Touch, mid + 200.0, y, 1.0, 0.0, 0.0, 0.0, down).is_none());
        let moves: Vec<_> = (1..=steps).map(|k| ((mid - half(k), y), (mid + half(k), y), age(k))).collect();
        pinch_moves(&s, &moves);
        // the next event, a frame later
        std::thread::sleep(Duration::from_millis(20));
        let last = half(steps) * 0.995;
        pinch_moves(&s, &[((mid - last, y), (mid + last, y), 0.0)]);
        let out = s.pointer_now(1, Phase::Up, PointerKind::Touch, mid - last, y, 1.0, 0.0, 0.0, 0.0, 0.0);
        let _ = s.pointer_now(2, Phase::Up, PointerKind::Touch, mid + last, y, 1.0, 0.0, 0.0, 0.0, 0.0);
        (out, s.edit(|e| e.view_gliding()))
    };
    // 18 sixtieths of a slow pinch (0.98 of the spread a sixtieth), 0.3 s, come in at once
    assert_eq!(pinch(true, 18, 0.98), (None, false), "kept their own times: no fit");
    // stamped when handed over, as they were: taken for one step, so for a quick pinch
    assert_eq!(pinch(false, 18, 0.98), (Some(TouchOutcome::Refit), true), "stamped on arrival");
    // a quick pinch (0.7 of the spread in a sixtieth) late as well: still fits
    assert_eq!(pinch(true, 2, 0.7), (Some(TouchOutcome::Refit), true), "a quick pinch");
}
