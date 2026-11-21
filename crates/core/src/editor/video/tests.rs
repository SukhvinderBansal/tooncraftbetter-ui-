use super::*;
use crate::sound::pieces;
use tooncraft_engine::audio::{Pcm, to_i16};
use tooncraft_engine::project::Project;

fn editor() -> Editor {
    Editor::new(Project::new("P", 64, 48, 24))
}

fn movie(size: (u32, u32), fps: f32, duration: f64, sound: bool) -> MovieFacts {
    MovieFacts { size, fps, duration, sound }
}

fn row_names(e: &Editor) -> Vec<String> {
    e.clip().unwrap().layers.iter().map(|r| r.name.clone()).collect()
}

/// A picture `w` × `h` of one colour.
fn picture(w: u32, h: u32, rgba: [u8; 4]) -> Picture {
    Picture { width: w, height: h, frames: vec![(rgba.repeat((w * h) as usize), 0)] }
}

#[test]
fn a_file_name_without_its_extension_names_what_it_gives() {
    assert_eq!(stem("beach.mov"), "beach");
    assert_eq!(stem("C:\\clips\\my.trip.mp4"), "my.trip");
    assert_eq!(stem("/a/noext"), "noext");
    assert_eq!(stem(".hidden"), ".hidden");
    let mut names = ["f10.png", "f2.png", "F1.png", "f02b.png"];
    names.sort_by(|a, b| natural_cmp(a, b));
    assert_eq!(names, ["F1.png", "f2.png", "f02b.png", "f10.png"]);
}

#[test]
fn a_movie_taken_in_goes_in_as_a_symbol_of_its_own_clip_in_one_undo_step() {
    let mut e = editor();
    e.go_to_frame(3);
    let id = e.import_video("beach.mov", b"movie".to_vec(), movie((320, 180), 30.0, 2.0, true)).unwrap();
    // the video and its clip: the video row over the movie's own sound
    let v = e.project.video(id).unwrap();
    assert_eq!((v.name.as_str(), v.frames()), ("beach", 60));
    let clip = e.project.video_clip_of(id).unwrap();
    let names: Vec<&str> = e.project.symbol(clip).unwrap().clip.layers.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Video", "Audio"]);
    // in the scene: a row named after it above the selected one, from frame 3 for 48 frames
    assert_eq!(row_names(&e), ["beach", "Layer 1"]);
    assert_eq!(e.selected_layer(), 0);
    let d = &e.clip().unwrap().layers[0].drawings[0];
    assert_eq!((d.start, d.length), (3, 48));
    assert_eq!(d.layers[0].symbol.as_ref().unwrap().clip, clip);
    // undone: the row goes, the video and its clip stay in the Library
    assert!(e.undo());
    assert_eq!(row_names(&e), ["Layer 1"]);
    assert!(e.project.video(id).is_some() && e.project.symbol(clip).is_some());
    // put in again from the Library: the same clip
    assert!(e.insert_video(id));
    assert_eq!(e.project.symbols.len(), 1);
    assert_eq!(e.clip().unwrap().layers[0].drawings[0].layers[0].symbol.as_ref().unwrap().clip, clip);
}

#[test]
fn a_movie_over_4096_pixels_is_refused() {
    let mut e = editor();
    let r = e.import_video("big.mov", Vec::new(), movie((4097, 2160), 30.0, 1.0, false));
    assert_eq!(r, Err(VideoRefusal::TooLarge));
    assert!(e.project.videos.is_empty() && e.project.symbols.is_empty());
    assert_eq!(row_names(&e), ["Layer 1"]);
    assert!(e.import_video("ok.mov", Vec::new(), movie((4096, 2160), 30.0, 1.0, false)).is_ok());
}

#[test]
fn a_video_row_takes_no_drawing_edits() {
    let mut e = editor();
    let id = e.import_video("v.mov", Vec::new(), movie((64, 48), 24.0, 1.0, false)).unwrap();
    let clip = e.project.video_clip_of(id).unwrap();
    assert!(e.edit_library_clip(clip));
    e.select_layer(0);
    assert!(e.video_selected());
    // no current drawing: nothing to paint on, no Layers list
    assert!(e.current_drawing().is_none());
    let info = e.timeline();
    let row = &info.rows[0];
    assert!(row.video && row.cells.is_empty());
    assert_eq!((row.span_start, row.span_end), (1, 0));
}

