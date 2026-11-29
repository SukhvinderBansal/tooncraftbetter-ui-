//! Shape Assist on the canvas (Settings › Gestures): a brush or eraser stroke whose pen rests at
//! its end for the delay turns into the shape it looks like (see
//! [`tooncraft_engine::shape_assist`]) and is drawn again as that shape, in the stroke's own undo
//! step. Until the pen lifts the shape follows it (a second finger down makes an ellipse a circle).
//!
//! The pen rests when no input comes for the delay (the interfaces ask when through
//! [`Editor::shape_assist_due`]) or when inputs keep coming without it moving.

use tooncraft_engine::brush::stroke::Sample;
use tooncraft_engine::geom::Vec2;
use tooncraft_engine::shape_assist::{Shape, ShapeInput, ShapeKind, recognise, rested};

use super::{Editor, Tool};

/// Settings › Gestures › Shape Assist: on, and how long the pen rests (seconds).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShapeAssistSettings {
    pub on: bool,
    pub delay: f64,
}

impl Default for ShapeAssistSettings {
    fn default() -> ShapeAssistSettings {
        ShapeAssistSettings { on: true, delay: 0.6 }
    }
}

/// A stroke Shape Assist watches: the pen's inputs so far, the shape they became, whether it
/// changed since it was drawn, and whether a second finger is down.
#[derive(Clone, Debug, Default)]
pub(crate) struct Shaping {
    inputs: Vec<ShapeInput>,
    shape: Option<Shape>,
    dirty: bool,
    round: bool,
}

impl Editor {
    /// Settings › Gestures › Shape Assist: on, and its delay (seconds, 0.1 to 1.5).
    pub fn set_shape_assist(&mut self, on: bool, delay: f64) {
        let delay = if delay.is_finite() { delay.clamp(0.1, 1.5) } else { 0.6 };
        self.shape_settings = ShapeAssistSettings { on, delay };
        if !on {
            self.shaping = None;
        }
    }

    /// A brush or eraser stroke began: Shape Assist watches it (while it is on, and not while the
    /// stroke is held to the ruler or a guide).
    pub(super) fn shaping_begin(&mut self) {
        let watches = self.shape_settings.on
            && matches!(self.tool, Tool::Brush | Tool::Eraser)
            && self.stroke.is_some()
            && self.ge.assist.is_none();
        self.shaping = watches.then(Shaping::default);
    }

    /// The pen went on to screen point `screen` (`sample` where on the canvas): kept for the
    /// shape to come; true when there is a shape already, which follows the pen instead (drawn
    /// again as the canvas next shows).
    pub(super) fn shaping_input(&mut self, screen: Vec2, sample: Sample) -> bool {
        let Some(sh) = self.shaping.as_mut() else { return false };
        let input = ShapeInput {
            at: Vec2::new(sample.x, sample.y),
            screen,
            pressure: sample.pressure,
            tilt: sample.tilt,
            orientation: sample.orientation,
            roll: sample.roll,
            time: sample.time.unwrap_or(0.0),
        };
        match sh.shape.as_mut() {
            Some(shape) => {
                shape.follow(input, sh.round);
                sh.dirty = true;
                self.changed();
                true
            }
            None => {
                sh.inputs.push(input);
                false
            }
        }
    }

    /// When (the pen's clock) the pen will have rested long enough for its stroke to turn into a
    /// shape, if no input comes before then.
    pub fn shape_assist_due(&self) -> Option<f64> {
        let sh = self.shaping.as_ref().filter(|s| s.shape.is_none() && s.inputs.len() > 2)?;
        // a moment after the delay: the rest must be longer than it
        Some(sh.inputs.last()?.time + self.shape_settings.delay + 1e-3)
    }

    /// The pen's clock is at `now`: if it has rested long enough, its stroke turns into a shape.
    /// True when it did.
    pub fn shape_assist_tick(&mut self, now: f64) -> bool {
        if self.shape_assist_due().is_none_or(|due| now < due) {
            return false;
        }
        self.shape_check(now)
    }

    /// The stroke turns into its shape if the pen has rested at time `now` and the stroke looks
    /// like one. True when it did.
    pub(super) fn shape_check(&mut self, now: f64) -> bool {
        let unit = self.viewport().density.max(1e-3);
        let delay = self.shape_settings.delay;
        let Some(sh) = self.shaping.as_ref() else { return false };
        if sh.shape.is_some() || !rested(&sh.inputs, now, delay, unit) {
            return false;
        }
        let Some(shape) = recognise(&sh.inputs, unit) else { return false };
        if let Some(sh) = self.shaping.as_mut() {
            sh.shape = Some(shape);
            sh.dirty = true;
        }
        self.shape_flush();
        true
    }

