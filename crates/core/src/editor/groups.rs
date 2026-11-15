//! Groups in the Layers panel (of the current drawing's layers) and in the timeline (of rows): what
//! the lists show of them, moving entries in and out of them, and a locked group asking to be
//! unlocked first.

use tooncraft_engine::geom::Vec2;
use tooncraft_engine::groups::{self, Drop, Group, Nested};
use tooncraft_engine::project::{AnimationLayer, DrawingLayer, Id, Project};
use tooncraft_engine::transform::Transform;

use super::Editor;
use super::reorder::LayerList;

/// What a new group is called (every one: no number).
pub const GROUP_NAME: &str = "Group";

/// Where a new entry goes in `list` with entry `selected` chosen: at the top of it when it is an
/// open group, else right above it, beside it (its place and depth).
pub(crate) fn place_new<T: Nested>(list: &[T], selected: usize) -> (usize, usize) {
    match list.get(selected) {
        None => (0, 0),
        Some(e) if e.is_group() && !e.is_collapsed() => (selected + 1, e.depth() + 1),
        Some(e) => (selected, e.depth()),
    }
}

/// Copies of drawing layers (a group and what is in it), with new ids.
pub(crate) fn copy_layers(p: &mut Project, layers: &[DrawingLayer]) -> Vec<DrawingLayer> {
    layers
        .iter()
        .map(|l| {
            let mut copy = DrawingLayer { id: p.new_id(), ..l.clone() };
            p.renew_effects(&mut copy.effects);
            copy
        })
        .collect()
}

/// Copies of rows (a group and what is in it), their drawings too, with new ids.
pub(crate) fn copy_rows(p: &mut Project, rows: &[AnimationLayer]) -> Vec<AnimationLayer> {
    rows.iter()
        .map(|r| {
            let drawings = r.drawings.iter().map(|d| p.copy_drawing(d)).collect();
            let mut copy = AnimationLayer { id: p.new_id(), drawings, ..r.clone() };
            p.renew_effects(&mut copy.effects);
            copy
        })
        .collect()
}

/// A locked group a move would have left or joined: the alert asks to unlock it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LockedGroup {
    pub list: LayerList,
    pub id: Id,
}

/// One entry of a list as it nests.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    pub id: Id,
    pub depth: usize,
    pub group: Option<Group>,
    pub locked: bool,
    pub name: String,
}

impl Nested for Entry {
    fn depth(&self) -> usize {
        self.depth
    }
    fn set_depth(&mut self, depth: usize) {
        self.depth = depth;
    }
    fn is_group(&self) -> bool {
        self.group.is_some()
    }
    fn is_collapsed(&self) -> bool {
        self.group.is_some_and(|g| g.collapsed)
    }
}

impl Editor {
    /// The entries of `list` as they nest, the top one first.
    pub(crate) fn nest_of(&self, list: LayerList) -> Vec<Entry> {
        match list {
            LayerList::DrawingLayers => self.current_drawing().map_or_else(Vec::new, |d| {
                d.layers
                    .iter()
                    .map(|l| Entry { id: l.id, depth: l.depth, group: l.group, locked: l.locked, name: l.name.clone() })
                    .collect()
            }),
            LayerList::Rows => self.clip().map_or_else(Vec::new, |c| {
                c.layers
                    .iter()
                    .map(|r| Entry { id: r.id, depth: r.depth, group: r.group, locked: r.locked, name: r.name.clone() })
                    .collect()
            }),
        }
    }

