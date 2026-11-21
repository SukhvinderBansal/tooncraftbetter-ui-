//! The canvas's pointers as the system gives them, turned into what they mean: the pen (or a
//! mouse) draws; one finger draws; two fingers move, zoom and turn the canvas (a second finger soon
//! after the first calls the first one's stroke off); a quick tap of two fingers undoes, of three
//! redoes; a quick pinch in fits the canvas again.

use tooncraft_engine::geom::Vec2;

use crate::editor::Editor;

/// What kind of pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PointerKind {
    Touch,
    Pen,
    Mouse,
}

/// Where a pointer is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Phase {
    Down,
    Move,
    Up,
    Cancel,
}

/// One pointer event, in screen units, at `time` seconds.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct PointerEvent {
    pub id: u64,
    pub phase: Phase,
    pub kind: PointerKind,
    pub x: f32,
    pub y: f32,
    /// 0..1 (a finger or mouse: 1).
    pub pressure: f32,
    /// The touch's larger radius in screen units, 0 when unknown.
    pub radius: f32,
    /// A pen's tilt from upright (radians, 0 to a quarter turn when it lies flat) and the way it
    /// leans on the screen (radians, 0 toward the top, turning clockwise); 0 when not known.
    pub tilt: f32,
    pub orientation: f32,
    pub time: f64,
}

/// The touch settings (Settings › Gestures).
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct GestureSettings {
    pub finger_drawing: bool,
    pub rotate_with_two_fingers: bool,
    pub pinch_to_refocus: bool,
    pub two_finger_tap_undo: bool,
    pub three_finger_tap_redo: bool,
}

impl Default for GestureSettings {
    fn default() -> GestureSettings {
        GestureSettings {
            finger_drawing: true,
            rotate_with_two_fingers: true,
            pinch_to_refocus: true,
            two_finger_tap_undo: true,
            three_finger_tap_redo: true,
        }
    }
}

/// A touch larger than this (interface units) is a palm, and ignored.
pub const PALM_RADIUS: f32 = 40.0;
/// A second finger this soon after the first (seconds) makes the first one's stroke a gesture.
pub const STROKE_GRACE: f64 = 0.25;
/// A tap lasts at most this long (seconds) and moves at most this far (interface units).
pub const TAP_TIME: f64 = 0.35;
pub const TAP_SLOP: f32 = 10.0;
/// A pinch this quick (seconds) that shrinks the canvas below this fits it again.
pub const QUICK_PINCH_TIME: f64 = 0.3;
pub const QUICK_PINCH_SCALE: f32 = 0.75;

/// What a touch did beyond the editor's own changes, for the interface to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum TouchOutcome {
    Undo,
    Redo,
    Refit,
}

#[derive(Clone, Copy, Debug)]
struct Finger {
    id: u64,
    at: Vec2,
    from: Vec2,
}

#[derive(Clone, Copy, Debug)]
struct Gesture {
    centre: Vec2,
    spread: f32,
    angle: f32,
    started: f64,
    scale: f32,
}

#[derive(Clone, Copy, Debug)]
struct Tap {
    started: f64,
    fingers: usize,
    moved: bool,
}

/// The pointers down on the canvas.
#[derive(Debug, Default)]
pub struct Touches {
    fingers: Vec<Finger>,
    /// The pointer drawing, and when its stroke began.
    drawing: Option<(u64, f64)>,
    gesture: Option<Gesture>,
    /// Fingers lifted after a gesture don't draw until all are up.
    held: bool,
    tap: Option<Tap>,
    /// A finger put down while a knob of the motion path was dragged (the knob's other handle
    /// stays put while it is down).
    knob_finger: Option<u64>,
    pub settings: GestureSettings,
    /// The pen's pressure curve (Settings › Tools), none for the pressure as it comes.
    pub curve: Option<crate::settings::Curve>,
}

impl Touches {
    /// Takes one event; returns what it did beyond drawing and moving the canvas.
    pub fn handle(&mut self, e: &mut Editor, ev: PointerEvent) -> Option<TouchOutcome> {
        let at = Vec2::new(ev.x, ev.y);
        if !at.is_finite() {
            return None;
        }
        let mut pressure = if ev.pressure.is_finite() && ev.pressure > 0.0 { ev.pressure.min(1.0) } else { 1.0 };
        if ev.kind == PointerKind::Pen
            && let Some(curve) = &self.curve
        {
            pressure = curve.apply(pressure);
        }
        e.set_pen_time(ev.time);
        // only a pen leans
        if ev.kind == PointerKind::Pen {
            e.set_pen_angles(ev.tilt, ev.orientation);
        } else {
            e.set_pen_angles(0.0, 0.0);
        }
        match ev.kind {
            PointerKind::Pen | PointerKind::Mouse => {
                self.pen(e, ev, at, pressure);
                None
            }
            PointerKind::Touch => self.touch(e, ev, at),
        }
    }

