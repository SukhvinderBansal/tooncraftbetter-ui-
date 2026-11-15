//! The selection and the pixels it lifts. A selection is a mask over the canvas (its coverage in a
//! picture's alpha, canvas coordinates); while one exists the canvas outside it is hatched, and the
//! transform tool works on the selected pixels of a pixel layer instead of the layer: they are
//! lifted out (the layer itself unchanged), the gizmo moves, turns, scales and flips them, and
//! they are dropped back, resampled by the resizing filter, as one undo step that also clears the
//! selection: when the tool, the layer or the frame changes, on a tap outside the box, when the
//! selection is cleared, or before any other change. Perspective and Warp bend them too; on a
//! pixel layer without a selection they lift its whole content once asked ("Edit Layer
//! Contents").

use tooncraft_engine::geom::{Affine, IRect, Vec2};
use tooncraft_engine::lift::{Lift, ResizingFilter};
use tooncraft_engine::raster::Raster;
use tooncraft_engine::transform::place;

use super::Editor;

/// The selection's state in the editor.
#[derive(Clone, Debug)]
pub(super) struct SelectionState {
    /// What is selected, canvas coordinates (none: no selection; a clear mask: an empty one).
    pub mask: Option<Raster>,
    /// The selected pixels lifted out of a layer, and where they go.
    pub lift: Option<Lift>,
    /// Where the lifted pixels' own pivot is (their coordinates) while temporary pivots are on.
    pub pivot: Option<Vec2>,
    pub filter: ResizingFilter,
    /// Settings › Tools › Quick Selection with Second Button Tap and Temporary Pivots Enabled.
    pub quick: bool,
    pub temporary_pivot: bool,
    /// Settings › Appearance › Selection Mask Visibility (0..1).
    pub visibility: f32,
    /// The layer's whole content is lifted, without a selection (Perspective or Warp picked).
    pub whole: bool,
    /// Perspective or Warp picked on a layer without a selection, waiting for the answer to
    /// whether to edit its whole content.
    pub asking: Option<super::ScalingMode>,
    /// The bent lifted pixels as they show, and what they were made from.
    pub preview: Option<(String, Raster)>,
}

impl Default for SelectionState {
    fn default() -> SelectionState {
        SelectionState {
            mask: None,
            lift: None,
            pivot: None,
            filter: ResizingFilter::Bilinear,
            quick: true,
            temporary_pivot: false,
            visibility: 1.0,
            whole: false,
            asking: None,
            preview: None,
        }
    }
}

/// The texture ids the renderer keeps the lifted pixels, what their layer keeps, and the
/// selection's mask under (none of the project's ids reach them).
pub(super) const REST_ID: u64 = u64::MAX - 1;
pub(super) const LIFTED_ID: u64 = u64::MAX - 2;
pub(super) const MASK_ID: u64 = u64::MAX - 3;

/// A mask covering rectangle `r` of a picture of `size`, fully.
fn rect_mask(size: (u32, u32), r: IRect) -> Raster {
    let mut m = Raster::new(size.0, size.1);
    let r = r.intersect(m.bounds());
    if r.is_empty() {
        return m;
    }
    let row = vec![255u8; r.width() as usize * 4];
    let block: Vec<u8> = row.iter().copied().cycle().take(row.len() * r.height() as usize).collect();
    m.paste(r.x0, r.y0, r.width(), r.height(), &block);
    m
}

impl Editor {
    pub fn has_selection(&self) -> bool {
        self.sel.mask.is_some()
    }

    pub fn resizing_filter(&self) -> ResizingFilter {
        self.sel.filter
    }

    /// The transform tool's Resizing Filter.
    pub fn set_resizing_filter(&mut self, filter: ResizingFilter) {
        if self.sel.filter != filter {
            self.sel.filter = filter;
            self.changed();
        }
    }

    pub fn set_quick_selection(&mut self, on: bool) {
        self.sel.quick = on;
    }