    /// A shape changed since it was drawn: the stroke is taken back and laid again as the shape.
    pub(super) fn shape_flush(&mut self) {
        let Some(sh) = self.shaping.as_mut().filter(|s| s.dirty) else { return };
        sh.dirty = false;
        let Some(shape) = sh.shape.as_ref() else { return };
        let inputs = shape.inputs(self.view.to_screen());
        if !self.restart_paint_stroke() {
            self.shaping = None;
            return;
        }
        let samples = inputs
            .iter()
            .map(|i| Sample {
                x: i.at.x,
                y: i.at.y,
                pressure: i.pressure,
                tilt: i.tilt,
                orientation: i.orientation,
                roll: i.roll,
                time: Some(i.time),
            })
            .collect();
        self.add_samples(samples);
    }

    /// A second finger went down (or all came up) while the pen draws: an ellipse the stroke
    /// became is made a circle through the pen.
    pub fn set_shape_round(&mut self, on: bool) {
        let Some(sh) = self.shaping.as_mut() else { return };
        if sh.round == on {
            return;
        }
        sh.round = on;
        if on && let Some(shape) = sh.shape.as_mut() {
            shape.follow(shape.pen(), true);
            sh.dirty = true;
            self.changed();
        }
    }

    /// What the stroke under way turned into, if it did.
    pub fn shaped(&self) -> Option<ShapeKind> {
        self.shaping.as_ref()?.shape.as_ref().map(|s| s.kind)
    }

