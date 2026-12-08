//! A tablet's touches and presses kept whole before the interface and the canvas take them.
//!
//! Tablet drivers send what a pen does in ways of their own. Some lift the pen and land it again
//! within a few milliseconds while it draws (a stroke broken into dots); some lose a lift, so the
//! next landing comes while the last is still down (the interface, which follows the first touch
//! down until it lifts, then takes no more taps: nothing can be closed); some lose a landing, so a
//! pen pressing comes only as moves. And a pen's tap slides a few points as it lands (a small
//! tablet makes each of its millimetres several of the screen's), or is slow, past what a click
//! allows. Here:
//!
//! - a pen's (or the mouse's) lift followed within [`JOIN_WINDOW`] by a landing within
//!   [`JOIN_REACH`] of it is no lift: the stroke goes on (the lift is held back that long), and
//!   the pen's moves meanwhile, up off the tablet, are not the stroke's;
//! - a pen landing while the last pen touch never lifted ends that one first;
//! - a pen moving with pressure that never landed lands where it is, unless the system says it
//!   isn't touching (a pen hovering with a little pressure left); such a landing lifts as soon as
//!   the pressure goes or the system says it is up, as no lift will come for it;
//! - the system saying a pen lifted, or that it is up as it moves, when no lift came ends its
//!   touch (unless it landed again since);
//! - the mouse pressed by a tablet's pen (its driver's Windows Ink off) lets go [`TIP_LIFT`] after
//!   the pen's own packets say its tip went up, if the driver's release hasn't come by then;
//! - the interface's pointer stays where a pen landed until it slides past [`TAP_SLIDE`] (its taps
//!   are taps; drags start from there).
//!
//! Each odd thing is told in the log (a few times each, then counted).

use std::collections::HashMap;

/// How soon after a lift a landing joins the stroke it lifted from (seconds), and how near
/// (points).
pub const JOIN_WINDOW: f64 = 0.04;
pub const JOIN_REACH: f32 = 24.0;
/// How far a pen's tap may slide and still be a tap (points).
pub const TAP_SLIDE: f32 = 12.0;
/// How long a press may be held and still be a tap (seconds): a desktop's buttons take a slow
/// click; a tablet's pen often is.
pub const SLOW_TAP: f64 = 2.0;
/// How long after a tablet's pen moving the mouse lifts its tip (as its packets say) the mouse's
/// press lets go if the driver's own release hasn't come (seconds): past the join's window, so a
/// driver's release, which comes with the packet, always comes first.
pub const TIP_LIFT: f64 = 0.08;
/// How long before the mouse's press the pen's tip may have touched and still be that press's
/// (seconds): a driver's packet may come a moment before the press it makes.
pub const TIP_EARLY: f64 = 0.25;

/// What a tablet's pen moving the mouse did last, as its own packets say (WinTab): when its tip
/// last touched and last went up (the guard's clock); none of either while nothing says.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tip {
    pub down: Option<f64>,
    pub up: Option<f64>,
}

/// A touch's phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

/// What came: a touch (`pen` when the system says it is a pen, or it has a pressure; `contact`
/// whether the system says the pen is touching, where it says), or the mouse's left button. Places
/// in logical points; `time` in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Touch { id: u64, phase: Phase, x: f32, y: f32, force: Option<f32>, pen: bool, contact: Option<bool> },
    Mouse { pressed: bool, x: f32, y: f32 },
}

/// A lift held back, to see whether a landing joins it.
#[derive(Clone, Copy, Debug)]
struct Held {
    input: Input,
    at: f64,
}

/// The pen touch handed on as down: its id (as handed on), where it was last, its force, when it
/// last landed (or landed again and joined), and whether that landing was made here for a pen
/// pressing with none.
#[derive(Clone, Copy, Debug)]
struct Down {
    id: u64,
    x: f32,
    y: f32,
    force: Option<f32>,
    landed: f64,
    made: bool,
}

/// How many of each odd thing were told, and seen.
#[derive(Default)]
struct Told {
    counts: HashMap<&'static str, u32>,
}

impl Told {
    /// The first few of `kind` told in full, then every 100th with its count.
    fn note(&mut self, kind: &'static str, text: impl FnOnce() -> String) -> Option<String> {
        let n = self.counts.entry(kind).or_default();
        *n += 1;
        let line = match *n {
            1..=3 => text(),
            n if n % 100 == 0 => format!("{} ({n} times so far)", text()),
            _ => return None,
        };
        log::info!("{line}");
        Some(line)
    }
}

