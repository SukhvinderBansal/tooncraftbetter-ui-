use tooncraft_engine::geom::{Affine, IRect, Vec2};
use tooncraft_engine::project::Project;

use super::*;
use crate::editor::Viewport;

/// An editor over a 400 × 300 canvas (shown 1:1 from the screen's top left, in a 500 × 400
/// screen) whose layer has a white block from (100, 100) to (200, 200), cropping.
fn editor() -> Editor {
    let mut p = Project::new("t", 400, 300, 12);
    p.scenes[0].layers[0].drawings[0].layers[0].pixels.paste(100, 100, 100, 100, &[255; 100 * 100 * 4]);
    let mut e = Editor::new(p);
    e.set_viewport(Viewport { width: 500.0, height: 400.0, density: 1.0, insets: [0.0; 4] });
    e.start_crop();
    e.view = View::from_affine(Affine::IDENTITY);
    e
}

fn screen(e: &Editor, x: f32, y: f32) -> Vec2 {
    e.view().to_screen().apply(Vec2::new(x, y))
}

/// A drag between canvas points (the screen's points under them as it starts).
fn drag(e: &mut Editor, from: (f32, f32), to: (f32, f32)) -> bool {
    let (a, b) = (screen(e, from.0, from.1), screen(e, to.0, to.1));
    if !e.stroke_begin(a, 1.0) {
        return false;
    }
    e.stroke_to(a.lerp(b, 0.5), 1.0);
    e.stroke_to(b, 1.0);
    e.stroke_end();
    true
}

fn win(x: i32, y: i32, width: u32, height: u32) -> Window {
    Window { x, y, width, height }
}

#[test]
fn it_starts_over_the_whole_canvas_with_its_cards() {
    let e = editor();
    assert!(e.cropping());
    assert_eq!(e.crop_window(), Some(win(0, 0, 400, 300)));
    let cards = e.crop_cards();
    assert_eq!(cards.len(), 2);
    assert_eq!(cards[0].title, "Crop");
    let fields: Vec<(String, String)> = cards[0]
        .rows
        .iter()
        .filter_map(|r| match &r.kind {
            EffectRowKind::Fields { fields } => Some(fields.iter().map(|f| (f.label.clone(), f.text.clone()))),
            _ => None,
        })
        .flatten()
        .collect();
    let want = [("X", "0"), ("Y", "0"), ("Width", "400"), ("Height", "300")];
    assert_eq!(fields, want.map(|(a, b)| (a.to_owned(), b.to_owned())));
    assert_eq!((cards[0].rows[2].label.as_str(), cards[1].rows[0].label.as_str()), ("Reset", "Apply Crop"));
    // its gizmo: the corners on the canvas's, eight handles (the canvas is large on the screen)
    let g = e.crop_gizmo().unwrap();
    let tl = screen(&e, 0.0, 0.0);
    assert_eq!((g.corners[0].x, g.corners[0].y), (tl.x, tl.y));
    assert_eq!(g.handles.len(), 8);
    assert_eq!(g.handles.iter().filter(|h| h.corner).count(), 4);
    assert_eq!((g.handles[4].width, g.handles[4].height), (SIDE_LONG, SIDE_SHORT));
    assert_eq!((g.handles[5].width, g.handles[5].height), (SIDE_SHORT, SIDE_LONG));
    assert!(g.past_canvas.is_empty() && g.label.is_none());
    // not cropping: none of it
    let plain = Editor::new(Project::new("t", 40, 30, 12));
    assert!(!plain.cropping() && plain.crop_gizmo().is_none() && plain.crop_cards().is_empty());
}

