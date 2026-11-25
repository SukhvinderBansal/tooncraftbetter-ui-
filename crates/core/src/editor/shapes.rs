//! Add Shape: the path tool's second tap lists nine preset shapes; a tap puts one in as a new path
//! layer, filled with the colour and unstroked, 0.4 of the canvas's visible area's smaller side
//! across (that many interface units taken as pixels, whatever the zoom), in the middle of what
//! shows, then picks the transform tool. One undo step. New paths of the path tool go where these
//! do: into a selected group at its top, else right above the selected layer, with Settings' Create
//! Vector Groups in a new open group of their own when there is no group round them.

use std::collections::BTreeMap;

use tooncraft_engine::colour::Rgba;
use tooncraft_engine::geom::{Affine, Vec2};
use tooncraft_engine::groups::{self, Group};
use tooncraft_engine::keyframes::Keyframes;
use tooncraft_engine::project::Project;
use tooncraft_engine::transform::Transform;
use tooncraft_engine::vector::path::Subpath;
use tooncraft_engine::vector::path_layer::PathArt;
use tooncraft_engine::vector::presets::{self, Preset};
use tooncraft_engine::vector::{Paint, VectorShape};

use super::{Editor, Tool, open_clip};

/// A preset shape of Add Shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ShapePreset {
    Rectangle,
    Ellipse,
    RoundedRect,
    Triangle,
    Diamond,
    Pentagon,
    Hexagon,
    Star,
    Heart,
}

impl ShapePreset {
    /// In the order the popover lists them, two to a row.
    pub const ALL: [ShapePreset; 9] = [
        ShapePreset::Rectangle,
        ShapePreset::Ellipse,
        ShapePreset::RoundedRect,
        ShapePreset::Triangle,
        ShapePreset::Diamond,
        ShapePreset::Pentagon,
        ShapePreset::Hexagon,
        ShapePreset::Star,
        ShapePreset::Heart,
    ];

    pub(crate) fn preset(self) -> Preset {
        match self {
            ShapePreset::Rectangle => Preset::Rectangle,
            ShapePreset::Ellipse => Preset::Ellipse,
            ShapePreset::RoundedRect => Preset::RoundedRect,
            ShapePreset::Triangle => Preset::Triangle,
            ShapePreset::Diamond => Preset::Diamond,
            ShapePreset::Pentagon => Preset::Pentagon,
            ShapePreset::Hexagon => Preset::Hexagon,
            ShapePreset::Star => Preset::Star,
            ShapePreset::Heart => Preset::Heart,
        }
    }

    /// How large its picture shows in the popover's 60-unit box (across, down), centred.
    pub fn icon_size(self) -> (f32, f32) {
        match self {
            ShapePreset::Rectangle | ShapePreset::Ellipse => (58.0, 58.0),
            ShapePreset::RoundedRect => (58.0, 41.0),
            ShapePreset::Triangle => (53.0, 49.0),
            ShapePreset::Diamond => (49.0, 49.0),
            ShapePreset::Pentagon => (55.0, 53.0),
            ShapePreset::Hexagon => (52.0, 59.0),
            ShapePreset::Star => (52.0, 49.0),
            ShapePreset::Heart => (53.0, 51.5),
        }
    }
}

/// Add Shape's size, and its stroke's width, as shares of the smaller side of the canvas's
/// visible area.
pub const SHAPE_SHARE: f32 = 0.4;
pub const SHAPE_STROKE_SHARE: f32 = 0.04;
/// The box a preset's picture is drawn in (interface units), and the rounded rectangle's corners
/// in its picture.
pub const ICON_BOX: f32 = 60.0;
pub const ICON_ROUNDING: f32 = 8.0;

