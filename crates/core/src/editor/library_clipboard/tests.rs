use super::*;
use crate::editor::video::MovieFacts;

fn editor(name: &str) -> Editor {
    Editor::new(Project::new(name, 64, 48, 24))
}

fn check(e: &mut Editor, ids: &[Id]) {
    e.clip_library.selecting = true;
    e.clip_library.checked = ids.to_vec();
}

fn clip_named<'a>(e: &'a Editor, name: &str) -> Option<&'a tooncraft_engine::project::Clip> {
    e.project.symbols.iter().map(|s| &*s.clip).find(|c| c.name == name)
}

/// The symbol clips clip `c` shows.
fn shown_by(c: &tooncraft_engine::project::Clip) -> Vec<Id> {
    c.layers
        .iter()
        .flat_map(|r| r.drawings.iter())
        .flat_map(|d| d.layers.iter())
        .filter_map(|l| l.symbol.as_ref())
        .map(|u| u.clip)
        .collect()
}

/// A project with clip "Walk" showing clip "Leg", both in folder "Moves", and clip "Sky" alone.
fn source() -> (Editor, Id, Id, Id, Id) {
    let mut e = editor("Source");
    let leg = e.project.new_clip("Leg", (64, 48), 24);
    let walk = e.project.new_clip("Walk", (64, 48), 24);
    let sky = e.project.new_clip("Sky", (64, 48), 24);
    let layer = e.project.new_symbol_layer("Leg", leg, tooncraft_engine::geom::Vec2::ZERO);
    let mut d = e.project.new_drawing(1, 1);
    d.layers = vec![layer];
    {
        let s = e.project.symbols.iter_mut().find(|s| s.clip.id == walk).unwrap();
        s.clip.layers[0].drawings.push(d);
    }
    let moves = e.project.new_folder("Moves", None, 1);
    e.project.move_to_folder(&[FolderItem::Clip(walk), FolderItem::Clip(leg)], Some(moves), 1);
    (e, leg, walk, sky, moves)
}

#[test]
fn copied_clips_paste_into_another_project_with_what_they_need_under_new_ids() {
    let (mut a, leg, walk, _, _) = source();
    check(&mut a, &[walk]);
    assert!(a.library_copy());
    assert!(a.can_paste_library());
    // copying changed nothing and took no step
    assert!(a.project.symbol(walk).is_some() && !a.can_undo());

    let mut b = editor("Target");
    b.clipboard = a.clipboard.clone();
    let before = b.project.symbols.len();
    assert!(b.library_paste());
    // Walk and the Leg it shows came in, linked to each other, under ids of the target's own
    assert_eq!(b.project.symbols.len(), before + 2);
    let new_walk = clip_named(&b, "Walk").unwrap();
    let new_leg = clip_named(&b, "Leg").unwrap().id;
    assert_eq!(shown_by(new_walk), [new_leg]);
    assert!(b.project.symbol(new_leg).is_some());
    let _ = leg;
    // one undo takes the paste out
    assert!(b.undo());
    assert_eq!(b.project.symbols.len(), before);
    // pasted again (once, then twice): names take a number, nothing else is doubled
    assert!(b.redo());
    assert!(b.library_paste());
    assert_eq!(b.project.symbols.len(), before + 4);
    let names: Vec<&str> = b.project.symbols.iter().map(|s| s.clip.name.as_str()).collect();
    assert!(names.contains(&"Walk 1") && names.contains(&"Leg 1"), "{names:?}");
    // the second Walk shows the second Leg
    let walk1 = clip_named(&b, "Walk 1").unwrap();
    assert_eq!(shown_by(walk1), [clip_named(&b, "Leg 1").unwrap().id]);
}

#[test]
fn a_copied_folder_brings_what_it_holds_into_the_open_folder() {
    let (mut a, _, _, _, moves) = source();
    check(&mut a, &[moves]);
    assert!(a.library_copy());
    let mut b = editor("Target");
    let into = b.project.new_folder("Here", None, 1);
    b.clip_library.open = vec![into];
    b.clipboard = a.clipboard.clone();
    assert!(b.library_paste());
    let pasted = b.project.folders.iter().find(|f| f.name == "Moves").unwrap();
    assert_eq!(pasted.children.len(), 2);
    assert!(b.project.folder_contents(into).contains(&FolderItem::Folder(pasted.id)));
}

