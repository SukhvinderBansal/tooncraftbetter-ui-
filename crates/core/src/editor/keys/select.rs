//! Keys selected several at once in keyframe mode, the key menu, keys moved by dragging them, and
//! keys copied and pasted.
//!
//! A tap on a key goes to its frame and selects its row as a tap on the row's label does (a row
//! not selected becomes the only one selected); a key not selected becomes the only selected key,
//! while a tap on a selected key keeps the selection and opens the key menu (unless the tap
//! changed the selected rows). A tap where a row has no key lets every key go and selects the row
//! the same way, the current frame staying; when the rows stay as they were the key menu opens. In
//! keyframe mode the rectangle selects the rows it spans and the keys it meets, in place of those
//! selected before.
//!
//! A key held still for the hold time lifts; dragged, it (and, when it is selected, every selected
//! key) moves by as many frames as the pointer has moved it from its frame, the move kept so each
//! stays within its drawing (a row's own effects' keys and the camera's within the scene). They
//! show where they would land and land when let go, one undo step, each in place of a key on its
//! frame. Selected keys stay selected where they land unless a key was swallowed or a moved key
//! passed one that stayed (then none is). A locked or hidden row says so and nothing moves.
//!
//! The key menu acts on the selected keys' rows over the frames from the first selected key to the
//! last: Copy (a key tapped), Paste (copied keys that fit), Select Multiple | Loop (two selected
//! keys or more) | Delete (a key tapped). Copy and Delete take every key of those rows within
//! those frames, selected or not; Loop keys each row on the first and last of those frames and
//! makes the last loop back over the keys from the first. The row's menu copies every key of every
//! selected row.
//!
//! The clipboard keeps copied keys by property, their frames counted from their drawing's first.
//! Paste puts each property's into every selected row with a property of the same id and the same
//! kind of value (one property copied and one selected row of one property: into it, whatever its
//! id), each in place of a key on its frame and taking its easing, without a first-frame key. From
//! the key menu the first copied key lands on the current frame and the others keep their distance
//! from it; from the row's menu or the keyboard each lands on its own frame. One undo step.

use std::collections::BTreeSet;

use tooncraft_engine::easing::{EaseKind, Easing};
use tooncraft_engine::effects::EffectKind;
use tooncraft_engine::keyframes::{Key, KeyValue};

use super::{Editor, KeySpec, RigHost, bone_value, rigs_in, value_at, value_kind, value_of};
use crate::editor::clipboard::Copied;
use crate::editor::groups::{LockedGroup, Refused};
use crate::editor::reorder::LayerList;

/// What the key menu offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum KeyMenuAction {
    Copy,
    Paste,
    SelectMultiple,
    Loop,
    Delete,
}

#[uniffi::export]
pub fn key_menu_action_label(action: KeyMenuAction) -> String {
    match action {
        KeyMenuAction::Copy => "Copy",
        KeyMenuAction::Paste => "Paste",
        KeyMenuAction::SelectMultiple => "Select Multiple",
        KeyMenuAction::Loop => "Loop",
        KeyMenuAction::Delete => "Delete",
    }
    .to_owned()
}

/// What the key menu acts on: the selected keys' rows and the scene frames from the first of them
/// to the last; `tapped`, whether it opened on a key (else on a row's empty frame: no Copy or
/// Delete).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeyMenuOn {
    rows: Vec<usize>,
    first: u32,
    last: u32,
    tapped: bool,
}

/// A copied property's keys: its id, the kind of value it keeps and its keys (frames from their
/// drawing's first).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CopiedKeys {
    pub id: String,
    pub kind: u8,
    pub keys: Vec<Key>,
}

/// A press on a key that a hold may lift: its row and scene frame, what a drag moves (each key's
/// row and frame as its row counts them, set at the lift), how many frames they move now, and
/// whether the row refused (locked or hidden).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct KeyDrag {
    pub row: usize,
    pub frame: u32,
    pub keys: Vec<(usize, i64)>,
    pub shift: i64,
    pub refused: bool,
}

