//! The clipboard: what Copy put by for Paste, one kind at a time (copying anything drops what was
//! there before): a layer's content (the selection tool's Copy and Cut, and the keyboard's), or
//! drawings (the drawing menu's Copy). It stays while other projects are opened, so drawings copied
//! in one paste in another.
//!
//! Copied drawings are kept as they were when copied, with their rows' order. Paste puts them right
//! after the current drawing (on the current frame when the selected row has none there), each as
//! far from the first copied one as it was and as long: drawings from one row go to the selected
//! row; from several, each copied row to the row that many places under the selected one as the
//! timeline shows them (a place that is a group or locked, or isn't there, takes none). On each row
//! the first drawing the pasted frames reach and every one after it move later together, just far
//! enough; the magnet and the split option play no part. The current frame then goes to the paste's
//! first frame. One undo step. Paste needs the selected row to be a plain row and unlocked (hidden is
//! fine); otherwise it isn't offered.
//!
//! Duplicate with two drawings or more selected pastes each row's selected drawings again right
//! after the last of them, in the same way, leaving the clipboard as it was; a locked row asks to be
//! unlocked first. The current frame goes to the selected row's first copy.

use tooncraft_engine::project::{Drawing, DrawingLayer, Id};

use super::Editor;
use super::groups::{LockedGroup, Refused};
use super::reorder::LayerList;

/// What Copy put by.
#[derive(Clone, Debug)]
pub(crate) enum Copied {
    /// A layer's content, pasted as a new layer.
    Layer(DrawingLayer),
    /// Drawings as they were, each with its row's place among the copied rows (the top one 0), in
    /// time order; `rows` copied rows.
    Drawings { rows: usize, drawings: Vec<(usize, Drawing)> },
}

/// The frames drawings span: the first one's first frame and the frames from it to the last end.
fn span_of<'a>(drawings: impl Iterator<Item = &'a Drawing> + Clone) -> Option<(u32, u32)> {
    let first = drawings.clone().map(|d| d.start).min()?;
    let last = drawings.map(Drawing::end).max()?;
    Some((first, last.saturating_sub(first) + 1))
}

impl Editor {
    /// The copied layer, if a layer's content is what was copied.
    pub(super) fn copied_layer(&self) -> Option<&DrawingLayer> {
        match &self.clipboard {
            Some(Copied::Layer(l)) => Some(l),
            _ => None,
        }
    }

    /// The drawing menu's Copy: every selected drawing (the current one and those beside it), with
    /// its row's place, for Paste. No undo step. Nothing is copied (what was copied stays) when one
    /// of them isn't on a plain row.
    pub fn copy_drawings(&mut self) -> bool {
        self.end_stroke();
        self.drop_lift();
        let chosen = self.chosen_drawings();
        let Some(clip) = self.clip() else { return false };
        let mut found: Vec<(usize, &Drawing)> = Vec::with_capacity(chosen.len());
        for id in &chosen {
            let Some((k, row)) = clip.layers.iter().enumerate().find(|(_, r)| r.drawing_index(*id).is_some()) else {
                continue;
            };
            if row.is_group() {
                return false;
            }
            if let Some(d) = row.drawings.iter().find(|d| d.id == *id) {
                found.push((k, d));
            }
        }
        if found.is_empty() {
            return false;
        }
        // the rows top first, each taking its place among them
        let mut places: Vec<usize> = found.iter().map(|(k, _)| *k).collect();
        places.sort_unstable();
        places.dedup();
        let mut drawings: Vec<(usize, Drawing)> =
            found.into_iter().map(|(k, d)| (places.iter().position(|p| *p == k).unwrap_or(0), d.clone())).collect();
        drawings.sort_by_key(|(_, d)| d.start);
        self.clipboard = Some(Copied::Drawings { rows: places.len(), drawings });
        self.changed();
        true
    }

    /// The selected row takes drawings and layers pasted: a plain row (not a group), unlocked.
    fn row_takes_paste(&self) -> bool {
        self.clip().and_then(|c| c.layers.get(self.layer)).is_some_and(|r| !r.is_group() && !r.locked)
    }

    /// Paste would put copied drawings in.
    pub fn can_paste_drawings(&self) -> bool {
        matches!(&self.clipboard, Some(Copied::Drawings { drawings, .. }) if !drawings.is_empty())
            && self.row_takes_paste()
    }

