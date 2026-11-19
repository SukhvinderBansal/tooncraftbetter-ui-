use super::*;
use crate::export::psd::tests::{File, read};
use crate::project::Project;

const RED: [u8; 4] = [255, 0, 0, 255];

/// A scene 20 x 10: a group of rows G holding A (one layer, a red block at 2, 2); B at half opacity
/// with two layers, Ink (a block at 10, 5) over Paint; C, hidden, one layer.
fn scene() -> Clip {
    let mut p = Project::new("t", 20, 10, 24);
    let g = p.new_row_group("G");
    let mut a = p.new_animation_layer("A");
    a.depth = 1;
    a.drawings[0].layers[0].pixels.paste(2, 2, 2, 2, &RED.repeat(4));
    let mut b = p.new_animation_layer("B");
    b.opacity = 0.5;
    let mut ink = p.new_drawing_layer("Ink");
    ink.pixels.paste(10, 5, 1, 1, &RED);
    b.drawings[0].layers[0].name = "Paint".to_owned();
    b.drawings[0].layers.insert(0, ink);
    let mut c = p.new_animation_layer("C");
    c.visible = false;
    let mut clip = p.scenes[0].clone();
    clip.layers = vec![g, a, b, c];
    clip.settle_groups();
    clip
}

fn export(clip: &Clip, settings: PsdSettings) -> File {
    let bytes = frame_psd(clip, 1, (20, 10), settings, &[0; 20 * 10 * 4], "Test", 2048);
    // EXPORT_KEEP=<file> keeps the scene's PSD, to check with other programs
    if let Some(keep) = std::env::var_os("EXPORT_KEEP").filter(|_| settings == PsdSettings::default()) {
        std::fs::write(keep, &bytes).unwrap();
    }
    read(&bytes)
}

fn names(f: &File) -> Vec<&str> {
    f.records.iter().map(|r| r.name.as_str()).collect()
}

#[test]
fn rows_are_folders_only_when_they_must_be_and_a_lone_layer_takes_the_rows_name() {
    let f = export(&scene(), PsdSettings::default());
    // bottom first: the paper, C (hidden: a folder), B (half opacity: a folder), the group G
    // holding A's one layer named after A
    assert_eq!(
        names(&f),
        [
            "Background",
            "</Group Layer>",
            "Layer 1",
            "C",
            "</Group Layer>",
            "Paint",
            "Ink",
            "B",
            "</Group Layer>",
            "A",
            "G",
        ]
    );
    let r = |name: &str| f.records.iter().find(|r| r.name == name).unwrap();
    // C's folder hidden; B's at 127; G open, Pass Through
    assert_eq!(r("C").flags & 2, 2);
    assert_eq!(r("B").opacity, 127);
    assert_eq!((&r("G").blend, &r("G").block(b"lsct").unwrap()[..4]), (b"pass", &[0, 0, 0, 1][..]));
    // A's pixels where they are, Ink's one pixel
    assert_eq!((r("A").rect, r("A").pixel(3, 3)), ([2, 2, 4, 4], RED));
    assert_eq!(r("Ink").rect, [10, 5, 11, 6]);
    // the paper: white, shown
    assert_eq!((r("Background").pixel(0, 0), r("Background").flags & 2), ([255, 255, 255, 255], 0));
}

#[test]
fn every_row_a_folder_when_asked_its_layers_keeping_their_names() {
    let f = export(&scene(), PsdSettings { rows_as_folders: true, ..PsdSettings::default() });
    let n = names(&f);
    assert_eq!(&n[n.len() - 5..], ["</Group Layer>", "</Group Layer>", "Layer 1", "A", "G"]);
}

#[test]
fn layers_lie_where_their_transforms_put_them_with_their_modes_clipping_and_locks() {
    let mut clip = scene();
    {
        let l = &mut clip.layers[1].drawings[0].layers[0];
        l.transform.position.x += 5.0;
        l.blend = crate::blending::Blend::Mode(crate::brush::BlendMode::Screen);
        l.alpha_lock = true;
    }
    clip.layers[2].drawings[0].layers[0].masking.clipped = true;
    let f = export(&clip, PsdSettings::default());
    let r = |name: &str| f.records.iter().find(|r| r.name == name).unwrap();
    assert_eq!((r("A").rect, &r("A").blend, r("A").flags & 1), ([7, 2, 9, 4], b"scrn", 1));
    assert_eq!(r("Ink").clipping, 1);
}

#[test]
fn a_drawings_groups_are_folders_open_unless_folded() {
    let mut p = Project::new("t", 20, 10, 24);
    let mut clip = p.scenes[0].clone();
    let mut g = p.new_layer_group("Shapes");
    g.group = Some(crate::groups::Group { collapsed: true, ..Default::default() });
    let mut inside = p.new_drawing_layer("Inside");
    inside.depth = 1;
    let d = &mut clip.layers[0].drawings[0];
    d.layers.insert(0, inside);
    d.layers.insert(0, g);
    d.settle_groups();
    let f = export(&clip, PsdSettings::default());
    // the drawing has two top-level layers: each keeps its own name
    assert_eq!(names(&f), ["Background", "Layer 1", "</Group Layer>", "Inside", "Shapes"]);
    let shapes = f.records.last().unwrap();
    assert_eq!(&shapes.block(b"lsct").unwrap()[..4], &[0, 0, 0, 2]);
}

#[test]
fn effects_rasterized_make_a_row_one_layer_and_left_out_keep_it_as_it_is() {
    let mut p = Project::new("t", 20, 10, 24);
    let blur = crate::effects::Effect::new(p.new_id(), crate::effects::GAUSSIAN_BLUR);
    let mut clip = p.scenes[0].clone();
    clip.layers[0].name = "Soft".to_owned();
    clip.layers[0].drawings[0].layers[0].pixels.paste(8, 4, 2, 2, &RED.repeat(4));
    clip.layers[0].effects.push(blur);
    let left_out = export(&clip, PsdSettings::default());
    let sharp = &left_out.records[1];
    assert_eq!((sharp.name.as_str(), sharp.rect), ("Soft", [8, 4, 10, 6]));
    let rasterized = export(&clip, PsdSettings { rasterize_effects: true, ..PsdSettings::default() });
    assert_eq!(names(&rasterized), ["Background", "Soft"]);
    let soft = &rasterized.records[1];
    // blurred past the block
    assert!(soft.rect[0] < 8 && soft.rect[2] > 10);
}
