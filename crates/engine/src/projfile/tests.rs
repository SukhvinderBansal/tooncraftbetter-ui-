//! The project file read and written: round trips, the older JSON form, the layout written, and
//! damaged input refused without a panic.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use serde_json::{Value, json};

use super::sqlite::{self, Value as Cell};
use super::zip::{ZipReader, ZipWriter};
use super::*;
use crate::colour::Rgba;
use crate::onion::{OnionMode, OnionOrder};
use crate::playback::{Loop, LoopMode};
use crate::project::{Clip, Project};
use crate::raster::Raster;
use crate::texture;

/// Gives `read` the file `good` cut short at many lengths and with bytes changed at many places;
/// fails, naming the cases, if any of them panicked.
pub(crate) fn survives(name: &str, good: &[u8], read: impl Fn(&[u8])) {
    let n = good.len();
    assert!(n > 0, "{name}: no sample");
    let mut cases: Vec<(String, Vec<u8>)> = Vec::new();
    // cut short: every length near the start and the end, and others spread between
    let mut lengths: Vec<usize> =
        (0..n.min(64)).chain(n.saturating_sub(64)..n).chain((0..256).map(|i| i * n / 256)).collect();
    lengths.sort_unstable();
    lengths.dedup();
    for len in lengths {
        cases.push((format!("cut to {len} bytes"), good[..len].to_vec()));
    }
    // a byte changed: each of the first ones (headers), then places spread over the file
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for i in 0..384usize {
        let at = if i < 64 { i % n } else { (next() % n as u64) as usize };
        let mut bad = good.to_vec();
        bad[at] ^= match i % 4 {
            0 => 0xFF,
            1 => 0x80,
            2 => 0x01,
            _ => (next() as u8) | 1,
        };
        cases.push((format!("byte {at} changed"), bad));
    }
    // several at once
    for i in 0..48 {
        let mut bad = good.to_vec();
        for _ in 0..8 {
            let at = (next() % n as u64) as usize;
            bad[at] = next() as u8;
        }
        cases.push((format!("eight bytes changed ({i})"), bad));
    }
    let failed: Vec<&str> = cases
        .iter()
        .filter(|(_, bad)| catch_unwind(AssertUnwindSafe(|| read(bad))).is_err())
        .map(|c| c.0.as_str())
        .collect();
    assert!(failed.is_empty(), "{name}: panicked when {}", failed.join("; "));
}

/// Files by their path in the project folder.
struct MapSource(HashMap<String, Vec<u8>>);

impl Source for MapSource {
    fn file(&self, path: &str) -> Option<Vec<u8>> {
        self.0.get(path).cloned()
    }
}

/// A project file's files by their path in its folder, and the folder's name.
fn unpack(bytes: &[u8]) -> (String, HashMap<String, Vec<u8>>) {
    let zip = ZipReader::new(bytes).unwrap();
    let names: Vec<String> = zip.names().map(str::to_owned).collect();
    let folder = names[0].trim_end_matches('/').to_owned();
    let files = names
        .iter()
        .filter(|n| !n.ends_with('/'))
        .map(|n| (n[folder.len() + 1..].to_owned(), zip.read(n).unwrap()))
        .collect();
    (folder, files)
}

/// Premultiplied RGBA: a soft disc of `rgb` centred in `w` × `h`.
fn disc(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
    let (cx, cy, r) = (w as f32 / 2.0, h as f32 / 2.0, w.min(h) as f32 / 2.0);
    (0..h)
        .flat_map(|y| {
            (0..w).flat_map(move |x| {
                let d = ((x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy) / r).min(1.0);
                let a = ((1.0 - d) * 255.0).round() as u8;
                let m = |c: u8| (u16::from(c) * u16::from(a) / 255) as u8;
                [m(rgb[0]), m(rgb[1]), m(rgb[2]), a]
            })
        })
        .collect()
}