/// Preset `preset`'s picture, `side` pixels square for the popover's 60-unit box: its silhouette in
/// white (premultiplied), the size [`ShapePreset::icon_size`] gives, centred.
pub fn preset_picture(preset: ShapePreset, side: u32) -> Vec<u8> {
    let side = side.clamp(1, 1024);
    let k = side as f32 / ICON_BOX;
    let (w, h) = preset.icon_size();
    let (w, h) = (w * k, h * k);
    let (x0, y0) = ((side as f32 - w) / 2.0, (side as f32 - h) / 2.0);
    let (sub, corners) = if preset == ShapePreset::RoundedRect {
        // its own picture: wider than tall, its corners rounded less
        let sub = Subpath::polygon(&[
            Vec2::new(x0, y0),
            Vec2::new(x0 + w, y0),
            Vec2::new(x0 + w, y0 + h),
            Vec2::new(x0, y0 + h),
        ]);
        let corners = (0..4).map(|p| ((0, p), ICON_ROUNDING * k)).collect();
        (sub, corners)
    } else {
        // the preset's points stretched over the box their content takes
        let (sub, _) = preset.preset().path();
        let pts: Vec<Vec2> = sub.points.iter().map(|p| p.at).collect();
        let (lo, hi) =
            pts.iter().fold((Vec2::new(f32::MAX, f32::MAX), Vec2::new(f32::MIN, f32::MIN)), |(lo, hi), p| {
                (Vec2::new(lo.x.min(p.x), lo.y.min(p.y)), Vec2::new(hi.x.max(p.x), hi.y.max(p.y)))
            });
        let span = Vec2::new((hi.x - lo.x).max(1e-3), (hi.y - lo.y).max(1e-3));
        let into = Affine::translate(Vec2::new(-lo.x, -lo.y))
            .then(Affine { a: w / span.x, d: h / span.y, ..Affine::IDENTITY })
            .then(Affine::translate(Vec2::new(x0, y0)));
        (sub.mapped(into), BTreeMap::new())
    };
    let mut art = PathArt {
        shape: VectorShape { subpaths: vec![sub], fill: Paint::Colour(Rgba::WHITE), ..VectorShape::default() },
        corners,
        ..PathArt::default()
    };
    let r = art.draw(&Keyframes::default(), 0, side, side);
    r.read_rect(r.bounds())
}

impl Editor {
    /// The canvas's visible area (the screen less the bars): its size in interface units and its
    /// middle on the screen.
    fn visible_area(&self) -> (Vec2, Vec2) {
        let v = self.viewport;
        let [left, top, right, bottom] = v.insets;
        let (w, h) = ((v.width - left - right).max(0.0), (v.height - top - bottom).max(0.0));
        let density = v.density.max(1e-3);
        (Vec2::new(w / density, h / density), Vec2::new(left + w / 2.0, top + h / 2.0))
    }

    /// Puts new path layer `art` (in its own space, placed at its origin) where the path tool's
    /// paths go, beside the selected layer of the current drawing (a drawing made on an empty
    /// frame): into a selected group at its top, right above a layer inside a group; at the top
    /// level right above the selected layer, or with Create Vector Groups in a new open group put
    /// there. Selects it and returns its index; none when the row or the selected layer is locked
    /// or the row is a group.
    pub(super) fn place_tool_path(&mut self, art: PathArt) -> Option<usize> {
        let row = self.clip()?.layers.get(self.layer)?;
        if row.locked || !row.holds_drawings() {
            return None;
        }
        if self.current_drawing_index().is_none() {
            // made as Add Drawing makes one on an empty frame
            let drawing = self.project.new_drawing(self.frame, self.drawing_length.max(1));
            if !self.add_on_row(self.layer, drawing) {
                return None;
            }
            self.drawing_layer = 0;
        }
        let names: Vec<String> = self.current_drawing()?.layers.iter().map(|l| l.name.clone()).collect();
        let mut path = self.project.new_path_layer(&Project::free_name("Shape", names.iter().map(String::as_str)), art);
        let mut group = self.project.new_layer_group(&Project::free_name("Layer", names.iter().map(String::as_str)));
        group.group = Some(Group { collapsed: false, ..Group::default() });
        let (wrap, chosen) = (self.create_vector_groups, self.drawing_layer);
        let d = self.current_drawing_mut()?;
        let k = chosen.min(d.layers.len().saturating_sub(1));
        let at = match d.layers.get(k) {
            None => 0,
            Some(t) if t.locked => return None,
            Some(t) if t.is_group() => {
                path.depth = t.depth + 1;
                k + 1
            }
            Some(t) if groups::parent(&d.layers, k).is_some() => {
                path.depth = t.depth;
                k
            }
            Some(_) if wrap => {
                (group.depth, path.depth) = (0, 1);
                d.layers.insert(k, group);
                k + 1
            }
            Some(_) => k,
        };
        let at = at.min(d.layers.len());
        d.layers.insert(at, path);
        d.settle_groups();
        self.drawing_layer = at;
        Some(at)
    }

    /// Settings › Tools › Path › Create Vector Groups: a new path at the top level goes into a new
    /// open group of its own.
    pub fn set_create_vector_groups(&mut self, on: bool) {
        self.create_vector_groups = on;
    }