/// See the module.
#[derive(Default)]
pub struct Guard {
    down: Option<Down>,
    /// A later touch joined to the one down: its id, and the id it is handed on as.
    joined: Option<(u64, u64)>,
    held_touch: Option<Held>,
    mouse_down: bool,
    /// When the mouse's press now down was handed on (none while it is up, or its release held).
    mouse_since: Option<f64>,
    held_mouse: Option<Held>,
    told: Told,
    /// The log's lines, kept for the tests.
    #[cfg(test)]
    pub lines: Vec<String>,
}

fn far(a: (f32, f32), b: (f32, f32), reach: f32) -> bool {
    (a.0 - b.0).hypot(a.1 - b.1) > reach
}

impl Guard {
    fn note(&mut self, kind: &'static str, text: impl FnOnce() -> String) {
        let _line = self.told.note(kind, text);
        #[cfg(test)]
        if let Some(line) = _line {
            self.lines.push(line);
        }
    }

    /// When a lift held back is due to be handed on (see [`Guard::tick`]).
    pub fn due(&self) -> Option<f64> {
        [self.held_touch, self.held_mouse].iter().flatten().map(|h| h.at + JOIN_WINDOW).reduce(f64::min)
    }

    /// The time is `now`: the lifts held back past [`JOIN_WINDOW`], to hand on.
    pub fn tick(&mut self, now: f64) -> Vec<Input> {
        let mut out = Vec::new();
        if let Some(h) = self.held_touch.filter(|h| now - h.at > JOIN_WINDOW) {
            self.held_touch = None;
            self.joined = None;
            out.push(h.input);
        }
        if let Some(h) = self.held_mouse.filter(|h| now - h.at > JOIN_WINDOW) {
            self.held_mouse = None;
            out.push(h.input);
        }
        out
    }

    /// The system says pen `id` lifted at `at` (its pointer let go): a touch still down that no
    /// lift came for ends where it was last (one that landed again since and joined goes on; its
    /// moves since, hovering, don't keep it down).
    pub fn lifted(&mut self, id: u64, at: f64, now: f64) -> Vec<Input> {
        let Some(d) = self.down.filter(|d| d.id == id || self.joined.is_some_and(|(j, _)| j == id)) else {
            return Vec::new();
        };
        if d.landed > at {
            return Vec::new();
        }
        self.note("lost lift", || "pen: the system lifted it but its lift never came: it lifts".to_owned());
        let up =
            Input::Touch { id: d.id, phase: Phase::Ended, x: d.x, y: d.y, force: d.force, pen: true, contact: None };
        self.event(up, now)
    }

    /// Whether the mouse's press is down, its release not yet handed on.
    pub fn mouse_held(&self) -> bool {
        self.mouse_since.is_some()
    }

    /// Whether a release of the mouse's press is held back (see [`JOIN_WINDOW`]).
    pub fn holds_mouse_release(&self) -> bool {
        self.held_mouse.is_some()
    }

    /// When the mouse's press is to let go because the tablet's pen pressing it lifted its tip
    /// (`tip`, as its packets say) with no release from its driver: the tip touched during this
    /// press (or a moment before it, [`TIP_EARLY`]) and is up; [`TIP_LIFT`] after it went up, or
    /// after the press where that came after (the driver's release came before its press). None
    /// while the press isn't a pen's that lifted.
    pub fn tip_due(&self, tip: Tip) -> Option<f64> {
        let since = self.mouse_since?;
        let (down, up) = (tip.down?, tip.up?);
        (up > down && down >= since - TIP_EARLY).then_some(up.max(since) + TIP_LIFT)
    }

    /// The time is `now`, the mouse pointer at `at`: the mouse's press lets go if the tablet's pen
    /// pressing it lifted its tip (`tip`) [`TIP_LIFT`] ago and its driver's release never came
    /// (see [`Guard::tip_due`]); what to hand on (the release, held back as any).
    pub fn tip_lift(&mut self, tip: Tip, at: (f32, f32), now: f64) -> Vec<Input> {
        match self.tip_due(tip) {
            Some(due) if now >= due => {
                self.note("tip up", || {
                    "pen: its tip went up but the mouse's press it made never let go: it lets go".to_owned()
                });
                self.mouse(false, at, now)
            }
            _ => Vec::new(),
        }
    }

    /// `input` came at `now`: what to hand on (none, it, or more).
    pub fn event(&mut self, input: Input, now: f64) -> Vec<Input> {
        match input {
            Input::Touch { pen: false, .. } => vec![input],
            Input::Touch { id, phase, x, y, force, pen: true, contact } => {
                self.pen(id, phase, (x, y), force, contact, now)
            }
            Input::Mouse { pressed, x, y } => self.mouse(pressed, (x, y), now),
        }
    }