impl Editor {
    /// The frame (as row `row`'s keys count it) of its key on scene frame `frame`, if it has one.
    pub(crate) fn key_on(&self, row: usize, frame: u32) -> Option<i64> {
        let specs = self.key_specs();
        let spec = specs.get(row)?;
        let (keys, start) = self.keys_of(spec.rig)?;
        let local = i64::from(frame) - i64::from(start);
        spec.channels.iter().filter_map(|c| keys.channel(c)).any(|c| c.key_at(local).is_some()).then_some(local)
    }

    /// Selects row `row` as a tap on it does: kept with the others when it is selected already,
    /// else alone. Whether the selected rows changed.
    pub(super) fn key_row_step(&mut self, row: usize) -> bool {
        if self.picked_rows().contains(&row) {
            self.key_pick.row = Some(row);
            self.key_pick.header = false;
            return false;
        }
        self.set_picked_rows(Some(row), BTreeSet::from([row]));
        true
    }

    /// A tap on the key of row `row` on scene frame `frame`: whether the key menu is due.
    pub(crate) fn tap_key(&mut self, row: usize, frame: u32) -> bool {
        let Some(local) = self.key_on(row, frame) else { return false };
        let selected = self.picked_keys().contains(&(row, local));
        let drawing = self.current_drawing_id();
        self.go_to_frame(frame);
        let rows_changed = self.key_row_step(row);
        // a key past its drawing's end: its frame is another drawing's (or none's), not its keys
        if self.current_drawing_id() != drawing {
            self.key_pick.keys.clear();
            self.key_pick.menu = None;
            self.changed();
            return false;
        }
        if !selected {
            self.set_picked_keys(BTreeSet::from([(row, local)]));
        }
        let due = selected && !rows_changed;
        self.key_pick.menu = if due { self.key_menu_on(true) } else { None };
        self.changed();
        due
    }

    /// A tap on row `row` where it has no key: whether the key menu is due.
    pub(crate) fn tap_key_space(&mut self, row: usize) -> bool {
        if row >= self.key_specs().len() {
            return false;
        }
        self.key_pick.keys.clear();
        let due = !self.key_row_step(row);
        self.key_pick.menu =
            due.then_some(KeyMenuOn { rows: Vec::new(), first: self.frame, last: self.frame, tapped: false });
        self.changed();
        due
    }

    /// What the key menu acts on for the keys selected now.
    fn key_menu_on(&self, tapped: bool) -> Option<KeyMenuOn> {
        let specs = self.key_specs();
        let mut rows = Vec::new();
        let (mut first, mut last) = (u32::MAX, 0);
        for (r, local) in self.picked_keys() {
            let Some((_, start)) = specs.get(r).and_then(|s| self.keys_of(s.rig)) else { continue };
            let Ok(f) = u32::try_from(local + i64::from(start)) else { continue };
            if !rows.contains(&r) {
                rows.push(r);
            }
            (first, last) = (first.min(f), last.max(f));
        }
        (!rows.is_empty()).then_some(KeyMenuOn { rows, first, last, tapped })
    }

    /// What the key menu offers, in its groups (none while it isn't due).
    pub fn key_menu(&self) -> Vec<Vec<KeyMenuAction>> {
        let Some(on) = &self.key_pick.menu else { return Vec::new() };
        let mut first = Vec::new();
        if on.tapped {
            first.push(KeyMenuAction::Copy);
        }
        if self.can_paste_keys() {
            first.push(KeyMenuAction::Paste);
        }
        first.push(KeyMenuAction::SelectMultiple);
        let mut groups = vec![first];
        if self.picked_keys().iter().filter(|(r, _)| on.rows.contains(r)).count() >= 2 {
            groups.push(vec![KeyMenuAction::Loop]);
        }
        if on.tapped {
            groups.push(vec![KeyMenuAction::Delete]);
        }
        groups
    }

    /// Runs the key menu's action (Paste, Loop and Delete one undo step each).
    pub fn key_menu_action(&mut self, action: KeyMenuAction) -> bool {
        let Some(on) = self.key_pick.menu.take() else { return false };
        match action {
            KeyMenuAction::Copy => {
                self.copy_keys(&on.rows, Some((on.first, on.last)));
                true
            }
            KeyMenuAction::Paste => self.paste_keys(Some(self.frame)),
            KeyMenuAction::SelectMultiple => {
                self.arm_select_multiple();
                true
            }
            KeyMenuAction::Loop => self.loop_keys(&on.rows, on.first, on.last),
            KeyMenuAction::Delete => self.delete_keys_in(&on.rows, on.first, on.last),
        }
    }

