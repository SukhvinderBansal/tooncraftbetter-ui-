//! Path layers and vector groups in the editor: how the Layers panel shows them, what the tools
//! and menus do with them, and the Properties panel's cards for a path layer (Corner Radius, Path
//! Style, Trim), keyed in keyframe mode.

use tooncraft_engine::brush::{LineCap, LineJoin};
use tooncraft_engine::colour::Rgba;
use tooncraft_engine::keyframes::{KeyValue, Keyframes};
use tooncraft_engine::project::DrawingLayer;
use tooncraft_engine::vector::path_layer::{self, PathArt};
use tooncraft_engine::vector::{Paint, StrokeAlign};

use super::Editor;
use super::effects::{EffectCard, EffectControl, EffectRowKind, Format, colour, row, slider};
use super::keys::OpacityKeying;

/// The Path Style card's lists, in their order.
const ALIGNMENTS: [&str; 3] = ["Inside", "Center", "Outside"];
const CAPS: [&str; 3] = ["Butt", "Round", "Square"];
const JOINS: [&str; 3] = ["Miter", "Round", "Bevel"];

/// The most a stroke width or corner radius goes to.
const MOST_SIZE: f32 = 500.0;

/// Whether `control` is one of a path layer's cards'.
pub fn is_path_control(control: EffectControl) -> bool {
    use EffectControl as C;
    matches!(
        control,
        C::PathFill
            | C::PathStroke
            | C::PathStrokeWidth
            | C::PathAlignment
            | C::PathCap
            | C::PathJoin
            | C::PathStartTrim
            | C::PathEndTrim
            | C::PathCornerRadius
    )
}

/// The channel a path card's slider or well keys, and the name its undo step merges by.
fn channel_of(control: EffectControl) -> Option<(&'static str, &'static str)> {
    use EffectControl as C;
    Some(match control {
        C::PathFill => (path_layer::FILL, "path fill"),
        C::PathStroke => (path_layer::STROKE, "path stroke"),
        C::PathStrokeWidth => (path_layer::STROKE_WIDTH, "path stroke width"),
        C::PathStartTrim => (path_layer::START_TRIM, "path start trim"),
        C::PathEndTrim => (path_layer::END_TRIM, "path end trim"),
        _ => return None,
    })
}

/// Sets `art`'s own value of `channel` (its plain value, where it has no keys).
fn set_plain(art: &mut PathArt, channel: &str, value: &KeyValue) {
    let float = || if let KeyValue::Float(v) = value { Some(*v) } else { None };
    match channel {
        path_layer::FILL | path_layer::STROKE => {
            let KeyValue::Other(v) = value else { return };
            let paint = path_layer::fill_value_colour(v).map_or(Paint::None, Paint::Colour);
            let paint = if paint.is_none() { Paint::None } else { paint };
            if channel == path_layer::FILL {
                art.shape.fill = paint;
            } else {
                art.shape.stroke = paint;
            }
        }
        path_layer::STROKE_WIDTH => art.shape.stroke_width = float().unwrap_or(0.0),
        path_layer::START_TRIM => art.start_trim = float().unwrap_or(0.0),
        path_layer::END_TRIM => art.end_trim = float().unwrap_or(1.0),
        _ => {
            let Some((s, p)) = channel.strip_prefix("cr,").and_then(|r| r.split_once(',')) else { return };
            let (Ok(s), Ok(p)) = (s.parse::<usize>(), p.parse::<usize>()) else { return };
            match float().filter(|r| *r > 0.0) {
                Some(r) => art.corners.insert((s, p), r),
                None => art.corners.remove(&(s, p)),
            };
        }
    }
}

