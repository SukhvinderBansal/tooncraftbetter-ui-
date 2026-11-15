//! Moving a layer of the current drawing (the Layers panel) or a timeline row (the timeline's layer
//! column) by dragging it.
//!
//! A press held still for [`HOLD_SECONDS`] lifts the row: it grows to [`LIFT_SCALE`] in its place.
//! Moving more than [`START_DISTANCE`] from where the pointer was then starts the drag: a picture of
//! the row follows the pointer, its middle under it, the row's place closes and the other rows make
//! room where it would land, sliding over [`SLIDE_SECONDS`]. Over a row's upper half it lands above
//! that row, over its lower half below it; above the list it goes first, below the list last (never
//! under the timeline's paper); beside the list nowhere. Letting go lands it as one undo step, the
//! picture sliding into its place; with nowhere to land, the picture fades away drifting and nothing
//! moves. A lifted row let go without moving shrinks back, and a press let go before the lift is a
//! tap. A drawing layer moves within its own drawing only. Masks and the selection go by what each
//! layer is: a masked layer is masked by whatever is under it now, and the selected layer stays
//! selected wherever it goes.
//!
//! Places are in interface units from the list's top left (the first row's top).

use std::collections::HashMap;

use tooncraft_engine::geom::Vec2;
use tooncraft_engine::project::Id;

use super::Editor;
use crate::chrome;

/// How long a press must stay still to lift a row (seconds), and how far it may move before then.
pub const HOLD_SECONDS: f64 = 0.5;
pub const HOLD_SLOP: f32 = 10.0;
/// A lifted row's size, reached over [`ANIMATION_SECONDS`] (and lost again over as long).
pub const LIFT_SCALE: f32 = 1.1;
/// How far a lifted row must be moved from where the pointer was at the lift to start the drag.
pub const START_DISTANCE: f32 = 4.0;
/// The lift, the shrink back, the drop into place and the fading away of a drag called off.
pub const ANIMATION_SECONDS: f64 = 0.2;
/// The rows making room during a drag.
pub const SLIDE_SECONDS: f64 = 0.4;
/// The rows going back after a drag called off.
pub const LIST_SECONDS: f64 = 0.2;
/// The most a called-off picture drifts across and down as it fades.
pub const CANCEL_DRIFT: f32 = 40.0;

/// The id the timeline's paper row goes by.
const PAPER: Id = Id::MAX;

/// The two lists whose rows can be dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum LayerList {
    /// The current drawing's layers in the Layers panel.
    DrawingLayers,
    /// The timeline's rows (the paper's row stays last).
    Rows,
}

/// The picture of a dragged row: its middle, its size and how much it shows.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct DragPreview {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub alpha: f32,
}

/// What a list being dragged in shows now.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ListDragView {
    pub list: LayerList,
    /// The held row's place in the list as it is now.
    pub index: u32,
    /// Where each row shows, its top from the list's top (the timeline's paper row last); the held
    /// row's is its own place.
    pub tops: Vec<f32>,
    /// The held row shows in its place, `scale` times its size about its middle; else the preview
    /// stands for it and its place is empty.
    pub in_place: bool,
    pub scale: f32,
    pub preview: Option<DragPreview>,
    /// Something is still changing (or waiting for the lift): draw again next frame.
    pub animating: bool,
}

/// A row's top moving from one place to another.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Slide {
    from: f32,
    to: f32,
    since: f64,
    seconds: f64,
}

impl Slide {
    fn still(at: f32) -> Slide {
        Slide { from: at, to: at, since: 0.0, seconds: 0.0 }
    }

    fn at(&self, now: f64) -> f32 {
        let t = progress(now, self.since, self.seconds);
        self.from + (self.to - self.from) * ease_in_out(t)
    }