    /// Moves entry `id` of `list` (with what is in it) to `to` as one undo step, the selection
    /// staying on what it was on; whether it moved. Leaving or joining a locked group moves nothing:
    /// the group comes back.
    pub(crate) fn move_nested(&mut self, list: LayerList, id: Id, to: Drop) -> Result<bool, LockedGroup> {
        let nest = self.nest_of(list);
        let Some(from) = nest.iter().position(|e| e.id == id) else { return Ok(false) };
        let old = groups::parent(&nest, from);
        let new = groups::drop_parent(&nest, to).and_then(|(p, _)| p);
        if let Some(g) = [old, new].into_iter().flatten().find_map(|g| nest.get(g).filter(|e| e.locked)) {
            return Err(LockedGroup { list, id: g.id });
        }
        // the groups it leaves and joins follow their content
        let left = old.and_then(|g| nest.get(g)).map(|g| g.id);
        let homes =
            |list: &[Entry], at: usize| [left, groups::parent(list, at).and_then(|g| list.get(g)).map(|g| g.id)];
        Ok(match list {
            LayerList::DrawingLayers => {
                let chosen = nest.get(self.selected_drawing_layer()).map(|e| e.id);
                self.step(|e| {
                    let Some(d) = e.current_drawing_mut() else { return false };
                    let Some(at) = groups::move_block(&mut d.layers, from, to) else { return false };
                    if let Some(k) = d.layers.iter().position(|l| Some(l.id) == chosen) {
                        e.drawing_layer = k;
                    }
                    let nest = e.nest_of(list);
                    let gs: Vec<usize> = homes(&nest, at)
                        .into_iter()
                        .flatten()
                        .filter_map(|id| nest.iter().position(|n| n.id == id))
                        .collect();
                    e.recentre_layer_groups(&gs);
                    true
                })
            }
            LayerList::Rows => {
                let chosen = nest.get(self.layer).map(|e| e.id);
                self.step(|e| {
                    let Some(clip) = e.clip_mut() else { return false };
                    let Some(at) = groups::move_block(&mut clip.layers, from, to) else { return false };
                    if let Some(k) = clip.layers.iter().position(|r| Some(r.id) == chosen) {
                        e.layer = k;
                    }
                    let nest = e.nest_of(list);
                    let gs: Vec<usize> = homes(&nest, at)
                        .into_iter()
                        .flatten()
                        .filter_map(|id| nest.iter().position(|n| n.id == id))
                        .collect();
                    e.recentre_row_groups(&gs);
                    true
                })
            }
        })
    }

    /// Whether layer `index` of the current drawing can be merged onto the one under it.
    pub fn can_merge_down(&self, index: usize) -> bool {
        self.current_drawing().is_some_and(|d| super::merges_down(&d.layers, index))
    }

    /// Adds a group to the current drawing (inside the selected layer when it is an open group, at
    /// its top; else right above it), and selects it. One undo step.
    pub fn add_layer_group(&mut self) -> bool {
        self.step(|e| {
            let at = e.selected_drawing_layer();
            let mut group = e.project.new_layer_group(GROUP_NAME);
            let Some(d) = e.current_drawing_mut() else { return false };
            let (place, depth) = place_new(&d.layers, at);
            group.depth = depth;
            d.layers.insert(place.min(d.layers.len()), group);
            e.drawing_layer = place;
            true
        })
    }

    /// Adds a group of rows (inside the selected row when it is an open group, at its top; else
    /// right above it), placed about the canvas's middle, and selects it. One undo step.
    pub fn add_row_group(&mut self) -> bool {
        self.step(|e| {
            let (w, h) = e.canvas_size();
            let mut group = e.project.new_row_group(GROUP_NAME);
            group.transform = Transform::still_at(Vec2::new(w as f32 / 2.0, h as f32 / 2.0));
            let at = e.layer;
            let Some(clip) = e.clip_mut() else { return false };
            let (place, depth) = place_new(&clip.layers, at);
            group.depth = depth;
            clip.layers.insert(place.min(clip.layers.len()), group);
            e.layer = place;
            e.drawing_layer = 0;
            true
        })
    }

    /// Folds group `index` of `list` away in the list (or opens it). Not an undo step, but kept
    /// with the project.
    pub fn set_group_collapsed(&mut self, list: LayerList, index: usize, collapsed: bool) -> bool {
        let group = match list {
            LayerList::DrawingLayers => {
                self.current_drawing_mut().and_then(|d| d.layers.get_mut(index)).and_then(|l| l.group.as_mut())
            }
            LayerList::Rows => self.clip_mut().and_then(|c| c.layers.get_mut(index)).and_then(|r| r.group.as_mut()),
        };
        let Some(g) = group.filter(|g| g.collapsed != collapsed) else { return false };
        g.collapsed = collapsed;
        self.changed();
        true
    }