    fn pen(&mut self, e: &mut Editor, ev: PointerEvent, at: Vec2, pressure: f32) {
        match ev.phase {
            Phase::Down => {
                // the pen takes over from a finger drawing
                if self.drawing.is_some() {
                    e.stroke_end();
                }
                self.drawing = e.stroke_begin(at, pressure).then_some((ev.id, ev.time));
            }
            Phase::Move if self.drawing.is_some_and(|(id, _)| id == ev.id) => e.stroke_to(at, pressure),
            Phase::Up if self.drawing.is_some_and(|(id, _)| id == ev.id) => {
                e.stroke_to(at, pressure);
                e.stroke_end();
                self.drawing = None;
            }
            Phase::Cancel if self.drawing.is_some_and(|(id, _)| id == ev.id) => {
                e.cancel_stroke();
                self.drawing = None;
            }
            _ => {}
        }
    }

    fn touch(&mut self, e: &mut Editor, ev: PointerEvent, at: Vec2) -> Option<TouchOutcome> {
        let density = e.viewport().density;
        match ev.phase {
            Phase::Down => {
                if ev.radius.is_finite() && ev.radius > PALM_RADIUS * density {
                    return None;
                }
                // a second finger while a knob of the motion path is dragged: no gesture, the
                // knob's other handle stays put
                if self.drawing.is_some_and(|(id, _)| id != ev.id) && e.dragging_knob() {
                    self.knob_finger = Some(ev.id);
                    e.set_knob_alone(true);
                    if let Some(t) = self.tap.as_mut() {
                        t.moved = true;
                    }
                    return None;
                }
                self.fingers.retain(|f| f.id != ev.id);
                self.fingers.push(Finger { id: ev.id, at, from: at });
                let n = self.fingers.len();
                match self.tap.as_mut() {
                    Some(t) => t.fingers = t.fingers.max(n),
                    None => self.tap = Some(Tap { started: ev.time, fingers: n, moved: false }),
                }
                if n == 1 {
                    // the transform, path and text tools take a finger whatever the drawing setting
                    // says
                    let takes = self.settings.finger_drawing
                        || e.guide_takes(at)
                        || matches!(
                            e.tool(),
                            crate::editor::Tool::Pointer
                                | crate::editor::Tool::Path
                                | crate::editor::Tool::Text
                                | crate::editor::Tool::Bone
                                | crate::editor::Tool::Mesh
                        );
                    if takes && self.drawing.is_none() && !self.held {
                        self.drawing = e.stroke_begin(at, 1.0).then_some((ev.id, ev.time));
                    }
                } else if n == 2 {
                    if let Some((id, began)) = self.drawing
                        && self.fingers.iter().any(|f| f.id == id)
                    {
                        if ev.time - began < STROKE_GRACE {
                            e.cancel_stroke();
                        } else {
                            e.stroke_end();
                        }
                        self.drawing = None;
                    }
                    self.start_gesture(ev.time);
                }
                None
            }
            Phase::Move => {
                let slop = TAP_SLOP * density;
                let f = self.fingers.iter_mut().find(|f| f.id == ev.id)?;
                f.at = at;
                if f.at.distance(f.from) > slop
                    && let Some(t) = self.tap.as_mut()
                {
                    t.moved = true;
                }
                if self.drawing.is_some_and(|(id, _)| id == ev.id) {
                    e.stroke_to(at, 1.0);
                } else if self.gesture.is_some() {
                    self.move_gesture(e);
                }
                None
            }
            Phase::Up | Phase::Cancel => {
                if self.knob_finger == Some(ev.id) {
                    self.knob_finger = None;
                    e.set_knob_alone(false);
                    return None;
                }
                let known = self.fingers.iter().any(|f| f.id == ev.id);
                self.fingers.retain(|f| f.id != ev.id);
                if self.drawing.is_some_and(|(id, _)| id == ev.id) {
                    if ev.phase == Phase::Up {
                        e.stroke_to(at, 1.0);
                        e.stroke_end();
                    } else {
                        e.cancel_stroke();
                    }
                    self.drawing = None;
                }
                let mut outcome = None;
                if let Some(g) = self.gesture
                    && self.fingers.len() < 2
                {
                    self.gesture = None;
                    self.held = true;
                    if self.settings.pinch_to_refocus
                        && ev.time - g.started < QUICK_PINCH_TIME
                        && g.scale < QUICK_PINCH_SCALE
                    {
                        e.fit();
                        outcome = Some(TouchOutcome::Refit);
                    }
                }
                if self.fingers.is_empty() {
                    self.held = false;
                    if let Some(t) = self.tap.take()
                        && known
                        && ev.phase == Phase::Up
                        && !t.moved
                        && ev.time - t.started <= TAP_TIME
                        && outcome.is_none()
                    {
                        if t.fingers == 2 && self.settings.two_finger_tap_undo {
                            e.undo();
                            outcome = Some(TouchOutcome::Undo);
                        } else if t.fingers == 3 && self.settings.three_finger_tap_redo {
                            e.redo();
                            outcome = Some(TouchOutcome::Redo);
                        }
                    }
                }
                outcome
            }
        }
    }