    fn done(&self, now: f64) -> bool {
        self.from == self.to || now >= self.since + self.seconds
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    /// Pressed, waiting for the lift.
    Holding,
    /// Moved too far before the lift: neither a tap nor a drag.
    Failed,
    /// Lifted (at the press's time plus the hold), the pointer then at `from`.
    Lifted { from: Vec2 },
    /// Following the pointer; where it would land in the list without it.
    Dragging { target: Option<usize> },
    /// Let go after the lift without moving: shrinking back.
    Settling { since: f64 },
    /// Landed (`index` in the list as it is now): the picture going from `from` into its place.
    Dropping { since: f64, from: Vec2, index: usize },
    /// Called off: the picture fading from `from`, drifting by `drift`.
    Cancelling { since: f64, from: Vec2, drift: Vec2 },
}

/// A press on a row, and the drag it may become.
#[derive(Clone, Debug)]
pub(crate) struct ListDrag {
    list: LayerList,
    /// The held row.
    id: Id,
    /// The list's width and the height of its part on the screen.
    width: f32,
    visible: f32,
    pressed: f64,
    start: Vec2,
    at: Vec2,
    phase: Phase,
    /// Each row's top as it slides, by the row's id.
    slides: HashMap<Id, Slide>,
}

/// Rows by id with their heights, in the list's order.
type Items = Vec<(Id, f32)>;

/// The tops of `items` laid one under another, with a gap `gap` tall before the item at `gap_at`
/// (or after the last).
fn lay(items: &[(Id, f32)], gap: Option<(usize, f32)>) -> Vec<(Id, f32)> {
    let mut y = 0.0;
    let mut out = Vec::with_capacity(items.len());
    for (k, (id, h)) in items.iter().enumerate() {
        if let Some((at, g)) = gap
            && at == k
        {
            y += g;
        }
        out.push((*id, y));
        y += h;
    }
    out
}

fn progress(now: f64, since: f64, seconds: f64) -> f32 {
    if seconds <= 0.0 { 1.0 } else { ((now - since) / seconds).clamp(0.0, 1.0) as f32 }
}

/// A cubic Bézier timing curve from (0, 0) to (1, 1) through handles at (`x1`, `y1`) and (`x2`,
/// `y2`), at `t` along the time.
fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let curve = |a: f32, b: f32, s: f32| 3.0 * a * s * (1.0 - s) * (1.0 - s) + 3.0 * b * s * s * (1.0 - s) + s * s * s;
    // the curve's parameter whose x is t, by halving (the curve's x only grows)
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if curve(x1, x2, mid) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    curve(y1, y2, (lo + hi) / 2.0)
}

/// The system's ease-in-out and ease-in curves.
fn ease_in_out(t: f32) -> f32 {
    bezier(0.42, 0.0, 0.58, 1.0, t)
}

fn ease_in(t: f32) -> f32 {
    bezier(0.42, 0.0, 1.0, 1.0, t)
}

/// Two numbers in -1..1 from `seed`, the same each time.
fn jitter(seed: f64) -> (f32, f32) {
    let mut x = seed.to_bits() ^ 0x9E37_79B9_7F4A_7C15;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
    };
    (next(), next())
}

impl ListDrag {
    fn lift_time(&self) -> f64 {
        self.pressed + HOLD_SECONDS
    }

    /// Lifts the row once the press has been held long enough.
    fn advance(&mut self, now: f64) {
        if self.phase == Phase::Holding && now >= self.lift_time() {
            self.phase = Phase::Lifted { from: self.at };
        }
    }

    /// Sends every row toward its top in `tops`, over `seconds` from `now`.
    fn retarget(&mut self, tops: &[(Id, f32)], now: f64, seconds: f64) {
        for (id, to) in tops {
            let slide = self.slides.entry(*id).or_insert_with(|| Slide::still(*to));
            if slide.to != *to {
                *slide = Slide { from: slide.at(now), to: *to, since: now, seconds };
            }
        }
    }