    /// Each group's folding in the open project, by its id.
    pub(crate) fn foldings(&self) -> Vec<(Id, bool)> {
        let mut out = Vec::new();
        for clip in &self.project.scenes {
            for r in &clip.layers {
                out.extend(r.group.map(|g| (r.id, g.collapsed)));
                for l in r.drawings.iter().flat_map(|d| &d.layers) {
                    out.extend(l.group.map(|g| (l.id, g.collapsed)));
                }
            }
        }
        out
    }

    /// Folds each group as `foldings` says (undo leaves the folding as it is).
    pub(crate) fn refold(&mut self, foldings: &[(Id, bool)]) {
        let fold = |id: Id, g: &mut Option<Group>| {
            if let (Some(g), Some((_, c))) = (g.as_mut(), foldings.iter().find(|(f, _)| *f == id)) {
                g.collapsed = *c;
            }
        };
        for clip in &mut self.project.scenes {
            for r in &mut clip.layers {
                fold(r.id, &mut r.group);
                for l in r.drawings.iter_mut().flat_map(|d| d.layers.iter_mut()) {
                    fold(l.id, &mut l.group);
                }
            }
        }
    }

    /// The locked group a move was refused for: its name and what kind of layer it is, for the
    /// alert.
    pub fn locked_prompt(&self) -> Option<(String, &'static str)> {
        let locked = self.locked_prompt?;
        let name = self.nest_of(locked.list).into_iter().find(|e| e.id == locked.id)?.name;
        let kind = match locked.list {
            LayerList::DrawingLayers => "Group Layer",
            LayerList::Rows => "Animation Layer",
        };
        Some((name, kind))
    }

    /// The alert's answer: unlock the group (one undo step; the move isn't made again), or leave
    /// it locked.
    pub fn answer_locked_prompt(&mut self, unlock: bool) -> bool {
        let Some(locked) = self.locked_prompt.take() else { return false };
        self.changed();
        if !unlock {
            return false;
        }
        let Some(index) = self.nest_of(locked.list).iter().position(|e| e.id == locked.id) else { return false };
        match locked.list {
            LayerList::DrawingLayers => self.set_drawing_layer_locked(index, false),
            LayerList::Rows => self.set_layer_locked(index, false),
        }
    }
}

#[cfg(test)]
mod tests {
    use tooncraft_engine::geom::Vec2;
    use tooncraft_engine::project::Project;

    use super::*;
    use crate::chrome;
    use crate::editor::Viewport;

    /// An editor on a 200 × 100 canvas with layers A (top), B and C in its drawing, B selected.
    fn editor() -> Editor {
        let mut p = Project::new("g", 200, 100, 24);
        let layers: Vec<_> = ["A", "B", "C"].iter().map(|n| p.new_drawing_layer(n)).collect();
        p.scenes[0].layers[0].drawings[0].layers = layers;
        let mut e = Editor::new(p);
        e.set_viewport(Viewport { width: 300.0, height: 200.0, density: 1.0, insets: [0.0; 4] });
        e.select_drawing_layer(1);
        e
    }

    /// The panel's rows: each name with its depth.
    fn shown(e: &Editor) -> Vec<(String, u32)> {
        e.drawing_layers().into_iter().map(|l| (l.name, l.depth)).collect()
    }

    fn rows(names: &[(&str, u32)]) -> Vec<(String, u32)> {
        names.iter().map(|(n, d)| ((*n).to_owned(), *d)).collect()
    }