#[test]
fn a_video_sound_is_heard_through_the_symbol_at_its_own_rate() {
    let mut e = editor();
    e.go_to_frame(25);
    let id = e.import_video("v.mov", Vec::new(), movie((64, 48), 30.0, 2.0, true)).unwrap();
    // the movie's sound decoded: a ramp whose samples say their time
    let sound = e.project.video_sound(id).unwrap().id;
    let ramp = Pcm::new(44_100, 1, (0..88_200).map(|n| to_i16(n as f32 / 88_200.0)).collect());
    assert!(e.sound_decoded(sound, ramp));
    let heard = pieces(&e.project, e.clip().unwrap());
    // the symbol's drawing from frame 25 (1 s in at 24 fps) for 48 frames (2 s)
    assert_eq!(heard.len(), 1);
    let p = &heard[0];
    assert!((p.at - 1.0).abs() < 1e-9 && p.from.abs() < 1e-9, "{} {}", p.at, p.from);
    assert!((p.length - 2.0).abs() < 1e-6, "{}", p.length);
    // a muted symbol: nothing
    let l = &mut e.clip_mut().unwrap().layers[0].drawings[0].layers[0];
    l.symbol.as_mut().unwrap().muted = true;
    assert!(pieces(&e.project, e.clip().unwrap()).is_empty());
}

#[test]
fn a_sound_in_a_looping_symbol_plays_again_each_turn_cut_to_its_drawing() {
    let mut e = editor();
    let id = e.import_video("v.mov", Vec::new(), movie((64, 48), 24.0, 1.0, true)).unwrap();
    let sound = e.project.video_sound(id).unwrap().id;
    assert!(e.sound_decoded(sound, Pcm::new(44_100, 1, vec![to_i16(0.5); 44_100])));
    // the drawing made 2.5 s long: three turns, the last cut to half a second
    e.clip_mut().unwrap().layers[0].drawings[0].length = 60;
    let heard = pieces(&e.project, e.clip().unwrap());
    let spans: Vec<(f64, f64)> = heard.iter().map(|p| (p.at, p.length)).collect();
    assert_eq!(spans.len(), 3);
    for ((at, length), want) in spans.iter().zip([(0.0, 1.0), (1.0, 1.0), (2.0, 0.5)]) {
        assert!((at - want.0).abs() < 1e-9 && (length - want.1).abs() < 1e-9, "{spans:?}");
    }
}

#[test]
fn a_picture_goes_in_as_a_clip_or_as_a_pixel_layer() {
    let mut e = editor();
    e.go_to_frame(4);
    // as a symbol: a one-frame clip "Image", its paper hidden, put in for the drawing length
    assert!(e.import_image("photo.png", &picture(20, 10, [255, 0, 0, 255]), true));
    let clip = e.clip().unwrap().layers[0].drawings[0].layers[0].symbol.as_ref().unwrap().clip;
    let s = e.project.symbol(clip).unwrap();
    assert_eq!((s.width, s.height, s.clip.name.as_str()), (20, 10, "photo"));
    assert!(!s.clip.background_visible);
    assert_eq!(s.clip.layers[0].name, "Image");
    assert_eq!(row_names(&e), ["photo", "Layer 1"]);
    // as a pixel layer: a row named after it, the picture shrunk to fit and centred
    assert!(e.import_image("wide.png", &picture(128, 24, [0, 0, 255, 255]), false));
    assert_eq!(row_names(&e)[0], "wide");
    let d = &e.clip().unwrap().layers[0].drawings[0];
    assert_eq!(d.start, 4);
    let px = &d.layers[0].pixels;
    // 128 × 24 into 64 × 48: half size, 64 × 12, rows 18 to 29
    assert_eq!(px.pixel(32, 24), [0, 0, 255, 255]);
    assert_eq!(px.pixel(32, 17)[3], 0);
    assert_eq!(px.pixel(32, 30)[3], 0);
    // each one undo step
    assert!(e.undo());
    assert!(e.undo());
    assert_eq!(row_names(&e), ["Layer 1"]);
}