    /// Settings › Tools › Temporary Pivots Enabled (the menu's Enable Pivot with a selection).
    pub fn set_temporary_pivot(&mut self, on: bool) {
        if self.sel.temporary_pivot != on {
            self.sel.temporary_pivot = on;
            self.settings_changed = true;
            self.changed();
        }
    }

    pub fn temporary_pivot(&self) -> bool {
        self.sel.temporary_pivot
    }

    pub fn set_selection_visibility(&mut self, v: f32) {
        let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 1.0 };
        if self.sel.visibility != v {
            self.sel.visibility = v;
            self.changed();
        }
    }

    /// The selection's mask and how strongly its hatching shows, for drawing.
    pub(super) fn selection_shown(&self) -> Option<(&Raster, f32)> {
        self.sel.mask.as_ref().map(|m| (m, self.sel.visibility))
    }

    /// Selects all of the selected pixel layer's content (the transform tool's second tap): the
    /// rectangle round its painted pixels, where the layer shows on the canvas; an empty layer or
    /// frame gives an empty selection. One undo step.
    pub fn select_layer_contents(&mut self) -> bool {
        let i = self.selected_drawing_layer();
        let (w, h) = self.canvas_size();
        let mask = match self.current_drawing().and_then(|d| d.layers.get(i)) {
            Some(l) if l.is_vector() => return false,
            Some(l) => {
                let own = rect_mask((l.pixels.width(), l.pixels.height()), l.pixels.painted_bounds());
                let world = self.drawing_layer_world(i).unwrap_or(Affine::IDENTITY);
                place(&own, world, w, h, false)
            }
            None => Raster::new(w, h),
        };
        self.step(|e| {
            e.sel.mask = Some(mask);
            true
        })
    }

    /// Clears the selection (the right bar's button), dropping what it lifted. One undo step.
    pub fn clear_selection(&mut self) -> bool {
        if self.sel.mask.is_none() {
            return false;
        }
        if self.drop_lift() {
            return true;
        }
        self.step(|e| e.sel.mask.take().is_some())
    }

    /// Whether the transform tool works on a selection's pixels (its top bar shows the resizing
    /// filter).
    pub fn works_on_selection(&self) -> bool {
        self.tool == super::Tool::Pointer && self.lift_target().is_some()
    }

    /// Clears the selected pixels of the selected pixel layer (the trash, with a selection):
    /// those lifted and moved are let go of too. One undo step; the selection stays.
    pub fn clear_selected_pixels(&mut self) -> bool {
        if self.sel.mask.is_none() {
            return false;
        }
        let Some(rest) = self.ensure_lift().map(|l| (l.layer, l.rest.clone())) else { return false };
        self.sel.lift = None;
        self.sel.pivot = None;
        let (id, rest) = rest;
        self.step(|e| {
            let Some(l) = e.current_drawing_mut().and_then(|d| d.layers.iter_mut().find(|l| l.id == id)) else {
                return false;
            };
            l.pixels = rest;
            l.settle_pivot();
            true
        })
    }

    /// The selected pixel layer's index when the transform tool works on its selected pixels.
    pub(super) fn lift_target(&self) -> Option<usize> {
        if self.sel.mask.is_none() && !self.sel.whole {
            return None;
        }
        let i = self.transform_target()?;
        let l = self.current_drawing()?.layers.get(i)?;
        (!l.is_vector()).then_some(i)
    }

    /// The selected pixels of the selected layer, lifted now if they weren't (none when the
    /// selection covers nothing painted there).
    pub(super) fn ensure_lift(&mut self) -> Option<&Lift> {
        let i = self.lift_target()?;
        let l = self.current_drawing()?.layers.get(i)?;
        if self.sel.lift.as_ref().is_some_and(|lift| lift.layer == l.id) {
            return self.sel.lift.as_ref();
        }
        let lift = match self.sel.mask.as_ref() {
            Some(mask) => {
                // the selection in the layer's own coordinates
                let back = self.drawing_layer_world(i)?.inverse()?;
                let local = place(mask, back, l.pixels.width(), l.pixels.height(), false);
                Lift::take(l.id, &l.pixels, Some(&local))?
            }
            None => Lift::take(l.id, &l.pixels, None)?,
        };
        self.sel.pivot = Some(lift.middle());
        self.sel.lift = Some(lift);
        self.sel.lift.as_ref()
    }

    /// Whether lifted pixels wait to be dropped (moved, turned, scaled or flipped).
    pub fn lift_pending(&self) -> bool {
        self.sel.lift.as_ref().is_some_and(Lift::moved)
    }

    /// Drops the lifted pixels where they show and clears the selection: one undo step. False
    /// when nothing waited to be dropped (what was lifted is let go).
    pub(crate) fn drop_lift(&mut self) -> bool {
        self.sel.whole = false;
        self.sel.preview = None;
        if self.xf.scaling.bends() {
            self.xf.scaling = super::ScalingMode::Uniform;
        }
        let Some(lift) = self.sel.lift.take() else { return false };
        self.sel.pivot = None;
        if !lift.moved() {
            self.changed();
            return false;
        }
        let pixels = lift.dropped(self.sel.filter);
        let before = self.snapshot();
        let mut found = false;
        if let Some(scene) = self.project.scenes.get_mut(self.scene) {
            for row in &mut scene.layers {
                for d in &mut row.drawings {
                    for l in d.layers.iter_mut().filter(|l| l.id == lift.layer) {
                        l.pixels = pixels.clone();
                        l.settle_pivot();
                        found = true;
                    }
                }
            }
        }
        if found {
            self.sel.mask = None;
            self.history.record(before);
            self.merging = None;
        }
        self.changed();
        found
    }

    /// Puts the lifted pixels back where they were (undo while they wait to be dropped).
    pub(super) fn reset_lift(&mut self) -> bool {
        let Some(lift) = self.sel.lift.as_mut() else { return false };
        if !lift.moved() {
            return false;
        }
        lift.transform = tooncraft_engine::transform::Transform::still_at(lift.middle());
        lift.distortion = tooncraft_engine::distort::Distortion::default();
        self.sel.pivot = Some(lift.middle());
        self.changed();
        true
    }

    /// Brings the picture of bent lifted pixels up to date (made on the processor, where they
    /// show on their layer, each time they are bent or moved).
    pub(super) fn update_lift_preview(&mut self) {
        let Some(lift) = self.sel.lift.as_ref().filter(|l| !l.distortion.is_flat()) else {
            self.sel.preview = None;
            return;
        };
        let key = format!("{:?}{:?}{:?}{}", lift.transform, lift.distortion, self.sel.filter, lift.layer);
        if self.sel.preview.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        let picture = lift.placed(self.sel.filter);
        self.sel.preview = Some((key, picture));
    }

    /// The map from the lifted pixels' layer to the canvas (none while nothing is lifted from the
    /// current drawing).
    pub(super) fn lift_world(&self) -> Option<Affine> {
        let lift = self.sel.lift.as_ref()?;
        let d = self.current_drawing()?;
        let i = d.layers.iter().position(|l| l.id == lift.layer)?;
        self.drawing_layer_world(i)
    }
}