/// Keys `channel` of path layer `l` at the current frame with `value` where it has keys or
/// keyframe mode adds them (the first key also on frame 0 when asked, holding its own value), else
/// sets its own value; its picture drawn again. Whether it changed.
fn set_value(keying: &OpacityKeying, l: &mut DrawingLayer, channel: &str, value: KeyValue) -> bool {
    let Some(art) = l.path.as_mut() else { return false };
    let before = (art.clone(), l.keyframes.clone());
    if l.keyframes.channel(channel).is_some() || keying.adds() {
        let base = keying.first_key().then(|| art.value_at(&Keyframes::default(), channel, 0)).flatten();
        keying.key_at(&mut l.keyframes, channel, value, base);
    } else {
        set_plain(art, channel, &value);
    }
    let changed = l.path.as_ref().is_some_and(|a| *a != before.0) || l.keyframes != before.1;
    if changed {
        l.redraw();
    }
    changed
}

impl Editor {
    /// The selected drawing layer's index when it is a path layer.
    fn path_index(&self) -> Option<usize> {
        let i = self.selected_drawing_layer();
        self.current_drawing()?.layers.get(i)?.is_path().then_some(i)
    }

    /// The most a path layer's stroke width and corner radius go to: 500, or the canvas's longer
    /// side where that is shorter.
    pub fn path_size_most(&self) -> f32 {
        let (w, h) = self.canvas_size();
        (w.max(h) as f32).min(MOST_SIZE)
    }

    /// The Properties panel's cards for a selected path layer, after its Transform card: an
    /// untitled one with Corner Radius, Path Style (Fill, Stroke, Stroke Width, Stroke Alignment,
    /// Cap Style, Join Style) and Trim, their values at the current frame. None for another layer.
    pub fn path_cards(&self) -> Vec<EffectCard> {
        let Some(l) = self.path_index().and_then(|i| self.current_drawing()?.layers.get(i)) else { return Vec::new() };
        let Some(art) = l.path.as_ref() else { return Vec::new() };
        let local = self.local_frame().unwrap_or(0);
        let value = |id: &str| art.value_at(&l.keyframes, id, local);
        let float = |id: &str| if let Some(KeyValue::Float(v)) = value(id) { v } else { 0.0 };
        let clear = Rgba::new(0.0, 0.0, 0.0, 0.0);
        let paint = |id: &str| match value(id) {
            Some(KeyValue::Other(v)) => path_layer::fill_value_colour(&v).unwrap_or(clear),
            _ => clear,
        };
        let most = self.path_size_most();
        // every point takes a change (none can be picked yet): the first one's radius shows
        let radius = art.points().first().map_or(0.0, |&(s, p)| float(&path_layer::corner_channel(s, p)));
        let s = &art.shape;
        let choice = |control, label: &str, options: &[&str], chosen: u32| {
            let options = options.iter().map(|o| (*o).to_owned()).collect();
            row(control, label, EffectRowKind::Choice { options, chosen })
        };
        let align = match s.align {
            StrokeAlign::Inside => 0,
            StrokeAlign::Center => 1,
            StrokeAlign::Outside => 2,
        };
        let cap = match s.cap {
            LineCap::Butt => 0,
            LineCap::Round => 1,
            LineCap::Square => 2,
        };
        let join = match s.join {
            LineJoin::Miter => 0,
            LineJoin::Round => 1,
            LineJoin::Bevel => 2,
        };
        use EffectControl as C;
        let width = float(path_layer::STROKE_WIDTH);
        vec![
            EffectCard {
                id: l.id,
                title: String::new(),
                rows: vec![slider(C::PathCornerRadius, "Corner Radius", radius, (0.0, most), Format::Px(1))],
            },
            EffectCard {
                id: l.id,
                title: "Path Style".to_owned(),
                rows: vec![
                    colour(C::PathFill, "Fill", paint(path_layer::FILL), true),
                    colour(C::PathStroke, "Stroke", paint(path_layer::STROKE), true),
                    slider(C::PathStrokeWidth, "Stroke Width", width, (0.0, most), Format::Px(1)),
                    choice(C::PathAlignment, "Stroke Alignment", &ALIGNMENTS, align),
                    choice(C::PathCap, "Cap Style", &CAPS, cap),
                    choice(C::PathJoin, "Join Style", &JOINS, join),
                ],
            },
            EffectCard {
                id: l.id,
                title: "Trim".to_owned(),
                rows: vec![
                    slider(
                        C::PathStartTrim,
                        "Start Trim",
                        float(path_layer::START_TRIM),
                        (0.0, 1.0),
                        Format::Percent(0),
                    ),
                    slider(C::PathEndTrim, "End Trim", float(path_layer::END_TRIM), (0.0, 1.0), Format::Percent(0)),
                ],
            },
        ]
    }