    fn pen(
        &mut self,
        id: u64,
        phase: Phase,
        at: (f32, f32),
        force: Option<f32>,
        contact: Option<bool>,
        now: f64,
    ) -> Vec<Input> {
        let mut out = Vec::new();
        let touch = |id, phase, (x, y): (f32, f32), force| Input::Touch { id, phase, x, y, force, pen: true, contact };
        // as handed on: a touch joined to the one down goes on as it
        let as_id = match self.joined {
            Some((j, to)) if j == id => to,
            _ => id,
        };
        match phase {
            Phase::Started => {
                // a lift a moment ago, near: the stroke goes on
                if let Some(h) = self.held_touch
                    && let Input::Touch { id: was, x, y, .. } = h.input
                    && now - h.at <= JOIN_WINDOW
                    && !far((x, y), at, JOIN_REACH)
                {
                    self.held_touch = None;
                    let ms = (now - h.at) * 1000.0;
                    self.note("joined", || format!("pen: lifted and landed again within {ms:.0} ms: one stroke"));
                    if was != id {
                        self.joined = Some((id, was));
                    }
                    self.down = Some(Down { id: was, x: at.0, y: at.1, force, landed: now, made: false });
                    out.push(touch(was, Phase::Moved, at, force));
                    return out;
                }
                out.extend(self.tick(f64::INFINITY));
                // the last landing never lifted: it lifts first
                if let Some(d) = self.down.take() {
                    self.note("landed twice", || {
                        "pen: a landing came while the last never lifted: that one lifts first".to_owned()
                    });
                    out.push(touch(d.id, Phase::Ended, (d.x, d.y), d.force));
                }
                self.joined = None;
                self.down = Some(Down { id, x: at.0, y: at.1, force, landed: now, made: false });
                out.push(touch(id, Phase::Started, at, force));
            }
            Phase::Moved => {
                // pressing: touching, where the system says (a pen hovering with a little pressure
                // left isn't); else with a pressure
                let pressing = contact.unwrap_or_else(|| force.is_some_and(|f| f > 0.0));
                let held_here =
                    self.held_touch.is_some_and(|h| matches!(h.input, Input::Touch { id: held, .. } if held == as_id));
                match self.down {
                    // the system says the pen is up though its lift never came: it lifts here
                    Some(d) if d.id == as_id && contact == Some(false) => {
                        self.note("up with no lift", || {
                            "pen: the system says it is up but its lift never came: it lifts".to_owned()
                        });
                        return self.pen(id, Phase::Ended, at, force, contact, now);
                    }
                    // a landing made here (none came) lifts as the pressure goes: no lift will
                    // come for it
                    Some(d) if d.id == as_id && d.made && !pressing => {
                        self.note("made landing lifts", || {
                            "pen: a landing made for it lifts as it stops pressing".to_owned()
                        });
                        return self.pen(id, Phase::Ended, at, force, contact, now);
                    }
                    Some(d) if d.id == as_id => {
                        self.down = Some(Down { x: at.0, y: at.1, force, ..d });
                        out.push(touch(as_id, Phase::Moved, at, force));
                    }
                    // pressing with no landing (lost): it lands here (joining a lift a moment ago,
                    // near, as a landing would)
                    None if pressing => {
                        self.note("no landing", || "pen: pressing with no landing before: it lands".to_owned());
                        let out = self.pen(id, Phase::Started, at, force, contact, now);
                        if let Some(d) = self.down.as_mut() {
                            d.made = true;
                        }
                        return out;
                    }
                    // up off the tablet while its lift is held back: not the stroke's
                    _ if held_here => {}
                    // hovering (or another pen's moves while one is down)
                    _ => out.push(touch(id, Phase::Moved, at, force)),
                }
            }
            Phase::Ended => {
                if self.down.is_some_and(|d| d.id == as_id) {
                    self.down = None;
                    out.extend(self.tick(f64::INFINITY));
                    self.held_touch = Some(Held { input: touch(as_id, Phase::Ended, at, force), at: now });
                }
            }
            Phase::Cancelled => {
                if self.down.is_some_and(|d| d.id == as_id) {
                    self.down = None;
                    self.joined = None;
                    out.push(touch(as_id, Phase::Cancelled, at, force));
                }
            }
        }
        out
    }