#[test]
fn an_image_sequence_is_one_row_a_picture_a_frame_in_name_order() {
    let mut e = editor();
    let mut files = vec![
        ("f10.png".to_owned(), picture(8, 8, [10, 0, 0, 255])),
        ("f2.png".to_owned(), picture(8, 8, [2, 0, 0, 255])),
        ("f1.png".to_owned(), picture(8, 8, [1, 0, 0, 255])),
    ];
    assert!(e.import_image_sequence(&mut files));
    assert_eq!(row_names(&e), ["Image Sequence", "Layer 1"]);
    assert_eq!(e.selected_layer(), 0);
    let row = &e.clip().unwrap().layers[0];
    let firsts: Vec<(u32, u32, u8)> =
        row.drawings.iter().map(|d| (d.start, d.length, d.layers[0].pixels.pixel(32, 24)[0])).collect();
    assert_eq!(firsts, [(1, 1, 1), (2, 1, 2), (3, 1, 10)]);
    assert!(e.undo());
    assert_eq!(row_names(&e), ["Layer 1"]);
}

#[test]
fn the_library_puts_sounds_in_again_and_renames_and_deletes_media() {
    let mut e = editor();
    assert!(e.import_sound("Clap", &Pcm::new(44_100, 1, vec![0; 44_100]), false));
    let sound = e.project.sounds[0].id;
    e.go_to_frame(10);
    assert!(e.insert_sound(sound));
    let d = &e.clip().unwrap().layers[0].drawings[0];
    assert_eq!((d.start, d.length), (10, 24));
    assert!(e.rename_sound(sound, " Snap "));
    assert_eq!(e.project.sounds[0].name, "Snap");
    let id = e.import_video("v.mov", Vec::new(), movie((64, 48), 24.0, 1.0, false)).unwrap();
    assert!(e.rename_video(id, "Sea"));
    assert!(!e.rename_video(id, "  "));
    assert_eq!(e.project.video(id).unwrap().name, "Sea");
    assert!(e.delete_media(&[id, sound]));
    assert!(e.project.videos.is_empty() && e.project.sounds.is_empty());
    assert!(e.undo());
    assert_eq!((e.project.videos.len(), e.project.sounds.len()), (1, 1));
}

#[test]
fn the_library_lists_videos_and_sounds_on_their_tabs() {
    use super::super::clip_library::{ClipAction, LibraryItemKind, LibraryTab};
    let mut e = editor();
    let id = e.import_video("beach.mov", Vec::new(), movie((320, 180), 29.97, 1.0, true)).unwrap();
    assert!(e.import_sound("Clap", &Pcm::new(44_100, 1, vec![0; 4410]), false));
    e.open_clip_library();
    e.set_library_tab(LibraryTab::Videos);
    let items = e.clip_library().items;
    assert_eq!(items.len(), 1);
    let item = &items[0];
    assert_eq!(
        (item.id, item.kind, item.name.as_str(), item.detail.as_str()),
        (id, LibraryItemKind::Video, "beach", "320 x 180px 29.97fps")
    );
    // the movie's own sound isn't among the sounds; the video's clip is among the clips
    e.set_library_tab(LibraryTab::AudioClips);
    let names: Vec<String> = e.clip_library().items.iter().map(|i| i.name.clone()).collect();
    assert_eq!(names, ["Clap"]);
    assert_eq!(e.clip_library().items[0].kind, LibraryItemKind::Sound);
    e.set_library_tab(LibraryTab::AnimationClips);
    assert_eq!(e.clip_library().items.len(), 1);
    // select mode on a video: Insert and Delete, Edit hidden, Duplicate off
    e.set_library_tab(LibraryTab::Videos);
    e.library_long_press(id);
    let actions = e.clip_library().actions;
    let state = |a| actions.iter().find(|s| s.action == a).map(|s| (s.shown, s.enabled)).unwrap();
    assert_eq!(state(ClipAction::Insert), (true, true));
    assert_eq!(state(ClipAction::Rename), (true, true));
    assert_eq!(state(ClipAction::Edit), (false, false));
    assert_eq!(state(ClipAction::Duplicate), (true, false));
    assert_eq!(state(ClipAction::Delete), (true, true));
    assert!(e.rename_clip(id, "Sea"));
    assert_eq!(e.project.video(id).unwrap().name, "Sea");
    // a tap out of select mode puts its clip in again
    e.set_library_selecting(false);
    let rows = e.clip().unwrap().layers.len();
    assert!(e.library_tap(id));
    assert_eq!(e.clip().unwrap().layers.len(), rows + 1);
    assert_eq!(e.project.symbols.len(), 1);
    // deleted from select mode: gone from the tab, its clip kept
    e.library_long_press(id);
    assert!(!e.library_action(ClipAction::Delete));
    assert!(e.project.videos.is_empty());
    assert!(e.clip_library().items.is_empty());
    assert_eq!(e.project.symbols.len(), 1);
}
