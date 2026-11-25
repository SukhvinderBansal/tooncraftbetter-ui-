use tooncraft_engine::effects;
use tooncraft_engine::geom::Vec2;
use tooncraft_engine::project::Project;

use super::*;
use crate::editor::camera::RowAddItem;
use crate::editor::transform::GizmoPoint;
use crate::editor::{Tool, Viewport};

/// An editor on a 200 × 100 canvas shown 1:1 at the screen's top left: "Layer 1" holding a drawing
/// over frames 1–10 whose layer is painted at (40..60, 40..60).
fn editor() -> Editor {
    let mut p = Project::new("h", 200, 100, 24);
    let mut d = p.new_drawing(1, 10);
    d.layers[0].pixels.paste(40, 40, 20, 20, &[255; 20 * 20 * 4]);
    p.scenes[0].layers[0].drawings = vec![d];
    let mut e = Editor::new(p);
    e.set_viewport(Viewport { width: 300.0, height: 200.0, density: 1.0, insets: [0.0; 4] });
    e
}

/// Where the row named `name`'s first drawing's first layer puts its origin at the current frame.
fn origin(e: &Editor, name: &str) -> Vec2 {
    let c = e.clip().unwrap();
    let row = c.layers.iter().find(|r| r.name == name).unwrap();
    let d = &row.drawings[0];
    let local = i64::from(e.frame()) - i64::from(d.start);
    row.world_of(&d.layers[0], e.frame(), local, c.fps, true).apply(Vec2::ZERO)
}

fn id_of(e: &Editor, name: &str) -> u64 {
    e.clip().unwrap().layers.iter().find(|r| r.name == name).unwrap().id
}

fn names(rows: &[HierarchyRow]) -> Vec<(&str, u32)> {
    rows.iter().map(|r| (r.name.as_str(), r.depth)).collect()
}

#[test]
fn add_layers_transform_layer_puts_in_a_row_that_draws_nothing() {
    let mut e = editor();
    assert!(e.row_add_menu()[1].contains(&RowAddItem::TransformLayer));
    assert_eq!(crate::editor::camera::row_add_label(RowAddItem::TransformLayer), "Transform Layer");
    assert!(e.add_transform_layer());
    let c = e.clip().unwrap();
    let t = &c.layers[0];
    // "Transform" on top, selected, its box 0.4 of the 100-pixel side round the canvas's corner
    assert_eq!((t.name.as_str(), e.layer, t.drawings.len()), ("Transform", 0, 0));
    assert_eq!(t.transform_layer.map(|l| l.bounds), Some([-20.0, -20.0, 40.0, 40.0]));
    assert!(c.hierarchy.is_empty());
    // a second one: also "Transform"
    assert!(e.add_transform_layer());
    assert_eq!(e.clip().unwrap().layers[0].name, "Transform");
    // shown alone with its Effects and Transform cards; it takes Noise, Orient, Spin and Parallax
    assert!(e.camera_selected() && e.transform_layer_selected() && e.property_tabs().is_empty());
    assert!(!e.properties_blank());
    let kinds: Vec<i64> = e.effect_groups(true).iter().flat_map(|g| g.items.iter().map(|i| i.kind)).collect();
    let mut sorted = kinds.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, [effects::NOISE, effects::ORIENT, effects::SPIN, effects::PARALLAX]);
    // the timeline: one cell over the scene; its menu without fill reference, rasterizing or masks
    let row = e.timeline().rows.into_iter().find(|r| r.index == 0).unwrap();
    assert!(row.transform_layer && row.cells.is_empty() && (row.span_start, row.span_end) == (1, 0));
    assert_eq!(e.row_add_menu().len(), 2);
    // one undo step each
    assert!(e.undo() && e.undo());
    assert!(e.clip().unwrap().layers.iter().all(|r| !r.is_transform_layer()));
}

#[test]
fn the_transform_tool_frames_a_transform_layer_by_its_box_and_moves_it() {
    let mut e = editor();
    assert!(e.add_transform_layer());
    e.tap_tool(Tool::Pointer);
    // its box round the canvas's corner, where the view shows it
    let g = e.transform_gizmo().unwrap();
    let at = |x: f32, y: f32| {
        let p = e.view().to_screen().apply(Vec2::new(x, y));
        GizmoPoint { x: p.x, y: p.y }
    };
    assert_eq!((g.corners[0], g.corners[2]), (at(-20.0, -20.0), at(20.0, 20.0)));
    // hidden, it can still be moved
    e.clip_mut().unwrap().layers[0].visible = false;
    assert!(e.transform_gizmo().is_some());
}

