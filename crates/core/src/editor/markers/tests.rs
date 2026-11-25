use tooncraft_engine::colour::Rgba;
use tooncraft_engine::easing::EaseKind;
use tooncraft_engine::keyframes::KeyValue;
use tooncraft_engine::project::Project;
use tooncraft_engine::symbol::TIME;

use super::*;
use crate::editor::Viewport;

fn editor() -> Editor {
    let mut p = Project::new("m", 40, 20, 24);
    p.scenes[0].layers[0].drawings[0].length = 30;
    let mut e = Editor::new(p);
    e.set_viewport(Viewport { width: 300.0, height: 200.0, density: 1.0, insets: [0.0; 4] });
    e
}

#[test]
fn the_play_cursors_menu_sets_and_deletes_markers_and_the_loops_bounds() {
    let mut e = editor();
    e.go_to_frame(4);
    let menu = e.cursor_menu();
    assert_eq!(
        (menu.start.as_str(), menu.marker.as_str(), menu.end.as_str()),
        ("Start Loop", "Set Marker", "End Loop")
    );
    // Set Marker: a one-frame marker on frame 4, the accent's colour at full strength (#7EC1D2 as
    // the screen shows it; the light theme's #016EFA), its info to open
    assert_eq!(e.cursor_action(CursorAction::Marker), Some(0));
    let m = &e.markers()[0];
    assert_eq!((m.start, m.end, m.own_colour, m.colour), (4, 4, false, 0x7EC1D2));
    assert_eq!(e.timeline().markers.len(), 1);
    assert_eq!(e.cursor_menu().marker, "Delete Marker");
    // Delete Marker: gone; each one undo step
    assert_eq!(e.cursor_action(CursorAction::Marker), None);
    assert!(e.markers().is_empty());
    assert!(e.undo());
    assert_eq!(e.markers().len(), 1);
    // the loop: starting at 4, then Reset Start; an end before the start lets the start go
    e.cursor_action(CursorAction::Start);
    assert!(e.looping.enabled && e.looping.start == Some(4));
    assert_eq!(e.cursor_menu().start, "Reset Start");
    e.cursor_action(CursorAction::Start);
    assert_eq!(e.looping.start, None);
    e.cursor_action(CursorAction::Start);
    e.go_to_frame(2);
    e.cursor_action(CursorAction::End);
    assert_eq!((e.looping.start, e.looping.end), (None, Some(2)));
}

#[test]
fn a_markers_info_moves_stretches_colours_and_names_it_without_overlaps() {
    let mut e = editor();
    e.go_to_frame(3);
    e.cursor_action(CursorAction::Marker);
    e.go_to_frame(10);
    e.cursor_action(CursorAction::Marker);
    // the first stretched to 3–7, then moved to 5 keeping its length (5–9)
    assert!(e.edit_marker(0, MarkerEdit::To { frame: 7 }));
    assert!(e.edit_marker(0, MarkerEdit::From { frame: 5 }));
    assert_eq!((e.markers()[0].start, e.markers()[0].end), (5, 9));
    // onto the other marker's frame: refused; a To before From stays at From
    assert!(!e.edit_marker(0, MarkerEdit::To { frame: 10 }));
    assert!(e.edit_marker(0, MarkerEdit::To { frame: 2 }));
    assert_eq!((e.markers()[0].start, e.markers()[0].end), (5, 5));
    assert!(!e.edit_marker(0, MarkerEdit::From { frame: 10 }));
    // colour, loop, comment; sorted by first frame whatever the order made
    assert!(e.edit_marker(1, MarkerEdit::From { frame: 1 }));
    assert!(e.edit_marker(0, MarkerEdit::Colour { colour: Some(0xFF8000) }));
    assert!(e.edit_marker(0, MarkerEdit::Looped { on: true }));
    assert!(e.edit_marker(0, MarkerEdit::Comment { text: "jump".into() }));
    let shown: Vec<(u32, u32, &str)> = e.markers().iter().map(|m| (m.index, m.start, "")).collect();
    assert_eq!(shown, [(1, 1, ""), (0, 5, "")]);
    let m = e.markers()[1].clone();
    assert_eq!((m.colour, m.own_colour, m.looped, m.comment.as_str()), (0xFF8000, true, true, "jump"));
    // nothing changed: no step
    assert!(!e.edit_marker(0, MarkerEdit::Looped { on: true }));
    assert!(e.edit_marker(0, MarkerEdit::Delete));
    assert_eq!(e.markers().len(), 1);
}

