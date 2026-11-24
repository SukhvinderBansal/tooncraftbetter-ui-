use super::*;
use crate::export::psd::tests::{File, read};
use crate::project::Project;
use crate::transform::Transform;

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
    let bytes = frame_psd(clip, &FileIds::default(), 1, (20, 10), settings, &[0; 20 * 10 * 4], "Test", 2048);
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

/// Whether `data` holds `key` as a descriptor's key (a zero length and four letters, or its length
/// and letters).
fn has_key(data: &[u8], key: &str) -> bool {
    let mut k = if key.len() == 4 { vec![0; 4] } else { (key.len() as u32).to_be_bytes().to_vec() };
    k.extend_from_slice(key.as_bytes());
    data.windows(k.len()).any(|w| w == k)
}

#[test]
fn a_frame_animation_has_a_closed_folder_a_frame_the_last_on_top_and_shown() {
    // one row drawn on frames 1 and 2 (two drawings), exported as frames 1 to 3
    let mut p = Project::new("t", 20, 10, 24);
    let mut clip = p.scenes[0].clone();
    clip.layers[0].drawings[0].layers[0].pixels.paste(2, 2, 2, 2, &RED.repeat(4));
    let mut second = p.new_drawing(2, 2);
    second.layers[0].pixels.paste(12, 2, 2, 2, &RED.repeat(4));
    clip.layers[0].drawings.push(second);
    let frames: Vec<(Clip, u32)> = (1..=3).map(|f| (clip.clone(), f)).collect();
    let bytes = frames_psd(&frames, &FileIds::default(), 24, (20, 10), PsdSettings::default(), &[0; 800], "Test", 2048);
    let f = read(&bytes);
    // the frame animation's resource: three frames of 4 hundredths, the last active
    let anim = &f.resources.iter().find(|(id, _)| *id == 4000).unwrap().1;
    assert_eq!(&anim[..8], b"maniIRFR");
    assert!(anim.windows(8).any(|w| w == b"8BIMAnDs") && anim.windows(8).any(|w| w == b"8BIMRoll"));
    for k in ["FrIn", "FrID", "FrDl", "FrGA", "FSts", "AFrm", "FsFr"] {
        assert!(has_key(anim, k), "{k}");
    }
    let delay = anim.windows(8).position(|w| w == [0, 0, 0, 0, b'F', b'r', b'D', b'l']).unwrap();
    assert_eq!(&anim[delay + 8..delay + 16], b"long\0\0\0\x04");
    // bottom first: frame 1's records (hidden), then frame 2's, then frame 3's on top (shown)
    let names: Vec<&str> = f.records.iter().map(|r| r.name.as_str()).collect();
    let per_frame = ["</Group Layer>", "Background", "Layer 1"];
    assert_eq!(names.len(), 3 * (per_frame.len() + 1));
    for (k, frame) in names.chunks(per_frame.len() + 1).enumerate() {
        assert_eq!(&frame[..3], per_frame);
        assert_eq!(frame[3], format!("Frame {}", k + 1));
    }
    let last = f.records.len() - 1;
    for (i, r) in f.records.iter().enumerate() {
        assert_eq!(r.flags & 2 == 0, i > last - 4, "{} shown only on the last frame", r.name);
        let shmd = r.block(b"shmd").unwrap();
        assert_eq!(&shmd[4..12], b"8BIMmlst");
        assert!(has_key(shmd, "LaID") && has_key(shmd, "LaSt") && has_key(shmd, "FrLs"));
    }
    // the frame folders closed, in Normal
    let folder = f.records.last().unwrap();
    assert_eq!((&folder.block(b"lsct").unwrap()[..12], &folder.blend), (&b"\0\0\0\x028BIMnorm"[..], b"norm"));
    // each frame's own drawing: frame 1 the left block, frames 2 and 3 the right one
    let layer = |k: usize| &f.records[k * 4 + 2];
    assert_eq!((layer(0).rect, layer(1).rect, layer(2).rect), ([2, 2, 4, 4], [12, 2, 14, 4], [12, 2, 14, 4]));
}