#[test]
fn rows_dropped_into_the_tree_follow_their_parent_and_stay_where_they_show() {
    let mut e = editor();
    assert!(e.add_transform_layer());
    let (t, l) = (id_of(&e, "Transform"), id_of(&e, "Layer 1"));
    // the transform layer moved to (100, 50) first
    e.clip_mut().unwrap().layers[0].transform.position = Vec2::new(100.0, 50.0);
    let lists = e.hierarchy_lists();
    assert_eq!((names(&lists.all), lists.tree.len()), (vec![("Transform", 0), ("Layer 1", 0)], 0));
    // the empty tree: a root; the transform layer then the row on its middle: its child
    assert_eq!(e.hierarchy_drop_at(10.0), HierarchyDrop::Root);
    assert!(e.hierarchy_drop(t, HierarchyDrop::Root));
    assert_eq!(
        (e.hierarchy_drop_at(5.0), e.hierarchy_drop_at(30.0)),
        (HierarchyDrop::Above { id: t }, HierarchyDrop::Into { id: t })
    );
    assert_eq!(e.hierarchy_drop_at(60.0), HierarchyDrop::Root);
    assert_eq!(origin(&e, "Layer 1"), Vec2::ZERO);
    assert!(e.hierarchy_drop(l, HierarchyDrop::Into { id: t }));
    let lists = e.hierarchy_lists();
    assert_eq!((names(&lists.tree), lists.all.len()), (vec![("Transform", 0), ("Layer 1", 1)], 0));
    assert_eq!(lists.tree[1].indent, 12.0);
    // it didn't jump: its layer took (−100, −50) under the transform layer
    assert!(origin(&e, "Layer 1").length() < 1e-3, "{:?}", origin(&e, "Layer 1"));
    let layer = &e.clip().unwrap().layers[1].drawings[0].layers[0];
    assert!((layer.transform.position - Vec2::new(-100.0, -50.0)).length() < 1e-3);
    // now it follows: the transform layer 30 to the right takes it along
    e.clip_mut().unwrap().layers[0].transform.position.x += 30.0;
    e.clip_mut().unwrap().settle_groups();
    assert!((origin(&e, "Layer 1") - Vec2::new(30.0, 0.0)).length() < 1e-3);
    // a loop is refused: the transform layer under its own child
    assert!(!e.hierarchy_drop(t, HierarchyDrop::Into { id: l }));
    // dragged back to the first list: out with what is under it, both where they show
    let before = origin(&e, "Layer 1");
    assert!(e.hierarchy_drop(t, HierarchyDrop::Remove));
    assert!(e.clip().unwrap().hierarchy.is_empty());
    assert!((origin(&e, "Layer 1") - before).length() < 1e-3);
    // each drop one undo step
    assert!(e.undo());
    assert_eq!(names(&e.hierarchy_lists().tree), vec![("Transform", 0), ("Layer 1", 1)]);
}

#[test]
fn a_keyed_row_is_keyed_where_it_is_parented_and_siblings_drop_above() {
    use tooncraft_engine::easing::Easing;
    use tooncraft_engine::keyframes::{KeyValue, POINT, POSITION};
    let mut e = editor();
    assert!(e.add_transform_layer());
    assert!(e.add_transform_layer());
    let ids: Vec<u64> = e.clip().unwrap().layers.iter().map(|r| r.id).collect();
    let (t2, t1) = (ids[0], ids[1]);
    // the lower transform layer keyed across over frames 1–11, moved 50 down
    {
        let r = &mut e.clip_mut().unwrap().layers[1];
        r.transform.position = Vec2::new(0.0, 50.0);
        let c = r.keyframes.channel_mut(POSITION, POINT).unwrap();
        for (f, x) in [(0, 0.0), (10, 100.0)] {
            c.set(
                f,
                KeyValue::Point { at: Vec2::new(x, 50.0), inward: Vec2::ZERO, outward: Vec2::ZERO },
                &Easing::default(),
            );
        }
    }
    // the upper one moved 100 to the right
    e.clip_mut().unwrap().layers[0].transform.position = Vec2::new(100.0, 0.0);
    e.go_to_frame(6);
    assert!(e.hierarchy_drop(t2, HierarchyDrop::Root));
    // the keyed one dropped above it at frame 6: a key there keeps it in place
    assert!(e.hierarchy_drop(t1, HierarchyDrop::Above { id: t2 }));
    assert_eq!(e.clip().unwrap().hierarchy.roots, vec![t2, t1]);
    assert_eq!(names(&e.hierarchy_lists().tree).into_iter().map(|(_, d)| d).collect::<Vec<_>>(), vec![0, 0]);
    // now under the other one: it keeps its place (50, 50) at frame 6 with a key there (−50, 50)
    assert!(e.hierarchy_drop(t1, HierarchyDrop::Into { id: t2 }));
    let r = &e.clip().unwrap().layers[1];
    let keys = r.keyframes.channel(POSITION).map(|c| c.keys.iter().map(|k| k.frame).collect::<Vec<_>>());
    assert_eq!(keys, Some(vec![0, 5, 10]));
    let world = r.transform_layer_matrix_at(6, 24, true).apply(Vec2::ZERO);
    assert!((world - Vec2::new(50.0, 50.0)).length() < 1e-3, "{world:?}");
}

