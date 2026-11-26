use tooncraft_engine::colour::{Rgba, mix_oklab};
use tooncraft_engine::geom::Vec2;
use tooncraft_engine::project::{Id, Project};
use tooncraft_engine::vector::path::Subpath;
use tooncraft_engine::vector::path_layer::PathArt;
use tooncraft_engine::vector::{Paint, VectorShape};

use super::*;
use crate::editor::Viewport;

const BLUE: Rgba = Rgba::new(0.0, 0.0, 1.0, 1.0);
const RED: Rgba = Rgba::new(1.0, 0.0, 0.0, 1.0);

/// A drawing holding one pixel layer and a path layer over it: a square 20 … 60 filled blue (no
/// stroke), selected, the transform tool in hand (the colour button bound to the path's fill).
fn editor() -> (Editor, Id) {
    let mut p = Project::new("t", 200, 100, 24);
    let corners = [Vec2::new(20.0, 20.0), Vec2::new(60.0, 20.0), Vec2::new(60.0, 60.0), Vec2::new(20.0, 60.0)];
    let art = PathArt {
        shape: VectorShape {
            subpaths: vec![Subpath::polygon(&corners)],
            fill: Paint::Colour(BLUE),
            ..VectorShape::default()
        },
        ..PathArt::default()
    };
    let l = p.new_path_layer("Shape", art);
    let id = l.id;
    let d = &mut p.scenes[0].layers[0].drawings[0];
    d.length = 10;
    d.layers.insert(0, l);
    let mut e = Editor::new(p);
    e.set_viewport(Viewport { width: 300.0, height: 200.0, density: 1.0, insets: [0.0; 4] });
    e.select_drawing_layer(0);
    e.tap_tool(Tool::Pointer);
    (e, id)
}

fn fill(e: &Editor, id: Id) -> Paint {
    e.path_paint(id, false).unwrap()
}

fn close(a: Rgba, b: Rgba) -> bool {
    [a.r - b.r, a.g - b.g, a.b - b.b, a.a - b.a].iter().all(|d| d.abs() < 1e-3)
}

#[test]
fn only_a_path_layers_stroke_and_fill_take_gradients() {
    let (mut e, id) = editor();
    assert_eq!(e.colour_fill(), Some(ColourFill { kind: ColourKind::Solid, stops: Vec::new(), selected: 0 }));
    // the brush's colour: no gradients
    e.tap_tool(Tool::Brush);
    assert_eq!(e.colour_fill(), None);
    assert!(!e.set_colour_kind(ColourKind::Linear));
    // the path's Stroke well: yes
    assert!(e.edit_path_colour(true));
    assert!(e.colour_fill().is_some());
    e.end_effect_colour();
    assert_eq!(e.colour_fill(), None);
    assert_eq!(fill(&e, id), Paint::Colour(BLUE));
}

#[test]
fn linear_or_radial_make_a_new_gradient_across_the_path_and_solid_keeps_the_colour() {
    let (mut e, id) = editor();
    assert!(e.set_colour_kind(ColourKind::Linear));
    let g = fill(&e, id).gradient().unwrap();
    assert_eq!(g.kind, GradientKind::Linear);
    assert_eq!((g.start, g.end), (Vec2::new(20.0, 20.0), Vec2::new(60.0, 60.0)));
    assert_eq!(g.stops.iter().map(|s| (s.colour, s.at)).collect::<Vec<_>>(), [(BLUE, 0.0), (Rgba::BLACK, 1.0)]);
    let shown = e.colour_fill().unwrap();
    assert_eq!((shown.kind, shown.stops.len(), shown.selected), (ColourKind::Linear, 2, 0));
    assert_eq!(shown.stops[0], GradientStopView { colour: 0x0000FF, alpha: 1.0, at: 0.0 });
    // the kind shown: nothing
    assert!(!e.set_colour_kind(ColourKind::Linear));
    // the picker edits the selected stop (its alpha kept)
    e.set_colour(RED);
    assert_eq!(fill(&e, id).gradient().unwrap().stops[0].colour, RED);
    e.select_gradient_stop(1);
    assert_eq!(e.colour(), Rgba::BLACK);
    // radial: a new one from the selected stop's colour, from the middle to the corner
    assert!(e.set_colour_kind(ColourKind::Radial));
    let g = fill(&e, id).gradient().unwrap();
    assert_eq!((g.kind, g.start, g.end), (GradientKind::Radial, Vec2::new(40.0, 40.0), Vec2::new(60.0, 60.0)));
    assert_eq!(g.stops[0].colour, Rgba::BLACK);
    // the selection kept in range (stop 1 of 2)
    assert_eq!(e.colour_fill().unwrap().selected, 1);
    // solid: the selected stop's colour
    e.select_gradient_stop(0);
    e.set_colour(RED);
    assert!(e.set_colour_kind(ColourKind::Solid));
    assert_eq!(fill(&e, id), Paint::Colour(RED));
    // each switch one undo step: back to the radial, the linear, blue
    assert!(e.undo());
    assert_eq!(fill(&e, id).gradient().map(|g| g.kind), Some(GradientKind::Radial));
    assert!(e.undo());
    assert!(e.undo());
    assert_eq!(fill(&e, id).gradient().map(|g| g.kind), Some(GradientKind::Linear));
}