#[cfg(test)]
mod tests {
    use tooncraft_engine::geom::{Affine, Vec2};
    use tooncraft_engine::lift::ResizingFilter;
    use tooncraft_engine::project::{DrawingLayer, Project};

    use super::{LIFTED_ID, REST_ID};
    use crate::editor::{Editor, ScalingMode, Tool, Viewport};

    const BLACK: [u8; 4] = [0, 0, 0, 255];
    const RED: [u8; 4] = [255, 0, 0, 255];

    /// An editor on a 200 × 100 canvas shown 1:1 at the screen's top left, a black square at
    /// (40..60, 40..60) with a red corner (40..45, 40..45), the transform tool picked.
    fn editor() -> Editor {
        let mut e = Editor::new(Project::new("t", 200, 100, 24));
        e.set_viewport(Viewport { width: 300.0, height: 200.0, density: 1.0, insets: [0.0; 4] });
        e.view = tooncraft_engine::view::View::from_affine(Affine::IDENTITY);
        if let Some(l) = e.current_drawing_mut().and_then(|d| d.layers.get_mut(0)) {
            l.pixels.paste(40, 40, 20, 20, &BLACK.repeat(20 * 20));
            l.pixels.paste(40, 40, 5, 5, &RED.repeat(5 * 5));
            l.settle_pivot();
        }
        e.tap_tool(Tool::Pointer);
        e
    }