    /// Where the held row would land among `others` (the list without it) with the pointer at
    /// `at`, while it would land at `was`; `last` is the furthest place it may go.
    fn target(&self, others: &[(Id, f32)], was: Option<usize>, held: f32, last: usize) -> Option<usize> {
        let at = self.at;
        if !(0.0..=self.width).contains(&at.x) {
            return None;
        }
        if at.y < 0.0 {
            return Some(0);
        }
        if at.y > self.visible {
            return Some(last);
        }
        let tops = lay(others, was.map(|w| (w, held)));
        for (k, ((id, top), (_, h))) in tops.iter().zip(others).enumerate() {
            if at.y < *top {
                // in the gap before this row: where it was
                return Some(was.unwrap_or(k).min(last));
            }
            if at.y < top + h {
                if *id == PAPER {
                    return Some(last);
                }
                let below = at.y - top >= h / 2.0;
                return Some((k + usize::from(below)).min(last));
            }
        }
        Some(last)
    }
}

impl Editor {
    /// The rows of `list` by id with their heights, in order; the timeline's paper row last.
    fn list_items(&self, list: LayerList) -> Items {
        match list {
            LayerList::DrawingLayers => self
                .current_drawing()
                .map(|d| d.layers.iter().map(|l| (l.id, chrome::PANEL_ROW)).collect())
                .unwrap_or_default(),
            LayerList::Rows => {
                let Some(clip) = self.clip() else { return Vec::new() };
                let keys = if self.keyframe_mode { self.key_rows().len() } else { 0 };
                let mut out: Items = clip
                    .layers
                    .iter()
                    .enumerate()
                    .map(|(i, r)| {
                        let below = if i == self.layer { keys as f32 * chrome::KEY_ROW } else { 0.0 };
                        (r.id, chrome::TIMELINE_ROW + below)
                    })
                    .collect();
                out.push((PAPER, chrome::TIMELINE_ROW));
                out
            }
        }
    }

    /// The rows that can be moved in `list` (the paper's can't), and where the held one could land
    /// at the most among the others.
    fn movable(list: LayerList, items: &[(Id, f32)]) -> usize {
        match list {
            LayerList::DrawingLayers => items.len(),
            LayerList::Rows => items.len().saturating_sub(1),
        }
    }

    /// The drag under way, with its row's place now; none (and the drag dropped) when its row is
    /// gone or its list changed under it.
    fn live_drag(&mut self) -> Option<(Items, usize)> {
        let drag = self.drag.as_ref()?;
        let items = self.list_items(drag.list);
        match items.iter().position(|(id, _)| *id == drag.id) {
            Some(i) => Some((items, i)),
            None => {
                self.drag = None;
                None
            }
        }
    }

    /// A press on row `index` of `list` at `at` (the list `width` wide, `visible` tall on the
    /// screen), at time `now` (seconds). False when there is no such row (or it is the paper's).
    pub fn list_press(&mut self, list: LayerList, index: usize, at: Vec2, width: f32, visible: f32, now: f64) -> bool {
        let items = self.list_items(list);
        if index >= Self::movable(list, &items) {
            return false;
        }
        let Some((id, _)) = items.get(index).copied() else { return false };
        let slides = lay(&items, None).into_iter().map(|(id, top)| (id, Slide::still(top))).collect();
        self.drag =
            Some(ListDrag { list, id, width, visible, pressed: now, start: at, at, phase: Phase::Holding, slides });
        self.changed();
        true
    }

    /// The press has moved to `at`.
    pub fn list_move(&mut self, at: Vec2, now: f64) {
        let Some((items, index)) = self.live_drag() else { return };
        let Some(drag) = self.drag.as_mut() else { return };
        drag.advance(now);
        drag.at = at;
        match drag.phase {
            Phase::Holding if (at - drag.start).length() > HOLD_SLOP => drag.phase = Phase::Failed,
            Phase::Lifted { from } if (at - from).length() > START_DISTANCE => {
                // the row leaves its place; the others close up round where it was
                drag.phase = Phase::Dragging { target: Some(index) };
            }
            _ => {}
        }
        if let Phase::Dragging { target } = drag.phase {
            let held = items.get(index).map_or(0.0, |(_, h)| *h);
            let mut others = items.clone();
            others.remove(index);
            let now_target = drag.target(&others, target, held, Self::movable(drag.list, &items).saturating_sub(1));
            drag.phase = Phase::Dragging { target: now_target };
            let tops = lay(&others, now_target.map(|t| (t, held)));
            drag.retarget(&tops, now, SLIDE_SECONDS);
        }
        self.changed();
    }