    /// Paste would add the copied layer.
    pub fn can_paste_layer(&self) -> bool {
        self.copied_layer().is_some() && self.row_takes_paste()
    }

    /// Paste would do something with what was copied.
    pub fn can_paste(&self) -> bool {
        self.can_paste_drawings() || self.can_paste_layer()
    }

    /// Pastes what was copied: drawings along the rows, or a layer as a new layer.
    pub fn paste(&mut self) -> bool {
        if self.can_paste_drawings() { self.paste_drawings() } else { self.paste_layer() }
    }

    /// Copies of `drawings` with new ids, each `shift` frames later, their pictures the canvas's size.
    fn pasted_copies(&mut self, drawings: &[&Drawing], shift: i64) -> Vec<Drawing> {
        let (w, h) = self.canvas_size();
        drawings
            .iter()
            .map(|d| {
                let mut copy = self.project.copy_drawing(d);
                copy.start = (i64::from(d.start) + shift).clamp(1, i64::from(u32::MAX)) as u32;
                for l in &mut copy.layers {
                    l.fit_canvas(w, h);
                }
                copy
            })
            .collect()
    }

    /// Pastes the copied drawings after the current drawing (on the current frame when the selected
    /// row has none there), along the selected row and those shown under it; the current frame goes
    /// to the paste's first frame. One undo step.
    pub fn paste_drawings(&mut self) -> bool {
        if !self.can_paste_drawings() {
            return false;
        }
        let Some(Copied::Drawings { rows, drawings }) = self.clipboard.clone() else { return false };
        let Some((first, span)) = span_of(drawings.iter().map(|(_, d)| d)) else { return false };
        self.step(|e| {
            let at = e.current_drawing().map_or(e.frame, |d| d.end().saturating_add(1));
            let Some(clip) = e.clip() else { return false };
            // copied row k goes to the row k places under the selected one as the timeline shows them
            let shown = tooncraft_engine::groups::shown(&clip.layers);
            let base = shown.iter().position(|&i| i == e.layer);
            let targets: Vec<Option<usize>> = (0..rows)
                .map(|k| {
                    let place = if k == 0 { Some(e.layer) } else { base.and_then(|b| shown.get(b + k)).copied() };
                    place.filter(|&i| clip.layers.get(i).is_some_and(|r| !r.is_group() && !r.locked))
                })
                .collect();
            let shift = i64::from(at) - i64::from(first);
            let mut done = false;
            for (k, target) in targets.into_iter().enumerate() {
                let Some(row) = target else { continue };
                let mine: Vec<&Drawing> = drawings.iter().filter(|(r, _)| *r == k).map(|(_, d)| d).collect();
                if mine.is_empty() {
                    continue;
                }
                let copies = e.pasted_copies(&mine, shift);
                let scene = e.scene;
                if let Some(r) = e.project.scenes.get_mut(scene).and_then(|c| c.layers.get_mut(row)) {
                    r.paste_drawings(at, span, copies);
                    done = true;
                }
            }
            if done {
                e.frame = at;
            }
            done && e.clear_secondary_in_step()
        })
    }

    /// Duplicate with two drawings or more selected: each row's selected drawings pasted again right
    /// after the last of them, as Paste places drawings (the clipboard left as it was). A locked row
    /// asks to be unlocked and nothing is done. The current frame goes to the selected row's first
    /// copy (it stays when that row has none). One undo step.
    pub(super) fn duplicate_chosen_drawings(&mut self) -> bool {
        let chosen = self.chosen_drawings();
        let Some(clip) = self.clip() else { return false };
        let mut rows: Vec<usize> = Vec::new();
        for id in &chosen {
            let Some(k) = clip.layers.iter().position(|r| r.drawing_index(*id).is_some()) else { return false };
            if !rows.contains(&k) {
                rows.push(k);
            }
        }
        if let Some(locked) = rows.iter().filter_map(|&k| clip.layers.get(k)).find(|r| r.locked) {
            let id: Id = locked.id;
            self.locked_prompt = Some(LockedGroup { list: LayerList::Rows, id, why: Refused::RowLocked });
            self.changed();
            return false;
        }
        self.step(|e| {
            let primary = e.layer;
            let mut frame = None;
            let mut done = false;
            for k in rows {
                let Some(row) = e.clip().and_then(|c| c.layers.get(k)) else { continue };
                let mine: Vec<Drawing> = row.drawings.iter().filter(|d| chosen.contains(&d.id)).cloned().collect();
                let Some((first, span)) = span_of(mine.iter()) else { continue };
                let at = first.saturating_add(span);
                let refs: Vec<&Drawing> = mine.iter().collect();
                let copies = e.pasted_copies(&refs, i64::from(span));
                let scene = e.scene;
                if let Some(r) = e.project.scenes.get_mut(scene).and_then(|c| c.layers.get_mut(k)) {
                    r.paste_drawings(at, span, copies);
                    done = true;
                }
                if k == primary {
                    frame = Some(at);
                }
            }
            if let Some(f) = frame {
                e.frame = f;
            }
            done && e.clear_secondary_in_step()
        })
    }
}

