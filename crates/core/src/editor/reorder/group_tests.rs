//! Layers and rows dragged within, out of, into and between groups (open and folded), held and
//! moved in small steps as a finger goes, and lists longer than their part on the screen scrolled
//! by a drag held near their edges.

use super::*;
use tooncraft_engine::project::Project;

const W: f32 = chrome::PANEL_WIDTH;
/// A list tall enough for every row (nothing to scroll).
const TALL: f32 = 1000.0;

/// What a list is made of: each entry's name, depth and whether it is a group.
type Spec<'a> = &'a [(&'a str, usize, bool)];

/// A character in groups: Char holds Right hand, Legs and Body; Arms holds Left hand; then
/// Background, at the top level.
const CHARACTER: Spec<'static> = &[
    ("Char", 0, true),
    ("Right hand", 1, false),
    ("Legs", 1, false),
    ("Body", 1, false),
    ("Arms", 0, true),
    ("Left hand", 1, false),
    ("Background", 0, false),
];

/// An editor whose current drawing's layers are `spec`, the first one selected.
fn layers_editor(spec: Spec) -> Editor {
    let mut p = Project::new("g", 64, 64, 24);
    let layers = spec
        .iter()
        .map(|&(name, depth, group)| {
            let mut l = if group { p.new_layer_group(name) } else { p.new_drawing_layer(name) };
            l.depth = depth;
            l
        })
        .collect();
    let d = &mut p.scenes[0].layers[0].drawings[0];
    d.layers = layers;
    d.settle_groups();
    let mut e = Editor::new(p);
    e.select_drawing_layer(0);
    e
}

/// An editor whose scene's rows are `spec` (the paper's row after them), the last one selected.
fn rows_editor(spec: Spec) -> Editor {
    let mut p = Project::new("g", 64, 64, 24);
    let rows = spec
        .iter()
        .map(|&(name, depth, group)| {
            let mut r = if group { p.new_row_group(name) } else { p.new_animation_layer(name) };
            r.depth = depth;
            r
        })
        .collect();
    let clip = &mut p.scenes[0];
    clip.layers = rows;
    clip.settle_groups();
    let mut e = Editor::new(p);
    e.select_layer(spec.len() - 1);
    e
}

/// A row's height in `list`.
fn row(list: LayerList) -> f32 {
    match list {
        LayerList::Rows => chrome::TIMELINE_ROW,
        _ => chrome::PANEL_ROW,
    }
}

/// Every entry of `list` (those folded away too) with its depth.
fn shape(e: &Editor, list: LayerList) -> Vec<(String, usize)> {
    e.nest_of(list).into_iter().map(|n| (n.name, n.depth)).collect()
}

fn expect(spec: &[(&str, usize)]) -> Vec<(String, usize)> {
    spec.iter().map(|(n, d)| ((*n).to_owned(), *d)).collect()
}

/// Holds row `index` of `list` (as it shows) until it lifts, drags it in small steps, as a finger
/// goes, to `y` down from the list's top (`visible` tall, not scrolled) and lets go; the drop is
/// over after.
fn drop_at(e: &mut Editor, list: LayerList, index: usize, y: f32) {
    let r = row(list);
    let start = Vec2::new(W / 2.0, index as f32 * r + r / 2.0);
    assert!(e.list_press(list, index, start, W, TALL, 0.0), "{index} pressed");
    e.list_move(start, 0.6);
    const STEPS: u32 = 40;
    for k in 1..=STEPS {
        let t = k as f32 / STEPS as f32;
        e.list_move(Vec2::new(W / 2.0, start.y + (y - start.y) * t), 0.6 + 0.01 * f64::from(k));
    }
    assert!(!e.list_release(1.1));
    e.list_drag(5.0);
    assert!(e.list_drag(5.0).is_none());
}

/// Where in shown row `k` the pointer lands: `f` of the way down it.
fn at(list: LayerList, k: usize, f: f32) -> f32 {
    (k as f32 + f) * row(list)
}

/// Each case on the Layers panel and on the timeline's rows alike.
fn both(check: impl Fn(LayerList, fn(Spec) -> Editor)) {
    check(LayerList::DrawingLayers, layers_editor);
    check(LayerList::Rows, rows_editor);
}

/// A tester's character: the body could not be put above the legs and the right hand in their
/// group. Inside one group a member goes above or below the others, as one undo step.
#[test]
fn a_member_moves_above_or_below_the_others_in_its_group() {
    both(|list, make| {
        let mut e = make(CHARACTER);
        // Body over Right hand's upper half: first in Char
        drop_at(&mut e, list, 3, at(list, 1, 0.25));
        let moved = expect(&[
            ("Char", 0),
            ("Body", 1),
            ("Right hand", 1),
            ("Legs", 1),
            ("Arms", 0),
            ("Left hand", 1),
            ("Background", 0),
        ]);
        assert_eq!(shape(&e, list), moved, "{list:?}");
        assert!(e.undo());
        assert_eq!(shape(&e, list), expect(&CHARACTER.iter().map(|(n, d, _)| (*n, *d)).collect::<Vec<_>>()));
        // Right hand over Body's lower half: last in Char (still in it)
        drop_at(&mut e, list, 1, at(list, 3, 0.75));
        let names: Vec<_> = shape(&e, list).into_iter().take(4).collect();
        assert_eq!(names, expect(&[("Char", 0), ("Legs", 1), ("Body", 1), ("Right hand", 1)]), "{list:?}");
        // Legs over Right hand's upper half: between Body and Right hand
        drop_at(&mut e, list, 1, at(list, 3, 0.25));
        let names: Vec<_> = shape(&e, list).into_iter().take(4).collect();
        assert_eq!(names, expect(&[("Char", 0), ("Body", 1), ("Legs", 1), ("Right hand", 1)]), "{list:?}");
    });
}

/// Out of a group: over its row's top band (above it), or over the upper half of the next row
/// outside it (below the group, at the top level); never by the lower half of its last member.
#[test]
fn a_member_leaves_its_group_above_it_or_by_the_next_row_outside() {
    both(|list, make| {
        // Body over Char's top band: first of all, at the top level
        let mut e = make(CHARACTER);
        drop_at(&mut e, list, 3, at(list, 0, 0.05));
        assert_eq!(shape(&e, list)[..2], expect(&[("Body", 0), ("Char", 0)]), "{list:?}");
        // Body over Arms's top band: between the groups, at the top level
        let mut e = make(CHARACTER);
        drop_at(&mut e, list, 3, at(list, 4, 0.05));
        assert_eq!(shape(&e, list)[2..5], expect(&[("Legs", 1), ("Body", 0), ("Arms", 0)]), "{list:?}");
        // Left hand over Background's upper half: out of Arms, below it
        let mut e = make(CHARACTER);
        drop_at(&mut e, list, 5, at(list, 6, 0.25));
        assert_eq!(shape(&e, list)[4..], expect(&[("Arms", 0), ("Left hand", 0), ("Background", 0)]), "{list:?}");
        // Right hand over Body's lower half (Char's last member): stays in Char, last
        let mut e = make(CHARACTER);
        drop_at(&mut e, list, 1, at(list, 3, 0.75));
        assert_eq!(shape(&e, list)[3], ("Right hand".to_owned(), 1), "{list:?}");
    });
}

/// Into a group: over the middle of its row (at its top), its bottom band when it is open (at its
/// top too), or beside one of its members.
#[test]
fn a_row_goes_into_a_group_by_its_row_or_beside_a_member() {
    both(|list, make| {
        for f in [0.5, 0.95] {
            let mut e = make(CHARACTER);
            drop_at(&mut e, list, 6, at(list, 0, f));
            assert_eq!(shape(&e, list)[..3], expect(&[("Char", 0), ("Background", 1), ("Right hand", 1)]), "{f}");
        }
        // Background over Legs's upper half: between Right hand and Legs
        let mut e = make(CHARACTER);
        drop_at(&mut e, list, 6, at(list, 2, 0.25));
        assert_eq!(shape(&e, list)[1..4], expect(&[("Right hand", 1), ("Background", 1), ("Legs", 1)]), "{list:?}");
        // Background over Left hand's lower half: last in Arms
        let mut e = make(CHARACTER);
        drop_at(&mut e, list, 6, at(list, 5, 0.75));
        assert_eq!(shape(&e, list)[4..], expect(&[("Arms", 0), ("Left hand", 1), ("Background", 1)]), "{list:?}");
    });
}

/// Between groups: a member of one goes beside a member of another, either way.
#[test]
fn a_member_moves_from_one_group_into_another() {
    both(|list, make| {
        // Left hand (in Arms) over Legs's upper half: into Char, above Legs
        let mut e = make(CHARACTER);
        drop_at(&mut e, list, 5, at(list, 2, 0.25));
        let moved = expect(&[
            ("Char", 0),
            ("Right hand", 1),
            ("Left hand", 1),
            ("Legs", 1),
            ("Body", 1),
            ("Arms", 0),
            ("Background", 0),
        ]);
        assert_eq!(shape(&e, list), moved, "{list:?}");
        // Body (in Char) over Left hand's lower half: into Arms, below Left hand
        let mut e = make(CHARACTER);
        drop_at(&mut e, list, 3, at(list, 5, 0.75));
        assert_eq!(shape(&e, list)[3..6], expect(&[("Arms", 0), ("Left hand", 1), ("Body", 1)]), "{list:?}");
        // Right hand (in Char) over Arms's middle: at Arms's top
        let mut e = make(CHARACTER);
        drop_at(&mut e, list, 1, at(list, 4, 0.5));
        assert_eq!(shape(&e, list)[3..6], expect(&[("Arms", 0), ("Right hand", 1), ("Left hand", 1)]), "{list:?}");
    });
}

/// A folded group shows as its row alone: dropped on its middle a row goes in at its top, on its
/// bottom band below the whole group; dragged, it takes its hidden members along.
#[test]
fn a_folded_group_takes_rows_in_by_its_middle_and_moves_whole() {
    both(|list, make| {
        let fold = |e: &mut Editor| assert!(e.set_group_collapsed(list, 0, true));
        // shown: Char (folded), Arms, Left hand, Background
        let mut e = make(CHARACTER);
        fold(&mut e);
        drop_at(&mut e, list, 3, at(list, 0, 0.5));
        assert_eq!(shape(&e, list)[..3], expect(&[("Char", 0), ("Background", 1), ("Right hand", 1)]), "{list:?}");
        // Left hand over the folded Char's bottom band: below the group, at the top level
        let mut e = make(CHARACTER);
        fold(&mut e);
        drop_at(&mut e, list, 2, at(list, 0, 0.92));
        assert_eq!(shape(&e, list)[3..6], expect(&[("Body", 1), ("Left hand", 0), ("Arms", 0)]), "{list:?}");
        // the folded Char over Left hand's lower half: into Arms whole, its members one deeper
        let mut e = make(CHARACTER);
        fold(&mut e);
        drop_at(&mut e, list, 0, at(list, 2, 0.75));
        let moved = expect(&[
            ("Arms", 0),
            ("Left hand", 1),
            ("Char", 1),
            ("Right hand", 2),
            ("Legs", 2),
            ("Body", 2),
            ("Background", 0),
        ]);
        assert_eq!(shape(&e, list), moved, "{list:?}");
        // an open group dragged takes its members along too: Char below Background, last
        let mut e = make(CHARACTER);
        drop_at(&mut e, list, 0, at(list, 6, 0.75));
        let moved = expect(&[
            ("Arms", 0),
            ("Left hand", 1),
            ("Background", 0),
            ("Char", 0),
            ("Right hand", 1),
            ("Legs", 1),
            ("Body", 1),
        ]);
        assert_eq!(shape(&e, list), moved, "{list:?}");
    });
}

/// How fast a dragged row's pointer scrolls a list by where it is in the list's part on the
/// screen: nothing in the middle, the deeper into either band the faster, faster still past the
/// edge; top first where the bands meet in a short list.
#[test]
fn the_edge_bands_scroll_faster_the_deeper_the_pointer() {
    let v = 400.0;
    let speeds = [0.0, 40.0, 79.0, 80.0, 200.0, 320.0, 321.0, 360.0, 400.0];
    let got: Vec<f32> = speeds.iter().map(|&y| edge_speed(y, v)).collect();
    assert_eq!(got, [-200.0, -100.0, -2.5, 0.0, 0.0, 0.0, 2.5, 100.0, 200.0]);
    assert_eq!((edge_speed(-20.0, v), edge_speed(420.0, v)), (-250.0, 250.0));
    // a list 100 tall: up above 80, down below
    assert_eq!((edge_speed(50.0, 100.0), edge_speed(90.0, 100.0)), (-75.0, 175.0));
    assert_eq!((edge_speed(f32::NAN, v), edge_speed(10.0, f32::INFINITY)), (0.0, 0.0));
}

/// A list `n` rows long: Char holding Right hand and Legs, then fillers, then Body last in Char.
fn long_character(n: usize) -> Vec<(String, usize, bool)> {
    let mut spec =
        vec![("Char".to_owned(), 0, true), ("Right hand".to_owned(), 1, false), ("Legs".to_owned(), 1, false)];
    spec.extend((0..n - 4).map(|k| (format!("Part {k}"), 1, false)));
    spec.push(("Body".to_owned(), 1, false));
    spec
}

/// A list the way an interface shows it during a drag: scrolled `scroll`, the pointer handed over
/// at its place on the screen plus the scroll, the scroll taken from the drag once it has one.
struct Ui {
    list: LayerList,
    scroll: f32,
    visible: f32,
    now: f64,
}

impl Ui {
    fn press(&mut self, e: &mut Editor, index: usize) {
        let r = row(self.list);
        let at = Vec2::new(W / 2.0, index as f32 * r + r / 2.0);
        assert!(e.list_press_scrolled(self.list, index, at, W, self.visible, self.scroll, self.now));
        self.now += 0.6;
        e.list_move(at, self.now);
    }

    /// The pointer to `y` down from the top of the list's part on the screen.
    fn point(&mut self, e: &mut Editor, x: f32, y: f32) {
        self.now += 1.0 / 60.0;
        e.list_move(Vec2::new(x, y + self.scroll), self.now);
        self.frame(e);
    }

    /// A frame drawn: the drag's view, the list scrolled as it says.
    fn frame(&mut self, e: &mut Editor) -> Option<ListDragView> {
        let v = e.list_drag(self.now)?;
        if let Some(s) = v.scrolled {
            self.scroll = s;
        }
        Some(v)
    }

    /// Frames drawn for `seconds`, the pointer held still.
    fn hold(&mut self, e: &mut Editor, seconds: f64) {
        let end = self.now + seconds;
        while self.now < end - 1e-9 {
            self.now += 1.0 / 60.0;
            self.frame(e);
        }
    }
}

fn drawing(spec: &[(String, usize, bool)]) -> Editor {
    let spec: Vec<(&str, usize, bool)> = spec.iter().map(|(n, d, g)| (n.as_str(), *d, *g)).collect();
    layers_editor(&spec)
}

/// A tester's character in a list longer than the panel: Body, at the bottom, could not reach the
/// top of its group, the rows above out of sight and the list still under the drag. Held near the
/// list's top the list scrolls up, and Body lands above Right hand.
#[test]
fn a_drag_held_near_the_top_scrolls_the_list_to_rows_out_of_sight() {
    let r = chrome::PANEL_ROW;
    let spec = long_character(12);
    let mut e = drawing(&spec);
    // four rows on the screen, scrolled to the bottom (rows 8 to 11)
    let mut ui = Ui { list: LayerList::DrawingLayers, scroll: 8.0 * r, visible: 4.0 * r, now: 0.0 };
    ui.press(&mut e, 11);
    ui.point(&mut e, W / 2.0, 3.0 * r);
    ui.point(&mut e, W / 2.0, 10.0);
    // 70 deep into the top band: 175 units a second
    let before = ui.scroll;
    assert!(before < 8.0 * r);
    ui.hold(&mut e, 1.0);
    assert!((before - ui.scroll - 175.0).abs() < 0.1, "{before} {}", ui.scroll);
    // the picture stays under the pointer as the list moves under it
    let v = ui.frame(&mut e).unwrap();
    assert!((v.preview.unwrap().y - ui.scroll - 10.0).abs() < 1e-3);
    // on to the top, and no further
    ui.hold(&mut e, 2.0);
    assert_eq!(ui.scroll, 0.0);
    // over Right hand's upper half (in the middle of the list now), let go
    ui.point(&mut e, W / 2.0, 1.25 * r);
    assert!(!e.list_release(ui.now));
    // the list keeps the drag's scroll while the picture drops in
    assert_eq!(ui.frame(&mut e).and_then(|v| v.scrolled), Some(0.0));
    let names: Vec<_> = shape(&e, LayerList::DrawingLayers).into_iter().take(3).collect();
    assert_eq!(names, expect(&[("Char", 0), ("Body", 1), ("Right hand", 1)]));
    assert!(e.undo());
    assert_eq!(shape(&e, LayerList::DrawingLayers).last(), Some(&("Body".to_owned(), 1)));
}

/// And the other way: Right hand held near the bottom scrolls down to Body; the timeline's rows go
/// the same way.
#[test]
fn a_drag_held_near_the_bottom_scrolls_the_list_down() {
    let spec = long_character(12);
    for list in [LayerList::DrawingLayers, LayerList::Rows] {
        let r = row(list);
        let spec: Vec<(&str, usize, bool)> = spec.iter().map(|(n, d, g)| (n.as_str(), *d, *g)).collect();
        let mut e = if list == LayerList::Rows { rows_editor(&spec) } else { layers_editor(&spec) };
        // (the timeline's paper row makes one more)
        let content = (spec.len() + usize::from(list == LayerList::Rows)) as f32 * r;
        let mut ui = Ui { list, scroll: 0.0, visible: 4.0 * r, now: 0.0 };
        ui.press(&mut e, 1);
        ui.point(&mut e, W / 2.0, 2.5 * r);
        ui.point(&mut e, W / 2.0, 4.0 * r - 20.0);
        // 60 deep: 150 units a second, to the end of the list
        let before = ui.scroll;
        ui.hold(&mut e, 0.5);
        assert!((ui.scroll - before - 75.0).abs() < 0.1, "{list:?} {before} {}", ui.scroll);
        ui.hold(&mut e, 10.0);
        assert_eq!(ui.scroll, content - 4.0 * r, "{list:?}");
        // over Body's upper half, then its lower half (it moves up out of the way), let go: last
        // in Char (Body is the eleventh of the rows without Right hand)
        let body = (spec.len() - 2) as f32 * r;
        let to_screen = |ui: &Ui, y: f32| y - ui.scroll;
        let y = to_screen(&ui, body + 0.25 * r);
        ui.point(&mut e, W / 2.0, y);
        let y = to_screen(&ui, body + 1.75 * r);
        ui.point(&mut e, W / 2.0, y);
        e.list_release(ui.now);
        let shape = shape(&e, list);
        assert_eq!(shape[shape.len() - 2..], expect(&[("Body", 1), ("Right hand", 1)]), "{list:?}");
    }
}

/// No scrolling where none is wanted: a list that fits, the middle of the list, beside it, a row
/// only held or lifted, the other lists; and a late frame scrolls no further than a tenth of a
/// second's worth.
#[test]
fn a_drag_scrolls_the_list_only_near_its_edges_while_dragging() {
    let r = chrome::PANEL_ROW;
    let spec = long_character(12);
    // the whole list on the screen: nothing to scroll
    let mut e = drawing(&spec);
    let mut ui = Ui { list: LayerList::DrawingLayers, scroll: 0.0, visible: 12.0 * r, now: 0.0 };
    ui.press(&mut e, 11);
    ui.point(&mut e, W / 2.0, 11.0 * r - 10.0);
    ui.point(&mut e, W / 2.0, 12.0 * r - 5.0);
    ui.hold(&mut e, 1.0);
    assert_eq!(ui.frame(&mut e).unwrap().scrolled, None);
    e.list_cancel(ui.now);
    // scrolled halfway: the middle of the part on the screen, and beside the list, stay
    let mut e = drawing(&spec);
    let mut ui = Ui { list: LayerList::DrawingLayers, scroll: 4.0 * r, visible: 4.0 * r, now: 0.0 };
    ui.press(&mut e, 6);
    ui.point(&mut e, W / 2.0, 2.0 * r);
    ui.hold(&mut e, 1.0);
    assert_eq!((ui.scroll, ui.frame(&mut e).unwrap().scrolled), (4.0 * r, None));
    ui.point(&mut e, W + 30.0, 10.0);
    ui.hold(&mut e, 1.0);
    assert_eq!(ui.scroll, 4.0 * r);
    e.list_cancel(ui.now);
    // held in the band before the lift, and lifted without moving: nothing
    let mut e = drawing(&spec);
    let at = Vec2::new(W / 2.0, 4.0 * r + 10.0);
    assert!(e.list_press_scrolled(LayerList::DrawingLayers, 4, at, W, 4.0 * r, 4.0 * r, 0.0));
    for k in 1..=60 {
        let v = e.list_drag(f64::from(k) / 60.0).unwrap();
        assert_eq!(v.scrolled, None, "{k}");
    }
    e.list_cancel(1.0);
    // a frame a whole second late scrolls a tenth of a second's worth
    let mut e = drawing(&spec);
    let mut ui = Ui { list: LayerList::DrawingLayers, scroll: 8.0 * r, visible: 4.0 * r, now: 0.0 };
    ui.press(&mut e, 11);
    ui.point(&mut e, W / 2.0, 0.0);
    let before = ui.scroll;
    ui.now += 1.0;
    ui.frame(&mut e);
    assert!((before - ui.scroll - 20.0).abs() < 1e-3, "{before} {}", ui.scroll);
    e.list_cancel(ui.now);
    // the scenes' list stays as it is
    let mut e = drawing(&spec);
    for _ in 0..11 {
        e.add_scene();
    }
    let mut ui = Ui { list: LayerList::Scenes, scroll: 8.0 * r, visible: 4.0 * r, now: 0.0 };
    let sr = SCENE_ROW;
    let at = Vec2::new(W / 2.0, 11.0 * sr + sr / 2.0);
    assert!(e.list_press_scrolled(LayerList::Scenes, 11, at, W, 4.0 * sr, 8.0 * sr, 0.0));
    e.list_move(at, 0.6);
    e.list_move(Vec2::new(W / 2.0, 8.0 * sr), 0.7);
    ui.now = 0.7;
    ui.hold(&mut e, 1.0);
    assert_eq!(ui.frame(&mut e).unwrap().scrolled, None);
}
