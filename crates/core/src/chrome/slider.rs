//! A settings card's slider while a press holds it, as the reference's sliders go: the knob grows
//! from its 12 at rest to 30 while held (and back when let go) over a tenth of a second; the further
//! the finger goes up or down from the track, the finer the knob moves (every 40 points one level
//! more, up to nine, each stretching the track by three quarters of itself again), the value never
//! jumping as the level changes; and let go, the value the finger set in its last moments (younger
//! than 0.033 s for a finger, 0.005 s for a pen) is dropped for the one before, so lifting doesn't
//! nudge it. The interfaces keep the [`SliderGrip`] a press gives and hand it back with each move.

use super::cards::{ROW_PAD, SLIDER_KNOB};

/// The knob while held, and how long it takes to grow to it or shrink back.
pub const SLIDER_KNOB_HELD: f32 = 30.0;
pub const SLIDER_KNOB_SECONDS: f64 = 0.1;
/// The finer levels: one more each this far up or down from the track's middle, at most this
/// many, each stretching the track by this share of itself.
pub const SLIDER_FINE_STEP: f32 = 40.0;
pub const SLIDER_FINE_LEVELS: u32 = 9;
pub const SLIDER_FINE_STRETCH: f32 = 0.75;
/// How many recent values a press keeps, and how young a value is dropped at the lift (a finger,
/// a pen).
pub const SLIDER_RECENT: usize = 5;
pub const SLIDER_LIFT_FINGER: f64 = 0.033;
pub const SLIDER_LIFT_PEN: f64 = 0.005;

/// A slider held by a press: the knob held `held` right of its middle (from
/// [`super::cards::slider_press`], 0 when it jumped to the finger), how fine it moves now
/// (`level`, 0: it follows the finger), where its stretched track starts (`origin`, moved so the
/// value stays when the level changes), the value it set last (`t`, 0 … 1) and its last few values
/// with their times (seconds), oldest first.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SliderGrip {
    pub held: f32,
    pub level: u32,
    pub origin: f32,
    pub t: f32,
    pub times: Vec<f64>,
    pub values: Vec<f32>,
}

/// The knob's travel on a card `width` wide: from its middle's first place, how far.
fn travel(width: f32) -> (f32, f32) {
    let from = ROW_PAD + SLIDER_KNOB / 2.0;
    (from, (width - 2.0 * from).max(1e-6))
}

fn keep(grip: &mut SliderGrip, now: f64) {
    grip.times.push(now);
    grip.values.push(grip.t);
    while grip.times.len() > SLIDER_RECENT {
        grip.times.remove(0);
        grip.values.remove(0);
    }
}

/// A press took a slider's knob at time `now`, the knob held `held` right of its middle, the value
/// (after any jump to the finger) `t`.
#[uniffi::export]
pub fn slider_grip(t: f32, held: f32, now: f64) -> SliderGrip {
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
    let held = if held.is_finite() { held } else { 0.0 };
    let mut grip = SliderGrip { held, level: 0, origin: 0.0, t, times: Vec::new(), values: Vec::new() };
    keep(&mut grip, now);
    grip
}

/// The finger holding `grip` on a card `width` wide is at `x` from the card's left and `y` from the
/// track's middle at time `now`: the grip with the value it sets (its `t`). Up or down from the
/// track the knob moves finer; back at the plain level with the value at an end and the finger past
/// it, the knob meets the finger again.
#[uniffi::export]
pub fn slider_follow(grip: SliderGrip, width: f32, x: f32, y: f32, now: f64) -> SliderGrip {
    let (from, plain) = travel(width);
    slider_follow_along(grip, from, plain, x, y, now)
}

/// [`slider_follow`] for a slider whose knob's middle travels `length` from `from` (the brush
/// editor's, along its whole track): the finger at `x` across and `y` from the track's middle.
#[uniffi::export]
pub fn slider_follow_along(grip: SliderGrip, from: f32, length: f32, x: f32, y: f32, now: f64) -> SliderGrip {
    let mut grip = grip;
    if !(x.is_finite() && y.is_finite() && from.is_finite() && length.is_finite()) {
        return grip;
    }
    let plain = length.max(1e-6);
    let level = ((y.abs() / SLIDER_FINE_STEP).floor() as u32).min(SLIDER_FINE_LEVELS);
    let span = plain * (1.0 + SLIDER_FINE_STRETCH * level as f32);
    // where the knob's middle would be on the plain track, from its first place
    let at = x - grip.held - from;
    if level != grip.level {
        grip.origin = at - grip.t * span;
        grip.level = level;
    }
    let mut t = ((at - grip.origin) / span).clamp(0.0, 1.0);
    if level == 0 && grip.origin != 0.0 {
        let under = at / plain;
        if (t <= 0.0 && under <= 0.0) || (t >= 1.0 && under >= 1.0) {
            grip.origin = 0.0;
            t = under.clamp(0.0, 1.0);
        }
    }
    grip.t = t;
    keep(&mut grip, now);
    grip
}