    /// The press is let go at time `now`: lands a dragged row, or calls the drag off. True when it
    /// was a tap (let go before the lift, without moving away).
    pub fn list_release(&mut self, now: f64) -> bool {
        let Some((items, index)) = self.live_drag() else { return false };
        let Some(drag) = self.drag.as_mut() else { return false };
        drag.advance(now);
        let (list, at, phase) = (drag.list, drag.at, drag.phase);
        match phase {
            Phase::Holding => {
                self.drag = None;
                self.changed();
                true
            }
            Phase::Lifted { .. } => {
                drag.phase = Phase::Settling { since: now };
                self.changed();
                false
            }
            Phase::Dragging { target: Some(to) } => {
                self.move_in_list(list, index, to);
                // the rows are already going where the move puts them
                if let Some(drag) = self.drag.as_mut() {
                    drag.phase = Phase::Dropping { since: now, from: at, index: to };
                }
                self.changed();
                false
            }
            Phase::Dragging { target: None } => {
                self.call_off(&items, now);
                false
            }
            _ => {
                self.drag = None;
                self.changed();
                false
            }
        }
    }

    /// The system took the press away: a drag is called off, a lifted row shrinks back.
    pub fn list_cancel(&mut self, now: f64) {
        let Some((items, _)) = self.live_drag() else { return };
        let Some(drag) = self.drag.as_mut() else { return };
        drag.advance(now);
        match drag.phase {
            Phase::Lifted { .. } => drag.phase = Phase::Settling { since: now },
            Phase::Dragging { .. } => self.call_off(&items, now),
            Phase::Holding | Phase::Failed => self.drag = None,
            _ => {}
        }
        self.changed();
    }

    /// The picture fades away drifting, and the rows go back to their places.
    fn call_off(&mut self, items: &[(Id, f32)], now: f64) {
        let Some(drag) = self.drag.as_mut() else { return };
        let (dx, dy) = jitter(drag.pressed + now);
        drag.phase = Phase::Cancelling { since: now, from: drag.at, drift: Vec2::new(dx, dy) * CANCEL_DRIFT };
        drag.retarget(&lay(items, None), now, LIST_SECONDS);
        self.changed();
    }

    /// Moves row `from` of `list` to `to` (its place once moved) as one undo step, the selection
    /// staying with the layer it was on.
    fn move_in_list(&mut self, list: LayerList, from: usize, to: usize) -> bool {
        match list {
            LayerList::DrawingLayers => {
                let selected = self.selected_drawing_layer();
                let Some(id) = self.current_drawing().and_then(|d| d.layers.get(selected)).map(|l| l.id) else {
                    return false;
                };
                self.step(|e| {
                    let Some(d) = e.current_drawing_mut() else { return false };
                    if !d.move_layer(from, to) {
                        return false;
                    }
                    e.drawing_layer = d.layers.iter().position(|l| l.id == id).unwrap_or(selected);
                    true
                })
            }
            LayerList::Rows => {
                let Some(id) = self.clip().and_then(|c| c.layers.get(self.layer)).map(|r| r.id) else { return false };
                self.step(|e| {
                    let Some(clip) = e.clip_mut() else { return false };
                    if !clip.move_row(from, to) {
                        return false;
                    }
                    e.layer = clip.layers.iter().position(|r| r.id == id).unwrap_or(e.layer);
                    true
                })
            }
        }
    }