    /// Presses the panel's row `index`, holds it, lifts it and drags it to `y`, from time `t`.
    fn drag(e: &mut Editor, index: usize, y: f32, t: f64) {
        let (r, w) = (chrome::PANEL_ROW, chrome::PANEL_WIDTH);
        let start = Vec2::new(w / 2.0, index as f32 * r + r / 2.0);
        assert!(e.list_press(LayerList::DrawingLayers, index, start, w, 400.0, t));
        e.list_move(start, t + 0.6);
        e.list_move(Vec2::new(w / 2.0, y), t + 0.7);
    }

    #[test]
    fn new_groups_go_above_the_selected_layer_or_into_an_open_group() {
        let mut e = editor();
        assert!(e.add_layer_group());
        assert_eq!(shown(&e), rows(&[("A", 0), ("Group", 0), ("B", 0), ("C", 0)]));
        let g = e.drawing_layers().into_iter().find(|l| l.selected).unwrap();
        assert!(g.group && !g.collapsed && g.kind_label == "Group Layer");
        // the open group chosen: a layer and another group at its top; every group is "Group"
        assert!(e.add_drawing_layer());
        assert_eq!(shown(&e)[2], ("Layer 1".to_owned(), 1));
        e.select_drawing_layer(1);
        assert!(e.add_layer_group());
        assert_eq!(shown(&e)[2], ("Group".to_owned(), 1));
        // folded, a group takes new layers above it; what is in it leaves the list
        e.select_drawing_layer(1);
        assert!(e.set_group_collapsed(LayerList::DrawingLayers, 1, true));
        assert_eq!(shown(&e), rows(&[("A", 0), ("Group", 0), ("B", 0), ("C", 0)]));
        assert!(e.add_drawing_layer());
        assert_eq!(shown(&e)[1], ("Layer 2".to_owned(), 0));
        // each one undo step; folding none, and undo leaves it folded
        assert!(e.undo());
        assert_eq!(shown(&e), rows(&[("A", 0), ("Group", 0), ("B", 0), ("C", 0)]));
        assert!(e.undo());
        assert!(e.drawing_layers().iter().any(|l| l.collapsed));
    }

    #[test]
    fn a_layer_dragged_over_a_groups_middle_goes_in_at_its_top_and_a_locked_group_asks_first() {
        let (r, w) = (chrome::PANEL_ROW, chrome::PANEL_WIDTH);
        let mut e = editor();
        e.select_drawing_layer(0);
        assert!(e.add_layer_group());
        // Group, A, B, C: C over the group's middle goes in, no room made
        drag(&mut e, 3, r / 2.0, 0.0);
        assert_eq!(e.list_drag(1.5).unwrap().tops, [0.0, r, 2.0 * r, 3.0 * r]);
        assert!(!e.list_release(1.5));
        assert_eq!(shown(&e), rows(&[("Group", 0), ("C", 1), ("A", 0), ("B", 0)]));
        // the picture shrinks into the group's row
        let p = e.list_drag(1.6).unwrap().preview.unwrap();
        assert!(p.width < w && p.height < r);
        assert!(e.list_drag(2.5).is_none());
        // over the top band of a group's row: above it, beside it
        drag(&mut e, 3, 0.1 * r, 10.0);
        e.list_release(10.7);
        assert_eq!(shown(&e), rows(&[("B", 0), ("Group", 0), ("C", 1), ("A", 0)]));
        // locked: nothing goes in or out, and the alert offers to unlock it
        assert!(e.set_drawing_layer_locked(1, true));
        drag(&mut e, 2, 3.0 * r + 40.0, 20.0);
        e.list_release(20.7);
        assert_eq!(shown(&e), rows(&[("B", 0), ("Group", 0), ("C", 1), ("A", 0)]));
        assert_eq!(e.locked_prompt(), Some(("Group".to_owned(), "Group Layer")));
        assert!(e.answer_locked_prompt(true));
        assert!(e.locked_prompt().is_none() && !e.drawing_layers()[1].locked);
    }