#[test]
fn a_video_timeline_has_a_row_of_clips_a_row_each_drawing_lasting_its_frames() {
    // one row: a drawing on frames 1 and 2, then one of two layers on frames 3 to 5
    let mut p = Project::new("t", 20, 10, 24);
    let mut clip = p.scenes[0].clone();
    clip.layers[0].name = "Walk".to_owned();
    clip.layers[0].drawings[0].length = 2;
    clip.layers[0].drawings[0].layers[0].pixels.paste(2, 2, 2, 2, &RED.repeat(4));
    let mut second = p.new_drawing(3, 3);
    let mut top = p.new_drawing_layer("Top");
    top.pixels.paste(12, 2, 2, 2, &RED.repeat(4));
    second.layers.insert(0, top);
    second.layers[1].pixels.paste(6, 6, 1, 1, &RED);
    clip.layers[0].drawings.push(second);
    let bytes =
        video_psd(&[(clip, 0)], &FileIds::default(), 5, 24, (20, 10), PsdSettings::default(), &[0; 800], "Test", 2048);
    let f = read(&bytes);
    let ids: Vec<u16> = f.resources.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, [1057, 1005, 1075, 1078, 1044]);
    let timeline = &f.resources[2].1;
    assert_eq!(&timeline[..4], &16u32.to_be_bytes());
    for k in ["frameStep", "frameRate", "duration", "workOutTime", "globalTrackList", "hasMotion"] {
        assert!(has_key(timeline, k), "{k}");
    }
    // bottom first: the paper, the row's end, the first drawing, the second (laid together,
    // unnamed), the row's start: a row of clips (sub-kind 1), open
    let names: Vec<&str> = f.records.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Background", "</Group Layer>", "Layer 1", "", "Walk"]);
    let row = &f.records[4];
    assert_eq!(&row.block(b"lsct").unwrap()[..16], b"\0\0\0\x018BIMpass\0\0\0\x01");
    // the second drawing: both its layers in one picture
    assert_eq!(f.records[3].rect, [6, 2, 14, 7]);
    // each lasting its frames: the second from frame 2 (from 0) for 3, as hundredths of 2400
    let span = |r: &crate::export::psd::tests::Rec| {
        let shmd = r.block(b"shmd").unwrap();
        assert_eq!(&shmd[4..12], b"8BIMtmln");
        let at = shmd.windows(8).position(|w| w == b"\0\0\0\0Strt").unwrap();
        // Strt: an object (class null) of numerator and denominator
        let num = shmd.windows(9).skip(at).position(|w| w == b"numerator").unwrap() + at + 9 + 4;
        i32::from_be_bytes(shmd[num..num + 4].try_into().unwrap())
    };
    assert_eq!((span(&f.records[2]), span(&f.records[3]), span(&f.records[0])), (0, 200, 0));
}

#[test]
fn a_vector_layer_is_kept_as_a_closed_folder_of_its_shapes_unless_rasterized() {
    use crate::colour::Rgba;
    use crate::geom::Vec2;
    use crate::vector::{Paint, VectorShape};
    let mut p = Project::new("t", 20, 10, 24);
    let mut clip = p.scenes[0].clone();
    let mut v = p.new_vector_layer("Ink");
    let square = vec![Vec2::new(5.0, 2.0), Vec2::new(10.0, 2.0), Vec2::new(10.0, 7.0), Vec2::new(5.0, 7.0)];
    let mut outlined = VectorShape::filled(std::slice::from_ref(&square), Rgba::new(1.0, 0.0, 0.0, 1.0));
    outlined.fill = Paint::None;
    outlined.stroke = Paint::Colour(Rgba::new(0.0, 0.0, 1.0, 0.5));
    outlined.stroke_width = 3.0;
    let art = v.vector.as_mut().unwrap();
    art.shapes = vec![VectorShape::filled(&[square], Rgba::new(1.0, 0.0, 0.0, 1.0)), outlined];
    v.redraw();
    // moved right by 2: its paths with it
    v.transform.position.x += 2.0;
    clip.layers[0].drawings[0].layers = vec![v];
    let f = export(&clip, PsdSettings::default());
    // bottom first: the paper, the folder's end, the filled shape, the outlined one, the folder (named
    // after the row: the drawing's one layer)
    let names: Vec<&str> = f.records.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Background", "</Group Layer>", "Layer 1", "Layer 1", "Layer 1"]);
    let folder = &f.records[4];
    assert_eq!(&folder.block(b"lsct").unwrap()[..4], &[0, 0, 0, 2]);
    let [filled, outlined] = [&f.records[2], &f.records[3]];
    assert!(filled.channels.is_empty() && filled.rect == [0; 4]);
    // the path: version 3, the fill rule records, a closed part of four points, at fractions of the
    // canvas (x 7 of 20 = 0.35, y 2 of 10 = 0.2)
    let mask = filled.block(b"vmsk").unwrap();
    assert_eq!(&mask[..8], &[0, 0, 0, 3, 0, 0, 0, 0]);
    let record = |k: usize| &mask[8 + 26 * k..8 + 26 * (k + 1)];
    assert_eq!((&record(0)[..2], &record(1)[..2]), (&[0, 6][..], &[0, 8][..]));
    assert_eq!(&record(2)[..4], &[0, 0, 0, 4]);
    let anchor = record(3);
    let fixed = |at: usize| i32::from_be_bytes(anchor[at..at + 4].try_into().unwrap()) as f64 / 16_777_216.0;
    assert_eq!(&anchor[..2], &[0, 2]);
    assert!((fixed(10) - 0.2).abs() < 1e-6 && (fixed(14) - 0.35).abs() < 1e-6);
    // the fill's colour; the stroke style: no stroke for the filled, a half-blue stroke 3 wide for
    // the outlined, its fill off
    let soco = filled.block(b"SoCo").unwrap();
    assert!(soco.windows(4).any(|w| w == b"RGBC"));
    let vstk = |r: &crate::export::psd::tests::Rec| r.block(b"vstk").unwrap().to_vec();
    let enabled = |d: &[u8], k: &str| {
        let at = d.windows(k.len()).position(|w| w == k.as_bytes()).unwrap() + k.len();
        assert_eq!(&d[at..at + 4], b"bool");
        d[at + 4] == 1
    };
    let (a, b) = (vstk(filled), vstk(outlined));
    assert_eq!((enabled(&a, "strokeEnabled"), enabled(&a, "fillEnabled")), (false, true));
    assert_eq!((enabled(&b, "strokeEnabled"), enabled(&b, "fillEnabled")), (true, false));
    let width = b.windows(20).position(|w| w == b"strokeStyleLineWidth").unwrap() + 20;
    assert_eq!(&b[width..width + 8], b"UntF#Pxl");
    assert_eq!(f64::from_be_bytes(b[width + 8..width + 16].try_into().unwrap()), 3.0);
    // rasterized: one layer of pixels
    let flat = export(&clip, PsdSettings { rasterize_vectors: true, ..PsdSettings::default() });
    assert_eq!(flat.records.len(), 2);
    assert_eq!(flat.records[1].pixel(9, 4), RED);
}