#[cfg(test)]
mod tests {
    use tooncraft_engine::geom::Vec2;
    use tooncraft_engine::project::Project;
    use tooncraft_engine::projfile::EditState;

    use super::*;
    use crate::chrome;
    use crate::editor::{DrawingMenuAt, GridWindow, SelectionAction};
    use crate::{DrawingAction as A, Shortcut};

    const FW: f32 = 80.0;
    const WIN: GridWindow = GridWindow { left: 0.0, width: 800.0, height: 300.0 };

    /// Rows R1 (top), R2, … of `spans` each, every drawing painted with one pixel at (its start, 0)
    /// so copies can be told apart; R1 selected on frame 1.
    fn editor(spans: &[&[(u32, u32)]]) -> Editor {
        let mut p = Project::new("t", 16, 16, 24);
        let mut rows = Vec::new();
        for (k, row_spans) in spans.iter().enumerate() {
            let mut row = p.new_animation_layer(&format!("R{}", k + 1));
            row.drawings = row_spans
                .iter()
                .map(|&(s, n)| {
                    let mut d = p.new_drawing(s, n);
                    d.layers[0].pixels.paste(s as i32, 0, 1, 1, &[0, 0, 0, 255]);
                    d
                })
                .collect();
            rows.push(row);
        }
        if let Some(c) = p.scenes.first_mut() {
            c.layers = rows;
        }
        Editor::new(p)
    }

    fn spans(e: &Editor) -> Vec<Vec<(u32, u32)>> {
        e.clip().unwrap().layers.iter().map(|r| r.drawings.iter().map(|d| (d.start, d.length)).collect()).collect()
    }

    /// Where each drawing was painted (the start of the drawing it is a copy of), row by row.
    fn painted(e: &Editor) -> Vec<Vec<u32>> {
        let first_ink = |d: &Drawing| (0..16).find(|&x| d.layers[0].pixels.pixel(x, 0)[3] > 0).unwrap_or(99);
        e.clip().unwrap().layers.iter().map(|r| r.drawings.iter().map(first_ink).collect()).collect()
    }

    fn at(r: usize, f: u32) -> Vec2 {
        Vec2::new(chrome::frame_x(f, FW, 0.0) + 10.0, r as f32 * chrome::TIMELINE_ROW + 10.0)
    }

    fn tap(e: &mut Editor, p: Vec2, now: f64) -> Option<DrawingMenuAt> {
        e.grid_press(p, FW, WIN, now);
        e.grid_release(now + 0.05)
    }

    #[test]
    fn copied_drawings_paste_after_the_current_drawing_pushing_what_follows() {
        // R1 A[1-2] B[3] C[4]; R2 X[1-2], copied by the drawing menu
        let mut e = editor(&[&[(1, 2), (3, 1), (4, 1)], &[(1, 2)]]);
        e.select_layer(1);
        assert!(tap(&mut e, at(1, 1), 0.0).is_some());
        assert!(e.drawing_action(A::Copy));
        // on A's second frame: still after A, B and C two along, the frame on the copy
        e.select_layer(0);
        e.go_to_frame(2);
        assert!(e.can_paste_drawings());
        assert!(e.paste());
        assert_eq!(spans(&e)[0], vec![(1, 2), (3, 2), (5, 1), (6, 1)]);
        assert_eq!(painted(&e)[0], vec![1, 1, 3, 4]);
        assert_eq!(e.frame(), 3);
        // on an empty frame: there
        e.go_to_frame(8);
        assert!(e.paste());
        assert_eq!(spans(&e)[0].last(), Some(&(8, 2)));
        // every paste a copy of its own
        let mut ids: Vec<Id> = e.clip().unwrap().layers[0].drawings.iter().map(|d| d.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 5);
        // each paste one undo step, the clipboard kept
        assert!(e.undo());
        assert!(e.undo());
        assert_eq!(spans(&e)[0], vec![(1, 2), (3, 1), (4, 1)]);
        assert!(e.can_paste_drawings());
    }