    /// The frames a row's keys can be on, as they count them: within the current drawing (a row's
    /// own effects' and the camera's: the scene).
    fn key_bounds(&self, rig: Option<RigHost>) -> (i64, i64) {
        let scene = i64::from(self.clip().map_or(1, |c| c.length()).max(1)) - 1;
        let drawing = self.current_drawing().map_or(scene, |d| i64::from(d.length.max(1)) - 1);
        match rig {
            Some(h) if h.row => (0, scene),
            None if self.keyed_camera().is_some() || self.paper_selected() => (0, scene),
            _ => (0, drawing),
        }
    }

    /// `wanted` frames of move for `keys` (rows and frames), kept so that each stays within its
    /// bounds (none when that can't be).
    pub(crate) fn key_shift(&self, keys: &[(usize, i64)], wanted: i64) -> i64 {
        let specs = self.key_specs();
        let (mut lo, mut hi) = (i64::MIN, i64::MAX);
        for (r, local) in keys {
            let Some(spec) = specs.get(*r) else { continue };
            let (a, b) = self.key_bounds(spec.rig);
            (lo, hi) = (lo.max(a - local), hi.min(b - local));
        }
        if lo > hi { 0 } else { wanted.clamp(lo, hi) }
    }

    /// Moves `keys` (rows and frames) `shift` frames, each in every channel of its row, in place of
    /// keys where they land. One undo step. The selected keys follow, unless a key was swallowed or
    /// passed one that stayed.
    pub(crate) fn move_keys(&mut self, keys: &[(usize, i64)], shift: i64) -> bool {
        if shift == 0 || keys.is_empty() {
            return false;
        }
        let specs = self.key_specs();
        let moves: Vec<(Option<RigHost>, &[String], i64)> =
            keys.iter().filter_map(|(r, l)| specs.get(*r).map(|s| (s.rig, s.channels.as_slice(), *l))).collect();
        let rigs = rigs_in(moves.iter().map(|m| m.0));
        let before = self.keys_total();
        let picked = self.picked_keys();
        let mut passed = false;
        let done = self.edit_rows_keys(&rigs, |rig, kf, _| {
            let mut changed = false;
            for ch in &mut kf.channels {
                let frames: Vec<i64> =
                    moves.iter().filter(|m| m.0 == rig && m.1.contains(&ch.id)).map(|m| m.2).collect();
                if frames.is_empty() {
                    continue;
                }
                let (taken, kept): (Vec<Key>, Vec<Key>) =
                    std::mem::take(&mut ch.keys).into_iter().partition(|k| frames.contains(&k.frame));
                for k in &taken {
                    let (a, b) = (k.frame.min(k.frame + shift), k.frame.max(k.frame + shift));
                    passed |= kept.iter().any(|x| x.frame > a && x.frame < b);
                }
                changed |= !taken.is_empty();
                let mut all: Vec<Key> =
                    kept.into_iter().filter(|x| !taken.iter().any(|t| t.frame + shift == x.frame)).collect();
                all.extend(taken.into_iter().map(|mut t| {
                    t.frame += shift;
                    t
                }));
                all.sort_by_key(|k| k.frame);
                ch.keys = all;
            }
            changed
        });
        if done {
            if passed || self.keys_total() != before {
                self.key_pick.keys.clear();
            } else {
                let moved: BTreeSet<(usize, i64)> = picked
                    .into_iter()
                    .map(|(r, l)| if keys.contains(&(r, l)) { (r, l + shift) } else { (r, l) })
                    .collect();
                self.set_picked_keys(moved);
            }
            self.keys_settled();
        }
        done
    }

    /// Why a drag of keys can't start: the selected row locked or hidden (its alert).
    pub(crate) fn key_drag_refusal(&self) -> Option<LockedGroup> {
        let row = self.clip()?.layers.get(self.layer)?;
        let why = if row.locked {
            Refused::RowLocked
        } else if !row.visible {
            Refused::RowHidden
        } else {
            return None;
        };
        Some(LockedGroup { list: LayerList::Rows, id: row.id, why })
    }