    fn mouse(&mut self, pressed: bool, at: (f32, f32), now: f64) -> Vec<Input> {
        let input = Input::Mouse { pressed, x: at.0, y: at.1 };
        if pressed {
            if let Some(h) = self.held_mouse
                && let Input::Mouse { x, y, .. } = h.input
                && now - h.at <= JOIN_WINDOW
                && !far((x, y), at, JOIN_REACH)
            {
                self.held_mouse = None;
                self.mouse_down = true;
                self.mouse_since = Some(now);
                let ms = (now - h.at) * 1000.0;
                self.note("mouse joined", || format!("mouse: let go and pressed again within {ms:.0} ms: one stroke"));
                return Vec::new();
            }
            let mut out: Vec<Input> = self.held_mouse.take().map(|h| h.input).into_iter().collect();
            self.mouse_down = true;
            self.mouse_since = Some(now);
            out.push(input);
            return out;
        }
        self.mouse_since = None;
        if !std::mem::take(&mut self.mouse_down) {
            return vec![input];
        }
        let out: Vec<Input> = self.held_mouse.take().map(|h| h.input).into_iter().collect();
        self.held_mouse = Some(Held { input, at: now });
        out
    }
}

/// Where the interface's pointer is while a pen touches: held where it landed until it slides past
/// [`TAP_SLIDE`], so a tap that slid a little is still a tap (and a drag starts from where it
/// landed).
#[derive(Default)]
pub struct TapHold {
    /// Where the pen landed, when, and whether it has slid past the tap's reach.
    landed: Option<((f32, f32), f64, bool)>,
}

impl TapHold {
    /// A pen touch did `phase` at `at` (points) at `now`: where the interface's pointer is to be
    /// (where it landed while it is a tap's), and at a lift whether it was a tap that slid or was
    /// slow (its slide, points, and how long it was held).
    pub fn pen(&mut self, phase: Phase, at: (f32, f32), now: f64) -> ((f32, f32), Option<(f32, f64)>) {
        match phase {
            Phase::Started => {
                self.landed = Some((at, now, false));
                (at, None)
            }
            Phase::Moved => match self.landed.as_mut() {
                Some((from, _, slid)) => {
                    *slid |= far(*from, at, TAP_SLIDE);
                    (if *slid { at } else { *from }, None)
                }
                None => (at, None),
            },
            Phase::Ended | Phase::Cancelled => match self.landed.take() {
                Some((from, when, false)) => {
                    let slide = (from.0 - at.0).hypot(from.1 - at.1);
                    (from, (phase == Phase::Ended).then_some((slide, now - when)))
                }
                _ => (at, None),
            },
        }
    }
}

/// The interface's events made of a pen's touch (`events`, the touch among them, as egui-winit
/// makes them: the touch, then the pointer it moves and presses), at `now`: the pointer held where
/// the pen landed while the touch is a tap's (see [`TapHold`]); a tap that slid or was slow told.
pub fn hold_pointer(hold: &mut TapHold, notes: &mut TapNotes, events: &mut [egui::Event], now: f64) {
    let touch = events.iter().find_map(|e| match e {
        egui::Event::Touch { phase, pos, .. } => Some((*phase, *pos)),
        _ => None,
    });
    let Some((phase, pos)) = touch else { return };
    let phase = match phase {
        egui::TouchPhase::Start => Phase::Started,
        egui::TouchPhase::Move => Phase::Moved,
        egui::TouchPhase::End => Phase::Ended,
        egui::TouchPhase::Cancel => Phase::Cancelled,
    };
    let (at, tap) = hold.pen(phase, (pos.x, pos.y), now);
    let at = egui::pos2(at.0, at.1);
    for e in events.iter_mut() {
        match e {
            egui::Event::PointerMoved(p) => *p = at,
            egui::Event::PointerButton { pos, .. } => *pos = at,
            _ => {}
        }
    }
    if let Some((slide, held)) = tap {
        odd_tap(notes, slide, held);
    }
}

/// A tap of the pen that slid `slide` points or was held `held` seconds, past what a mouse's click
/// allows: told in the log (a few times, then counted).
pub fn odd_tap(told: &mut TapNotes, slide: f32, held: f64) {
    if slide > 6.0 || held > 0.8 {
        told.0.note("odd tap", || format!("pen: a tap slid {slide:.0} points and was held {held:.2} s: still a tap"));
    }
}

/// The log's count of odd taps.
#[derive(Default)]
pub struct TapNotes(Told);

#[cfg(test)]
mod tests {
    use super::*;

    fn pen(id: u64, phase: Phase, x: f32, y: f32) -> Input {
        Input::Touch { id, phase, x, y, force: Some(0.5), pen: true, contact: None }
    }

    /// A pen's touch as the system gives one on Windows: its pressure, and whether it touches.
    fn ink(id: u64, phase: Phase, x: f32, force: Option<f32>, contact: bool) -> Input {
        Input::Touch { id, phase, x, y: 0.0, force, pen: true, contact: Some(contact) }
    }