#[test]
fn handles_resize_from_the_opposite_side_and_a_drag_inside_moves_it() {
    let mut e = editor();
    // the bottom right corner in by (100, 50): the top left stays
    assert!(drag(&mut e, (400.0, 300.0), (300.0, 250.0)));
    assert_eq!(e.crop_window(), Some(win(0, 0, 300, 250)));
    // the left side's middle in by 20: across only, the right side stays
    assert!(drag(&mut e, (0.0, 125.0), (20.0, 160.0)));
    assert_eq!(e.crop_window(), Some(win(20, 0, 280, 250)));
    // inside: moved, its size kept
    assert!(drag(&mut e, (150.0, 100.0), (130.0, 140.0)));
    assert_eq!(e.crop_window(), Some(win(0, 40, 280, 250)));
    // past the opposite side it stays a pixel wide
    assert!(drag(&mut e, (280.0, 290.0), (-50.0, 290.0)));
    assert_eq!(e.crop_window().map(|w| (w.x, w.width)), Some((0, 1)));
    // outside it and its handles: not the tool's, nothing painted
    let before = e.project.clone();
    assert!(!drag(&mut e, (390.0, 10.0), (380.0, 20.0)));
    assert_eq!(e.project, before);
}

#[test]
fn the_size_shows_while_a_handle_is_dragged() {
    let mut e = editor();
    let (a, b) = (screen(&e, 400.0, 300.0), screen(&e, 350.0, 280.0));
    assert!(e.stroke_begin(a, 1.0));
    e.stroke_to(b, 1.0);
    let label = e.crop_gizmo().unwrap().label.unwrap();
    assert_eq!(label.text, "350 x 280px");
    assert_eq!((label.x, label.y, label.width, label.height), (250.0 - 45.0, 54.0, 90.0, 40.0));
    e.stroke_end();
    assert!(e.crop_gizmo().unwrap().label.is_none());
    // a move shows none
    let (a, b) = (screen(&e, 100.0, 100.0), screen(&e, 110.0, 100.0));
    assert!(e.stroke_begin(a, 1.0));
    e.stroke_to(b, 1.0);
    assert!(e.crop_gizmo().unwrap().label.is_none());
    e.stroke_end();
}

#[test]
fn side_handles_hide_and_touch_areas_shrink_when_it_is_small_on_the_screen() {
    let mut e = editor();
    assert!(e.set_crop(win(10, 10, 45, 45), true));
    // 45 points: the sides shown, the touch areas the handles' own
    assert_eq!(e.crop_gizmo().unwrap().handles.len(), 8);
    let corner = screen(&e, 55.0, 55.0);
    assert!(!e.stroke_begin(corner + Vec2::new(14.0, 14.0), 1.0), "past the corner's 12, no padding");
    assert!(e.set_crop(win(10, 10, 30, 30), true));
    assert_eq!(e.crop_gizmo().unwrap().handles.len(), 4);
    assert!(e.set_crop(win(10, 10, 200, 200), true));
    // from 50 points up, 12 more round each handle
    let corner = screen(&e, 210.0, 210.0);
    assert!(e.stroke_begin(corner + Vec2::new(20.0, 20.0), 1.0));
    e.cancel_stroke();
    assert_eq!(e.crop_window(), Some(win(10, 10, 200, 200)));
}

#[test]
fn sides_snap_to_the_canvas_with_snapping_on() {
    let mut e = editor();
    assert!(e.set_crop(win(50, 50, 200, 100), true));
    e.set_transform_snapping(true);
    // the right side dragged to 4 short of the canvas's right: it lands on it
    assert!(drag(&mut e, (250.0, 100.0), (396.0, 100.0)));
    assert_eq!(e.crop_window(), Some(win(50, 50, 350, 100)));
    e.set_transform_snapping(false);
    assert!(drag(&mut e, (400.0, 100.0), (396.0, 100.0)));
    assert_eq!(e.crop_window(), Some(win(50, 50, 346, 100)));
    // a guide shows while snapped
    e.set_transform_snapping(true);
    let (a, b) = (screen(&e, 50.0, 100.0), screen(&e, 3.0, 100.0));
    assert!(e.stroke_begin(a, 1.0));
    e.stroke_to(b, 1.0);
    assert_eq!(e.crop_window().map(|w| w.x), Some(0));
    assert_eq!(e.crop_gizmo().unwrap().guides.len(), 1);
    e.stroke_end();
}