#[test]
fn the_slider_puts_stops_in_drags_and_deletes_the_middle_ones_only() {
    let (mut e, id) = editor();
    e.set_colour(RED);
    assert!(e.set_colour_kind(ColourKind::Linear));
    // a tap on the track at the middle: a stop mixed from its neighbours, selected
    assert!(e.add_gradient_stop(0.5));
    let g = fill(&e, id).gradient().unwrap();
    assert_eq!(g.stops.len(), 3);
    assert!(close(g.stops[1].colour, mix_oklab(RED, Rgba::BLACK, 0.5)));
    assert_eq!(e.colour_fill().unwrap().selected, 1);
    // dragged: the middle one moves (and past nothing here), the ends don't
    assert_eq!(e.move_gradient_stop(1, 0.8), 1);
    assert!((fill(&e, id).gradient().unwrap().stops[1].at - 0.8).abs() < 1e-6);
    assert_eq!(e.move_gradient_stop(0, 0.5), 0);
    assert_eq!(fill(&e, id).gradient().unwrap().stops[0].at, 0.0);
    // a second stop put in before it; the first middle one dragged past it changes places
    assert!(e.add_gradient_stop(0.3));
    assert_eq!(e.colour_fill().unwrap().selected, 1);
    assert_eq!(e.move_gradient_stop(1, 0.9), 2);
    assert_eq!(e.colour_fill().unwrap().selected, 2);
    // a tap selects; on the selected middle stop its Delete is due; the ends never
    assert!(!e.tap_gradient_stop(1));
    assert!(e.tap_gradient_stop(1));
    assert!(e.delete_gradient_stop(1));
    assert_eq!(fill(&e, id).gradient().unwrap().stops.len(), 3);
    assert!(!e.tap_gradient_stop(0) && !e.tap_gradient_stop(0));
    assert!(!e.delete_gradient_stop(0) && !e.delete_gradient_stop(2));
    // the slider's places
    assert_eq!(gradient_stop_x(380.0, 0.0), 10.0);
    assert_eq!(gradient_stop_x(380.0, 1.0), 370.0);
    assert_eq!(gradient_slider_place(380.0, 190.0), 0.5);
    assert_eq!(gradient_slider_place(380.0, 0.0), 0.0);
}

#[test]
fn the_path_layer_draws_its_gradient() {
    let (mut e, id) = editor();
    e.set_colour(Rgba::WHITE);
    assert!(e.set_colour_kind(ColourKind::Linear));
    let l = e.current_drawing().unwrap().layers.iter().find(|l| l.id == id).unwrap().clone();
    let mut art = l.path.clone().unwrap();
    let r = art.draw(&l.keyframes, 0, 200, 100);
    // white at the top left corner, black at the bottom right, grey across the middle
    assert!(r.pixel(21, 21)[0] > 240, "{:?}", r.pixel(21, 21));
    assert!(r.pixel(58, 58)[0] < 15, "{:?}", r.pixel(58, 58));
    let mid = r.pixel(40, 40)[0];
    assert!((118..=138).contains(&mid), "{mid}");
    assert_eq!(r.pixel(40, 40)[3], 255);
}

