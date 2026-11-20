//! Text layers in the editor.

#[cfg(test)]
mod tests {
    use tooncraft_engine::colour::Rgba;
    use tooncraft_engine::geom::Vec2;
    use tooncraft_engine::project::Project;
    use tooncraft_engine::text::TextArt;

    use crate::editor::{Editor, Tool, Viewport};

    /// A project of 200 × 100 whose drawing holds a pixel layer under a text layer "Title" (black
    /// "Hi" 40 px at (20, 20)).
    fn editor() -> Editor {
        let mut p = Project::new("t", 200, 100, 24);
        let mut title = p.new_text_layer("Title", TextArt { text: "Hi".into(), size: 40.0, ..TextArt::default() });
        title.transform.position = Vec2::new(20.0, 20.0);
        if let Some(d) = p.scenes[0].layers[0].drawings.first_mut() {
            d.layers.insert(0, title);
        }
        let mut e = Editor::new(p);
        e.set_viewport(Viewport { width: 300.0, height: 200.0, density: 1.0, insets: [0.0; 4] });
        e.drawing_layer = 0;
        e
    }

    fn drag(e: &mut Editor, pts: &[(f32, f32)]) -> bool {
        let v = e.view().to_screen();
        let mut it = pts.iter().map(|&(x, y)| v.apply(Vec2::new(x, y)));
        let Some(first) = it.next() else { return false };
        if !e.stroke_begin(first, 1.0) {
            return false;
        }
        for p in it {
            e.stroke_to(p, 1.0);
        }
        e.stroke_end();
        true
    }

    #[test]
    fn a_text_layer_shows_as_one_in_the_layers_panel() {
        let e = editor();
        let rows = e.drawing_layers();
        let t = &rows[0];
        assert!(t.text && !t.vector && !t.path && !t.symbol && !t.group);
        assert_eq!(t.kind_label, "Text Layer");
        assert!(!rows[1].text);
        // its picture is its text, drawn where its transform puts it
        let l = &e.current_drawing().unwrap().layers[0];
        assert!(!l.pixels.is_clear() && l.is_text() && !l.is_pixel());
    }

    #[test]
    fn a_brush_on_a_text_layer_paints_a_new_layer_above_it() {
        let mut e = editor();
        e.tap_tool(Tool::Brush);
        assert!(drag(&mut e, &[(30.0, 80.0), (90.0, 80.0)]));
        let d = e.current_drawing().unwrap();
        assert_eq!(d.layers.len(), 3);
        assert!(d.layers[0].is_pixel() && !d.layers[0].pixels.is_clear());
        assert!(d.layers[1].is_text());
        assert_eq!(d.layers[1].text.as_ref().unwrap().text, "Hi");
        // the eraser, the smudge and the fill leave it alone
        let mut e = editor();
        let before = e.current_drawing().unwrap().clone();
        for tool in [Tool::Eraser, Tool::Smudge, Tool::Fill] {
            e.tap_tool(tool);
            drag(&mut e, &[(25.0, 40.0), (60.0, 45.0)]);
            assert_eq!(e.current_drawing().unwrap(), &before, "{tool:?}");
        }
    }

    #[test]
    fn clear_empties_the_text_and_rasterize_keeps_its_picture() {
        let mut e = editor();
        assert!(e.can_rasterize_layer(0));
        let shown = e.current_drawing().unwrap().layers[0].pixels.clone();
        assert!(e.rasterize_layer(0));
        let l = &e.current_drawing().unwrap().layers[0];
        assert!(l.is_pixel() && l.name == "Title");
        let painted = l.pixels.painted_bounds();
        assert!(!painted.is_empty() && painted.x0 >= 20 && painted.y0 >= 20, "{painted:?}");
        assert_eq!(shown.painted_bounds().width(), painted.width());
        assert!(e.undo());
        // Clear takes the text away, one undo step
        assert!(e.clear_drawing_layer(0));
        let l = &e.current_drawing().unwrap().layers[0];
        assert!(l.is_text() && l.text.as_ref().unwrap().is_empty() && l.pixels.is_clear());
        assert!(!e.clear_drawing_layer(0), "nothing left to clear");
        assert!(e.undo());
        assert_eq!(e.current_drawing().unwrap().layers[0].text.as_ref().unwrap().text, "Hi");
        // the colour picker's colour isn't the text's: still black
        let colour = e.current_drawing().unwrap().layers[0].text.as_ref().unwrap().colour;
        assert_eq!(colour, Rgba::BLACK);
    }
}