    /// The shape the stroke under way turned into, if it did.
    pub fn shape(&self) -> Option<&Shape> {
        self.shaping.as_ref()?.shape.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use tooncraft_engine::project::Project;

    use super::super::Viewport;
    use super::*;
    use crate::touch::{Phase, PointerEvent, PointerKind, Touches};

    /// An editor with a thin brush (4 px).
    fn editor() -> Editor {
        let mut e = Editor::new(Project::new("t", 200, 100, 24));
        e.set_viewport(Viewport { width: 300.0, height: 200.0, density: 1.0, insets: [0.0; 4] });
        e.set_brush_size_px(4.0);
        e
    }

    fn pixel(e: &Editor, x: u32, y: u32) -> [u8; 4] {
        e.current_drawing().map_or([0; 4], |d| d.layers[0].pixels.pixel(x, y))
    }

    /// A pen event at canvas point (x, y), time `t`.
    fn pen(e: &Editor, id: u64, phase: Phase, x: f32, y: f32, t: f64) -> PointerEvent {
        let at = e.view().to_screen().apply(Vec2::new(x, y));
        PointerEvent {
            id,
            phase,
            kind: PointerKind::Pen,
            x: at.x,
            y: at.y,
            pressure: 1.0,
            radius: 0.0,
            tilt: 0.0,
            orientation: 0.0,
            time: t,
        }
    }

    /// The pen's event at canvas point (x, y), time `t`, handled.
    fn send(e: &mut Editor, touches: &mut Touches, id: u64, phase: Phase, x: f32, y: f32, t: f64) {
        let ev = pen(e, id, phase, x, y, t);
        touches.handle(e, ev);
    }

    /// Drags the pen through canvas `points`, one every hundredth of a second from time `t0`;
    /// returns the time of the last.
    fn drag(e: &mut Editor, touches: &mut Touches, points: &[Vec2], t0: f64) -> f64 {
        let mut t = t0;
        for (k, p) in points.iter().enumerate() {
            let phase = if k == 0 { Phase::Down } else { Phase::Move };
            send(e, touches, 1, phase, p.x, p.y, t);
            t += 0.01;
        }
        t - 0.01
    }

    /// A wobbly stroke from (20, 20) to (180, 20) by way of `n` points, a little off the line (8 px
    /// at most, first at x 47).
    fn wobbly(n: usize) -> Vec<Vec2> {
        (0..=n)
            .map(|k| {
                let t = k as f32 / n as f32;
                Vec2::new(20.0 + 160.0 * t, 20.0 + 8.0 * (t * 3.0 * std::f32::consts::PI).sin())
            })
            .collect()
    }

    fn inked(e: &Editor, x: u32, y: u32) -> bool {
        pixel(e, x, y)[3] > 0
    }

    #[test]
    fn a_stroke_whose_pen_rests_past_the_delay_turns_into_its_shape_in_one_undo_step() {
        let mut e = editor();
        let mut touches = Touches::default();
        let steps = e.history.len();
        let pts = wobbly(80);
        let last = drag(&mut e, &mut touches, &pts, 0.0);
        // drawn as it went: off the straight line at its wobble
        assert!(inked(&e, 47, 28));
        assert_eq!(e.shaped(), None);
        // the pen rests: the shape comes once the delay has passed (0.6 s by default), not before
        let due = e.shape_assist_due().unwrap();
        assert!((due - (last + 0.6)).abs() < 0.01, "{due}");
        assert!(!e.shape_assist_tick(last + 0.5));
        assert!(e.shape_assist_tick(due));
        assert_eq!(e.shaped(), Some(ShapeKind::Line));
        // drawn again straight from end to end: the wobble's ink is gone, the line's there
        assert!(inked(&e, 100, 20) && inked(&e, 178, 20));
        assert!(!inked(&e, 47, 28) && !inked(&e, 47, 26));
        // the pen lifts: one undo step, which takes the whole stroke away
        send(&mut e, &mut touches, 1, Phase::Up, 180.0, 20.0, due + 0.01);
        assert_eq!(e.shaped(), None);
        assert_eq!(e.history.len(), steps + 1);
        e.undo();
        assert!(!inked(&e, 100, 20));
    }

    #[test]
    fn the_shape_comes_while_inputs_keep_coming_without_the_pen_moving_and_follows_it_after() {
        let mut e = editor();
        let mut touches = Touches::default();
        let pts = wobbly(80);
        let mut t = drag(&mut e, &mut touches, &pts, 0.0);
        // the pen keeps sending inputs where it rests: the shape comes at the first past the delay
        while e.shaped().is_none() && t < 2.0 {
            t += 0.05;
            send(&mut e, &mut touches, 1, Phase::Move, 180.0, 20.0, t);
        }
        assert!(t > 0.8 + 0.6 - 1e-6 && t < 0.8 + 0.7, "{t}");
        assert_eq!(e.shaped(), Some(ShapeKind::Line));
        // still down, the pen moves on: the line's end goes with it, drawn as the canvas shows
        send(&mut e, &mut touches, 1, Phase::Move, 180.0, 90.0, t + 0.05);
        let _ = e.render_frame();
        assert!(inked(&e, 100, 55) && !inked(&e, 178, 20));
        send(&mut e, &mut touches, 1, Phase::Up, 180.0, 90.0, t + 0.1);
        assert!(inked(&e, 178, 89));
    }

    #[test]
    fn no_shape_when_the_pen_moves_on_lifts_first_or_shape_assist_is_off() {
        let mut e = editor();
        let mut touches = Touches::default();
        // lifted before the delay: the stroke as drawn
        let last = drag(&mut e, &mut touches, &wobbly(80), 0.0);
        assert!(!e.shape_assist_tick(last + 0.3));
        send(&mut e, &mut touches, 1, Phase::Up, 180.0, 20.0, last + 0.3);
        assert_eq!(e.shape_assist_due(), None);
        assert!(inked(&e, 47, 28));
        // off in Settings: nothing waits for the pen to rest
        e.set_shape_assist(false, 0.6);
        let last = drag(&mut e, &mut touches, &wobbly(80), 5.0);
        assert_eq!(e.shape_assist_due(), None);
        assert!(!e.shape_assist_tick(last + 5.0));
        send(&mut e, &mut touches, 1, Phase::Up, 180.0, 20.0, last + 5.0);
        // its delay as Settings says (0.1 to 1.5)
        e.set_shape_assist(true, 1.2);
        let last = drag(&mut e, &mut touches, &wobbly(80), 20.0);
        let due = e.shape_assist_due().unwrap();
        assert!((due - (last + 1.2)).abs() < 0.01);
        send(&mut e, &mut touches, 1, Phase::Up, 180.0, 20.0, last + 0.1);
        // the smudge never turns into a shape
        e.tap_tool(Tool::Smudge);
        let _ = drag(&mut e, &mut touches, &wobbly(80), 40.0);
        assert_eq!(e.shape_assist_due(), None);
        send(&mut e, &mut touches, 1, Phase::Up, 180.0, 20.0, 41.0);
    }

    #[test]
    fn a_second_finger_down_makes_the_ellipse_the_pen_drew_a_circle() {
        let mut e = editor();
        let mut touches = Touches::default();
        // a wide oval about (100, 60), round once and a little more
        let pts: Vec<Vec2> = (0..=200)
            .map(|k| k as f32 / 200.0 * std::f32::consts::TAU * 1.03)
            .map(|t| Vec2::new(100.0 + 60.0 * t.cos(), 60.0 + 30.0 * t.sin()))
            .collect();
        let last = drag(&mut e, &mut touches, &pts, 0.0);
        assert!(e.shape_assist_tick(last + 0.61));
        assert_eq!(e.shaped(), Some(ShapeKind::Ellipse));
        let el = e.shape().and_then(|s| s.ellipse).unwrap();
        assert!(el.closed && (el.a - 60.0).abs() < 2.0 && (el.b - 30.0).abs() < 2.0, "{el:?}");
        // a finger down while the pen holds: a circle through the pen
        let finger =
            PointerEvent { id: 9, kind: PointerKind::Touch, ..pen(&e, 9, Phase::Down, 10.0, 10.0, last + 0.7) };
        touches.handle(&mut e, finger);
        let el = e.shape().and_then(|s| s.ellipse).unwrap();
        assert!((el.a - el.b).abs() < 1e-3, "{el:?}");
        let pen_at = e.shape().unwrap().pen().at;
        assert!((el.a - pen_at.distance(el.centre)).abs() < 1e-3);
        touches.handle(&mut e, PointerEvent { phase: Phase::Up, ..finger });
        send(&mut e, &mut touches, 1, Phase::Up, pen_at.x, pen_at.y, last + 0.8);
        // drawn as the circle: ink a radius above the middle
        let up = el.centre - Vec2::new(0.0, el.a);
        assert!(inked(&e, up.x.round() as u32, up.y.round() as u32), "{up:?}");
    }
}