    /// A path card's slider moved to `value` (one undo step while it moves): the stroke width
    /// and the corner radius within 0 and [`Editor::path_size_most`], the trims within 0 and 1.
    pub(super) fn set_path_number(&mut self, control: EffectControl, value: f32) -> bool {
        let Some(i) = self.path_index() else { return false };
        let Some(id) = self.current_drawing().and_then(|d| d.layers.get(i)).map(|l| l.id) else { return false };
        if !value.is_finite() {
            return false;
        }
        let (most, keying) = (self.path_size_most(), self.opacity_keying());
        if control == EffectControl::PathCornerRadius {
            let r = value.clamp(0.0, most);
            return self.step_merging(("path corner radius", id), |e| {
                let Some(l) = e.current_drawing_mut().and_then(|d| d.layers.get_mut(i)) else { return false };
                let points = l.path.as_ref().map(PathArt::points).unwrap_or_default();
                let mut changed = false;
                for (s, p) in points {
                    changed |= set_value(&keying, l, &path_layer::corner_channel(s, p), KeyValue::Float(r));
                }
                changed
            });
        }
        let Some((channel, merge)) =
            channel_of(control).filter(|(c, _)| *c != path_layer::FILL && *c != path_layer::STROKE)
        else {
            return false;
        };
        let v = if control == EffectControl::PathStrokeWidth { value.clamp(0.0, most) } else { value.clamp(0.0, 1.0) };
        self.step_merging((merge, id), |e| {
            let Some(l) = e.current_drawing_mut().and_then(|d| d.layers.get_mut(i)) else { return false };
            set_value(&keying, l, channel, KeyValue::Float(v))
        })
    }

    /// A path card's list picked: Stroke Alignment, Cap Style or Join Style (not keyed). One undo
    /// step.
    pub(super) fn choose_path_option(&mut self, control: EffectControl, index: usize) -> bool {
        let Some(i) = self.path_index() else { return false };
        self.edit_drawing_layer(i, |l| {
            let Some(art) = l.path.as_mut() else { return false };
            let before = art.shape.clone();
            let s = &mut art.shape;
            match (control, index) {
                (EffectControl::PathAlignment, 0) => s.align = StrokeAlign::Inside,
                (EffectControl::PathAlignment, 1) => s.align = StrokeAlign::Center,
                (EffectControl::PathAlignment, 2) => s.align = StrokeAlign::Outside,
                (EffectControl::PathCap, 0) => s.cap = LineCap::Butt,
                (EffectControl::PathCap, 1) => s.cap = LineCap::Round,
                (EffectControl::PathCap, 2) => s.cap = LineCap::Square,
                (EffectControl::PathJoin, 0) => s.join = LineJoin::Miter,
                (EffectControl::PathJoin, 1) => s.join = LineJoin::Round,
                (EffectControl::PathJoin, 2) => s.join = LineJoin::Bevel,
                _ => return false,
            }
            let changed = art.shape != before;
            if changed {
                l.redraw();
            }
            changed
        })
    }

    /// Opens the selected path layer's Fill (or `stroke`: Stroke) well: the colour picker shows and
    /// changes it until [`Editor::end_effect_colour`]. False when no path layer is selected.
    pub fn edit_path_colour(&mut self, stroke: bool) -> bool {
        let Some(id) = self.path_index().and_then(|i| self.current_drawing()?.layers.get(i)).map(|l| l.id) else {
            return false;
        };
        let brush_hue = self.colour_target.map_or(self.hue, |(_, h)| h);
        self.colour_target = Some((super::effects::Well::Path { id, stroke }, brush_hue));
        if let Some(c) = self.path_colour(id, stroke) {
            let (h, s, _) = c.to_hsv();
            if s > 0.0 {
                self.hue = h;
            }
        }
        self.changed();
        true
    }