    /// Add Shape's `preset` put in: a new path layer (see the module's note), selected; the
    /// transform tool picked. Whether it was put in.
    pub fn add_shape(&mut self, preset: ShapePreset) -> bool {
        let (size, middle) = self.visible_area();
        let side = size.x.min(size.y);
        let s = SHAPE_SHARE * side;
        if !(s.is_finite() && s > 0.0) {
            return false;
        }
        let (sub, corners) = preset.preset().scaled(Vec2::new(s / presets::BOX, s / presets::BOX));
        let art = PathArt {
            shape: VectorShape {
                subpaths: vec![sub],
                fill: Paint::Colour(self.colour),
                stroke: Paint::None,
                stroke_width: SHAPE_STROKE_SHARE * side,
                ..VectorShape::default()
            },
            corners,
            ..PathArt::default()
        };
        let put = self.step(|e| {
            let Some(at) = e.place_tool_path(art) else { return false };
            // the box's middle on the visible area's, in the space the layer is placed in
            let place = e
                .drawing_layer_world(at)
                .and_then(|w| w.inverse())
                .zip(e.view.screen_to_canvas(middle))
                .map(|(back, p)| back.apply(p));
            if let Some(l) = e.current_drawing_mut().and_then(|d| d.layers.get_mut(at)) {
                let half = Vec2::new(s / 2.0, s / 2.0);
                l.transform = Transform { position: place.unwrap_or(half), pivot: Some(half), ..Transform::default() };
                l.redraw();
                l.settle_pivot();
            }
            true
        });
        if put {
            self.pick_tool(Tool::Pointer);
        }
        put
    }
}

#[cfg(test)]
mod tests {
    use tooncraft_engine::colour::Rgba;
    use tooncraft_engine::geom::Vec2;
    use tooncraft_engine::groups::Group;
    use tooncraft_engine::project::Project;
    use tooncraft_engine::vector::Paint;

    use super::{ShapePreset, preset_picture};
    use crate::editor::{Editor, Tool, Viewport};

    /// An editor over a 400 × 300 canvas on a 1000 × 800 screen at density 2 with bars round it,
    /// so the visible area is 400 × 300 interface units.
    fn editor() -> Editor {
        let mut e = Editor::new(Project::new("t", 400, 300, 24));
        e.set_viewport(Viewport { width: 1000.0, height: 800.0, density: 2.0, insets: [100.0, 100.0, 100.0, 100.0] });
        e
    }

    fn names(e: &Editor) -> Vec<(String, u32, bool)> {
        e.drawing_layers().iter().map(|l| (l.name.clone(), l.depth, l.path)).collect()
    }

    #[test]
    fn add_shape_puts_a_filled_path_layer_in_the_middle_of_what_shows() {
        let mut e = editor();
        e.set_colour(Rgba::new(1.0, 0.0, 0.0, 1.0));
        assert!(e.add_shape(ShapePreset::Rectangle));
        assert_eq!(names(&e), [("Shape 1".to_owned(), 0, true), ("Layer 1".to_owned(), 0, false)]);
        assert_eq!(e.selected_drawing_layer(), 0);
        assert_eq!(e.tool(), Tool::Pointer);
        let d = e.current_drawing().unwrap();
        let l = &d.layers[0];
        let art = l.path.as_ref().unwrap();
        // 0.4 of the smaller side (300 units) across: 120 pixels, filled red, not stroked
        let pts: Vec<Vec2> = art.shape.subpaths[0].points.iter().map(|p| p.at).collect();
        assert!(pts[2].distance(Vec2::new(120.0, 120.0)) < 1e-3, "{pts:?}");
        assert_eq!(art.shape.fill, Paint::Colour(Rgba::new(1.0, 0.0, 0.0, 1.0)));
        assert!(art.shape.stroke.is_none());
        assert!((art.shape.stroke_width - 12.0).abs() < 1e-4);
        // its middle on the canvas's middle (the canvas fits the visible area), pivot there too
        let m = l.matrix_at(0, 24, false).apply(Vec2::new(60.0, 60.0));
        assert!(m.distance(Vec2::new(200.0, 150.0)) < 1.5, "{m:?}");
        let pivot = l.transform.pivot.unwrap();
        assert!(pivot.distance(Vec2::new(60.0, 60.0)) < 1.5, "{pivot:?}");
        // one undo step takes it away
        assert!(e.undo());
        assert_eq!(names(&e), [("Layer 1".to_owned(), 0, false)]);
    }