    /// The first two fingers' middle, spread and angle.
    fn pair(&self) -> Option<(Vec2, f32, f32)> {
        let (a, b) = (self.fingers.first()?.at, self.fingers.get(1)?.at);
        let d = b - a;
        Some((a.lerp(b, 0.5), d.length(), d.y.atan2(d.x)))
    }

    fn start_gesture(&mut self, time: f64) {
        if let Some((centre, spread, angle)) = self.pair() {
            self.gesture = Some(Gesture { centre, spread, angle, started: time, scale: 1.0 });
        }
    }

    fn move_gesture(&mut self, e: &mut Editor) {
        let Some((centre, spread, angle)) = self.pair() else { return };
        let Some(g) = self.gesture.as_mut() else { return };
        let scale = if g.spread > 1e-3 && spread > 1e-3 { spread / g.spread } else { 1.0 };
        let mut turn = angle - g.angle;
        if turn > std::f32::consts::PI {
            turn -= std::f32::consts::TAU;
        } else if turn < -std::f32::consts::PI {
            turn += std::f32::consts::TAU;
        }
        let turn = if self.settings.rotate_with_two_fingers { turn } else { 0.0 };
        e.gesture(g.centre, centre - g.centre, scale, turn);
        g.scale *= scale;
        *g = Gesture { centre, spread, angle, ..*g };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::Viewport;
    use tooncraft_engine::project::Project;

    fn editor() -> Editor {
        let mut e = Editor::new(Project::new("t", 200, 100, 24));
        e.set_viewport(Viewport { width: 300.0, height: 200.0, density: 1.0, insets: [0.0; 4] });
        e
    }

    fn ev(id: u64, phase: Phase, kind: PointerKind, x: f32, y: f32, time: f64) -> PointerEvent {
        PointerEvent { id, phase, kind, x, y, pressure: 1.0, radius: 0.0, tilt: 0.0, orientation: 0.0, time }
    }

    fn touch(
        t: &mut Touches,
        e: &mut Editor,
        id: u64,
        phase: Phase,
        x: f32,
        y: f32,
        time: f64,
    ) -> Option<TouchOutcome> {
        t.handle(e, ev(id, phase, PointerKind::Touch, x, y, time))
    }

    fn painted(e: &Editor) -> bool {
        e.clip().unwrap().layers[0].drawings.iter().any(|d| !d.is_clear())
    }

    #[test]
    fn the_pressure_curve_changes_only_the_pens_pressure() {
        fn ink(curve: Option<crate::settings::Curve>, kind: PointerKind) -> u64 {
            let (mut e, mut t) = (editor(), Touches::default());
            t.curve = curve;
            t.handle(&mut e, ev(1, Phase::Down, kind, 100.0, 100.0, 0.0));
            t.handle(&mut e, ev(1, Phase::Move, kind, 150.0, 100.0, 0.1));
            t.handle(&mut e, ev(1, Phase::Up, kind, 200.0, 100.0, 0.2));
            let d = e.clip().unwrap().layers[0].drawings.iter().find(|d| !d.is_clear()).unwrap().clone();
            let px = &d.layers[0].pixels;
            (0..200).flat_map(|x| (0..100).map(move |y| (x, y))).map(|(x, y)| u64::from(px.pixel(x, y)[3])).sum()
        }
        let flat = || crate::settings::Curve::from_points(vec![(0.0, 0.0), (1.0, 0.0)]);
        // a curve flat at nothing lightens the pen's stroke, not the mouse's
        assert!(ink(flat(), PointerKind::Pen) < ink(None, PointerKind::Pen));
        assert_eq!(ink(flat(), PointerKind::Mouse), ink(None, PointerKind::Mouse));
    }

    #[test]
    fn the_pen_draws() {
        let (mut e, mut t) = (editor(), Touches::default());
        t.handle(&mut e, ev(1, Phase::Down, PointerKind::Pen, 100.0, 100.0, 0.0));
        t.handle(&mut e, ev(1, Phase::Move, PointerKind::Pen, 150.0, 100.0, 0.1));
        t.handle(&mut e, ev(1, Phase::Up, PointerKind::Pen, 160.0, 100.0, 0.2));
        assert!(painted(&e) && e.can_undo() && !e.stroking());
    }

    #[test]
    fn a_second_finger_soon_after_calls_the_stroke_off_and_moves_the_canvas() {
        let (mut e, mut t) = (editor(), Touches::default());
        touch(&mut t, &mut e, 1, Phase::Down, 100.0, 100.0, 0.0);
        touch(&mut t, &mut e, 1, Phase::Move, 110.0, 100.0, 0.05);
        assert!(painted(&e));
        touch(&mut t, &mut e, 2, Phase::Down, 200.0, 100.0, 0.1);
        assert!(!painted(&e) && !e.can_undo());
        let before = e.view().zoom();
        // spread from 90 to 180 apart: twice the zoom
        touch(&mut t, &mut e, 2, Phase::Move, 290.0, 100.0, 0.5);
        assert!((e.view().zoom() / before - 2.0).abs() < 1e-3);
        touch(&mut t, &mut e, 2, Phase::Up, 290.0, 100.0, 0.6);
        // the finger left behind doesn't draw
        touch(&mut t, &mut e, 1, Phase::Move, 50.0, 50.0, 0.7);
        touch(&mut t, &mut e, 1, Phase::Up, 50.0, 50.0, 0.8);
        assert!(!painted(&e));
    }

    #[test]
    fn a_long_stroke_is_kept_when_a_second_finger_comes() {
        let (mut e, mut t) = (editor(), Touches::default());
        touch(&mut t, &mut e, 1, Phase::Down, 100.0, 100.0, 0.0);
        touch(&mut t, &mut e, 1, Phase::Move, 150.0, 100.0, 0.5);
        touch(&mut t, &mut e, 2, Phase::Down, 200.0, 150.0, 1.0);
        assert!(painted(&e) && e.can_undo());
    }

    #[test]
    fn two_finger_tap_undoes_and_three_redoes() {
        let (mut e, mut t) = (editor(), Touches::default());
        e.add_drawing();
        touch(&mut t, &mut e, 1, Phase::Down, 100.0, 100.0, 0.0);
        touch(&mut t, &mut e, 2, Phase::Down, 150.0, 100.0, 0.02);
        touch(&mut t, &mut e, 1, Phase::Up, 100.0, 100.0, 0.1);
        assert_eq!(touch(&mut t, &mut e, 2, Phase::Up, 150.0, 100.0, 0.12), Some(TouchOutcome::Undo));
        assert_eq!(e.timeline().rows[0].cells.len(), 1);
        for (id, x) in [(1, 100.0), (2, 150.0), (3, 200.0)] {
            touch(&mut t, &mut e, id, Phase::Down, x, 100.0, 1.0);
        }
        touch(&mut t, &mut e, 1, Phase::Up, 100.0, 100.0, 1.1);
        touch(&mut t, &mut e, 2, Phase::Up, 150.0, 100.0, 1.1);
        assert_eq!(touch(&mut t, &mut e, 3, Phase::Up, 200.0, 100.0, 1.15), Some(TouchOutcome::Redo));
        assert_eq!(e.timeline().rows[0].cells.len(), 2);
        // too slow for a tap
        touch(&mut t, &mut e, 1, Phase::Down, 100.0, 100.0, 2.0);
        touch(&mut t, &mut e, 2, Phase::Down, 150.0, 100.0, 2.0);
        touch(&mut t, &mut e, 1, Phase::Up, 100.0, 100.0, 3.0);
        assert_eq!(touch(&mut t, &mut e, 2, Phase::Up, 150.0, 100.0, 3.0), None);
    }

    #[test]
    fn a_quick_pinch_in_fits_the_canvas_and_palms_are_ignored() {
        let (mut e, mut t) = (editor(), Touches::default());
        e.gesture(Vec2::ZERO, Vec2::new(40.0, 0.0), 1.5, 0.0);
        let fitted = {
            let mut f = editor();
            f.fit();
            f.view()
        };
        touch(&mut t, &mut e, 1, Phase::Down, 50.0, 100.0, 0.0);
        touch(&mut t, &mut e, 2, Phase::Down, 250.0, 100.0, 0.0);
        touch(&mut t, &mut e, 2, Phase::Move, 100.0, 100.0, 0.1);
        touch(&mut t, &mut e, 1, Phase::Up, 50.0, 100.0, 0.15);
        assert_eq!(touch(&mut t, &mut e, 2, Phase::Up, 100.0, 100.0, 0.2), None);
        assert_eq!(e.view(), fitted);
        let mut palm = ev(9, Phase::Down, PointerKind::Touch, 100.0, 100.0, 5.0);
        palm.radius = 60.0;
        t.handle(&mut e, palm);
        assert!(!e.stroking());
    }
}