    /// The colour a path layer's well shows at the current frame (`stroke`: its stroke's), clear
    /// for none.
    pub(super) fn path_colour(&self, id: tooncraft_engine::project::Id, stroke: bool) -> Option<Rgba> {
        let l = self.current_drawing()?.layers.iter().find(|l| l.id == id)?;
        let channel = if stroke { path_layer::STROKE } else { path_layer::FILL };
        match l.path.as_ref()?.value_at(&l.keyframes, channel, self.local_frame().unwrap_or(0))? {
            KeyValue::Other(v) => path_layer::fill_value_colour(&v),
            _ => None,
        }
    }

    /// Sets a path layer's fill or stroke colour (straight alpha; a clear one made opaque, so
    /// what is picked shows), keyed as its sliders are. Changes in a row make one undo step.
    pub(super) fn set_path_colour(&mut self, id: tooncraft_engine::project::Id, stroke: bool, c: Rgba) -> bool {
        let Some(i) = self.current_drawing().and_then(|d| d.layers.iter().position(|l| l.id == id)) else {
            return false;
        };
        let was = self.path_colour(id, stroke).map_or(0.0, |w| w.a);
        let c = c.clamped().with_alpha(if was > 0.0 { was } else { 1.0 });
        let keying = self.opacity_keying();
        let channel = if stroke { path_layer::STROKE } else { path_layer::FILL };
        let value = KeyValue::Other(path_layer::fill_value(&Paint::Colour(c)));
        self.step_merging((if stroke { "path stroke" } else { "path fill" }, id), |e| {
            let Some(l) = e.current_drawing_mut().and_then(|d| d.layers.get_mut(i)) else { return false };
            set_value(&keying, l, channel, value)
        })
    }
}

#[cfg(test)]
mod tests {
    use tooncraft_engine::colour::Rgba;
    use tooncraft_engine::easing::Easing;
    use tooncraft_engine::geom::Vec2;
    use tooncraft_engine::groups::Group;
    use tooncraft_engine::keyframes::{self, KeyValue};
    use tooncraft_engine::project::Project;
    use tooncraft_engine::vector::path::Subpath;
    use tooncraft_engine::vector::path_layer::{self, PathArt};
    use tooncraft_engine::vector::{Paint, VectorShape};

    use crate::editor::effects::{EffectControl, EffectRowKind};
    use crate::editor::{Editor, Tool, Viewport};
    use tooncraft_engine::brush::LineCap;

    fn square(x0: f32, y0: f32, x1: f32, y1: f32) -> PathArt {
        let corners = [Vec2::new(x0, y0), Vec2::new(x1, y0), Vec2::new(x1, y1), Vec2::new(x0, y1)];
        PathArt {
            shape: VectorShape {
                subpaths: vec![Subpath::polygon(&corners)],
                fill: Paint::Colour(Rgba::new(0.0, 0.0, 1.0, 1.0)),
                ..VectorShape::default()
            },
            ..PathArt::default()
        }
    }

    /// An editor whose drawing holds a folded vector group of two path layers over its pixel
    /// layer, the drawing 10 frames long.
    fn editor() -> Editor {
        let mut p = Project::new("t", 200, 100, 24);
        let mut group = p.new_layer_group("Layer 2");
        group.group = Some(Group { collapsed: false, ..Group::default() });
        let mut a = p.new_path_layer("Shape 1", square(20.0, 20.0, 60.0, 60.0));
        let mut b = p.new_path_layer("Shape 2", square(100.0, 20.0, 140.0, 60.0));
        (a.depth, b.depth) = (1, 1);
        let d = &mut p.scenes[0].layers[0].drawings[0];
        d.length = 10;
        for (i, l) in [group, a, b].into_iter().enumerate() {
            d.layers.insert(i, l);
        }
        d.settle_groups();
        let mut e = Editor::new(p);
        e.set_viewport(Viewport { width: 300.0, height: 200.0, density: 1.0, insets: [0.0; 4] });
        e
    }