    /// What a drag of the key of row `row` on its frame `local` takes: every selected key when it is
    /// one of them (it first), else it alone.
    pub(crate) fn key_drag_items(&self, row: usize, local: i64) -> Vec<(usize, i64)> {
        let picked = self.picked_keys();
        let mut items = vec![(row, local)];
        if picked.contains(&(row, local)) {
            items.extend(picked.into_iter().filter(|k| *k != (row, local)));
        }
        items
    }

    /// Puts the keys of rows `rows` on the clipboard (only those within scene frames `range`, when
    /// given), by property; with none to copy the clipboard keeps what it held.
    pub(super) fn copy_keys(&mut self, rows: &[usize], range: Option<(u32, u32)>) {
        let specs = self.key_specs();
        let mut copied: Vec<CopiedKeys> = Vec::new();
        for &r in rows {
            let Some(spec) = specs.get(r) else { continue };
            let Some((keys, start)) = self.keys_of(spec.rig) else { continue };
            let start = i64::from(start);
            let within = |f: i64| range.is_none_or(|(a, b)| (i64::from(a) - start..=i64::from(b) - start).contains(&f));
            for ch in spec.channels.iter().filter_map(|c| keys.channel(c)) {
                let kept: Vec<Key> = ch.keys.iter().filter(|k| within(k.frame)).cloned().collect();
                if !kept.is_empty() && !copied.iter().any(|x| x.id == ch.id) {
                    copied.push(CopiedKeys { id: ch.id.clone(), kind: ch.kind, keys: kept });
                }
            }
        }
        if !copied.is_empty() {
            self.put_on_clipboard(Copied::Keys(copied));
        }
    }

    /// The kind of value property `channel` of a row's keys keeps (as its keys say, else as its
    /// value does).
    fn kind_in(&self, rig: Option<RigHost>, channel: &str) -> Option<u8> {
        if let Some(ch) = self.keys_of(rig).and_then(|(k, _)| k.channel(channel)) {
            return Some(ch.kind);
        }
        let value: KeyValue = match rig {
            Some(host) => {
                let e = self.effect_of(host)?;
                match &e.kind {
                    EffectKind::Bones(bones) => bone_value(bones, &e.keyframes, channel, 0),
                    other => other.keyed(&e.keyframes, 0).channel_value(channel),
                }
            }
            None if self.paper_selected() => {
                let clip = self.clip()?;
                super::super::paper::paper_value(&clip.paper.keyframes, channel, 0, clip.background)
            }
            None => match self.keyed_camera() {
                Some(i) => {
                    let r = self.clip()?.layers.get(i)?;
                    value_of(&r.transform, 1.0, &r.keyframes, channel, 0)
                }
                None => value_at(self.keyed_layer()?.0, channel, 0),
            },
        }?;
        Some(value_kind(&value, channel))
    }

    /// Where Paste puts the copied keys: each target's container and property, and which copied
    /// property goes there.
    fn key_paste_plan(&self) -> Vec<(Option<RigHost>, String, usize)> {
        let Some(Copied::Keys(copied)) = &self.clipboard else { return Vec::new() };
        let targets: Vec<KeySpec> = self.picked_specs().into_iter().map(|(_, s)| s).collect();
        let ids: BTreeSet<&str> = copied.iter().map(|c| c.id.as_str()).collect();
        let single = ids.len() == 1 && matches!(targets.as_slice(), [t] if t.channels.len() == 1);
        let mut plan = Vec::new();
        for t in &targets {
            for c in &t.channels {
                for (i, k) in copied.iter().enumerate() {
                    if (k.id == *c || single) && self.kind_in(t.rig, c) == Some(k.kind) {
                        plan.push((t.rig, c.clone(), i));
                    }
                }
            }
        }
        plan
    }

    /// Whether copied keys fit a selected row (Paste is offered).
    pub(crate) fn can_paste_keys(&self) -> bool {
        !self.key_paste_plan().is_empty()
    }