    fn layer(e: &Editor) -> &DrawingLayer {
        &e.current_drawing().unwrap().layers[0]
    }

    fn drag(e: &mut Editor, from: Vec2, to: Vec2) {
        assert!(e.stroke_begin(from, 1.0));
        e.stroke_to(from.lerp(to, 0.5), 1.0);
        e.stroke_to(to, 1.0);
        e.stroke_end();
    }

    fn tap(e: &mut Editor, at: Vec2) {
        e.stroke_begin(at, 1.0);
        e.stroke_end();
    }

    #[test]
    fn a_second_tap_selects_the_layer_s_content_and_the_box_frames_the_selected_pixels() {
        let mut e = editor();
        assert!(!e.has_selection() && !e.works_on_selection());
        assert!(e.tap_tool(Tool::Pointer));
        assert!(e.has_selection() && e.works_on_selection());
        // the rectangle round the content
        let mask = e.sel.mask.as_ref().unwrap();
        assert_eq!(mask.pixel(45, 45)[3], 255);
        assert_eq!(mask.pixel(59, 59)[3], 255);
        assert_eq!(mask.pixel(60, 50)[3], 0);
        // the box hugs the selected pixels; no pivot of their own
        let g = e.transform_gizmo().unwrap();
        assert_eq!((g.corners[0].x, g.corners[0].y, g.corners[2].x, g.corners[2].y), (40.0, 40.0, 60.0, 60.0));
        assert_eq!(g.pivot, None);
        // the selection is an undo step
        assert!(e.undo());
        assert!(!e.has_selection());
        // with the setting off, a second tap selects nothing
        e.set_quick_selection(false);
        e.tap_tool(Tool::Pointer);
        assert!(!e.has_selection());
    }

    #[test]
    fn moving_lifts_the_pixels_and_a_tap_round_the_box_drops_them_in_one_undo_step() {
        let mut e = editor();
        e.set_transform_snapping(false);
        e.tap_tool(Tool::Pointer);
        let before = layer(&e).pixels.clone();
        drag(&mut e, Vec2::new(50.0, 50.0), Vec2::new(80.0, 50.0));
        // nothing written yet: the frame shows the layer's rest and the lifted pixels, moved
        assert_eq!(layer(&e).pixels, before);
        assert!(e.lift_pending() && e.can_undo());
        {
            let f = e.render_frame();
            let ids: Vec<u64> = f.layers.iter().map(|l| l.id).collect();
            assert_eq!(ids, vec![REST_ID, LIFTED_ID]);
            assert!(f.selection.is_some());
            let moved = f.layers[1].transform;
            assert_eq!((moved[4], moved[5]), (30.0, 0.0));
        }
        // a tap round the box drops them and lets the selection go
        tap(&mut e, Vec2::new(150.0, 90.0));
        assert!(!e.has_selection() && !e.lift_pending());
        assert_eq!(layer(&e).pixels.pixel(72, 42), RED);
        assert_eq!(layer(&e).pixels.pixel(85, 55), BLACK);
        assert_eq!(layer(&e).pixels.pixel(45, 50), [0; 4]);
        // the layer's pivot follows its content
        assert_eq!(layer(&e).transform.pivot, Some(Vec2::new(80.0, 50.0)));
        // one undo step back to before the lift, the selection with it
        assert!(e.undo());
        assert_eq!(layer(&e).pixels, before);
        assert!(e.has_selection());
    }

