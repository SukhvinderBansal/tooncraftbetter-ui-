//! A press on a keyframe mode property row's label: let go where it went down, a tap (see
//! [`Editor::tap_key_row`]); moved off nearly level before anything else, a swipe, as a row of the
//! Layers panel or the timeline is swiped. The label follows the pointer to the right (dragging
//! behind it past the swipe strip) and, let go however far it went, the row joins the selected
//! rows or, selected already, leaves them, even the last one; the keys, the row tapped last and
//! the menus stay as they were. Then the label goes back to its place. A move mostly up or down
//! within the first few moves calls the swipe off; a swipe to the left does nothing.

use std::collections::BTreeSet;

use tooncraft_engine::geom::Vec2;

use super::Editor;
use crate::editor::reorder::{HOLD_SLOP, SWIPE_BACK_SECONDS, SWIPE_CHECKS, ease_in_out, level, progress, swipe_offset};

/// What letting go of a label's press did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum KeyLabelRelease {
    /// Neither a tap nor a swipe that did something (moved off up or down, or swiped left).
    Ignored,
    /// A tap: the row picked (see [`Editor::tap_key_row`]); `menu` when its menu is due.
    Tap { menu: bool },
    /// A swipe: the row joined the selected rows or left them.
    Swiped,
}

/// A label shown moved right by a swipe (`offset` interface units), or going back after one.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct KeyLabelSlide {
    pub row: u32,
    pub offset: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    /// Down, not moved off yet: a tap if let go now.
    Holding,
    /// Swiped: the label `offset` to the right, its first moves still `checks` checked for going
    /// up or down.
    Swiping { offset: f32, checks: u8 },
    /// Moved off up or down: nothing when let go.
    Failed,
    /// Let go (or called off) after a swipe: the label going back from `from`.
    Back { since: f64, from: f32 },
}

/// A press on property row `row`'s label, from `start` (interface units) to `at`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LabelPress {
    row: usize,
    start: Vec2,
    phase: Phase,
}

impl Editor {
    /// A press goes down on property row `row`'s label at `at`. False when there is no such row.
    pub fn key_label_press(&mut self, row: usize, at: Vec2) -> bool {
        if row >= self.key_specs().len() {
            return false;
        }
        self.key_label = Some(LabelPress { row, start: at, phase: Phase::Holding });
        true
    }

    /// The press moves to `at` at time `now` (seconds).
    pub fn key_label_move(&mut self, at: Vec2, now: f64) {
        let Some(press) = self.key_label.as_mut() else { return };
        let d = at - press.start;
        press.phase = match press.phase {
            Phase::Holding if d.length() > HOLD_SLOP => {
                if level(d) {
                    Phase::Swiping { offset: swipe_offset(d.x), checks: 0 }
                } else {
                    Phase::Failed
                }
            }
            Phase::Swiping { offset, checks } if checks < SWIPE_CHECKS && !level(d) => {
                Phase::Back { since: now, from: offset }
            }
            Phase::Swiping { checks, .. } => {
                Phase::Swiping { offset: swipe_offset(d.x), checks: checks.saturating_add(1) }
            }
            other => other,
        };
        self.changed();
    }

    /// The press is let go at time `now`: a tap picks the row, a swipe to the right puts it into
    /// the selected rows or takes it out.
    pub fn key_label_release(&mut self, now: f64) -> KeyLabelRelease {
        let Some(press) = self.key_label else { return KeyLabelRelease::Ignored };
        match press.phase {
            Phase::Holding => {
                self.key_label = None;
                KeyLabelRelease::Tap { menu: self.tap_key_row(press.row) }
            }
            Phase::Swiping { offset, .. } => {
                self.key_label = Some(LabelPress { phase: Phase::Back { since: now, from: offset }, ..press });
                if offset > 0.0 && self.swipe_key_row(press.row) {
                    KeyLabelRelease::Swiped
                } else {
                    self.changed();
                    KeyLabelRelease::Ignored
                }
            }
            Phase::Failed => {
                self.key_label = None;
                KeyLabelRelease::Ignored
            }
            Phase::Back { .. } => KeyLabelRelease::Ignored,
        }
    }

    /// The system took the press (or the pointer left): nothing happens, a swiped label goes back.
    pub fn key_label_cancel(&mut self, now: f64) {
        let Some(press) = self.key_label else { return };
        self.key_label = match press.phase {
            Phase::Swiping { offset, .. } => {
                Some(LabelPress { phase: Phase::Back { since: now, from: offset }, ..press })
            }
            Phase::Back { .. } => Some(press),
            Phase::Holding | Phase::Failed => None,
        };
        self.changed();
    }

    /// Whether a label's press is being followed: the interface sends its moves and its release.
    pub fn key_label_pressed(&self) -> bool {
        self.key_label.is_some_and(|p| !matches!(p.phase, Phase::Back { .. }))
    }

    /// The label shown moved at time `now`: while swiped or going back (none when it is home).
    pub fn key_label_slide(&mut self, now: f64) -> Option<KeyLabelSlide> {
        let press = self.key_label?;
        let offset = match press.phase {
            Phase::Swiping { offset, .. } => offset,
            Phase::Back { since, from } => {
                let t = progress(now, since, SWIPE_BACK_SECONDS);
                if t >= 1.0 {
                    self.key_label = None;
                    return None;
                }
                from * (1.0 - ease_in_out(t))
            }
            Phase::Holding | Phase::Failed => return None,
        };
        Some(KeyLabelSlide { row: press.row as u32, offset })
    }

    /// Property row `row` swiped to the right: it joins the selected rows, or, selected, leaves
    /// them (even the last one). The selected keys, the row tapped last (while it stays selected)
    /// and the menus stay. False when there is no such row.
    pub fn swipe_key_row(&mut self, row: usize) -> bool {
        if row >= self.key_specs().len() {
            return false;
        }
        let mut rows: BTreeSet<usize> = self.picked_rows();
        if !rows.remove(&row) {
            rows.insert(row);
        }
        let (last, header) = (self.key_pick.row, self.key_pick.header);
        let last = last.filter(|r| rows.contains(r));
        self.set_picked_rows(last, rows);
        self.key_pick.header = header && last.is_some();
        self.changed();
        true
    }
}

#[cfg(test)]
mod tests;