#[test]
fn its_steps_undo_while_cropping_and_go_with_another_tool() {
    let mut e = editor();
    assert!(!e.can_undo());
    assert!(drag(&mut e, (400.0, 300.0), (300.0, 200.0)));
    assert!(e.set_crop_number(EffectControl::CropX, 12.4));
    assert_eq!(e.crop_window(), Some(win(12, 0, 300, 200)));
    assert!(e.set_crop_number(EffectControl::CropWidth, 0.0));
    assert_eq!(e.crop_window().map(|w| w.width), Some(1));
    assert!(e.press_crop_button(EffectControl::CropReset));
    assert_eq!(e.crop_window(), Some(win(0, 0, 400, 300)));
    assert!(e.can_undo());
    assert!(e.undo());
    assert_eq!(e.crop_window(), Some(win(12, 0, 1, 200)));
    assert!(e.undo() && e.undo());
    assert_eq!(e.crop_window(), Some(win(0, 0, 300, 200)));
    assert!(e.redo());
    assert_eq!(e.crop_window(), Some(win(12, 0, 300, 200)));
    // another tool: the rectangle and its steps go, the project untouched
    e.pick_tool(Tool::Eraser);
    assert!(!e.cropping() && !e.can_undo() && !e.can_redo());
    assert_eq!((e.project.width, e.project.height), (400, 300));
    // the canvas doesn't turn while cropping
    e.start_crop();
    let before = e.view().rotation();
    e.gesture(Vec2::new(250.0, 200.0), Vec2::ZERO, 1.0, 0.5);
    assert_eq!(e.view().rotation(), before);
}

#[test]
fn apply_crop_makes_the_rectangle_the_canvas_in_one_step() {
    let mut e = editor();
    // the whole canvas: nothing to do
    assert!(!e.apply_crop());
    assert!(e.set_crop(win(50, 80, 200, 150), true));
    // where the block's corner shows on the screen before
    let seen = screen(&e, 100.0, 100.0);
    assert!(e.press_crop_button(EffectControl::CropApply));
    assert_eq!((e.project.width, e.project.height), (200, 150));
    assert_eq!(e.canvas_size(), (200, 150));
    let px = &e.project.scenes[0].layers[0].drawings[0].layers[0].pixels;
    assert_eq!((px.width(), px.height()), (200, 150));
    assert_eq!(px.painted_bounds(), IRect::new(50, 20, 150, 120));
    // the content stays where it was on the screen; the brush in hand; cropping over
    let now = screen(&e, 50.0, 20.0);
    assert!((now - seen).length() < 1e-3, "{now:?} vs {seen:?}");
    assert!(!e.cropping());
    assert_eq!(e.tool(), Tool::Brush);
    // one undo step back to the whole canvas and its pixels
    assert!(e.undo());
    assert_eq!((e.project.width, e.project.height), (400, 300));
    let px = &e.project.scenes[0].layers[0].drawings[0].layers[0].pixels;
    assert_eq!(px.painted_bounds(), IRect::new(100, 100, 200, 200));
    assert!(e.redo());
    assert_eq!(e.canvas_size(), (200, 150));
}

#[test]
fn a_crop_past_the_canvas_grows_it_and_every_scene_is_cropped() {
    let mut p = Project::new("t", 100, 80, 12);
    p.scenes[0].layers[0].drawings[0].layers[0].pixels.paste(0, 0, 10, 10, &[255; 400]);
    let mut second = p.new_scene("Two", 12);
    second.layers[0].drawings[0].layers[0].pixels.paste(0, 0, 10, 10, &[255; 400]);
    p.scenes.push(second);
    let mut e = Editor::new(p);
    e.set_viewport(Viewport { width: 500.0, height: 400.0, density: 1.0, insets: [0.0; 4] });
    e.start_crop();
    assert!(e.set_crop(win(-20, -10, 140, 100), true));
    // the parts past the canvas show: above, below, left and right of it
    let g = e.crop_gizmo().unwrap();
    assert_eq!(g.past_canvas.len(), 4);
    assert!(e.apply_crop());
    assert_eq!((e.project.width, e.project.height), (140, 100));
    for scene in &e.project.scenes {
        let px = &scene.layers[0].drawings[0].layers[0].pixels;
        assert_eq!((px.width(), px.height()), (140, 100));
        assert_eq!(px.painted_bounds(), IRect::new(20, 10, 30, 20));
    }
}
