//! Path layers and vector groups in the editor: how the Layers panel shows them and what the
//! tools and menus do with them.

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

    use crate::editor::{Editor, Tool, Viewport};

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