    /// The phases and ids handed on for `inputs`, each at its time, then the held ones at `end`.
    fn run(g: &mut Guard, inputs: &[(f64, Input)], end: f64) -> Vec<(u64, Phase)> {
        let mut out: Vec<Input> = inputs.iter().flat_map(|(t, i)| g.event(*i, *t)).collect();
        out.extend(g.tick(end));
        out.iter()
            .map(|i| match i {
                Input::Touch { id, phase, .. } => (*id, *phase),
                Input::Mouse { pressed, .. } => (u64::MAX, if *pressed { Phase::Started } else { Phase::Ended }),
            })
            .collect()
    }

    #[test]
    fn a_pen_lifted_and_landed_again_at_once_draws_one_stroke() {
        use Phase::*;
        // a driver lifting the pen and landing it again every few milliseconds while it draws
        // (the stroke came out as dots), a new pointer each time or the same
        let mut g = Guard::default();
        let mut inputs = vec![(0.0, pen(1, Started, 10.0, 10.0))];
        let (mut cur, mut fresh) = (1u64, 100u64);
        for k in 0..20u32 {
            let t = 0.01 + f64::from(k) * 0.02;
            let x = 12.0 + k as f32 * 3.0;
            inputs.push((t, pen(cur, Moved, x, 10.0)));
            inputs.push((t + 0.002, pen(cur, Ended, x, 10.0)));
            let id = if k % 2 == 0 {
                cur
            } else {
                fresh += 1;
                fresh
            };
            inputs.push((t + 0.006, pen(id, Started, x + 1.0, 10.0)));
            cur = id;
        }
        inputs.push((0.5, pen(cur, Moved, 80.0, 10.0)));
        inputs.push((0.51, pen(cur, Ended, 80.0, 10.0)));
        let out = run(&mut g, &inputs, 1.0);
        // one landing, one lift, all of it under the first pointer
        assert_eq!(out.iter().filter(|(_, p)| *p == Started).count(), 1, "{out:?}");
        assert_eq!(out.iter().filter(|(_, p)| *p == Ended).count(), 1, "{out:?}");
        assert!(out.iter().all(|(id, _)| *id == 1), "{out:?}");
        assert_eq!(out.last(), Some(&(1, Ended)));
        // told, but not twenty times
        let joined = g.lines.iter().filter(|l| l.contains("landed again")).count();
        assert!((1..=3).contains(&joined), "{:?}", g.lines);
        // a real lift (past the window) and a landing elsewhere: two strokes
        let mut g = Guard::default();
        let out = run(
            &mut g,
            &[(0.0, pen(1, Started, 0.0, 0.0)), (0.1, pen(1, Ended, 5.0, 0.0)), (0.2, pen(2, Started, 6.0, 0.0))],
            0.3,
        );
        assert_eq!(out, [(1, Started), (1, Ended), (2, Started)]);
        // quick but far: two strokes
        let mut g = Guard::default();
        let out = run(
            &mut g,
            &[(0.0, pen(1, Started, 0.0, 0.0)), (0.1, pen(1, Ended, 5.0, 0.0)), (0.11, pen(2, Started, 200.0, 0.0))],
            0.3,
        );
        assert_eq!(out, [(1, Started), (1, Ended), (2, Started)]);
        // the lift is handed on once its window has passed (a frame later)
        let mut g = Guard::default();
        assert_eq!(g.event(pen(1, Started, 0.0, 0.0), 0.0).len(), 1);
        assert!(g.event(pen(1, Ended, 0.0, 0.0), 0.1).is_empty());
        assert_eq!(g.due(), Some(0.1 + JOIN_WINDOW));
        assert!(g.tick(0.12).is_empty());
        assert_eq!(g.tick(0.2).len(), 1);
        assert_eq!(g.due(), None);
    }