    #[test]
    fn handles_scale_about_the_opposite_handle_and_the_turn_is_about_the_middle() {
        let mut e = editor();
        e.set_transform_snapping(false);
        e.tap_tool(Tool::Pointer);
        // the bottom right corner (60, 60) to (80, 80): twice the size about the top left (40, 40)
        drag(&mut e, Vec2::new(60.0, 60.0), Vec2::new(80.0, 80.0));
        e.tap_tool(Tool::Brush);
        assert!(!e.has_selection());
        let px = &layer(&e).pixels;
        assert_eq!(px.pixel(45, 45), RED);
        assert_eq!(px.pixel(78, 78), BLACK);
        assert_eq!(px.pixel(81, 50)[3], 0);
        // the layer itself never moved
        assert!(layer(&e).transform.is_identity());
        e.undo();
        e.tap_tool(Tool::Pointer);
        // the rotation handle (50, 110) round to (-10, 50): a quarter turn about (50, 50); the red
        // corner goes from the top left to the top right
        drag(&mut e, Vec2::new(50.0, 110.0), Vec2::new(-10.0, 50.0));
        e.tap_tool(Tool::Brush);
        assert_eq!(layer(&e).pixels.pixel(57, 42), RED);
        assert_eq!(layer(&e).pixels.pixel(42, 42), BLACK);
    }

    #[test]
    fn flips_turn_the_lifted_pixels_round_their_middle_and_undo_puts_them_back_first() {
        let mut e = editor();
        e.tap_tool(Tool::Pointer);
        assert!(e.flip_layer(true));
        assert!(e.lift_pending());
        // undo while they wait: back where they were, the selection kept
        assert!(e.undo());
        assert!(!e.lift_pending() && e.has_selection());
        assert!(e.flip_layer(false));
        assert!(e.clear_selection());
        assert_eq!(layer(&e).pixels.pixel(42, 57), RED);
        assert_eq!(layer(&e).pixels.pixel(42, 42), BLACK);
        assert!(layer(&e).transform.is_identity());
    }

    #[test]
    fn the_resizing_filter_takes_whole_pixels_or_blends_them_at_the_drop() {
        let place = |filter: ResizingFilter| {
            let mut e = editor();
            e.set_transform_snapping(false);
            e.set_resizing_filter(filter);
            e.tap_tool(Tool::Pointer);
            drag(&mut e, Vec2::new(50.0, 50.0), Vec2::new(60.5, 50.0));
            e.clear_selection();
            layer(&e).pixels.pixel(50, 50)
        };
        // half a pixel along: nearest keeps it whole, bilinear half covers it
        assert_eq!(place(ResizingFilter::Nearest)[3], 255);
        assert_eq!(place(ResizingFilter::Bilinear)[3], 128);
    }

    #[test]
    fn the_trash_with_a_selection_clears_the_selected_pixels() {
        let mut e = editor();
        // a dot outside what the second tap will select (after it: the selection is its rectangle)
        e.tap_tool(Tool::Pointer);
        if let Some(l) = e.current_drawing_mut().and_then(|d| d.layers.get_mut(0)) {
            l.pixels.paste(100, 80, 2, 2, &BLACK.repeat(4));
        }
        assert!(e.trash_shown(None));
        assert!(e.trash(None));
        assert_eq!(layer(&e).pixels.pixel(50, 50)[3], 0);
        assert_eq!(layer(&e).pixels.pixel(100, 80), BLACK);
        // the drawing and the selection are still there; one undo puts the pixels back
        assert!(e.current_drawing().is_some() && e.has_selection());
        assert!(e.undo());
        assert_eq!(layer(&e).pixels.pixel(50, 50), BLACK);
    }