/// The value a slider held by `grip` keeps when let go at time `now` (by a `pen` or a finger): the
/// newest one set before the lift's last moments (the oldest kept when they all are that young).
#[uniffi::export]
pub fn slider_lift(grip: SliderGrip, now: f64, pen: bool) -> f32 {
    let young = if pen { SLIDER_LIFT_PEN } else { SLIDER_LIFT_FINGER };
    let settled = grip.times.iter().zip(&grip.values).rev().find(|(at, _)| now - **at >= young).map(|(_, v)| *v);
    settled.or(grip.values.first().copied()).unwrap_or(grip.t)
}

/// The knob's size (its diameter) at time `now`: growing to [`SLIDER_KNOB_HELD`] from a press at
/// `since` while `held`, else shrinking back to its 12 from the lift at `since` (ease in and out).
#[uniffi::export]
pub fn slider_knob_size(held: bool, since: f64, now: f64) -> f32 {
    let t = if SLIDER_KNOB_SECONDS <= 0.0 { 1.0 } else { ((now - since) / SLIDER_KNOB_SECONDS).clamp(0.0, 1.0) as f32 };
    let t = if t.is_finite() { t } else { 1.0 };
    let eased = crate::editor::reorder::ease_in_out(t);
    let (a, b) = if held { (SLIDER_KNOB, SLIDER_KNOB_HELD) } else { (SLIDER_KNOB_HELD, SLIDER_KNOB) };
    a + (b - a) * eased
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chrome::cards::{slider_knob_x, slider_value_at};

    const W: f32 = 270.0;

    /// A press at `x` (the knob jumping there) followed through `moves` (x, y) a frame apart.
    fn drag(x: f32, moves: &[(f32, f32)]) -> SliderGrip {
        let mut grip = slider_grip(slider_value_at(W, x), 0.0, 0.0);
        for (i, (mx, my)) in moves.iter().enumerate() {
            grip = slider_follow(grip, W, *mx, *my, 0.016 * (i + 1) as f64);
        }
        grip
    }

    #[test]
    fn up_or_down_from_the_track_the_knob_moves_finer_and_never_jumps() {
        let (from, plain) = travel(W);
        // on the track: the knob follows the finger
        let g = drag(100.0, &[(150.0, 0.0), (160.0, 39.0)]);
        assert_eq!(g.level, 0);
        assert!((slider_knob_x(W, g.t) - 160.0).abs() < 1e-3);
        // 40 above: level 1, nothing moves at the change; then 30 across moves it 30 / 1.75 of the
        // plain track's worth
        let g = slider_follow(g, W, 160.0, -40.0, 1.0);
        assert_eq!(g.level, 1);
        assert!((slider_knob_x(W, g.t) - 160.0).abs() < 1e-3);
        let before = g.t;
        let g = slider_follow(g, W, 190.0, -45.0, 1.1);
        assert!(((g.t - before) * plain - 30.0 / 1.75).abs() < 1e-3, "{}", (g.t - before) * plain);
        // far up: nine levels at most (×7.75)
        let g = slider_follow(g, W, 190.0, -1000.0, 1.2);
        assert_eq!(g.level, SLIDER_FINE_LEVELS);
        let before = g.t;
        let g = slider_follow(g, W, 221.0, -1000.0, 1.3);
        assert!(((g.t - before) * plain - 31.0 / 7.75).abs() < 1e-3);
        // back on the track the value stays where it was, then moves one to one again
        let g = slider_follow(g, W, 221.0, 3.0, 1.4);
        assert_eq!(g.level, 0);
        assert!((g.t - before - 31.0 / 7.75 / plain).abs() < 1e-5);
        let t0 = g.t;
        let g = slider_follow(g, W, 231.0, 3.0, 1.5);
        assert!(((g.t - t0) * plain - 10.0).abs() < 1e-3);
        // pushed past the right end at the plain level: the knob meets the finger again coming back
        let g = slider_follow(g, W, 400.0, 0.0, 1.6);
        assert_eq!(g.t, 1.0);
        assert_eq!(g.origin, 0.0);
        let g = slider_follow(g, W, 120.0, 0.0, 1.7);
        assert!((slider_knob_x(W, g.t) - 120.0).abs() < 1e-3);
        assert!(from > 0.0);
        // nothing changes for a point that isn't a number
        let same = slider_follow(g.clone(), W, f32::NAN, 0.0, 1.8);
        assert_eq!(same, g);
    }

    #[test]
    fn a_slider_along_a_whole_track_moves_finer_the_same_way() {
        // the brush editor's: the knob's middle from 20 to 320
        let mut g = slider_grip(0.5, 0.0, 0.0);
        g = slider_follow_along(g, 20.0, 300.0, 200.0, 0.0, 0.1);
        assert!((g.t - 0.6).abs() < 1e-5);
        g = slider_follow_along(g, 20.0, 300.0, 200.0, 85.0, 0.2);
        assert_eq!(g.level, 2);
        g = slider_follow_along(g, 20.0, 300.0, 250.0, 85.0, 0.3);
        assert!((g.t - (0.6 + 50.0 / 2.5 / 300.0)).abs() < 1e-5);
    }

    #[test]
    fn a_held_knob_keeps_its_place_under_the_finger() {
        // taken 4 right of its middle: moving 20 moves it 20, still 4 left of the finger
        let start = slider_value_at(W, 100.0);
        let mut g = slider_grip(start, 4.0, 0.0);
        g = slider_follow(g, W, 124.0, 2.0, 0.1);
        assert!((slider_knob_x(W, g.t) - 120.0).abs() < 1e-3);
    }

    #[test]
    fn the_lift_drops_the_values_of_its_last_moments() {
        // a drag ending in a quick flick: the finger's last 0.033 s dropped
        let mut g = slider_grip(0.2, 0.0, 0.0);
        for (at, x) in [(0.1, 100.0), (0.2, 120.0), (0.3, 140.0), (0.31, 170.0), (0.32, 200.0)] {
            g = slider_follow(g, W, x, 0.0, at);
        }
        assert_eq!(g.times.len(), SLIDER_RECENT);
        let kept = slider_lift(g.clone(), 0.335, false);
        assert!((slider_knob_x(W, kept) - 140.0).abs() < 1e-3, "{}", slider_knob_x(W, kept));
        // a pen's only the last 0.005 s
        let pen = slider_lift(g.clone(), 0.324, true);
        assert!((slider_knob_x(W, pen) - 170.0).abs() < 1e-3);
        // let go a while after the last move: the last value
        assert_eq!(slider_lift(g.clone(), 1.0, false), g.t);
        // a quick tap: the value it jumped to (nothing older)
        let tap = slider_grip(0.7, 0.0, 5.0);
        assert_eq!(slider_lift(tap, 5.01, false), 0.7);
    }

    #[test]
    fn the_knob_grows_while_held_and_shrinks_back_in_a_tenth_of_a_second() {
        assert_eq!(slider_knob_size(true, 0.0, 0.0), SLIDER_KNOB);
        let half = slider_knob_size(true, 0.0, SLIDER_KNOB_SECONDS / 2.0);
        assert!((half - (SLIDER_KNOB + SLIDER_KNOB_HELD) / 2.0).abs() < 1e-3, "{half}");
        assert_eq!(slider_knob_size(true, 0.0, 1.0), SLIDER_KNOB_HELD);
        assert_eq!(slider_knob_size(false, 2.0, 2.0), SLIDER_KNOB_HELD);
        assert_eq!(slider_knob_size(false, 2.0, 2.2), SLIDER_KNOB);
        // slow at first (ease in and out)
        assert!(slider_knob_size(true, 0.0, 0.01) - SLIDER_KNOB < (SLIDER_KNOB_HELD - SLIDER_KNOB) * 0.1);
        assert_eq!(slider_knob_size(true, 0.0, f64::NAN), SLIDER_KNOB_HELD);
    }
}