    /// Paste of the copied keys into the selected rows: the first of them on scene frame `at` (the
    /// others as far from it as they were), else each on its own frame. One undo step.
    pub(crate) fn paste_keys(&mut self, at: Option<u32>) -> bool {
        let plan = self.key_paste_plan();
        let Some(Copied::Keys(copied)) = self.clipboard.clone() else { return false };
        if plan.is_empty() {
            return false;
        }
        let earliest = copied.iter().flat_map(|c| c.keys.iter().map(|k| k.frame)).min().unwrap_or(0);
        let rigs = rigs_in(plan.iter().map(|p| p.0));
        let offsets: Vec<(Option<RigHost>, i64)> = rigs
            .iter()
            .map(|r| {
                let start = self.keys_of(*r).map_or(1, |(_, s)| i64::from(s));
                (*r, at.map_or(0, |f| i64::from(f) - start - earliest))
            })
            .collect();
        let before = self.keys_total();
        let done = self.edit_rows_keys(&rigs, |rig, keys, _| {
            let off = offsets.iter().find(|(r, _)| *r == rig).map_or(0, |(_, o)| *o);
            let mut changed = false;
            for (_, target, i) in plan.iter().filter(|p| p.0 == rig) {
                let Some(src) = copied.get(*i) else { continue };
                let Some(ch) = keys.channel_mut(target, src.kind) else { continue };
                for k in &src.keys {
                    let f = k.frame + off;
                    if f < 0 {
                        continue;
                    }
                    let was = ch.keys.iter().find(|x| x.frame == f).cloned();
                    ch.set(f, k.value.clone(), &k.easing);
                    if let Some(x) = ch.keys.iter_mut().find(|x| x.frame == f) {
                        x.easing = k.easing.clone();
                    }
                    changed |= was.as_ref() != ch.keys.iter().find(|x| x.frame == f);
                }
            }
            changed
        });
        if done {
            if self.keys_total() != before {
                self.key_pick.keys.clear();
            }
            self.keys_settled();
        }
        done
    }

    /// The key menu's Delete: every key of rows `rows` on scene frames `first` to `last`. One undo
    /// step; the selected keys are let go.
    fn delete_keys_in(&mut self, rows: &[usize], first: u32, last: u32) -> bool {
        let specs: Vec<(usize, KeySpec)> =
            self.key_specs().into_iter().enumerate().filter(|(i, _)| rows.contains(i)).collect();
        let rigs = rigs_in(specs.iter().map(|(_, s)| s.rig));
        let starts: Vec<(Option<RigHost>, i64)> =
            rigs.iter().map(|r| (*r, self.keys_of(*r).map_or(1, |(_, s)| i64::from(s)))).collect();
        let done = self.edit_rows_keys(&rigs, |rig, keys, _| {
            let start = starts.iter().find(|(r, _)| *r == rig).map_or(1, |(_, s)| *s);
            let range = i64::from(first) - start..=i64::from(last) - start;
            let channels: Vec<&String> =
                specs.iter().filter(|(_, s)| s.rig == rig).flat_map(|(_, s)| &s.channels).collect();
            let mut changed = false;
            for ch in keys.channels.iter_mut().filter(|ch| channels.contains(&&ch.id)) {
                let before = ch.keys.len();
                ch.keys.retain(|k| !range.contains(&k.frame));
                changed |= ch.keys.len() != before;
            }
            super::prune(keys);
            changed
        });
        if done {
            self.key_pick.keys.clear();
            self.keys_settled();
        }
        done
    }