    #[test]
    fn drawings_of_several_rows_paste_down_the_rows_from_the_selected_one() {
        // R1 A[2] and R3 W[3-4] copied (R2 in between not)
        let mut e = editor(&[&[(2, 1)], &[(1, 2), (3, 1)], &[(3, 2)]]);
        e.go_to_frame(2);
        e.secondary_drawings = vec![e.clip().unwrap().layers[2].drawings[0].id];
        assert!(e.copy_drawings());
        // pasted from R2's first drawing: into R2 and the row right under it, from frame 3 for 3
        // frames; R2's Z and R3's W (frame 3 in the paste) move on whole
        e.select_layer(1);
        e.go_to_frame(1);
        assert!(e.paste());
        assert_eq!(spans(&e)[1], vec![(1, 2), (3, 1), (6, 1)]);
        assert_eq!(painted(&e)[1], vec![1, 2, 3]);
        assert_eq!(spans(&e)[2], vec![(4, 2), (6, 2)]);
        assert_eq!(painted(&e)[2], vec![3, 3]);
        assert_eq!(e.frame(), 3);
        // from the bottom row the second copied row has nowhere to go; a locked row takes none
        assert!(e.undo());
        e.select_layer(2);
        assert!(e.paste());
        assert_eq!(spans(&e)[2], vec![(1, 1), (4, 2)]);
        assert!(e.undo());
        e.set_layer_locked(2, true);
        e.select_layer(1);
        assert!(e.paste());
        assert_eq!(spans(&e)[2], vec![(3, 2)]);
    }

    #[test]
    fn paste_needs_an_unlocked_plain_row_and_one_kind_is_copied_at_a_time() {
        let mut e = editor(&[&[(1, 1)], &[(1, 1)]]);
        assert!(e.copy_drawings());
        e.set_layer_locked(1, true);
        e.select_layer(1);
        assert!(!e.can_paste() && !e.paste());
        assert!(tap(&mut e, at(1, 1), 0.0).is_some());
        assert!(!e.drawing_menu().iter().flatten().any(|a| *a == A::Paste));
        // hidden is fine
        e.set_layer_locked(1, false);
        e.set_layer_visible(1, false);
        assert!(e.can_paste_drawings());
        // the layer's Copy drops the drawings, and the drawings' Copy the layer
        e.select_layer(0);
        assert!(e.copy_selection(false));
        assert!(!e.can_paste_drawings() && e.can_paste_layer());
        assert!(e.selection_actions().contains(&SelectionAction::Paste));
        assert!(e.copy_drawings());
        assert!(e.can_paste_drawings() && !e.can_paste_layer());
        assert!(!e.selection_actions().contains(&SelectionAction::Paste));
    }

    #[test]
    fn the_empty_frames_menu_opens_on_a_second_tap_and_adds_or_duplicates_there() {
        let mut e = editor(&[&[(1, 2)], &[(1, 1)]]);
        // the first tap moves there, the second opens the menu at the cell's middle
        assert!(tap(&mut e, at(0, 4), 0.0).is_none());
        assert_eq!(e.frame(), 4);
        assert_eq!(tap(&mut e, at(0, 4), 1.0), Some(DrawingMenuAt { frame: 4, y: chrome::TIMELINE_ROW / 2.0 }));
        assert_eq!(e.drawing_menu(), vec![vec![A::SelectMultiple], vec![A::AddDrawing, A::Duplicate]]);
        // with drawings copied, Paste comes first, and pastes on the empty frame
        e.select_layer(1);
        e.go_to_frame(1);
        assert!(e.copy_drawings());
        e.select_layer(0);
        e.go_to_frame(4);
        assert!(tap(&mut e, at(0, 4), 2.0).is_some());
        assert_eq!(e.drawing_menu()[0], vec![A::Paste, A::SelectMultiple]);
        assert!(e.drawing_action(A::Paste));
        assert_eq!(spans(&e)[0], vec![(1, 2), (4, 1)]);
        assert!(e.undo());
        // Duplicate Drawing: a copy of the drawing before it there, the magnet stretching that one
        assert!(tap(&mut e, at(0, 4), 3.0).is_some());
        assert!(e.drawing_action(A::Duplicate));
        assert_eq!(spans(&e)[0], vec![(1, 3), (4, 2)]);
        assert_eq!(painted(&e)[0], vec![1, 1]);
        assert_eq!(e.frame(), 4);
        assert!(e.undo());
        assert!(tap(&mut e, at(0, 4), 4.0).is_some());
        assert!(e.drawing_action(A::AddDrawing));
        assert_eq!(spans(&e)[0], vec![(1, 3), (4, 1)]);
        assert_eq!(e.frame(), 4);
        // a tap on a drawing that changes nothing isn't the empty frame's
        assert!(tap(&mut e, at(1, 1), 5.0).is_none());
        assert!(tap(&mut e, at(1, 1), 6.0).is_some());
        assert!(e.drawing_menu()[0].contains(&A::Copy));
    }