    #[test]
    fn a_dragged_group_takes_what_is_in_it_along() {
        let r = chrome::PANEL_ROW;
        let mut e = editor();
        e.select_drawing_layer(0);
        assert!(e.add_layer_group() && e.add_drawing_layer());
        assert_eq!(shown(&e), rows(&[("Group", 0), ("Layer 1", 1), ("A", 0), ("B", 0), ("C", 0)]));
        drag(&mut e, 0, 4.0 * r + 40.0, 0.0);
        // its member rides along unseen; the rest close up, room made under C
        let v = e.list_drag(1.5).unwrap();
        assert_eq!(v.riding, [1]);
        assert_eq!(&v.tops[2..], [0.0, r, 2.0 * r]);
        e.list_release(1.5);
        assert_eq!(shown(&e), rows(&[("A", 0), ("B", 0), ("C", 0), ("Group", 0), ("Layer 1", 1)]));
        let chosen = e.drawing_layers().into_iter().find(|l| l.selected).map(|l| l.name);
        assert_eq!(chosen.as_deref(), Some("Layer 1"));
    }

    #[test]
    fn groups_go_whole_and_their_members_mask_and_merge_among_themselves() {
        let mut e = editor();
        e.select_drawing_layer(0);
        assert!(e.add_layer_group() && e.add_drawing_layer());
        // Group, Layer 1 (in it), A, B, C: a duplicate copies it all above it
        assert!(e.duplicate_drawing_layer(0));
        let names: Vec<_> = shown(&e).into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["Group", "Layer 1", "Group", "Layer 1", "A", "B", "C"]);
        // the bottom member of a group has nothing beside it under it; a group merges nothing
        assert!(!e.can_merge_down(1) && !e.can_merge_down(0) && e.can_merge_down(4));
        assert!(!e.layer_mask_menu(1).toggle && e.layer_mask_menu(4).toggle);
        // clearing a group takes what is in it; deleting one takes it all
        assert!(e.clear_drawing_layer(0));
        assert_eq!(shown(&e).len(), 6);
        assert!(e.delete_drawing_layer(1));
        let names: Vec<_> = shown(&e).into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["Group", "A", "B", "C"]);
    }

    #[test]
    fn a_brush_on_a_chosen_group_paints_a_new_layer_in_it() {
        let mut e = editor();
        assert!(e.add_layer_group());
        let v = e.view().to_screen();
        assert!(e.stroke_begin(v.apply(Vec2::new(50.0, 50.0)), 1.0));
        e.stroke_to(v.apply(Vec2::new(150.0, 50.0)), 1.0);
        e.stroke_end();
        let l = e.drawing_layers().into_iter().find(|l| l.selected).unwrap();
        assert_eq!((l.name.as_str(), l.depth, l.group), ("Layer 1", 1, false));
        let d = e.current_drawing().unwrap();
        assert!(!d.layers[l.index as usize].pixels.is_clear());
    }

    #[test]
    fn groups_of_rows_hold_rows_and_take_no_drawings() {
        let mut e = editor();
        assert!(e.add_row_group());
        let t = e.timeline();
        let rows: Vec<_> =
            t.rows.iter().map(|r| (r.name.as_str(), r.group, r.depth, r.span_start, r.span_end)).collect();
        assert_eq!(rows, [("Group", true, 0, 1, 0), ("Layer 1", false, 0, 1, 0)]);
        assert_eq!(e.selected_layer(), 0);
        // nothing to draw on: no drawing, no layers, no stroke, no new drawing
        assert!(e.drawing_layers().is_empty() && !e.add_drawing());
        let v = e.view().to_screen();
        assert!(!e.stroke_begin(v.apply(Vec2::new(50.0, 50.0)), 1.0));
        // a new row goes into it, at its top
        assert!(e.add_layer());
        let rows: Vec<_> = e.timeline().rows.iter().map(|r| (r.name.clone(), r.depth)).collect();
        assert_eq!(rows, [("Group".to_owned(), 0), ("Layer 2".to_owned(), 1), ("Layer 1".to_owned(), 0)]);
        // folded, its rows are not shown
        assert!(e.set_group_collapsed(LayerList::Rows, 0, true));
        assert_eq!(e.timeline().rows.len(), 2);
        assert_eq!(e.timeline().rows[1].index, 2);
    }
}