#[test]
fn a_video_clips_video_and_sound_rows_and_a_camera_leave_nothing() {
    // a video's own clip: its video row over its sound row, a hidden camera and a picture row
    let mut p = Project::new("t", 20, 10, 24);
    let id = p.add_video("beach", std::sync::Arc::new(Vec::new()), (20, 10), 24.0, 1.0).unwrap();
    let clip_id = p.new_video_clip(id, true).unwrap();
    let mut clip = p.symbol(clip_id).unwrap().clip.clone();
    // the video row's picture as the deck gives it
    clip.layers[0].drawings[0].layers[0].pixels.paste(0, 0, 2, 2, &RED.repeat(4));
    let mut camera = p.new_camera_row((20, 10));
    camera.visible = false;
    clip.layers.insert(0, camera);
    let mut a = p.new_animation_layer("A");
    a.drawings[0].layers[0].pixels.paste(2, 2, 2, 2, &RED.repeat(4));
    clip.layers.insert(0, a);
    let names: Vec<&str> = clip.layers.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["A", "Camera", "Video", "Audio"]);
    for f in [
        read(&frame_psd(&clip, &FileIds::default(), 1, (20, 10), PsdSettings::default(), &[0; 800], "Test", 2048)),
        read(&video_psd(
            &[(clip.clone(), 0)],
            &FileIds::default(),
            24,
            24,
            (20, 10),
            PsdSettings::default(),
            &[0; 800],
            "Test",
            2048,
        )),
    ] {
        // the paper (hidden in a video's clip) and A alone
        let n: Vec<&str> =
            f.records.iter().map(|r| r.name.as_str()).filter(|n| !n.is_empty() && !n.starts_with("</")).collect();
        assert!(n.first() == Some(&"Background") && n.last() == Some(&"A"), "{n:?}");
        assert!(!n.iter().any(|n| ["Video", "Audio", "Camera"].contains(n)), "{n:?}");
    }
}

#[test]
fn a_scene_with_a_camera_is_written_through_it_on_the_cameras_canvas() {
    // red on the canvas's left half, green on its right; a 10 x 10 camera over the right half
    let mut p = Project::new("t", 20, 10, 24);
    let mut clip = p.scenes[0].clone();
    let green = [0, 255, 0, 255];
    let px = &mut clip.layers[0].drawings[0].layers[0].pixels;
    px.paste(0, 0, 10, 10, &RED.repeat(100));
    px.paste(10, 0, 10, 10, &green.repeat(100));
    let mut camera = p.new_camera_row((20, 10));
    let c = crate::camera::Camera::new(10, 10);
    camera.camera = Some(c);
    camera.transform = c.placed_on((30, 10));
    clip.layers.insert(0, camera.clone());
    assert_eq!(psd_canvas(&clip, (20, 10)), (10, 10));
    let f = read(&frame_psd(&clip, &FileIds::default(), 1, (10, 10), PsdSettings::default(), &[0; 400], "Test", 2048));
    assert_eq!((f.width, f.height), (10, 10));
    let layer = f.records.iter().find(|r| r.name == "Layer 1").unwrap();
    // what the camera frames: green, over the camera's whole picture
    assert_eq!((layer.rect, layer.pixel(0, 0), layer.pixel(9, 9)), ([0, 0, 10, 10], green, green));
    // turned a half turn over the canvas's middle (20 x 10): the halves change places
    let c = crate::camera::Camera::new(20, 10);
    camera.camera = Some(c);
    camera.transform = Transform { rotation: std::f32::consts::PI, ..c.placed_on((20, 10)) };
    clip.layers[0] = camera;
    assert_eq!(psd_canvas(&clip, (20, 10)), (20, 10));
    let f = read(&frame_psd(&clip, &FileIds::default(), 1, (20, 10), PsdSettings::default(), &[0; 800], "Test", 2048));
    let layer = f.records.iter().find(|r| r.name == "Layer 1").unwrap();
    assert_eq!((layer.pixel(2, 5), layer.pixel(17, 5)), (green, RED));
    // no camera: the canvas
    assert_eq!(psd_canvas(&p.scenes[0], (20, 10)), (20, 10));
}