    #[test]
    fn a_landing_while_the_last_never_lifted_lifts_it_first_so_taps_are_heard_again() {
        use Phase::*;
        let mut g = Guard::default();
        // the lift of pointer 1 lost; pointer 2 lands
        let out = run(
            &mut g,
            &[(0.0, pen(1, Started, 0.0, 0.0)), (0.05, pen(1, Moved, 3.0, 0.0)), (0.5, pen(2, Started, 300.0, 40.0))],
            0.6,
        );
        assert_eq!(out, [(1, Started), (1, Moved), (1, Ended), (2, Started)]);
        assert!(g.lines.iter().any(|l| l.contains("never lifted")), "{:?}", g.lines);
        // the system said pointer 2 lifted, no lift came: it lifts
        let up = g.lifted(2, 0.65, 0.7);
        assert!(up.is_empty(), "held a moment");
        assert_eq!(
            g.tick(1.0),
            [Input::Touch { id: 2, phase: Ended, x: 300.0, y: 40.0, force: Some(0.5), pen: true, contact: None }]
        );
        assert!(g.lifted(2, 0.65, 1.1).is_empty(), "once");
        // told of a lift late, after the pen landed again and joined it: the stroke goes on
        let mut g = Guard::default();
        let out = run(
            &mut g,
            &[(0.0, pen(1, Started, 0.0, 0.0)), (0.1, pen(1, Ended, 5.0, 0.0)), (0.11, pen(3, Started, 6.0, 0.0))],
            0.12,
        );
        assert_eq!(out, [(1, Started), (1, Moved)]);
        assert!(g.lifted(1, 0.1, 0.2).is_empty() && g.lifted(3, 0.1, 0.2).is_empty());
        assert_eq!(g.event(pen(3, Moved, 9.0, 0.0), 0.3), [pen(1, Moved, 9.0, 0.0)]);
        // pressing with no landing: it lands where it is; hovering (no pressure) passes as it is
        let mut g = Guard::default();
        let hover = Input::Touch { id: 4, phase: Moved, x: 1.0, y: 1.0, force: None, pen: true, contact: None };
        assert_eq!(g.event(hover, 0.0), [hover]);
        let out = run(&mut g, &[(0.1, pen(4, Moved, 2.0, 2.0)), (0.2, pen(4, Ended, 2.0, 2.0))], 0.5);
        assert_eq!(out, [(4, Started), (4, Ended)]);
        // fingers pass untouched
        let finger = Input::Touch { id: 9, phase: Started, x: 0.0, y: 0.0, force: None, pen: false, contact: None };
        assert_eq!(g.event(finger, 0.6), [finger]);
    }

    /// A tablet's pen that still reads a little pressure off the tablet (the system says it isn't
    /// touching) draws nothing once it lifts: its hovering never lands a stroke again, nor joins
    /// the one it lifted from, and none of it is handed on as that stroke's moves while its lift
    /// is held back. (Before, the first such move after the lift landed a stroke that then
    /// followed the hovering pen until it touched the tablet again.)
    #[test]
    fn a_pen_hovering_with_pressure_left_draws_nothing_once_it_lifts() {
        use Phase::*;
        let mut g = Guard::default();
        let mut out = Vec::new();
        out.extend(g.event(ink(7, Started, 0.0, Some(0.4), true), 0.0));
        out.extend(g.event(ink(7, Moved, 10.0, Some(0.5), true), 0.01));
        out.extend(g.event(ink(7, Ended, 12.0, Some(0.2), false), 0.02));
        // two seconds of hovering 120 times a second, at 2 % pressure, moving away
        for k in 0..240u32 {
            let t = 0.025 + f64::from(k) / 120.0;
            out.extend(g.tick(t));
            out.extend(g.event(ink(7, Moved, 13.0 + k as f32, Some(0.02), false), t));
        }
        out.extend(g.tick(3.0));
        let phases: Vec<Phase> = out
            .iter()
            .filter_map(|i| match i {
                Input::Touch { phase, .. } => Some(*phase),
                Input::Mouse { .. } => None,
            })
            .collect();
        assert_eq!(phases.iter().filter(|p| **p == Started).count(), 1, "{phases:?}");
        assert_eq!(phases.iter().filter(|p| **p == Ended).count(), 1, "{phases:?}");
        // the lift where it lifted; nothing of the hover in between as the stroke's
        let ended = phases.iter().position(|p| *p == Ended).unwrap();
        assert_eq!(&phases[..=ended], [Started, Moved, Ended], "{phases:?}");
        assert!(matches!(out[ended], Input::Touch { x, .. } if x == 12.0));
        // after it, the hover goes on as a hover's moves (the canvas shows the brush there)
        assert!(phases[ended + 1..].iter().all(|p| *p == Moved));
        assert!(g.down.is_none());
    }