#[test]
fn cut_is_copy_and_delete_in_one_step_and_is_refused_for_clips_in_use() {
    let (mut a, leg, walk, sky, _) = source();
    // Leg is shown by Walk: refused, nothing changed
    check(&mut a, &[leg]);
    assert_eq!(a.library_cut(), Err(IN_USE.to_owned()));
    assert!(a.project.symbol(leg).is_some() && !a.can_paste_library());
    // Walk with Leg: both go, in one step
    check(&mut a, &[walk, leg]);
    assert_eq!(a.library_cut(), Ok(()));
    assert!(a.project.symbol(walk).is_none() && a.project.symbol(leg).is_none());
    assert!(a.can_paste_library());
    assert!(a.undo());
    assert!(a.project.symbol(walk).is_some() && a.project.symbol(leg).is_some());
    // a clip on the stage is in use
    assert!(a.insert_clip(sky));
    check(&mut a, &[sky]);
    assert_eq!(a.library_cut(), Err(IN_USE.to_owned()));
    // nothing checked: nothing to tell
    check(&mut a, &[]);
    assert_eq!(a.library_cut(), Err(String::new()));
}

#[test]
fn a_pasted_video_the_project_has_already_isnt_taken_in_again() {
    let facts = || MovieFacts { size: (32, 18), fps: 24.0, duration: 1.0, sound: true };
    let mut a = editor("Source");
    let video = a.import_video("beach.mov", b"movie".to_vec(), facts()).unwrap();
    let clip = a.project.video_clip_of(video).unwrap();
    check(&mut a, &[clip]);
    assert!(a.library_copy());
    // into a project holding the same movie already: the clip comes, the movie doesn't
    let mut b = editor("Target");
    b.import_video("beach.mov", b"movie".to_vec(), facts()).unwrap();
    let (videos, sounds) = (b.project.videos.len(), b.project.sounds.len());
    let had: Vec<Id> = b.project.symbols.iter().map(|s| s.clip.id).collect();
    b.clipboard = a.clipboard.clone();
    assert!(b.library_paste());
    assert_eq!((b.project.videos.len(), b.project.sounds.len()), (videos, sounds));
    let own = b.project.videos[0].id;
    let pasted = b.project.symbols.iter().find(|s| !had.contains(&s.clip.id)).unwrap();
    assert!(pasted.clip.layers.iter().any(|r| r.video == Some(own)), "the pasted clip shows the project's own video");
    // into one without it: it comes along once
    let mut c = editor("Other");
    c.clipboard = a.clipboard.clone();
    assert!(c.library_paste());
    assert_eq!(c.project.videos.len(), 1);
}

#[test]
fn paste_on_the_stage_puts_each_picked_clip_on_a_new_row() {
    let (mut a, _, walk, sky, _) = source();
    check(&mut a, &[walk, sky]);
    assert!(a.library_copy());
    let mut b = editor("Target");
    b.clipboard = a.clipboard.clone();
    let rows = b.clip().unwrap().layers.len();
    // the keyboard's Paste on the stage
    assert!(b.paste());
    let names: Vec<String> = b.clip().unwrap().layers.iter().map(|r| r.name.clone()).collect();
    assert_eq!(names.len(), rows + 2, "{names:?}");
    assert!(names.contains(&"Walk".to_owned()) && names.contains(&"Sky".to_owned()), "{names:?}");
}

#[test]
fn a_video_is_cut_with_its_own_clip_and_sound_and_refused_while_on_the_stage() {
    let facts = MovieFacts { size: (32, 18), fps: 24.0, duration: 1.0, sound: true };
    let mut a = editor("Source");
    let video = a.library_add_video("beach.mov", b"movie".to_vec(), facts).unwrap();
    let clip = a.project.video_clip_of(video).unwrap();
    let sound = a.project.video_sound(video).unwrap().id;
    // the Videos tab's video checked alone: its clip and sound are part of it, shown nowhere
    check(&mut a, &[video]);
    assert_eq!(a.library_cut(), Ok(()));
    assert!(a.project.video(video).is_none() && a.project.symbol(clip).is_none());
    assert!(a.project.sounds.iter().all(|s| s.id != sound));
    // pasted elsewhere it comes alone, and put in it gets a clip and its sound again
    let mut b = editor("Target");
    b.clipboard = a.clipboard.clone();
    assert!(b.library_paste());
    assert_eq!(b.project.videos.len(), 1);
    let pasted = b.project.videos[0].id;
    assert!(b.insert_video(pasted));
    assert!(b.project.video_clip_of(pasted).is_some() && b.project.video_sound(pasted).is_some());
    assert_eq!(b.project.sounds.len(), 1);
    // one undo brings the three back
    assert!(a.undo());
    assert!(a.project.video(video).is_some() && a.project.symbol(clip).is_some());
    assert_eq!(a.project.video_sound(video).map(|s| s.id), Some(sound));
    // on the stage it is in use
    assert!(a.insert_video(video));
    check(&mut a, &[video]);
    assert_eq!(a.library_cut(), Err(IN_USE.to_owned()));
    assert!(a.project.video(video).is_some());
}