/// A small project with two scenes, rows that are hidden, locked and faint, drawings over several
/// frames, layers of their own, and pictures with soft edges.
pub(crate) fn sample() -> (Project, EditState) {
    let mut p = Project::new("Walk Cycle", 160, 90, 12);
    {
        let scene = &mut p.scenes[0];
        scene.background = Rgba::new(0.2, 0.4, 0.6, 1.0);
    }
    // the first row: two drawings, the first with two layers
    let mut d1 = p.new_drawing(1, 3);
    d1.layers[0].pixels.paste(10, 20, 30, 24, &disc(30, 24, [250, 20, 10]));
    let mut top = p.new_drawing_layer("Ink");
    top.pixels.paste(100, 50, 40, 40, &disc(40, 40, [5, 6, 200]));
    top.opacity = 0.5;
    top.locked = true;
    d1.layers.insert(0, top);
    let mut d2 = p.new_drawing(5, 2);
    d2.layers[0].pixels.paste(150, 80, 20, 20, &disc(20, 20, [0, 200, 0]));
    d2.layers[0].visible = false;
    let row = &mut p.scenes[0].layers[0];
    row.name = "Body".into();
    row.drawings = vec![d1, d2];
    row.onion_skin = true;
    // a second row above it, hidden, locked and faint, with an empty drawing
    let mut upper = p.new_animation_layer("Shadow");
    upper.visible = false;
    upper.locked = true;
    upper.opacity = 0.25;
    p.scenes[0].layers.insert(0, upper);
    // a second scene with its paper hidden
    let mut s2 = p.new_scene("Close-up", 30);
    s2.background_visible = false;
    s2.layers[0].drawings[0].layers[0].pixels.paste(0, 0, 160, 90, &disc(160, 90, [90, 80, 70]));
    p.scenes.push(s2);
    let mut state = EditState { scene: 0, frame: 2, layer: 1, drawing_layer: 1, ..EditState::default() };
    state.onion.before = 3;
    state.onion.after = 2;
    state.onion.mode = OnionMode::Frames;
    state.onion.order = OnionOrder::InFront;
    state.onion.tinted = false;
    state.onion.looped = true;
    state.onion.before_opacity = [0.9, 0.7, 0.5, 0.3, 0.1];
    state.onion.before_colour = Rgba::new(0.5, 0.25, 1.0, 1.0);
    state.onion_enabled = true;
    state.looping = Loop { enabled: true, start: Some(2), end: Some(6), mode: LoopMode::Boomerang };
    state.magnetic = false;
    state.keyframe_mode = true;
    (p, state)
}