    /// A landing made for a pen that pressed with none (its driver lost it) lifts as soon as its
    /// pressure goes, where the system says nothing of touching: no lift will come for it, and its
    /// hovering would otherwise go on as the stroke.
    #[test]
    fn a_landing_made_for_a_pen_lifts_as_its_pressure_goes() {
        use Phase::*;
        let mut g = Guard::default();
        let hover = |x: f32| Input::Touch { id: 5, phase: Moved, x, y: 0.0, force: None, pen: true, contact: None };
        let pressing =
            |x: f32, f: f32| Input::Touch { id: 5, phase: Moved, x, y: 0.0, force: Some(f), pen: true, contact: None };
        // (each event after the lifts due by then, as the app hands them on)
        let mut out = Vec::new();
        for (t, i) in [
            (0.0, pressing(0.0, 0.3)),
            (0.01, pressing(2.0, 0.4)),
            (0.02, hover(4.0)),
            (0.5, hover(60.0)),
            (0.6, hover(90.0)),
        ] {
            out.extend(g.tick(t));
            out.extend(g.event(i, t));
        }
        let phases: Vec<Phase> =
            out.iter().filter_map(|i| if let Input::Touch { phase, .. } = i { Some(*phase) } else { None }).collect();
        // lifted where the pressure went; the moves after it a hover's, the touch no longer down
        assert_eq!(phases, [Started, Moved, Ended, Moved, Moved]);
        assert!(matches!(out[2], Input::Touch { x, .. } if x == 4.0));
        assert!(g.down.is_none());
        // on Windows, the system saying it is up lifts it though a pressure is left
        let mut g = Guard::default();
        let mut out = g.event(ink(6, Moved, 0.0, Some(0.3), true), 0.0);
        out.extend(g.event(ink(6, Moved, 5.0, Some(0.1), false), 0.01));
        out.extend(g.tick(0.2));
        let phases: Vec<Phase> =
            out.iter().filter_map(|i| if let Input::Touch { phase, .. } = i { Some(*phase) } else { None }).collect();
        assert_eq!(phases, [Started, Ended]);
        // and a pen hovering with pressure, the system saying it isn't touching, never lands
        let mut g = Guard::default();
        assert_eq!(g.event(ink(8, Moved, 0.0, Some(0.3), false), 0.0), [ink(8, Moved, 0.0, Some(0.3), false)]);
        assert!(g.down.is_none());
    }

    /// The system saying a pen lifted ends a touch whose lift never came even after the pen went
    /// on moving above the tablet (before, any move after the lift kept the touch down for good);
    /// and where the system says whether it touches, its first move up off the tablet ends it.
    #[test]
    fn a_lost_lift_ends_the_touch_though_the_pen_hovers_on() {
        use Phase::*;
        let phases = |out: &[Input]| -> Vec<Phase> {
            out.iter().filter_map(|i| if let Input::Touch { phase, .. } = i { Some(*phase) } else { None }).collect()
        };
        // the system says nothing of touching as it moves: its lift ends it
        let mut g = Guard::default();
        let hover = |x: f32| Input::Touch { id: 3, phase: Moved, x, y: 0.0, force: None, pen: true, contact: None };
        let mut out = g.event(pen(3, Started, 0.0, 0.0), 0.0);
        out.extend(g.event(pen(3, Moved, 4.0, 0.0), 0.05));
        // the lift lost at 0.1; the pen hovers on (moves still handed on as the touch's)
        out.extend(g.event(hover(20.0), 0.2));
        out.extend(g.event(hover(40.0), 0.3));
        out.extend(g.lifted(3, 0.1, 0.35));
        out.extend(g.tick(0.5));
        assert_eq!(phases(&out), [Started, Moved, Moved, Moved, Ended]);
        assert!(g.down.is_none());
        assert!(g.lines.iter().any(|l| l.contains("lift never came")), "{:?}", g.lines);
        // the system says it is up as it moves (a little pressure left): it lifts there
        let mut g = Guard::default();
        let mut out = g.event(ink(4, Started, 0.0, Some(0.5), true), 0.0);
        out.extend(g.event(ink(4, Moved, 4.0, Some(0.5), true), 0.05));
        out.extend(g.event(ink(4, Moved, 6.0, Some(0.02), false), 0.1));
        out.extend(g.event(ink(4, Moved, 30.0, Some(0.02), false), 0.12));
        out.extend(g.tick(0.5));
        assert_eq!(phases(&out), [Started, Moved, Ended]);
        assert!(matches!(out[2], Input::Touch { x, .. } if x == 6.0));
        assert!(g.down.is_none());
    }