    #[test]
    fn the_size_follows_the_visible_area_not_the_zoom() {
        let mut e = editor();
        e.gesture(Vec2::new(500.0, 400.0), Vec2::ZERO, 2.0, 0.0);
        assert!(e.add_shape(ShapePreset::Ellipse));
        let d = e.current_drawing().unwrap();
        let art = d.layers[0].path.as_ref().unwrap();
        let right = art.shape.subpaths[0].points[1].at;
        assert!((right.x - 120.0).abs() < 0.01, "{right:?}");
    }

    #[test]
    fn a_rounded_rectangle_keeps_its_rounding_in_proportion() {
        let mut e = editor();
        assert!(e.add_shape(ShapePreset::RoundedRect));
        let d = e.current_drawing().unwrap();
        let art = d.layers[0].path.as_ref().unwrap();
        assert_eq!(art.corners.len(), 4);
        assert!(art.corners.values().all(|r| (r - 18.0).abs() < 1e-3));
    }

    #[test]
    fn shapes_go_into_a_selected_group_or_beside_a_layer_in_one() {
        let mut e = editor();
        let mut p = Project::new("t", 400, 300, 24);
        let mut group = p.new_layer_group("Layer 2");
        group.group = Some(Group { collapsed: false, ..Group::default() });
        let mut inner = p.new_drawing_layer("Layer 3");
        inner.depth = 1;
        let d = &mut p.scenes[0].layers[0].drawings[0];
        d.layers.insert(0, inner);
        d.layers.insert(0, group);
        d.settle_groups();
        e.open(p, &Default::default());
        e.set_viewport(Viewport { width: 1000.0, height: 800.0, density: 2.0, insets: [100.0; 4] });
        // the group chosen: at its top
        e.select_drawing_layer(0);
        assert!(e.add_shape(ShapePreset::Star));
        assert_eq!(
            names(&e)[..3],
            [("Layer 2".into(), 0, false), ("Shape 1".into(), 1, true), ("Layer 3".into(), 1, false)]
        );
        // a layer inside it chosen: right above that layer
        e.select_drawing_layer(2);
        assert!(e.add_shape(ShapePreset::Heart));
        assert_eq!(names(&e)[2..4], [("Shape 2".into(), 1, true), ("Layer 3".into(), 1, false)]);
        assert_eq!(e.selected_drawing_layer(), 2);
    }

    #[test]
    fn create_vector_groups_wraps_a_top_level_shape_in_an_open_group() {
        let mut e = editor();
        e.set_create_vector_groups(true);
        assert!(e.add_shape(ShapePreset::Triangle));
        let rows: Vec<_> = e.drawing_layers().iter().map(|l| (l.name.clone(), l.depth, l.group, l.collapsed)).collect();
        assert_eq!(
            rows,
            [
                ("Layer 2".to_owned(), 0, true, false),
                ("Shape 1".to_owned(), 1, false, false),
                ("Layer 1".to_owned(), 0, false, false)
            ]
        );
        assert_eq!(e.selected_drawing_layer(), 1);
    }

    #[test]
    fn an_empty_frame_gets_a_drawing_and_a_locked_layer_takes_no_shape() {
        let mut e = editor();
        e.go_to_frame(5);
        assert!(e.current_drawing().is_none());
        assert!(e.add_shape(ShapePreset::Diamond));
        assert_eq!(names(&e), [("Shape 1".to_owned(), 0, true), ("Layer 1".to_owned(), 0, false)]);
        let mut e = editor();
        e.set_drawing_layer_locked(0, true);
        assert!(!e.add_shape(ShapePreset::Diamond));
        assert_eq!(e.tool(), Tool::Brush);
        assert_eq!(names(&e), [("Layer 1".to_owned(), 0, false)]);
    }

    #[test]
    fn each_preset_has_a_picture_the_size_it_shows() {
        for p in ShapePreset::ALL {
            let px = preset_picture(p, 120);
            assert_eq!(px.len(), 120 * 120 * 4);
            // the painted columns and rows match its size in the 60-unit box (2 pixels a unit)
            let painted = |x: usize, y: usize| px[(y * 120 + x) * 4 + 3] > 127;
            let cols = (0..120).filter(|&x| (0..120).any(|y| painted(x, y))).count() as f32;
            let rows = (0..120).filter(|&y| (0..120).any(|x| painted(x, y))).count() as f32;
            let (w, h) = p.icon_size();
            assert!((cols - 2.0 * w).abs() <= 2.0 && (rows - 2.0 * h).abs() <= 2.0, "{p:?} {cols} × {rows}");
        }
    }
}