    fn names(e: &Editor) -> Vec<(String, bool)> {
        e.current_drawing()
            .map(|d| d.layers.iter().map(|l| (l.name.clone(), l.is_path())).collect())
            .unwrap_or_default()
    }

    #[test]
    fn the_layers_panel_badges_path_layers_and_vector_groups() {
        let mut e = editor();
        let rows = e.drawing_layers();
        let shape: Vec<(&str, bool, bool, &str)> =
            rows.iter().map(|r| (r.name.as_str(), r.path, r.vector_group, r.kind_label.as_str())).collect();
        assert_eq!(
            shape,
            [
                ("Layer 2", false, true, "Group Layer"),
                ("Shape 1", true, false, "Path Layer"),
                ("Shape 2", true, false, "Path Layer"),
                ("Layer 1", false, false, "Pixel Layer"),
            ]
        );
        e.select_drawing_layer(1);
        assert_eq!(e.property_tabs(), ["Path Layer", "Animation Layer"]);
        // the path layer's thumbnail shows its fill
        let thumb = e.drawing_layer_thumbnail(1, 40, 20).unwrap();
        assert!(thumb.chunks(4).any(|px| px == [0, 0, 255, 255]));
    }

    #[test]
    fn tools_meant_for_pixels_leave_a_path_layer_alone() {
        let mut e = editor();
        e.select_drawing_layer(1);
        // Lock Transparency is a pixel layer's
        assert!(!e.toggle_layer_alpha_lock(1));
        // the fill tool does nothing on it
        e.tap_tool(Tool::Fill);
        let at = e.view().to_screen().apply(Vec2::new(40.0, 40.0));
        assert!(!e.stroke_begin(at, 1.0));
        // a brush draws on a new layer above it, inside the group
        e.tap_tool(Tool::Brush);
        let v = e.view().to_screen();
        assert!(e.stroke_begin(v.apply(Vec2::new(10.0, 80.0)), 1.0));
        e.stroke_to(v.apply(Vec2::new(90.0, 80.0)), 1.0);
        e.stroke_end();
        let after = names(&e);
        assert_eq!(after.len(), 5);
        assert_eq!(after[1], ("Layer 3".to_owned(), false));
        assert_eq!(after[2], ("Shape 1".to_owned(), true));
        assert_eq!(e.current_drawing().unwrap().layers[1].depth, 1);
        // now the group holds a pixel layer: a plain group
        assert!(!e.drawing_layers()[0].vector_group);
    }

    #[test]
    fn clear_empties_a_path_and_rasterize_makes_its_picture_a_pixel_layer() {
        let mut e = editor();
        let shown = e.current_drawing().unwrap().layers[2].pixels.clone();
        assert!(e.can_rasterize_layer(2));
        assert!(e.rasterize_layer(2));
        let l = &e.current_drawing().unwrap().layers[2];
        assert!(l.is_pixel() && l.name == "Shape 2");
        assert_eq!(l.pixels.pixel(120, 40), shown.pixel(120, 40));
        assert!(e.undo());
        assert!(e.current_drawing().unwrap().layers[2].is_path());
        // Clear takes its path and its points' keys away, one undo step
        let id = path_layer::point_channel(0, 1);
        let e2 = Easing::default();
        if let Some(l) = e.current_drawing_mut().and_then(|d| d.layers.get_mut(1)) {
            let c = l.keyframes.channel_mut(&id, keyframes::POINT).unwrap();
            c.set(0, KeyValue::Point { at: Vec2::new(60.0, 20.0), inward: Vec2::ZERO, outward: Vec2::ZERO }, &e2);
            c.set(9, KeyValue::Point { at: Vec2::new(80.0, 20.0), inward: Vec2::ZERO, outward: Vec2::ZERO }, &e2);
        }
        assert!(e.clear_drawing_layer(1));
        let l = &e.current_drawing().unwrap().layers[1];
        assert!(l.is_path() && l.is_clear() && l.pixels.is_clear());
        assert!(l.keyframes.channel(&id).is_none());
        assert!(!e.clear_drawing_layer(1), "nothing left to clear");
        assert!(e.undo());
        assert!(!e.current_drawing().unwrap().layers[1].is_clear());
    }