    /// The mouse pressed by a tablet's pen (WinTab, Windows Ink off) lets go [`TIP_LIFT`] after the
    /// pen's packets say its tip went up when the driver's release never comes; a release that
    /// comes, a tip that touches again within that time (a packet at no pressure mid-stroke), the
    /// mouse alone and a pen's earlier stroke leave the press alone.
    #[test]
    fn the_mouse_press_a_pen_made_lets_go_once_its_tip_is_up() {
        let m = |pressed| Input::Mouse { pressed, x: 0.0, y: 0.0 };
        let tip = |down: f64, up: f64| Tip { down: Some(down), up: Some(up) };
        // the release never comes: let go 80 ms after the tip went up, held a moment as any
        let mut g = Guard::default();
        assert_eq!(g.event(m(true), 1.0), [m(true)]);
        assert_eq!(g.tip_due(tip(0.99, 1.5)), Some(1.5 + TIP_LIFT));
        assert!(g.tip_lift(tip(0.99, 1.5), (3.0, 4.0), 1.55).is_empty(), "not yet");
        assert!(g.tip_lift(tip(0.99, 1.5), (3.0, 4.0), 1.59).is_empty(), "held back as any release");
        assert!(!g.mouse_held() && g.holds_mouse_release());
        assert_eq!(g.tick(1.7), [Input::Mouse { pressed: false, x: 3.0, y: 4.0 }]);
        assert!(g.tip_lift(tip(0.99, 1.5), (3.0, 4.0), 2.0).is_empty(), "once");
        // the driver's own release, late, goes on as it came (nothing is down to end)
        assert_eq!(g.event(m(false), 2.1), [m(false)]);
        // the release comes in time: nothing more
        let mut g = Guard::default();
        g.event(m(true), 1.0);
        g.event(m(false), 1.51);
        assert_eq!(g.tip_due(tip(0.99, 1.5)), None);
        // the tip touches again within the time (up before down): the press goes on
        let mut g = Guard::default();
        g.event(m(true), 1.0);
        assert_eq!(g.tip_due(tip(1.52, 1.5)), None);
        // the mouse alone, and a pen's earlier stroke: nothing said of this press
        assert_eq!(g.tip_due(Tip::default()), None);
        assert_eq!(g.tip_due(tip(0.2, 0.5)), None);
        assert!(g.mouse_held());
        // the driver's release came before its press (out of order): the press lets go after it
        let mut g = Guard::default();
        assert_eq!(g.event(m(false), 0.97), [m(false)]);
        assert_eq!(g.event(m(true), 1.0), [m(true)]);
        assert_eq!(g.tip_due(tip(0.9, 0.95)), Some(1.0 + TIP_LIFT));
        assert!(g.tip_lift(tip(0.9, 0.95), (0.0, 0.0), 1.0 + TIP_LIFT).is_empty(), "held back as any release");
        assert_eq!(g.tick(1.5), [m(false)]);
        assert!(!g.mouse_held());
    }

    #[test]
    fn the_mouse_let_go_and_pressed_again_at_once_is_one_stroke_and_a_click_stays_a_click() {
        let mut g = Guard::default();
        let m = |pressed, x| Input::Mouse { pressed, x, y: 0.0 };
        let out =
            run(&mut g, &[(0.0, m(true, 0.0)), (0.1, m(false, 5.0)), (0.11, m(true, 6.0)), (0.3, m(false, 9.0))], 1.0);
        assert_eq!(out, [(u64::MAX, Phase::Started), (u64::MAX, Phase::Ended)]);
        // a click: let go after the window
        let out = run(&mut g, &[(2.0, m(true, 0.0)), (2.05, m(false, 0.0))], 2.2);
        assert_eq!(out, [(u64::MAX, Phase::Started), (u64::MAX, Phase::Ended)]);
        // a double click: its second press comes after the window, so both clicks stay
        let out =
            run(&mut g, &[(3.0, m(true, 0.0)), (3.05, m(false, 0.0)), (3.15, m(true, 0.0)), (3.2, m(false, 0.0))], 3.5);
        assert_eq!(out.len(), 4);
    }

    #[test]
    fn a_pens_tap_that_slides_a_little_or_is_slow_is_a_tap_and_a_drag_starts_where_it_landed() {
        let mut h = TapHold::default();
        assert_eq!(h.pen(Phase::Started, (100.0, 100.0), 0.0).0, (100.0, 100.0));
        // slid 10 points: the pointer stays where it landed, and the lift is a tap's
        assert_eq!(h.pen(Phase::Moved, (106.0, 108.0), 0.1).0, (100.0, 100.0));
        let (at, tap) = h.pen(Phase::Ended, (106.0, 108.0), 1.5);
        assert_eq!(at, (100.0, 100.0));
        let (slide, held) = tap.unwrap();
        assert!((slide - 10.0).abs() < 1e-4 && (held - 1.5).abs() < 1e-9);
        assert!(h.landed.is_none());
        // past the reach: from then on where the pen is, no tap
        h.pen(Phase::Started, (0.0, 0.0), 2.0);
        assert_eq!(h.pen(Phase::Moved, (20.0, 0.0), 2.1).0, (20.0, 0.0));
        assert_eq!(h.pen(Phase::Moved, (5.0, 0.0), 2.2).0, (5.0, 0.0));
        assert_eq!(h.pen(Phase::Ended, (5.0, 0.0), 2.3), ((5.0, 0.0), None));
        // told in the log, a few times
        let mut notes = TapNotes::default();
        for _ in 0..10 {
            odd_tap(&mut notes, 10.0, 0.2);
        }
        odd_tap(&mut notes, 2.0, 0.1);
        assert_eq!(notes.0.counts.get("odd tap"), Some(&10));
    }
}