    #[test]
    fn the_drawing_menus_add_drawing_acts_on_the_selected_row_and_keeps_the_frame() {
        let mut e = editor(&[&[(2, 4), (6, 1)], &[(2, 4)]]);
        e.set_split_drawings(false);
        e.go_to_frame(3);
        e.secondary_rows = vec![e.clip().unwrap().layers[1].id];
        assert!(tap(&mut e, at(0, 3), 0.0).is_some());
        assert!(e.drawing_action(A::AddDrawing));
        assert_eq!(spans(&e), vec![vec![(2, 4), (6, 1), (7, 1)], vec![(2, 4)]]);
        assert_eq!(e.frame(), 3);
    }

    #[test]
    fn duplicating_several_pastes_each_rows_drawings_after_themselves() {
        // R1 A[1] X[2] B[3] D[4]; R2 C[1-2] E[3]; A, B and C selected
        let mut e = editor(&[&[(1, 1), (2, 1), (3, 1), (4, 1)], &[(1, 2), (3, 1)]]);
        let layers = &e.clip().unwrap().layers;
        let (b, c) = (layers[0].drawings[2].id, layers[1].drawings[0].id);
        e.secondary_drawings = vec![b, c];
        // something copied before stays copied
        assert!(e.copy_selection(false));
        assert!(e.duplicate_drawing());
        // R1: A and B again after B, X's frame left empty between them, D pushed on; R2: C after itself
        assert_eq!(spans(&e)[0], vec![(1, 1), (2, 1), (3, 1), (4, 1), (6, 1), (7, 1)]);
        assert_eq!(painted(&e)[0], vec![1, 2, 3, 1, 3, 4]);
        assert_eq!(spans(&e)[1], vec![(1, 2), (3, 2), (5, 1)]);
        assert_eq!(e.frame(), 4);
        assert_eq!(e.chosen_drawings().len(), 1);
        assert!(e.can_paste_layer());
        assert!(e.undo());
        assert_eq!(spans(&e)[0].len(), 4);
        // a locked row asks first and nothing is done
        e.set_layer_locked(1, true);
        e.secondary_drawings = vec![c];
        assert!(!e.duplicate_drawing());
        assert_eq!(e.locked_prompt().map(|(n, _, why)| (n, why)), Some(("R2".to_owned(), Refused::RowLocked)));
        assert_eq!(spans(&e)[1].len(), 2);
    }

    #[test]
    fn drawings_copied_in_another_project_paste_there_with_their_paint_where_it_was() {
        let mut e = editor(&[&[(1, 1)]]);
        assert!(e.copy_drawings());
        let mut p = Project::new("wide", 32, 8, 24);
        let mut row = p.new_animation_layer("Other");
        row.drawings.clear();
        if let Some(c) = p.scenes.first_mut() {
            c.layers = vec![row];
        }
        e.open(p, &EditState::default());
        assert!(crate::keys::run(&mut e, Shortcut::Paste, 0.0));
        let d = &e.clip().unwrap().layers[0].drawings[0];
        assert_eq!((d.start, d.layers[0].pixels.width(), d.layers[0].pixels.height()), (1, 32, 8));
        assert_eq!(d.layers[0].pixels.pixel(1, 0)[3], 255);
    }
}