#[test]
fn a_transform_rows_cell_menu_opens_the_popover_and_its_row_menu_is_short() {
    let s = crate::Session::with_canvas(200, 100, 24);
    assert!(s.row_add(RowAddItem::TransformLayer));
    assert_eq!(s.row_cell_menu(0), Some("Edit Transform Hierarchy".to_owned()));
    assert_eq!(s.row_cell_menu(1), None);
    let menu: Vec<crate::RowAction> = s.row_menu(0).into_iter().flatten().collect();
    use crate::RowAction as A;
    assert_eq!(menu, [A::Rename, A::Lock, A::Copy, A::Duplicate, A::Delete]);
}

#[test]
fn a_tap_on_a_transform_rows_cell_picks_it_and_a_second_opens_its_menu() {
    let mut e = editor();
    assert!(e.add_transform_layer());
    e.select_layer(1);
    let fw = crate::chrome::FRAME_WIDTH;
    // the transform row is on top: its cell's frames along the grid's first row
    let at = |frame: u32| Vec2::new(crate::chrome::frame_x(frame, fw, 0.0) + 10.0, 10.0);
    // the first tap picks the row and the frame; the second there opens its own menu over the
    // current frame's column, at the row's top
    assert_eq!(e.grid_tap(at(4), fw), None);
    assert_eq!((e.selected_layer(), e.frame()), (0, 4));
    let menu = e.grid_tap(at(4), fw).unwrap();
    assert_eq!((menu.frame, menu.y, menu.cell_menu), (4, 0.0, Some(0)));
    // a tap on another frame of it only goes there; no empty frame's menu on it
    assert_eq!(e.grid_tap(at(7), fw), None);
    assert_eq!((e.selected_layer(), e.frame()), (0, 7));
    // a drawing's menu is still the drawing menu
    e.select_layer(1);
    assert_eq!(
        e.grid_tap(Vec2::new(crate::chrome::frame_x(7, fw, 0.0) + 10.0, 60.0), fw).map(|m| m.cell_menu),
        Some(None)
    );
}

#[test]
fn the_popovers_measures_and_colours_are_the_lists_and_themes() {
    use crate::chrome::{DARK, LIGHT};
    let z = crate::hierarchy_api::hierarchy_sizes();
    // held 0.2 s (not the other lists' 0.5) a row lifts as theirs do
    assert_eq!((z.hold, z.lift_scale, z.lift_seconds, z.hold_slop, z.drag_start), (0.2, 1.1, 0.2, 10.0, 4.0));
    // the tree's arrow and name fit its rows; the cell's pattern is a frame wide and a row tall
    assert!(z.arrow_x + z.arrow_box / 2.0 < z.tree_name_x && z.tree_name_x < z.width - z.all_width);
    assert_eq!((z.pattern_width, z.pattern_height), (crate::chrome::FRAME_WIDTH, z.row));
    // the rows: the foreground at 5 % over the popover (dark), the fourth background (light);
    // round them in the tree, the popover's ground (dark) or none (light: the tree's own)
    let over = |under: u32, ink: u32, a: f32| -> u32 {
        [16, 8, 0].iter().fold(0, |out, s| {
            let (u, i) = ((under >> s) & 0xFF, (ink >> s) & 0xFF);
            out | (((u as f32 + (i as f32 - u as f32) * a).round() as u32) << s)
        })
    };
    assert_eq!(DARK.hierarchy_row, over(DARK.background3, DARK.foreground, 0.05));
    assert_eq!(DARK.hierarchy_tree_ground, DARK.background3);
    assert_eq!((LIGHT.hierarchy_row, LIGHT.hierarchy_tree_ground), (LIGHT.background4, LIGHT.background2));
}