    fn cards(e: &Editor) -> Vec<(String, Vec<(String, EffectRowKind)>)> {
        e.path_cards().into_iter().map(|c| (c.title, c.rows.into_iter().map(|r| (r.label, r.kind)).collect())).collect()
    }

    fn slider_value(e: &Editor, card: usize, row: usize) -> f32 {
        match &cards(e)[card].1[row].1 {
            EffectRowKind::Slider { value, .. } => *value,
            k => panic!("{k:?}"),
        }
    }

    #[test]
    fn the_path_cards_show_its_style_and_change_it() {
        let mut e = editor();
        assert!(e.path_cards().is_empty(), "the group is selected");
        e.select_drawing_layer(1);
        let c = cards(&e);
        let titles: Vec<&str> = c.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(titles, ["", "Path Style", "Trim"]);
        let labels: Vec<&str> = c[1].1.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(labels, ["Fill", "Stroke", "Stroke Width", "Stroke Alignment", "Cap Style", "Join Style"]);
        assert_eq!(c[1].1[0].1, EffectRowKind::Colour { r: 0.0, g: 0.0, b: 1.0, a: 1.0, alpha: true });
        assert!(matches!(c[1].1[1].1, EffectRowKind::Colour { a, .. } if a == 0.0));
        assert!(matches!(&c[1].1[3].1, EffectRowKind::Choice { chosen: 1, options } if options[0] == "Inside"));
        assert!(matches!(&c[2].1[1].1, EffectRowKind::Slider { value, text, .. } if *value == 1.0 && text == "100%"));
        // the stroke width: up to the canvas's longer side here (200, under 500)
        let id = c.len() as u64; // any id: the path cards act on the selected path layer
        assert!(e.set_effect_number(false, id, EffectControl::PathStrokeWidth, 8.0));
        assert_eq!(slider_value(&e, 1, 2), 8.0);
        assert!(e.set_effect_number(false, id, EffectControl::PathStrokeWidth, 9999.0));
        assert_eq!(slider_value(&e, 1, 2), 200.0);
        assert!(e.choose_effect_option(false, id, EffectControl::PathCap, 1));
        assert_eq!(e.current_drawing().unwrap().layers[1].path.as_ref().unwrap().shape.cap, LineCap::Round);
        // the stroke well: picked red, made opaque (it was clear), drawn round the square
        assert!(e.edit_path_colour(true));
        e.set_colour(Rgba::new(1.0, 0.0, 0.0, 1.0));
        e.colour_picker_closed();
        let l = &e.current_drawing().unwrap().layers[1];
        assert_eq!(l.path.as_ref().unwrap().shape.stroke.colour(), Some(Rgba::new(1.0, 0.0, 0.0, 1.0)));
        assert_eq!(l.pixels.pixel(20, 40), [255, 0, 0, 255]);
        // the corner radius rounds every point; the trims cut the stroke's run
        assert!(e.set_effect_number(false, id, EffectControl::PathCornerRadius, 6.0));
        assert_eq!(e.current_drawing().unwrap().layers[1].path.as_ref().unwrap().corners.len(), 4);
        assert_eq!(slider_value(&e, 0, 0), 6.0);
        assert!(e.set_effect_number(false, id, EffectControl::PathEndTrim, 0.25));
        assert_eq!(slider_value(&e, 2, 1), 0.25);
        // each a step of its own: undone one by one
        assert!(e.undo());
        assert_eq!(slider_value(&e, 2, 1), 1.0);
        assert!(e.undo());
        assert!(e.current_drawing().unwrap().layers[1].path.as_ref().unwrap().corners.is_empty());
    }