    #[test]
    fn perspective_moves_the_box_s_corners_one_by_one() {
        let mut e = editor();
        e.set_transform_snapping(false);
        e.tap_tool(Tool::Pointer);
        assert!(e.set_scaling_mode(ScalingMode::Perspective));
        let g = e.transform_gizmo().unwrap();
        // the corners only: no edges, no rotation handle
        assert_eq!(g.handles.len(), 4);
        assert!(g.box_shown && !g.rotation_shown && g.warp_points.is_empty());
        // the bottom right corner (60, 60) pulled to (80, 80)
        drag(&mut e, Vec2::new(60.0, 60.0), Vec2::new(80.0, 80.0));
        let g = e.transform_gizmo().unwrap();
        assert!((g.corners[2].x - 80.0).abs() < 1e-3 && (g.corners[2].y - 80.0).abs() < 1e-3);
        assert_eq!((g.corners[0].x, g.corners[0].y), (40.0, 40.0));
        assert!(e.lift_pending());
        {
            // shown bent, as drawn where it goes on the layer
            let f = e.render_frame();
            assert_eq!(f.layers.len(), 2);
            assert_eq!(f.layers[1].pixels.pixel(75, 75), BLACK);
        }
        e.tap_tool(Tool::Brush);
        assert_eq!(layer(&e).pixels.pixel(75, 75), BLACK);
        assert_eq!(layer(&e).pixels.pixel(42, 42), RED);
        assert_eq!(layer(&e).pixels.pixel(45, 75)[3], 0);
        // the mode goes back to Uniform with the pixels dropped
        assert_eq!(e.scaling_mode(), ScalingMode::Uniform);
    }

    #[test]
    fn warp_points_bend_the_box_and_undo_flattens_it_first() {
        let mut e = editor();
        e.set_transform_snapping(false);
        e.tap_tool(Tool::Pointer);
        assert!(e.set_scaling_mode(ScalingMode::Warp));
        let g = e.transform_gizmo().unwrap();
        assert_eq!(g.warp_points.len(), 16);
        assert!(g.handles.is_empty() && !g.box_shown && !g.rotation_shown);
        // the edges and the lines at the thirds, across and down
        assert_eq!(g.warp_lines.len(), 8);
        assert!((g.warp_points[5].x - (40.0 + 20.0 / 3.0)).abs() < 1e-3);
        // the top left point (40, 40) pulled to (30, 30): the corner follows it
        drag(&mut e, Vec2::new(40.0, 40.0), Vec2::new(30.0, 30.0));
        let g = e.transform_gizmo().unwrap();
        assert!((g.warp_points[0].x - 30.0).abs() < 1e-3 && (g.warp_points[0].y - 30.0).abs() < 1e-3);
        // undo while it waits: flat again
        assert!(e.undo());
        assert!(!e.lift_pending());
        drag(&mut e, Vec2::new(40.0, 40.0), Vec2::new(30.0, 30.0));
        assert!(e.clear_selection());
        assert_eq!(layer(&e).pixels.pixel(32, 32), RED);
        assert_eq!(layer(&e).pixels.pixel(55, 55), BLACK);
    }

    #[test]
    fn a_layer_without_a_selection_asks_before_its_whole_content_is_bent() {
        let mut e = editor();
        assert!(e.scaling_mode_usable(ScalingMode::Warp));
        assert!(!e.set_scaling_mode(ScalingMode::Perspective));
        assert_eq!(e.scaling_prompt(), Some(ScalingMode::Perspective));
        // no: nothing changes
        assert!(!e.answer_scaling_prompt(false));
        assert_eq!(e.scaling_prompt(), None);
        assert_eq!(e.scaling_mode(), ScalingMode::Uniform);
        // yes: all of the layer lifted, the corners framing it
        e.set_scaling_mode(ScalingMode::Perspective);
        assert!(e.answer_scaling_prompt(true));
        assert_eq!(e.scaling_mode(), ScalingMode::Perspective);
        assert!(!e.has_selection());
        let g = e.transform_gizmo().unwrap();
        assert_eq!((g.corners[0].x, g.corners[0].y, g.corners[2].x, g.corners[2].y), (40.0, 40.0, 60.0, 60.0));
        e.set_transform_snapping(false);
        drag(&mut e, Vec2::new(60.0, 40.0), Vec2::new(70.0, 30.0));
        e.tap_tool(Tool::Brush);
        assert_eq!(layer(&e).pixels.pixel(66, 36), BLACK);
        assert_eq!(e.scaling_mode(), ScalingMode::Uniform);
    }
}