#[test]
fn select_from_markers_keys_the_symbols_time_to_play_the_marker() {
    let mut e = editor();
    assert!(e.create_symbol_from_drawing(0, e.current_drawing_id().unwrap()));
    // no markers in the clip: no row; one 3–7 marker there: the row and the picker
    assert!(!e.symbol_card().unwrap().markers);
    let clip = e.project.symbols[0].clip.id;
    let marker =
        tooncraft_engine::markers::FrameMarker { start: 3, end: 7, comment: "walk".into(), ..FrameMarker::at(3) };
    e.project.symbols.iter_mut().find(|s| s.clip.id == clip).unwrap().clip.markers.push(marker);
    assert!(e.symbol_card().unwrap().markers);
    let picker = e.marker_picker();
    assert_eq!((picker.len(), picker[0].comment.as_str(), picker[0].start), (1, "walk", 3));
    // the search field keeps those whose comment holds it, any case
    assert_eq!(e.marker_picker_matching("WAL").len(), 1);
    assert!(e.marker_picker_matching("run").is_empty());
    assert_eq!(e.marker_picker_matching("  ").len(), 1);
    // its cell: the clip at frame 3, cut to the 80 × 100 cell
    let cell = e.marker_thumbnail(0, 80, 100).unwrap();
    assert_eq!((cell.width, cell.height, cell.pixels.len()), (80, 100, 80 * 100 * 4));
    assert!(e.marker_thumbnail(5, 80, 100).is_none());
    // picked at frame 2 (frame 1 of the symbol's drawing, which starts at 1): 3 there, 7 at frame 6
    e.go_to_frame(2);
    assert!(e.pick_marker(0));
    let l = &e.current_drawing().unwrap().layers[0];
    let keys: Vec<(i64, i64, EaseKind)> = l
        .keyframes
        .channel(TIME)
        .unwrap()
        .keys
        .iter()
        .map(|k| (k.frame, if let KeyValue::Int(v) = k.value { v } else { -1 }, k.easing.kind))
        .collect();
    assert_eq!(keys, [(1, 3, EaseKind::Linear), (5, 7, EaseKind::Hold)]);
    // the Time card reads it: 5 at frame 4 (half way), 7 from frame 6
    e.go_to_frame(4);
    assert_eq!(e.symbol_card().unwrap().time, 5);
    e.go_to_frame(8);
    assert_eq!(e.symbol_card().unwrap().time, 7);
    assert!(e.undo());
    assert!(e.current_drawing().unwrap().layers[0].keyframes.channel(TIME).is_none_or(|c| c.keys.is_empty()));
}

#[test]
fn a_markers_colour_well_edits_it_through_the_picker_in_one_undo_step() {
    let mut e = editor();
    e.go_to_frame(3);
    e.cursor_action(CursorAction::Marker);
    // the well opens on the accent; the picker's colours go to the marker (alpha dropped)
    assert!(e.edit_marker_colour(0));
    assert!(!e.edit_marker_colour(4));
    assert_eq!(e.colour().rgb_hex(), 0x7EC1D2);
    e.set_colour(Rgba::from_rgb_hex(0xFF0000).with_alpha(0.5));
    e.set_colour(Rgba::from_rgb_hex(0x00FF00));
    e.set_colour_hsv(240.0, 1.0, 1.0);
    let m = e.markers()[0].clone();
    assert_eq!((m.colour, m.own_colour), (0x0000FF, true));
    // closing the picker gives the brush its colour back; the drag was one undo step
    e.colour_picker_closed();
    assert_ne!(e.colour().rgb_hex(), 0x0000FF);
    assert!(e.undo());
    assert!(!e.markers()[0].own_colour);
    assert_eq!(e.markers()[0].colour, 0x7EC1D2);
}

#[test]
fn the_ruler_strip_follows_the_scenes_markers() {
    let mut e = editor();
    e.go_to_frame(3);
    e.cursor_action(CursorAction::Marker);
    e.go_to_frame(6);
    e.cursor_action(CursorAction::Marker);
    assert!(e.edit_marker(1, MarkerEdit::To { frame: 8 }));
    let strip = e.marker_strip(80.0, 0.0, 900.0, vec![20.0, 20.0]);
    assert_eq!(strip.len(), 2);
    // the pin on frame 3's left edge (161), the bracket of 6–8 from 401 to 641
    assert_eq!(strip[0].outline[6], 161.0);
    assert_eq!((strip[1].pill.x, strip[1].pill.right()), (401.0, 641.0));
    assert_eq!(strip[1].index, 1);
}