    #[test]
    fn in_keyframe_mode_the_cards_and_rows_key_a_path_layers_channels() {
        let mut e = editor();
        e.select_drawing_layer(1);
        let labels: Vec<String> = e.key_rows().into_iter().map(|r| r.label).collect();
        assert_eq!(
            labels,
            [
                "Position",
                "Rotation",
                "Scale",
                "Opacity",
                "Control Points",
                "Corner Radius",
                "Fill Color",
                "Stroke Color",
                "Stroke Width",
                "Start Trim",
                "End Trim"
            ]
        );
        e.set_keyframe_mode(true);
        e.go_to_frame(5);
        let _ = e.render_frame();
        // the slider keys Stroke Width at frame 5
        assert!(e.set_effect_number(false, 0, EffectControl::PathStrokeWidth, 4.0));
        let l = &e.current_drawing().unwrap().layers[1];
        let c = l.keyframes.channel(path_layer::STROKE_WIDTH).unwrap();
        assert!(c.key_at(4).is_some());
        assert_eq!(l.path.as_ref().unwrap().shape.stroke_width, 0.0, "its own value stays");
        assert!(e.key_rows()[8].keys.contains(&5));
        // Control Points' Add Keyframe keys every point where it is
        e.pick_key_row(Some(4));
        assert!(e.add_keyframe());
        let l = &e.current_drawing().unwrap().layers[1];
        for p in 0..4 {
            assert!(l.keyframes.channel(&path_layer::point_channel(0, p)).and_then(|c| c.key_at(4)).is_some(), "{p}");
        }
        // (a first key also on the drawing's first frame, as Settings has it by default)
        assert_eq!(e.key_rows()[4].keys, [1, 5]);
        // a key moved: the picture follows (the square's corner dragged by its key)
        if let Some(l) = e.current_drawing_mut().and_then(|d| d.layers.get_mut(1)) {
            let c = l.keyframes.channel_mut(&path_layer::point_channel(0, 2), keyframes::POINT).unwrap();
            c.set(
                4,
                KeyValue::Point { at: Vec2::new(90.0, 90.0), inward: Vec2::ZERO, outward: Vec2::ZERO },
                &Easing::default(),
            );
            l.redraw();
        }
        assert_eq!(e.current_drawing().unwrap().layers[1].pixels.pixel(70, 70), [0, 0, 255, 255]);
        assert!(e.delete_keyframe());
        assert_eq!(e.current_drawing().unwrap().layers[1].pixels.pixel(70, 70), [0, 0, 0, 0]);
    }

    #[test]
    fn the_canvas_shows_a_keyed_path_at_the_frame_shown() {
        let mut e = editor();
        let e2 = Easing::default();
        if let Some(l) = e.current_drawing_mut().and_then(|d| d.layers.get_mut(1)) {
            let c = l.keyframes.channel_mut(path_layer::FILL, keyframes::FILL).unwrap();
            c.set(0, KeyValue::Other(serde_json::json!({"c": {"r": 0, "g": 0, "b": 1, "a": 1}})), &e2);
            c.set(9, KeyValue::Other(serde_json::json!({"c": {"r": 1, "g": 0, "b": 0, "a": 1}})), &e2);
        }
        let colour_at = |e: &Editor| e.current_drawing().unwrap().layers[1].pixels.pixel(40, 40);
        e.go_to_frame(10);
        let _ = e.render_frame();
        assert_eq!(colour_at(&e), [255, 0, 0, 255]);
        e.go_to_frame(1);
        let _ = e.render_frame();
        assert_eq!(colour_at(&e), [0, 0, 255, 255]);
    }
}