    /// What the list being dragged in shows at time `now`; none once the drag is over.
    pub fn list_drag(&mut self, now: f64) -> Option<ListDragView> {
        let (items, index) = self.live_drag()?;
        let drag = self.drag.as_mut()?;
        drag.advance(now);
        let natural = lay(&items, None);
        let tops: Vec<f32> = natural.iter().map(|(id, top)| drag.slides.get(id).map_or(*top, |s| s.at(now))).collect();
        let sliding = drag.slides.values().any(|s| !s.done(now));
        let held = items.get(index).map_or(0.0, |(_, h)| *h);
        let (width, list, phase, pointer, lift) = (drag.width, drag.list, drag.phase, drag.at, drag.lift_time());
        let preview = move |x: f32, y: f32, alpha: f32| DragPreview { x, y, width, height: held, alpha };
        let (in_place, scale, preview, busy) = match phase {
            Phase::Holding => (true, 1.0, None, true),
            Phase::Failed => (true, 1.0, None, false),
            Phase::Lifted { .. } => {
                let t = progress(now, lift, ANIMATION_SECONDS);
                (true, 1.0 + (LIFT_SCALE - 1.0) * ease_in_out(t), None, t < 1.0)
            }
            Phase::Dragging { .. } => (false, 1.0, Some(preview(pointer.x, pointer.y, 1.0)), true),
            Phase::Settling { since } => {
                let t = progress(now, since, ANIMATION_SECONDS);
                if t >= 1.0 && !sliding {
                    self.drag = None;
                    return None;
                }
                (true, LIFT_SCALE - (LIFT_SCALE - 1.0) * ease_in_out(t), None, true)
            }
            Phase::Dropping { since, from, index: landed } => {
                let t = progress(now, since, ANIMATION_SECONDS);
                if t >= 1.0 && !sliding {
                    self.drag = None;
                    return None;
                }
                let place = natural.get(landed).map_or(0.0, |(_, top)| *top);
                let to = Vec2::new(width / 2.0, place + held / 2.0);
                let at = from + (to - from) * ease_in(t);
                (false, 1.0, Some(preview(at.x, at.y, 1.0)), true)
            }
            Phase::Cancelling { since, from, drift } => {
                let t = progress(now, since, ANIMATION_SECONDS);
                if t >= 1.0 && !sliding {
                    self.drag = None;
                    return None;
                }
                let e = ease_in(t);
                let at = from + drift * e;
                (true, 1.0, Some(preview(at.x, at.y, 1.0 - e)), true)
            }
        };
        Some(ListDragView { list, index: index as u32, tops, in_place, scale, preview, animating: busy || sliding })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tooncraft_engine::project::Project;

    /// An editor whose drawing has layers A (top) to D, B selected, and three rows, the middle one
    /// selected.
    fn editor() -> Editor {
        let mut p = Project::new("x", 16, 16, 24);
        let row2 = p.new_animation_layer("Layer 2");
        let row3 = p.new_animation_layer("Layer 3");
        let layers: Vec<_> = ["A", "B", "C", "D"].iter().map(|n| p.new_drawing_layer(n)).collect();
        let clip = &mut p.scenes[0];
        clip.layers.insert(0, row2);
        clip.layers.push(row3);
        clip.layers[1].drawings[0].layers = layers;
        let mut e = Editor::new(p);
        e.select_layer(1);
        e.select_drawing_layer(1);
        e
    }

    fn names(e: &Editor) -> Vec<String> {
        e.drawing_layers().into_iter().map(|l| l.name).collect()
    }

    fn rows(e: &Editor) -> Vec<String> {
        e.clip().map(|c| c.layers.iter().map(|r| r.name.clone()).collect()).unwrap_or_default()
    }

    const W: f32 = chrome::PANEL_WIDTH;
    const R: f32 = chrome::PANEL_ROW;

    /// Presses row `index` of `list` at its middle, holds it, lifts it and drags it to `y`, at
    /// `x` across; returns the time.
    fn drag_to(e: &mut Editor, list: LayerList, index: usize, x: f32, y: f32) -> f64 {
        let start = Vec2::new(W / 2.0, index as f32 * R + R / 2.0);
        assert!(e.list_press(list, index, start, W, 400.0, 0.0));
        e.list_move(start, 0.6);
        e.list_move(Vec2::new(x, y), 0.7);
        0.7
    }

    #[test]
    fn a_held_row_lifts_after_half_a_second_and_a_quick_press_is_a_tap() {
        let mut e = editor();
        let at = Vec2::new(100.0, 75.0);
        assert!(e.list_press(LayerList::DrawingLayers, 1, at, W, 400.0, 10.0));
        let v = e.list_drag(10.3).unwrap();
        assert!(v.in_place && v.animating && v.scale == 1.0 && v.preview.is_none());
        // lifted at 10.5, full size 0.2 s later
        assert!(e.list_drag(10.6).unwrap().scale > 1.0);
        let v = e.list_drag(10.8).unwrap();
        assert!((v.scale - LIFT_SCALE).abs() < 1e-4 && !v.animating);
        // let go without moving: no tap, it shrinks back over 0.2 s, nothing moved and no step
        assert!(!e.list_release(10.8));
        assert!(e.list_drag(10.9).unwrap().scale > 1.0);
        assert!(e.list_drag(11.1).is_none());
        assert_eq!(names(&e), ["A", "B", "C", "D"]);
        assert!(!e.can_undo());
        // a quick press is a tap; one that wanders off before the lift is neither
        assert!(e.list_press(LayerList::DrawingLayers, 1, at, W, 400.0, 20.0));
        e.list_move(at + Vec2::new(3.0, 3.0), 20.1);
        assert!(e.list_release(20.2));
        assert!(e.list_drag(20.2).is_none());
        assert!(e.list_press(LayerList::DrawingLayers, 1, at, W, 400.0, 30.0));
        e.list_move(at + Vec2::new(0.0, 12.0), 30.1);
        assert!(!e.list_release(30.7));
        // a lifted row barely moved isn't dragged yet
        assert!(e.list_press(LayerList::DrawingLayers, 1, at, W, 400.0, 40.0));
        e.list_move(at, 40.6);
        e.list_move(at + Vec2::new(0.0, 3.0), 40.7);
        assert!(e.list_drag(40.7).unwrap().in_place);
        e.list_move(at + Vec2::new(0.0, 5.0), 40.8);
        let v = e.list_drag(40.8).unwrap();
        assert!(!v.in_place);
        assert_eq!(v.preview.map(|p| (p.x, p.y, p.height)), Some((at.x, at.y + 5.0, R)));
    }

    #[test]
    fn a_dragged_layer_lands_above_or_below_the_row_under_the_pointer() {
        // B (row 1) over C's lower half: below C
        let mut e = editor();
        let now = drag_to(&mut e, LayerList::DrawingLayers, 1, 100.0, 2.0 * R + 40.0);
        // the rows make room: A stays, C moves up into B's place, the gap after it, D stays (B's
        // own top is its place in the list, empty while its picture is dragged)
        let v = e.list_drag(now + 1.0).unwrap();
        assert_eq!(v.tops, [0.0, R, R, 3.0 * R]);
        assert!(!e.list_release(now + 1.0));
        assert_eq!(names(&e), ["A", "C", "B", "D"]);
        // the selection stays on B, and one undo puts it back
        assert_eq!(e.selected_drawing_layer(), 2);
        assert!(e.undo());
        assert_eq!(names(&e), ["A", "B", "C", "D"]);
        assert_eq!(e.selected_drawing_layer(), 1);
        assert!(e.redo());
        assert_eq!((names(&e), e.selected_drawing_layer()), (vec!["A".into(), "C".into(), "B".into(), "D".into()], 2));
        // A over D's upper half: above D, i.e. under B
        let mut e = editor();
        let now = drag_to(&mut e, LayerList::DrawingLayers, 0, 100.0, 3.0 * R + 10.0);
        assert!(!e.list_release(now));
        assert_eq!(names(&e), ["B", "C", "A", "D"]);
        assert_eq!(e.selected_drawing_layer(), 0);
        // D above the list: first; A below the list: last
        let mut e = editor();
        let now = drag_to(&mut e, LayerList::DrawingLayers, 3, 100.0, -30.0);
        e.list_release(now);
        assert_eq!(names(&e), ["D", "A", "B", "C"]);
        let mut e = editor();
        let now = drag_to(&mut e, LayerList::DrawingLayers, 0, 100.0, 450.0);
        e.list_release(now);
        assert_eq!(names(&e), ["B", "C", "D", "A"]);
    }

    #[test]
    fn a_drop_slides_into_place_and_a_drag_beside_the_list_is_called_off() {
        let mut e = editor();
        let now = drag_to(&mut e, LayerList::DrawingLayers, 1, 100.0, 2.0 * R + 40.0);
        e.list_release(now);
        // the picture goes from the pointer into its new place (row 2) and is gone after 0.2 s
        let v = e.list_drag(now).unwrap();
        assert_eq!((v.index, v.in_place), (2, false));
        assert_eq!(v.preview.map(|p| (p.x, p.y)), Some((100.0, 2.0 * R + 40.0)));
        let v = e.list_drag(now + 0.2).unwrap();
        assert_eq!(v.preview.map(|p| (p.x, p.y)), Some((W / 2.0, 2.0 * R + R / 2.0)));
        assert!(e.list_drag(now + 0.5).is_none());
        // beside the list: nowhere to land, the rows close up; let go, it fades away drifting
        let mut e = editor();
        let now = drag_to(&mut e, LayerList::DrawingLayers, 1, W + 20.0, 2.0 * R + 40.0);
        let v = e.list_drag(now + 1.0).unwrap();
        assert_eq!(v.tops[0], 0.0);
        assert_eq!(&v.tops[2..], [R, 2.0 * R]);
        assert!(!e.list_release(now + 1.0));
        let v = e.list_drag(now + 1.1).unwrap();
        let p = v.preview.unwrap();
        assert!(v.in_place && p.alpha < 1.0 && p.alpha > 0.0);
        assert!((p.x - (W + 20.0)).abs() <= CANCEL_DRIFT && (p.y - (2.0 * R + 40.0)).abs() <= CANCEL_DRIFT);
        assert!(e.list_drag(now + 1.5).is_none());
        assert_eq!(names(&e), ["A", "B", "C", "D"]);
        assert!(!e.can_undo());
        // dropped where it was: nothing moves, no step
        let mut e = editor();
        let now = drag_to(&mut e, LayerList::DrawingLayers, 1, 100.0, R + 10.0);
        e.list_release(now);
        assert_eq!(names(&e), ["A", "B", "C", "D"]);
        assert!(!e.can_undo());
    }

    #[test]
    fn rows_move_with_their_drawings_and_never_under_the_paper() {
        let mut e = editor();
        // the paper's row can't be held
        assert!(!e.list_press(LayerList::Rows, 3, Vec2::new(10.0, 160.0), 220.0, 400.0, 0.0));
        // the top row over the paper's row: lands last, above the paper
        let now = drag_to(&mut e, LayerList::Rows, 0, 100.0, 3.0 * chrome::TIMELINE_ROW + 30.0);
        e.list_release(now);
        assert_eq!(rows(&e), ["Layer 1", "Layer 3", "Layer 2"]);
        // the selected row is still the one holding the drawing with A to D
        assert_eq!(e.selected_layer(), 0);
        assert_eq!(names(&e), ["A", "B", "C", "D"]);
        assert!(e.undo());
        assert_eq!((rows(&e), e.selected_layer()), (vec!["Layer 2".into(), "Layer 1".into(), "Layer 3".into()], 1));
    }

    #[test]
    fn a_drag_ends_when_its_row_goes() {
        let mut e = editor();
        let now = drag_to(&mut e, LayerList::DrawingLayers, 0, 100.0, 120.0);
        assert!(e.delete_drawing_layer(0));
        assert!(e.list_drag(now).is_none());
        assert!(!e.list_release(now));
        assert_eq!(names(&e), ["B", "C", "D"]);
    }

    #[test]
    fn the_timing_curves_run_from_nothing_to_all() {
        for f in [ease_in_out, ease_in] {
            assert!(f(0.0).abs() < 1e-4 && (f(1.0) - 1.0).abs() < 1e-4);
            assert!(f(0.25) < f(0.5) && f(0.5) < f(0.75));
        }
        assert!((ease_in_out(0.5) - 0.5).abs() < 1e-3);
        assert!(ease_in(0.5) < 0.5);
        let (a, b) = jitter(12.5);
        assert!((-1.0..=1.0).contains(&a) && (-1.0..=1.0).contains(&b) && (a, b) == jitter(12.5));
    }
}