    /// The key menu's Loop: on each of rows `rows` a key on scene frames `first` and `last` (holding
    /// the value there where there is none), the last one looping back over the keys from the first.
    /// One undo step.
    fn loop_keys(&mut self, rows: &[usize], first: u32, last: u32) -> bool {
        if last <= first {
            return false;
        }
        let specs: Vec<(usize, KeySpec)> =
            self.key_specs().into_iter().enumerate().filter(|(i, _)| rows.contains(i)).collect();
        let rigs = rigs_in(specs.iter().map(|(_, s)| s.rig));
        let starts: Vec<(Option<RigHost>, i64)> =
            rigs.iter().map(|r| (*r, self.keys_of(*r).map_or(1, |(_, s)| i64::from(s)))).collect();
        let easing = self.default_easing.clone();
        let before = self.keys_total();
        let done = self.edit_rows_keys(&rigs, |rig, keys, value_at| {
            let start = starts.iter().find(|(r, _)| *r == rig).map_or(1, |(_, s)| *s);
            let (a, b) = (i64::from(first) - start, i64::from(last) - start);
            let mut changed = false;
            for c in specs.iter().filter(|(_, s)| s.rig == rig).flat_map(|(_, s)| &s.channels) {
                if keys.channel(c).is_none() {
                    continue;
                }
                for f in [a, b] {
                    if keys.channel(c).is_some_and(|ch| ch.key_at(f).is_none())
                        && let Some(v) = value_at(keys, c, f)
                    {
                        super::key(keys, c, f, v, &easing, None);
                        changed = true;
                    }
                }
                let Some(ch) = keys.channels.iter_mut().find(|ch| ch.id == *c) else { continue };
                let (Some(i), Some(j)) = (ch.key_at(a), ch.key_at(b)) else { continue };
                let looped = u32::try_from(j.saturating_sub(i)).unwrap_or(1).max(1);
                if let Some(k) = ch.keys.get_mut(j) {
                    let mut lp = Easing::new(EaseKind::Loop);
                    lp.looped = looped;
                    if k.easing != lp {
                        k.easing = lp;
                        changed = true;
                    }
                }
            }
            changed
        });
        if done {
            if self.keys_total() != before {
                self.key_pick.keys.clear();
            }
            self.keys_settled();
        }
        done
    }

    /// Keyframe mode's rectangle from `lo` to `hi` (grid units, frames `fw` wide): the property
    /// rows and the headers it spans become the selected ones (a header alone, as a swipe puts
    /// it) and the keys it meets the selected keys.
    pub(crate) fn select_keys_in(
        &mut self,
        lo: tooncraft_engine::geom::Vec2,
        hi: tooncraft_engine::geom::Vec2,
        fw: f32,
    ) {
        let band = self.key_band_top();
        let rows = self.key_rows();
        let mut picked_rows = BTreeSet::new();
        let mut headers = BTreeSet::new();
        let mut keys = BTreeSet::new();
        let specs = self.key_specs();
        let spans = |top: f32| hi.y >= top && lo.y < top + crate::chrome::KEY_ROW;
        for (i, row) in rows.iter().enumerate() {
            let Some(band) = band else { break };
            let top = band + row.line as f32 * crate::chrome::KEY_ROW;
            // the header on the line above the section's first row
            if row.header.is_some() && spans(top - crate::chrome::KEY_ROW) {
                headers.insert(i);
            }
            if !spans(top) {
                continue;
            }
            picked_rows.insert(i);
            let Some(start) = specs.get(i).and_then(|s| self.keys_of(s.rig)).map(|(_, s)| i64::from(s)) else {
                continue;
            };
            for &f in &row.keys {
                let x = crate::chrome::frame_x(f, fw, 0.0);
                if hi.x >= x && lo.x <= x + fw {
                    keys.insert((i, i64::from(f) - start));
                }
            }
        }
        self.set_picked_rows(picked_rows.first().copied(), picked_rows);
        self.key_pick.headers = headers;
        self.set_picked_keys(keys);
    }

    /// Where keyframe mode's property rows start in the grid (under the selected row, or the
    /// paper's), if they show.
    pub(crate) fn key_band_top(&self) -> Option<f32> {
        if !self.keyframe_mode {
            return None;
        }
        let (rows, paper_top, _) = self.grid_rows();
        if self.paper_selected() {
            return Some(paper_top + crate::chrome::TIMELINE_ROW);
        }
        rows.iter().find(|r| r.index == self.layer).map(|r| r.top + crate::chrome::TIMELINE_ROW)
    }

    /// The top of property row `row`'s line in the grid.
    pub(crate) fn key_row_top(&self, row: usize) -> f32 {
        let line = self.key_rows().get(row).map_or(0, |r| r.line);
        self.key_band_top().unwrap_or(0.0) + line as f32 * crate::chrome::KEY_ROW
    }
}

#[cfg(test)]
#[path = "select_tests.rs"]
mod tests;