#[test]
fn the_gizmo_shows_while_the_picker_is_open_and_moves_the_gradient() {
    let (mut e, id) = editor();
    assert!(e.set_colour_kind(ColourKind::Linear));
    assert!(e.gradient_gizmo().is_none(), "the picker is closed");
    e.set_colour_picker_open(true);
    let gz = e.gradient_gizmo().unwrap();
    let (to, _) = e.path_to_screen(id).unwrap();
    let (a, b) = (to.apply(Vec2::new(20.0, 20.0)), to.apply(Vec2::new(60.0, 60.0)));
    assert_eq!(gz.handles.len(), 2);
    assert!((gz.x0 - a.x).abs() < 1e-3 && (gz.y1 - b.y).abs() < 1e-3);
    assert!(gz.handles[0].selected && !gz.handles[1].selected);
    // the last handle dragged: the end follows into the layer's space
    assert!(e.gradient_press(b));
    let to_b = to.apply(Vec2::new(80.0, 60.0));
    e.gradient_move(to_b);
    assert_eq!(e.gradient_release(), None);
    let g = fill(&e, id).gradient().unwrap();
    assert!((g.end - Vec2::new(80.0, 60.0)).length() < 1e-3, "{:?}", g.end);
    assert_eq!(e.colour_fill().unwrap().selected, 1);
    // one undo step for the drag
    assert!(e.undo());
    assert!((fill(&e, id).gradient().unwrap().end - Vec2::new(60.0, 60.0)).length() < 1e-3);
    // a tap on the line half way: a stop in the middle
    let half = (a + b) * 0.5;
    assert!(e.gradient_press(half + Vec2::new(5.0, -5.0)));
    assert_eq!(e.gradient_release(), None);
    let g = fill(&e, id).gradient().unwrap();
    assert_eq!(g.stops.len(), 3);
    assert!((g.stops[1].at - 0.5).abs() < 0.02, "{:?}", g.stops[1]);
    // the middle handle tapped (selected already): its Delete due; far from it all: nothing
    let gz = e.gradient_gizmo().unwrap();
    let m = Vec2::new(gz.handles[1].x, gz.handles[1].y);
    assert!(e.gradient_press(m));
    assert_eq!(e.gradient_release(), Some(1));
    assert!(!e.gradient_press(Vec2::new(290.0, 190.0)));
    // dragged along the line: its place by its distances from the ends
    assert!(e.gradient_press(m));
    e.gradient_move(a + (b - a) * 0.25);
    e.gradient_release();
    assert!((fill(&e, id).gradient().unwrap().stops[1].at - 0.25).abs() < 0.02);
    // the picker closed: gone
    e.set_colour_picker_open(false);
    assert!(e.gradient_gizmo().is_none());
    assert!(!e.gradient_press(a));
}

#[test]
fn swapping_swatches_swaps_a_gradient_whole_and_wells_show_its_colours() {
    let (mut e, id) = editor();
    e.set_colour(RED);
    assert!(e.set_colour_kind(ColourKind::Linear));
    assert_eq!(e.well_gradient(true), vec![0xFF0000, 0x000000]);
    assert!(e.well_gradient(false).is_empty());
    e.swap_colours();
    assert!(e.path_paint(id, true).unwrap().gradient().is_some());
    assert!(e.path_paint(id, false).unwrap().gradient().is_none());
    // the brush's swatches show none
    e.tap_tool(Tool::Brush);
    assert!(e.well_gradient(true).is_empty());
}

#[test]
fn a_new_shapes_fill_takes_a_gradient_and_its_new_stop_takes_the_colour_picked() {
    let s = crate::Session::with_canvas(400, 300, 24);
    s.add_shape(crate::ShapePreset::Hexagon);
    s.set_colour(0xE5_43_2B);
    assert!(s.set_colour_kind(ColourKind::Linear));
    let f = s.colour_fill().unwrap();
    assert_eq!(f.stops.iter().map(|st| (st.colour, st.at)).collect::<Vec<_>>(), [(0xE5432B, 0.0), (0, 1.0)]);
    assert!(s.add_gradient_stop(0.4));
    let f = s.colour_fill().unwrap();
    assert_eq!((f.stops.len(), f.selected), (3, 1));
    assert_ne!(f.stops[1].colour, 0, "{:?}", f.stops);
    s.set_colour(0xF2_C9_4C);
    let f = s.colour_fill().unwrap();
    assert_eq!(f.stops[1].colour, 0xF2C94C, "{:?}", f.stops);
}