/// What a project holds, without its ids: to compare a project with itself read back.
fn shape(p: &Project) -> Value {
    let scene = |c: &Clip| {
        json!({
            "name": c.name, "fps": c.fps,
            "paper": [c.background.r, c.background.g, c.background.b], "paper shows": c.background_visible,
            "rows": c.layers.iter().map(|r| json!({
                "name": r.name, "visible": r.visible, "locked": r.locked, "onion": r.onion_skin,
                "opacity": r.opacity,
                "drawings": r.drawings.iter().map(|d| json!({
                    "start": d.start, "length": d.length,
                    "layers": d.layers.iter().map(|l| json!({
                        "name": l.name, "visible": l.visible, "locked": l.locked, "opacity": l.opacity,
                        "painted": l.pixels.painted_bounds().width() > 0,
                    })).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })
    };
    json!({"name": p.name, "size": [p.width, p.height], "scenes": p.scenes.iter().map(scene).collect::<Vec<_>>()})
}

/// Every picture of a project, in order.
fn pictures(p: &Project) -> Vec<&Raster> {
    p.scenes
        .iter()
        .flat_map(|c| &c.layers)
        .flat_map(|r| &r.drawings)
        .flat_map(|d| &d.layers)
        .map(|l| &l.pixels)
        .collect()
}

/// The UUIDs of every object of a project, in order.
fn uuids(p: &Project) -> Vec<String> {
    let f = &p.file;
    let mut out = vec![f.project.clone()];
    for c in &p.scenes {
        out.push(f.uuid(Kind::Object, c.id));
        out.push(f.uuid(Kind::Background, c.id));
        for r in &c.layers {
            out.push(f.uuid(Kind::Object, r.id));
            for d in &r.drawings {
                out.push(f.uuid(Kind::Object, d.id));
                for l in &d.layers {
                    out.push(f.uuid(Kind::Object, l.id));
                    if !l.pixels.is_clear() {
                        out.push(f.uuid(Kind::Texture, l.id));
                    }
                }
            }
        }
    }
    out
}

const NOW: i64 = 1_763_028_000;

#[test]
fn a_project_round_trips_with_its_pictures_and_editor_state() {
    let (p, state) = sample();
    let bytes = write(&p, &state, NOW).unwrap();
    let back = read(&bytes).unwrap();
    assert_eq!(shape(&back.project), shape(&p));
    assert_eq!(pictures(&back.project), pictures(&p));
    assert_eq!(back.state, state);
    assert!(back.skipped.is_empty(), "{:?}", back.skipped);
    // and once more, from what was read
    let again = read(&write(&back.project, &back.state, NOW + 60).unwrap()).unwrap();
    assert_eq!(shape(&again.project), shape(&p));
    assert_eq!(pictures(&again.project), pictures(&p));
    assert_eq!(again.state, state);
}

#[test]
fn uuids_stay_the_same_across_reading_and_writing() {
    let (p, state) = sample();
    let first = read(&write(&p, &state, NOW).unwrap()).unwrap();
    assert_eq!(uuids(&first.project), uuids(&p));
    // saving twice gives new objects the same UUIDs, and reading keeps them
    let mut edited = first.project.clone();
    let extra = edited.new_drawing(9, 1);
    edited.scenes[0].layers[1].drawings.push(extra);
    let twice = (write(&edited, &state, NOW).unwrap(), write(&edited, &state, NOW).unwrap());
    assert_eq!(twice.0, twice.1);
    let second = read(&twice.0).unwrap();
    assert_eq!(uuids(&second.project), uuids(&edited));
    assert_eq!(second.project.file.created.as_deref(), Some("2025-11-13T10:00:00Z"));
    // a project's UUID is its folder's name
    assert_eq!(unpack(&twice.0).0, p.file.project);
}

#[test]
fn the_file_holds_one_folder_of_databases_pictures_and_thumbnails() {
    let (p, state) = sample();
    let bytes = write(&p, &state, NOW).unwrap();
    let zip = ZipReader::new(&bytes).unwrap();
    let names: Vec<&str> = zip.names().collect();
    let folder = format!("{}/", p.file.project);
    assert!(names.iter().all(|n| n.starts_with(&folder)), "{names:?}");
    for sub in ["", "Animations/", "Textures/", "Thumbnails/", "Audio/", "Videos/"] {
        assert!(names.contains(&format!("{folder}{sub}").as_str()), "{sub}");
    }
    let (_, files) = unpack(&bytes);
    let scenes: Vec<String> = p.scenes.iter().map(|c| p.file.uuid(Kind::Object, c.id)).collect();
    // the project database
    let data = &files["data"];
    let db = sqlite::open(data).unwrap();
    let get = |table: &str| db.table(table).unwrap();
    let meta_i = get("meta_i");
    assert_eq!(
        meta_i.rows,
        vec![vec![Cell::Text("v".into()), Cell::Int(1)], vec![Cell::Text("sv".into()), Cell::Int(2)]]
    );
    let meta_d = get("meta_d");
    let blob = |key: &str| -> Value {
        let row = meta_d.rows.iter().find(|r| r[0] == Cell::Text(key.into())).unwrap();
        serde_json::from_slice(row[1].as_bytes().unwrap()).unwrap()
    };
    let me = blob("me");
    assert_eq!(me["v"], 1);
    assert_eq!(me["id"], json!(p.file.project));
    assert_eq!(me["na"], "Walk Cycle");
    assert_eq!(me["re"], json!({"w": 160, "h": 90}));
    assert_eq!(me["fr"], 12);
    assert_eq!(me["tC"], json!(scenes[0]));
    assert_eq!(me["cD"], "2025-11-13T10:00:00Z");
    let es = blob("eS");
    assert_eq!(es["v"], 4);
    assert_eq!(es["oS"]["v"], 3);
    assert_eq!(es["lo"], json!({"v": 1, "s": 2, "e": 6, "en": true, "md": 1}));
    assert_eq!(blob("oR")["tSD"], json!([]));
    let scene_rows = get("scenes");
    assert_eq!(scene_rows.rows.len(), 2);
    assert_eq!(scene_rows.get(&scene_rows.rows[1], "index"), Some(&Cell::Int(1)));
    assert_eq!(get("res_anim_clips").rows.len(), 2);
    assert!(get("res_video_clips").rows.is_empty() && get("res_audio_clips").rows.is_empty());
    assert!(get("res_shared_owners").rows.is_empty());
    // one picture for each painted layer, cropped, its file beside
    let shared = get("res_shared_textures");
    assert_eq!(shared.rows.len(), 4);
    for row in &shared.rows {
        let tex = shared.get(row, "textureId").and_then(Cell::as_text).unwrap();
        let t = texture::decode(&files[&format!("Textures/{tex}")]).unwrap();
        let w = shared.get(row, "w").and_then(Cell::as_int).unwrap();
        assert_eq!(i64::from(t.width), w);
        assert_eq!(shared.get(row, "width"), shared.get(row, "w"));
        assert_eq!(shared.get(row, "ownerType"), Some(&Cell::Int(1)));
    }
    // the red disc: cropped to its painted part, its pixels blue, green, red, alpha
    let owner = p.file.uuid(Kind::Object, p.scenes[0].layers[1].drawings[0].layers[1].id);
    let red = shared.rows.iter().find(|r| shared.get(r, "ownerId") == Some(&Cell::Text(owner.clone()))).unwrap();
    let painted = p.scenes[0].layers[1].drawings[0].layers[1].pixels.painted_bounds();
    assert_eq!(shared.get(red, "x"), Some(&Cell::Int(i64::from(painted.x0))));
    assert_eq!(shared.get(red, "y"), Some(&Cell::Int(i64::from(painted.y0))));
    let tex = shared.get(red, "textureId").and_then(Cell::as_text).unwrap();
    let t = texture::decode(&files[&format!("Textures/{tex}")]).unwrap();
    let centre = ((t.height as usize / 2) * t.width as usize + t.width as usize / 2) * 4;
    let px = &t.pixels[centre..centre + 4];
    assert!(px[2] > 200 && px[0] < 20 && px[3] > 200, "{px:?}");
    // a scene database, its layers bottom first
    let anim = sqlite::open(&files[&format!("Animations/{}.tsanim", scenes[0])]).unwrap();
    let clip_row = anim.table("animationClip").unwrap();
    let clip: Value = serde_json::from_slice(clip_row.rows[0][1].as_bytes().unwrap()).unwrap();
    assert_eq!(clip["v"], 5);
    assert_eq!(clip["fr"], 12);
    assert_eq!(clip["tF"], 1);
    let order: Vec<&str> = clip["lO"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    let rows = &p.scenes[0].layers;
    assert_eq!(
        order,
        [
            p.file.uuid(Kind::Background, p.scenes[0].id).as_str(),
            p.file.uuid(Kind::Object, rows[1].id).as_str(),
            p.file.uuid(Kind::Object, rows[0].id).as_str()
        ]
    );
    let layers = anim.table("layers").unwrap();
    let kinds: Vec<i64> = layers.rows.iter().map(|r| r[1].as_int().unwrap()).collect();
    assert_eq!(kinds, [11, 10, 0, 0, 0, 10, 0]);
    let drawings = anim.table("drawings").unwrap();
    let first: Value = serde_json::from_slice(drawings.rows[0][1].as_bytes().unwrap()).unwrap();
    assert_eq!((first["s"].as_i64(), first["e"].as_i64()), (Some(1), Some(3)));
    assert_eq!(first["ly"].as_array().unwrap().len(), 2);
    // thumbnails: the long side 600
    let png = &files[&format!("Thumbnails/{}.png", scenes[0])];
    assert_eq!(&png[12..16], b"IHDR");
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 600);
    assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 337);
}

#[test]
fn thumbnails_fit_the_long_side_into_600() {
    use super::write::thumbnail_size;
    assert_eq!(thumbnail_size(1920, 1080), (600, 337));
    assert_eq!(thumbnail_size(350, 250), (600, 428));
    assert_eq!(thumbnail_size(850, 1200), (425, 600));
    assert_eq!(thumbnail_size(256, 256), (600, 600));
}

#[test]
fn a_zip64_archive_or_a_folder_reads_the_same() {
    let (p, state) = sample();
    let bytes = write(&p, &state, NOW).unwrap();
    let (folder, files) = unpack(&bytes);
    let mut repacked = ZipWriter::new(NOW).always_zip64();
    // other order, no folder entries, a stray side folder first
    repacked.file("__MACOSX/._data", b"junk");
    let mut paths: Vec<&String> = files.keys().collect();
    paths.sort_unstable_by(|a, b| b.cmp(a));
    for path in paths {
        repacked.file(&format!("{folder}/{path}"), &files[path]);
    }
    let back = read(&repacked.finish()).unwrap();
    assert_eq!(shape(&back.project), shape(&p));
    assert_eq!(pictures(&back.project), pictures(&p));
    // unpacked into a folder
    let dir = std::env::temp_dir().join(format!("tooncraft-projfile-{}", std::process::id()));
    let root = dir.join(&folder);
    for (path, data) in &files {
        let at = root.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, data).unwrap();
    }
    let from_folder = read_folder(&root);
    let not_one = read_folder(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    let from_folder = from_folder.unwrap();
    assert_eq!(shape(&from_folder.project), shape(&p));
    assert_eq!(pictures(&from_folder.project), pictures(&p));
    assert!(matches!(not_one, Err(Error::NotAProject(_))));
}

/// The files of a project in the older form, all JSON: a 64 × 48 scene with a background, a
/// group holding a row, a row with a drawing of a moved pixel layer under a text layer, and a
/// sound row.
fn older_project() -> HashMap<String, Vec<u8>> {
    let (p, s, bg, group, row, inner, sound) = ("PROJ-1", "SCENE-1", "BG-1", "GRP-1", "ROW-1", "ROW-2", "ROW-3");
    let (d1, d2, d3, pix, txt, pix2) = ("DRW-1", "DRW-2", "DRW-3", "PIX-1", "TXT-1", "PIX-2");
    let channel = |v: Value| json!({"v": 1, "k": [{"v": 1, "f": 0, "vl": v, "e": {"md": 2, "tp": 0}}]});
    let base = |id: &str, name: &str, drawing: Option<&str>| {
        json!({"V": 2, "Id": id, "Na": name, "Vi": true, "Lo": false, "DI": drawing,
               "MD": {"v": 1, "cl": false, "hM": false, "iv": false}, "LD": "2022-03-30T19:04:16Z"})
    };
    let merge = |mut a: Value, b: Value| {
        a.as_object_mut().unwrap().extend(b.as_object().unwrap().clone());
        a
    };
    let position = |v: f64| channel(json!({"v": 1, "vl": v, "i": 0, "o": 0}));
    // pivot (20, 15), position (25, 13): the picture shows 5 right and 2 up of its area
    let transform = json!({"v": 1, "pX": position(25.0), "pY": position(13.0), "r": channel(json!(0)),
        "sX": channel(json!(1)), "sY": channel(json!(1)), "pi": [20, 15], "aU": true});
    let data = json!({
        "v": 2, "id": p, "na": "Old Project", "re": {"w": 64, "h": 48}, "fr": 24,
        "cD": "2022-03-29T20:20:02Z", "oD": "2022-05-01T08:42:16Z",
        "sc": [{"v": 1, "id": s}],
        "tC": {"v": 1, "id": s},
        "rs": {"v": 2, "an": [{"v": 1, "id": s}, {"v": 1, "id": "SYMBOL-1"}], "vi": [], "au": [], "tO": [],
            "tx": [{"v": 1, "id": "TEX-1", "sz": {"x": 4, "y": 2}}, {"v": 1, "id": "TEX-GONE", "sz": {"x": 1, "y": 1}}],
            "sT": [{"v": 1, "t": 1, "l": pix}, {"v": 1, "tx": {"v": 1, "id": "TEX-1", "sz": {"x": 4, "y": 2}},
                    "cA": {"o": {"x": 10, "y": 20}, "s": {"x": 4, "y": 2}}},
                   {"v": 1, "t": 1, "l": pix2}, {"v": 1, "tx": {"v": 1, "id": "TEX-GONE", "sz": {"x": 1, "y": 1}},
                    "cA": {"o": {"x": 0, "y": 0}, "s": {"x": 1, "y": 1}}}],
            "dRI": [], "txD": [], "anD": [], "viD": [], "auD": []},
        "eS": {"v": 4, "cF": 3, "sC": s, "sAL": inner, "sCL": pix, "sD": d1,
            "oS": {"v": 1, "b": 2, "a": 4, "bC": {"r": 1, "g": 0, "b": 0}, "aC": {"r": 0, "g": 0, "b": 1}},
            "lo": {"v": 1, "s": 1, "e": null, "en": true, "md": 0}, "oSE": true, "tM": 0, "sFW": 30,
            "cTH": null, "mT": true, "sP": [], "cAG": [], "cCG": [], "ssAL": [], "ssCL": [], "ssAD": [],
            "hP": [row, []], "eP": []},
    });
    let clip = json!({
        "v": 3, "id": s, "na": "Opening", "re": {"w": 64, "h": 48}, "fr": 12, "tF": 1,
        "cD": "2022-03-29T20:20:02Z", "lMD": "2022-04-09T12:16:38Z", "tH": {"v": 1, "r": [], "c": []}, "cL": null,
        "lO": [bg, row, group, sound],
        "ly": [
            {"v": 1, "t": 11, "l": merge(base(bg, "Background", None),
                json!({"v": 1, "co": channel(json!({"r": 0.4901960790157318, "g": 0.5, "b": 1})), "if": false, "iS": false}))},
            {"v": 1, "t": 10, "l": merge(base(row, "Body", None),
                json!({"v": 1, "iA": false, "mu": false, "op": 1, "bM": 200, "oS": true, "dr": [d1]}))},
            {"v": 1, "t": 5, "l": merge(base(group, "Group", None),
                json!({"v": 1, "op": channel(json!(0.5)), "bM": 200, "ch": [inner]}))},
            {"v": 1, "t": 10, "l": merge(base(inner, "Inside", None),
                json!({"v": 1, "iA": false, "mu": false, "op": 0.8, "bM": 200, "oS": false, "dr": [d3, d2]}))},
            {"v": 1, "t": 10, "l": merge(base(sound, "Audio", None),
                json!({"v": 1, "iA": true, "mu": false, "op": 1, "bM": 200, "oS": false, "dr": []}))},
            {"v": 1, "t": 0, "l": merge(base(pix, "Paint", Some(d1)),
                json!({"v": 2, "op": channel(json!(0.75)), "bM": 0, "tf": transform, "lMD": "2022-04-01T16:37:30Z"}))},
            {"v": 1, "t": 2, "l": merge(base(txt, "Words", Some(d1)), json!({"v": 3, "t": "Hello"}))},
            {"v": 1, "t": 0, "l": merge(base(pix2, "Lost", Some(d2)), json!({"v": 2, "op": channel(json!(1)), "bM": 3}))},
        ],
        "dr": [
            {"v": 2, "id": d1, "l": row, "s": 1, "e": 4, "ly": [pix, txt]},
            {"v": 2, "id": d2, "l": inner, "s": 2, "e": 2, "ly": [pix2]},
            {"v": 2, "id": d3, "l": inner, "s": 5, "e": 9, "ly": []},
        ],
    });
    // a 4 × 2 picture: red, green, blue, white over the top row; half-clear grey below
    let bgra: Vec<u8> = [[0, 0, 255, 255], [0, 255, 0, 255], [255, 0, 0, 255], [255, 255, 255, 255]]
        .into_iter()
        .chain([[64, 64, 64, 128]; 4])
        .flatten()
        .collect();
    let tex = texture::encode(&texture::Texture { width: 4, height: 2, pixels: bgra }).unwrap();
    HashMap::from([
        ("data".to_owned(), serde_json::to_vec(&data).unwrap()),
        (format!("Animations/{s}.tsanim"), serde_json::to_vec(&clip).unwrap()),
        ("Textures/TEX-1".to_owned(), tex),
    ])
}

#[test]
fn an_older_json_project_reads_with_what_it_has_and_says_what_it_left_out() {
    let files = older_project();
    let o = read::project(&MapSource(files.clone())).unwrap();
    let p = &o.project;
    assert_eq!((p.name.as_str(), p.width, p.height), ("Old Project", 64, 48));
    assert_eq!(p.file.project, "PROJ-1");
    assert_eq!(p.file.created.as_deref(), Some("2022-03-29T20:20:02Z"));
    assert_eq!(p.scenes.len(), 1);
    let c = &p.scenes[0];
    assert_eq!((c.name.as_str(), c.fps), ("Opening", 12));
    assert_eq!(c.background, Rgba::new(0.49019608, 0.5, 1.0, 1.0));
    assert!(c.background_visible);
    // top first: the group's row (faded by it), then the bottom row; the sound row left out
    let names: Vec<&str> = c.layers.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Inside", "Body"]);
    assert!((c.layers[0].opacity - 0.4).abs() < 1e-6);
    assert!(c.layers[1].onion_skin && !c.layers[0].onion_skin);
    // drawings in order, whatever order the row lists them in
    let spans: Vec<(u32, u32)> = c.layers[0].drawings.iter().map(|d| (d.start, d.length)).collect();
    assert_eq!(spans, [(2, 1), (5, 5)]);
    // a drawing left with no layer it can hold gets an empty one
    assert_eq!(c.layers[0].drawings[1].layers.len(), 1);
    assert!(c.layers[0].drawings[1].is_clear());
    let body = &c.layers[1].drawings[0];
    assert_eq!((body.start, body.length, body.layers.len()), (1, 4, 1));
    let paint = &body.layers[0];
    assert_eq!((paint.name.as_str(), paint.opacity), ("Paint", 0.75));
    // the picture at its area moved by its transform, red first, its colours turned to ours
    assert_eq!(paint.pixels.pixel(15, 18), [255, 0, 0, 255]);
    assert_eq!(paint.pixels.pixel(16, 18), [0, 255, 0, 255]);
    assert_eq!(paint.pixels.pixel(17, 18), [0, 0, 255, 255]);
    assert_eq!(paint.pixels.pixel(18, 19), [64, 64, 64, 128]);
    assert_eq!(paint.pixels.painted_bounds(), crate::geom::IRect::new(15, 18, 19, 20));
    // the editor's state
    let st = &o.state;
    assert_eq!((st.scene, st.frame, st.layer, st.drawing_layer), (0, 3, 0, 0));
    assert_eq!((st.onion.before, st.onion.after), (2, 4));
    assert_eq!(st.onion.before_colour, Rgba::new(1.0, 0.0, 0.0, 1.0));
    assert!(st.onion_enabled && st.magnetic && !st.keyframe_mode);
    assert_eq!(st.looping, Loop { enabled: true, start: None, end: None, mode: LoopMode::Normal });
    // what was left out
    let skipped: HashMap<&str, usize> = o.skipped.iter().map(|(k, n)| (k.as_str(), *n)).collect();
    assert_eq!(skipped.get("text layer"), Some(&1));
    assert_eq!(skipped.get("sound row"), Some(&1));
    assert_eq!(skipped.get("missing picture"), Some(&1));
    assert_eq!(skipped.get("blend mode (drawn as normal)"), Some(&1));
    assert_eq!(skipped.get("group (its rows kept)"), Some(&1));
    assert_eq!(skipped.get("symbol (a scene of its own inside scenes)"), Some(&1));
    // written and read again, it keeps what it had and its UUIDs
    let again = read(&write(p, st, NOW).unwrap()).unwrap();
    assert_eq!(shape(&again.project), shape(p));
    assert_eq!(pictures(&again.project), pictures(p));
    assert_eq!(uuids(&again.project), uuids(p));
    assert!(uuids(p).contains(&"PIX-1".to_owned()) && uuids(p).contains(&"TEX-1".to_owned()));
}

#[test]
fn a_turned_layer_is_redrawn_where_it_shows() {
    let mut files = older_project();
    let mut clip: Value = serde_json::from_slice(&files["Animations/SCENE-1.tsanim"]).unwrap();
    // the paint layer turned half a turn round its pivot (20, 15), not moved
    let tf = &mut clip["ly"][5]["l"]["tf"];
    tf["pX"]["k"][0]["vl"]["vl"] = json!(20);
    tf["pY"]["k"][0]["vl"]["vl"] = json!(15);
    tf["r"]["k"][0]["vl"] = json!(std::f64::consts::PI);
    files.insert("Animations/SCENE-1.tsanim".into(), serde_json::to_vec(&clip).unwrap());
    let o = read::project(&MapSource(files)).unwrap();
    let paint = &o.project.scenes[0].layers[1].drawings[0].layers[0].pixels;
    // the area (10..14, 20..22) turned round (20, 15) lands on (26..30, 8..10), mirrored both ways
    assert_eq!(paint.painted_bounds(), crate::geom::IRect::new(26, 8, 30, 10));
    assert_eq!(paint.pixel(29, 9), [255, 0, 0, 255]);
    assert_eq!(paint.pixel(26, 9), [255, 255, 255, 255]);
    assert_eq!(paint.pixel(27, 8), [64, 64, 64, 128]);
}

#[test]
fn newer_versions_and_other_files_are_refused() {
    assert!(matches!(read(b"not a zip"), Err(Error::NotAProject(_))));
    let mut empty = ZipWriter::new(NOW);
    empty.file("P/readme.txt", b"hello");
    assert!(matches!(read(&empty.finish()), Err(Error::NotAProject(_))));
    let mut files = older_project();
    let mut data: Value = serde_json::from_slice(&files["data"]).unwrap();
    data["v"] = json!(9);
    files.insert("data".into(), serde_json::to_vec(&data).unwrap());
    assert!(matches!(read::project(&MapSource(files.clone())), Err(Error::Unsupported(_))));
    // a scene from a newer version, and nothing else to read
    data["v"] = json!(2);
    files.insert("data".into(), serde_json::to_vec(&data).unwrap());
    let mut clip: Value = serde_json::from_slice(&files["Animations/SCENE-1.tsanim"]).unwrap();
    clip["v"] = json!(6);
    files.insert("Animations/SCENE-1.tsanim".into(), serde_json::to_vec(&clip).unwrap());
    assert!(matches!(read::project(&MapSource(files.clone())), Err(Error::Unsupported(_))));
    files.remove("Animations/SCENE-1.tsanim");
    assert!(matches!(read::project(&MapSource(files)), Err(Error::Damaged(_))));
    // a project database from a newer version
    let (p, state) = sample();
    let (_, mut written) = unpack(&write(&p, &state, NOW).unwrap());
    let db = sqlitewrite::write(&[sqlitewrite::NewTable {
        name: "meta_i",
        columns: &[("key", "TEXT"), ("value", "INTEGER")],
        key: &[0],
        rows: vec![vec![Cell::Text("v".into()), Cell::Int(2)]],
    }]);
    written.insert("data".into(), db);
    assert!(matches!(read::project(&MapSource(written)), Err(Error::Unsupported(_))));
}

#[test]
fn damaged_files_are_refused_or_read_in_part_never_a_panic() {
    // a small project, so that each damaged copy reads quickly
    let mut p = Project::new("Tiny", 24, 16, 24);
    p.scenes[0].layers[0].drawings[0].layers[0].pixels.paste(2, 3, 8, 8, &disc(8, 8, [200, 100, 50]));
    let state = EditState::default();
    let bytes = write(&p, &state, NOW).unwrap();
    survives("project file", &bytes, |b| {
        let _ = read(b);
    });
    // each file inside, damaged alone (the archive's checks would catch it otherwise)
    let (_, files) = unpack(&bytes);
    for (path, good) in &files {
        if path.starts_with("Thumbnails/") {
            continue;
        }
        survives(path, good, |b| {
            let mut damaged = files.clone();
            damaged.insert(path.clone(), b.to_vec());
            let _ = read::project(&MapSource(damaged));
        });
    }
    // and the older form's
    let older = older_project();
    for (path, good) in &older {
        survives(path, good, |b| {
            let mut damaged = older.clone();
            damaged.insert(path.clone(), b.to_vec());
            let _ = read::project(&MapSource(damaged));
        });
    }
}

#[test]
fn file_names_lose_what_a_file_name_cannot_hold() {
    assert_eq!(file_name("My Animation"), "My Animation.tsproj");
    assert_eq!(file_name("a/b:c"), "a_b_c.tsproj");
    assert_eq!(file_name("///"), "_.tsproj");
    assert_eq!(file_name(""), "_.tsproj");
    assert_eq!(file_name("..hidden"), "_.tsproj");
}
