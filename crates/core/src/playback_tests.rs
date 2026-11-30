//! Playback and scrubbing on a phone: what each frame costs the core, on the app's thread (the
//! interface reading the session again) and on the drawing thread (gathering the frame).

use std::time::{Duration, Instant};

use tooncraft_engine::easing::Easing;
use tooncraft_engine::effects::{Effect, EffectKind, GAUSSIAN_BLUR};
use tooncraft_engine::keyframes::{FLOAT, KeyValue, ROTATION};
use tooncraft_engine::project::{Drawing, Project};
use tooncraft_engine::projfile::EditState;
use tooncraft_engine::raster::Raster;

use crate::editor::Tool;
use crate::{Session, gather_away};

/// A third of a `w` × `h` canvas painted (a character's part).
fn part(w: u32, h: u32, shade: u8) -> Raster {
    let mut r = Raster::new(w, h);
    let (bw, bh) = (w / 3, h * 2 / 3);
    r.paste((w / 3) as i32, (h / 6) as i32, bw, bh, &[shade, shade / 2, 40, 255].repeat((bw * bh) as usize));
    r
}

/// A `w` × `h` scene of `rows` rows, each a drawing every two frames over 48 frames (24 drawings
/// of two layers, painted as a third of the canvas, the pictures shared), every third row turning
/// on keys; with `blur`, every fourth row's drawings blurred.
fn scene(w: u32, h: u32, rows: usize, blur: bool) -> Project {
    let mut p = Project::new("phone", w, h, 24);
    let shared = part(w, h, 90);
    let mut made = Vec::new();
    for i in 0..rows {
        let mut row = p.new_animation_layer(&format!("Part {i}"));
        let mut drawings: Vec<Drawing> = Vec::new();
        for k in 0..24u32 {
            let mut d = p.new_drawing(2 * k + 1, 2);
            d.layers[0].pixels = shared.clone();
            let mut lines = p.new_drawing_layer("Lines");
            lines.pixels = shared.clone();
            d.layers.insert(0, lines);
            if blur && i % 4 == 0 {
                let id = p.new_id();
                let mut fx = Effect::new(id, GAUSSIAN_BLUR);
                fx.kind = EffectKind::GaussianBlur { radius: 12.0, clip_to_bounds: false };
                d.layers[1].effects.push(fx);
            }
            drawings.push(d);
        }
        row.drawings = drawings;
        if i % 3 == 0 {
            let turn = row.keyframes.channel_mut(ROTATION, FLOAT).unwrap();
            turn.set(0, KeyValue::Float(0.0), &Easing::default());
            turn.set(47, KeyValue::Float(20.0), &Easing::default());
        }
        made.push(row);
    }
    p.scenes[0].layers = made;
    p
}

/// A session on `p` in a phone's window (1080 × 2400 pixels at 2.625), the brush in hand.
fn phone(p: Project) -> std::sync::Arc<Session> {
    let s = Session::new();
    s.with(|st| {
        st.editor.open(p, &EditState::default());
        st.editor.tap_tool(Tool::Brush);
    });
    s.set_viewport(1080.0, 2400.0, 2.625, 0.0, 0.0, 0.0, 0.0);
    s
}

/// What the interface reads again each time the session moves on (the editor screen's questions,
/// as a phone's asks them on each frame played or scrubbed to).
fn interface_reads(s: &Session) {
    std::hint::black_box(s.timeline());
    std::hint::black_box(s.tool_state());
    std::hint::black_box(s.wants_frames());
    std::hint::black_box(s.bone_bar());
    std::hint::black_box(s.mesh_bar());
    std::hint::black_box(s.symbol_path());
    std::hint::black_box(s.drawing_layers());
    std::hint::black_box(s.liquify_button());
    std::hint::black_box(s.edit_shape_button());
    std::hint::black_box(s.has_selection());
}

/// What a frame costs, on average over the scene's 48.
#[derive(Clone, Copy, Debug)]
struct Costs {
    /// The interface's reads (on the app's thread), the timeline's among them.
    reads: Duration,
    timeline: Duration,
    /// The frame gathered, its pictures made (on the drawing thread).
    gathered: Duration,
}

impl Costs {
    fn ms(d: Duration) -> f64 {
        d.as_secs_f64() * 1000.0
    }
}

/// Each of the 48 frames in turn, played (the clock stepping it) or scrubbed to.
fn per_frame(s: &Session, playing: bool) -> Costs {
    let (mut reads, mut timeline, mut gathered) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
    // the first frame makes every picture: not counted
    let _ = gather_away(&s.shared, 0.0, |_| true);
    if playing {
        s.with(|st| st.editor.play_pause(0.0));
    }
    for f in 1..=48u32 {
        if playing {
            s.with(|st| st.editor.tick((f64::from(f) - 0.5) / 24.0));
        } else {
            s.go_to_frame(f);
        }
        let t = Instant::now();
        interface_reads(s);
        reads += t.elapsed();
        let t = Instant::now();
        std::hint::black_box(s.timeline());
        timeline += t.elapsed();
        let t = Instant::now();
        std::hint::black_box(gather_away(&s.shared, 0.0, |_| true));
        gathered += t.elapsed();
    }
    Costs { reads: reads / 48, timeline: timeline / 48, gathered: gathered / 48 }
}

/// Playback and scrubbing on a phone-sized window over scenes of 12 and 24 rows (576 and 1,152
/// drawing layers), blurred or not, at 1920 × 1080 and at 4096 × 4096. The interface read the
/// timeline on every frame, and the timeline told each drawing's version by hashing each of its
/// layers' tiles (and whether it is clear by looking at them pixel by pixel): 5.5 ms a frame for
/// 12 rows at 1920 × 1080 on the PC (several times that on a phone, and more again on a larger
/// canvas), the frame's budget at 24 fps being 42 ms on the app's thread for everything. Each
/// picture now carries a stamp that changes with it, and keeps whether it is clear.
#[test]
fn a_played_or_scrubbed_frame_reads_the_timeline_quickly_whatever_the_canvas() {
    let mut seen = Vec::new();
    for (w, h, rows, blur, playing) in [
        (1920, 1080, 12, false, true),
        (1920, 1080, 12, false, false),
        (1920, 1080, 24, false, true),
        (1920, 1080, 12, true, true),
        (4096, 4096, 12, false, true),
    ] {
        let s = phone(scene(w, h, rows, blur));
        let c = per_frame(&s, playing);
        println!(
            "{w} × {h}, {rows} rows{}, {}: the interface's reads {:.3} ms (the timeline {:.3} ms), the frame gathered {:.2} ms",
            if blur { " (a quarter blurred)" } else { "" },
            if playing { "played" } else { "scrubbed" },
            Costs::ms(c.reads),
            Costs::ms(c.timeline),
            Costs::ms(c.gathered),
        );
        seen.push(c);
    }
    let [small, scrubbed, many, _blurred, large] = seen.as_slice() else { panic!() };
    // well inside a frame on the PC (5.47 ms and 10.6 ms before), so a phone several times slower
    // keeps up too
    assert!(Costs::ms(small.timeline) < 1.0, "{small:?}");
    assert!(Costs::ms(scrubbed.timeline) < 1.0, "{scrubbed:?}");
    assert!(Costs::ms(many.reads) < 2.0, "{many:?}");
    // the canvas's size no longer counts (8 times the tiles were 8 times the cost)
    assert!(large.timeline < small.timeline * 3 + Duration::from_micros(100), "{large:?} against {small:?}");
}
