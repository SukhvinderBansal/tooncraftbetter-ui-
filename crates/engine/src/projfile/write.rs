//! Writing our model as a project file, in the database form: `data` and one database per scene,
//! each row's JSON with the current versions' keys, the pictures cropped to their painted part,
//! and a thumbnail of each scene's first frame.

use serde_json::{Map, Value, json};

use super::ids::{Kind, is_plain, random_uuid};
use super::json::{date, num, object};
use super::sqlite::Value as Cell;
use super::sqlitewrite::{self, NewTable};
use super::zip::ZipWriter;
use super::{EditState, Error, png};
use crate::colour::Rgba;
use crate::onion::{OnionMode, OnionOrder, OnionSkin};
use crate::playback::{Loop, LoopMode};
use crate::project::{AnimationLayer, Clip, DrawingLayer, Project};
use crate::texture::{self, Texture};

/// A thumbnail's long side.
pub const THUMBNAIL: u32 = 600;
/// The frame a scene's thumbnail shows.
const THUMBNAIL_FRAME: u32 = 1;

/// Everything a save writes beside the databases.
struct Files {
    /// Each painted layer's picture: its UUID and container.
    textures: Vec<(String, Vec<u8>)>,
    /// The project's rows of `res_shared_textures`.
    shared: Vec<Vec<Cell>>,
}

fn blob(v: &Value) -> Cell {
    Cell::Blob(serde_json::to_vec(v).unwrap_or_default())
}

fn text(s: &str) -> Cell {
    Cell::Text(s.to_owned())
}

/// A keyframed property holding `value` throughout: one key on the first frame.
fn constant(value: Value) -> Value {
    json!({"v": 1, "k": [{"v": 1, "f": 0, "vl": value, "e": {"md": 2, "tp": 0}}]})
}

fn rgb(c: Rgba) -> Value {
    let c = c.clamped();
    object([("r", num(c.r)), ("g", num(c.g)), ("b", num(c.b))])
}

fn resolution(w: u32, h: u32) -> Value {
    json!({"w": w, "h": h})
}

/// The keys every layer has.
fn base(uuid: &str, drawing: Option<&str>, name: &str, visible: bool, locked: bool, now: &str) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("V".into(), json!(3));
    m.insert("Id".into(), json!(uuid));
    m.insert("DI".into(), drawing.map_or(Value::Null, |d| json!(d)));
    m.insert("Na".into(), json!(name));
    m.insert("Vi".into(), json!(visible));
    m.insert("Lo".into(), json!(locked));
    m.insert("MD".into(), json!({"v": 1, "cl": false, "hM": false, "iv": false}));
    m.insert("LD".into(), json!(now));
    m
}

fn with(mut m: Map<String, Value>, more: Value) -> Value {
    if let Value::Object(more) = more {
        m.extend(more);
    }
    Value::Object(m)
}

/// A transform leaving the layer where it is: its position on its pivot, `(x, y)`.
fn still(x: f32, y: f32) -> Value {
    let position = |v: f32| constant(json!({"v": 1, "vl": num(v), "i": 0, "o": 0}));
    json!({
        "v": 1,
        "pX": position(x),
        "pY": position(y),
        "r": constant(json!(0)),
        "sX": constant(json!(1)),
        "sY": constant(json!(1)),
        "pi": [num(x), num(y)],
        "aU": true,
    })
}

/// Swaps the red and blue of each pixel (our RGBA and the file's BGRA, both premultiplied).
fn swap_red_blue(px: &mut [u8]) {
    for p in px.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
}

fn pixel_layer(
    p: &Project,
    l: &DrawingLayer,
    drawing: &str,
    now: &str,
    files: &mut Files,
) -> Result<(String, Value), Error> {
    let ids = &p.file;
    let uuid = ids.uuid(Kind::Object, l.id);
    let cropped = l.pixels.cropped();
    let centre = match &cropped {
        Some((r, _)) => ((r.x0 + r.x1) as f32 / 2.0, (r.y0 + r.y1) as f32 / 2.0),
        None => (p.width as f32 / 2.0, p.height as f32 / 2.0),
    };
    if let Some((r, mut px)) = cropped {
        let (w, h) = (r.width(), r.height());
        let (Ok(tw), Ok(th)) = (u16::try_from(w), u16::try_from(h)) else {
            return Err(Error::Io(format!("layer \"{}\" is too large to save", l.name)));
        };
        swap_red_blue(&mut px);
        let container = texture::encode(&Texture { width: tw, height: th, pixels: px })
            .ok_or_else(|| Error::Io(format!("layer \"{}\" couldn't be packed", l.name)))?;
        let tex = ids.uuid(Kind::Texture, l.id);
        files.shared.push(vec![
            text(&uuid),
            Cell::Int(1),
            text(&tex),
            Cell::Int(i64::from(w)),
            Cell::Int(i64::from(h)),
            Cell::Int(i64::from(r.x0)),
            Cell::Int(i64::from(r.y0)),
            Cell::Int(i64::from(w)),
            Cell::Int(i64::from(h)),
        ]);
        files.textures.push((tex, container));
    }
    let json = with(
        base(&uuid, Some(drawing), &l.name, l.visible, l.locked, now),
        json!({
            "v": 4,
            "op": constant(num(l.opacity)),
            "bM": 0,
            "tf": still(centre.0, centre.1),
            "aL": false,
            "lMD": now,
        }),
    );
    Ok((uuid, json))
}

fn row_layer(p: &Project, row: &AnimationLayer, now: &str) -> (String, Value) {
    let uuid = p.file.uuid(Kind::Object, row.id);
    let drawings: Vec<String> = row.drawings.iter().map(|d| p.file.uuid(Kind::Object, d.id)).collect();
    let json = with(
        base(&uuid, None, &row.name, row.visible, row.locked, now),
        json!({
            "v": 3,
            "iA": false,
            "mu": false,
            "op": num(row.opacity),
            "bM": 200,
            "oS": row.onion_skin,
            "aL": false,
            "dr": drawings,
        }),
    );
    (uuid, json)
}

/// A scene's database.
fn scene(p: &Project, clip: &Clip, now: &str, created: &str, files: &mut Files) -> Result<Vec<u8>, Error> {
    let ids = &p.file;
    let uuid = ids.uuid(Kind::Object, clip.id);
    let mut layers: Vec<Vec<Cell>> = Vec::new();
    let mut drawings: Vec<Vec<Cell>> = Vec::new();
    // the paper first: the bottom of the order
    let paper = ids.uuid(Kind::Background, clip.id);
    let mut order = vec![paper.clone()];
    let background = with(
        base(&paper, None, "Background", clip.background_visible, false, now),
        json!({"v": 2, "co": constant(rgb(clip.background)), "if": false, "iS": false}),
    );
    layers.push(vec![text(&paper), Cell::Int(11), blob(&background)]);
    // the file's order is bottom first, ours top first
    for row in clip.layers.iter().rev() {
        let (row_uuid, json) = row_layer(p, row, now);
        layers.push(vec![text(&row_uuid), Cell::Int(10), blob(&json)]);
        order.push(row_uuid.clone());
        for d in &row.drawings {
            let d_uuid = ids.uuid(Kind::Object, d.id);
            let mut own = Vec::with_capacity(d.layers.len());
            for l in d.layers.iter().rev() {
                let (l_uuid, json) = pixel_layer(p, l, &d_uuid, now, files)?;
                layers.push(vec![text(&l_uuid), Cell::Int(0), blob(&json)]);
                own.push(l_uuid);
            }
            let json = json!({
                "v": 3,
                "id": d_uuid,
                "l": row_uuid,
                "s": d.start,
                "e": d.end(),
                "ly": own,
                "lMD": now,
            });
            drawings.push(vec![text(&d_uuid), blob(&json)]);
        }
    }
    let record = json!({
        "v": 5,
        "lMD": now,
        "id": uuid,
        "na": clip.name,
        "cD": created,
        "re": resolution(p.width, p.height),
        "fr": clip.fps,
        "tH": {"v": 1, "r": [], "c": []},
        "cL": null,
        "lO": order,
        "tF": THUMBNAIL_FRAME,
        "ma": [],
    });
    Ok(sqlitewrite::write(&[
        NewTable {
            name: "meta_i",
            columns: &[("key", "TEXT"), ("value", "INTEGER")],
            key: &[0],
            rows: vec![vec![text("v"), Cell::Int(1)]],
        },
        NewTable {
            name: "animationClip",
            columns: &[("id", "TEXT"), ("data", "BLOB")],
            key: &[0],
            rows: vec![vec![text(&uuid), blob(&record)]],
        },
        NewTable {
            name: "layers",
            columns: &[("id", "TEXT"), ("type", "INTEGER"), ("data", "BLOB")],
            key: &[0],
            rows: layers,
        },
        NewTable { name: "drawings", columns: &[("id", "TEXT"), ("data", "BLOB")], key: &[0], rows: drawings },
    ]))
}

fn onion(o: &OnionSkin) -> Value {
    let mut v = json!({
        "v": 3,
        "b": o.before,
        "a": o.after,
        "bC": rgb(o.before_colour),
        "aC": rgb(o.after_colour),
        "m": if o.mode == OnionMode::Frames { 1 } else { 0 },
        "o": if o.order == OnionOrder::InFront { 1 } else { 0 },
        "t": if o.tinted { 0 } else { 1 },
        "bO": o.before_opacity.iter().map(|x| num(*x)).collect::<Vec<_>>(),
        "aO": o.after_opacity.iter().map(|x| num(*x)).collect::<Vec<_>>(),
    });
    // written only when on
    if o.looped
        && let Value::Object(m) = &mut v
    {
        m.insert("l".into(), json!(true));
    }
    v
}

fn looping(l: &Loop) -> Value {
    json!({
        "v": 1,
        "s": l.start.unwrap_or(1).max(1),
        "e": l.end,
        "en": l.enabled,
        "md": if l.mode == LoopMode::Boomerang { 1 } else { 0 },
    })
}

/// The editor's state, in the shape every version reads (its older, project-wide form).
fn edit_state(p: &Project, state: &EditState, scenes: &[String]) -> Value {
    let ids = &p.file;
    let open = state.scene.min(p.scenes.len().saturating_sub(1));
    let clip = p.scenes.get(open);
    let row = clip.and_then(|c| c.layers.get(state.layer.min(c.layers.len().saturating_sub(1))));
    let drawing = row.and_then(|r| r.drawings.iter().find(|d| d.covers(state.frame)));
    let layer = drawing.and_then(|d| d.layers.get(state.drawing_layer.min(d.layers.len().saturating_sub(1))));
    let uuid = |id: Option<u64>| id.map_or(Value::Null, |id| json!(ids.uuid(Kind::Object, id)));
    let scene = scenes.get(open).map_or(Value::Null, |s| json!(s));
    json!({
        "v": 4,
        "cF": state.frame.max(1),
        "sC": scene,
        "sAL": uuid(row.map(|r| r.id)),
        "sCL": uuid(layer.map(|l| l.id)),
        "sD": uuid(drawing.map(|d| d.id)),
        "oS": onion(&state.onion),
        "lo": looping(&state.looping),
        "oSE": state.onion_enabled,
        "tM": if state.keyframe_mode { 1 } else { 0 },
        "sFW": 30,
        "cTH": null,
        "exS": {"v": 1, "re": resolution(p.width, p.height), "iA": true, "cI": scene},
        "mT": state.magnetic,
        "sP": [],
        "cAG": [],
        "cCG": [],
        "ssAL": [],
        "ssCL": [],
        "ssAD": [],
        "hP": [],
        "eP": [],
    })
}

fn data(
    p: &Project,
    state: &EditState,
    scenes: &[String],
    shared: Vec<Vec<Cell>>,
    now: &str,
    created: &str,
) -> Vec<u8> {
    let fps = p.scenes.first().map_or(crate::project::DEFAULT_FPS, |c| c.fps);
    let record = json!({
        "v": 1,
        "id": p.file.project,
        "na": p.name,
        "re": resolution(p.width, p.height),
        "fr": fps,
        "cD": created,
        "oD": now,
        "tC": scenes.first(),
    });
    let others = json!({"v": 1, "dRI": [], "txD": [], "tSD": [], "anD": [], "viD": [], "auD": []});
    sqlitewrite::write(&[
        NewTable {
            name: "meta_i",
            columns: &[("key", "TEXT"), ("value", "INTEGER")],
            key: &[0],
            rows: vec![vec![text("v"), Cell::Int(1)], vec![text("sv"), Cell::Int(2)]],
        },
        NewTable {
            name: "meta_d",
            columns: &[("key", "TEXT"), ("value", "BLOB")],
            key: &[0],
            rows: vec![
                vec![text("me"), blob(&record)],
                vec![text("eS"), blob(&edit_state(p, state, scenes))],
                vec![text("oR"), blob(&others)],
            ],
        },
        NewTable {
            name: "scenes",
            columns: &[("id", "TEXT"), ("index", "INTEGER")],
            key: &[0],
            rows: scenes.iter().enumerate().map(|(i, s)| vec![text(s), Cell::Int(i as i64)]).collect(),
        },
        NewTable {
            name: "res_anim_clips",
            columns: &[("id", "TEXT")],
            key: &[0],
            rows: scenes.iter().map(|s| vec![text(s)]).collect(),
        },
        NewTable { name: "res_video_clips", columns: &[("id", "TEXT")], key: &[0], rows: Vec::new() },
        NewTable {
            name: "res_audio_clips",
            columns: &[("id", "TEXT"), ("fileType", "INTEGER")],
            key: &[0],
            rows: Vec::new(),
        },
        NewTable {
            name: "res_shared_textures",
            columns: &[
                ("ownerId", "TEXT"),
                ("ownerType", "INTEGER"),
                ("textureId", "TEXT"),
                ("width", "INTEGER"),
                ("height", "INTEGER"),
                ("x", "INTEGER"),
                ("y", "INTEGER"),
                ("w", "INTEGER"),
                ("h", "INTEGER"),
            ],
            key: &[0, 1],
            rows: shared,
        },
        NewTable {
            name: "res_shared_owners",
            columns: &[("ownerId", "TEXT"), ("ownerType", "INTEGER"), ("textureId", "TEXT"), ("index", "INTEGER")],
            key: &[0, 1],
            rows: Vec::new(),
        },
    ])
}

/// A scene's thumbnail size: its canvas fitted into [`THUMBNAIL`] square.
pub fn thumbnail_size(width: u32, height: u32) -> (u32, u32) {
    let (w, h) = (u64::from(width.max(1)), u64::from(height.max(1)));
    let t = u64::from(THUMBNAIL);
    if w >= h { (THUMBNAIL, (t * h / w).max(1) as u32) } else { ((t * w / h).max(1) as u32, THUMBNAIL) }
}

/// Frame `frame` of `clip` as straight RGBA, `out_w` × `out_h` pixels: the paper (when it shows)
/// under each showing row's drawing, each output pixel the average of samples of the canvas
/// under it.
pub fn render_frame(p: &Project, clip: &Clip, frame: u32, out_w: u32, out_h: u32) -> Vec<u8> {
    let (cw, ch) = (p.width.max(1) as f32, p.height.max(1) as f32);
    let (sx, sy) = (cw / out_w.max(1) as f32, ch / out_h.max(1) as f32);
    let n = sx.max(sy).ceil().clamp(1.0, 4.0) as u32;
    // bottom first: each showing drawing's showing layers, at their strength
    let mut stack: Vec<(&DrawingLayer, f32)> = Vec::new();
    for row in clip.layers.iter().rev().filter(|r| r.visible && r.opacity > 0.0) {
        if let Some(d) = row.drawings.iter().find(|d| d.covers(frame)) {
            for l in d.layers.iter().rev().filter(|l| l.visible && l.opacity > 0.0) {
                stack.push((l, l.opacity * row.opacity));
            }
        }
    }
    let paper = clip.background_visible.then(|| clip.background.clamped());
    let mut out = vec![0u8; out_w as usize * out_h as usize * 4];
    for (i, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i as u32 % out_w.max(1)) as f32, (i as u32 / out_w.max(1)) as f32);
        let mut sum = [0.0f32; 4];
        for j in 0..n {
            for k in 0..n {
                let cx = (x + (k as f32 + 0.5) / n as f32) * sx;
                let cy = (y + (j as f32 + 0.5) / n as f32) * sy;
                let mut c = paper.map_or([0.0; 4], |p| [p.r, p.g, p.b, 1.0]);
                for (l, strength) in &stack {
                    let s = l.pixels.pixel(cx as u32, cy as u32).map(|v| f32::from(v) / 255.0 * strength);
                    let keep = 1.0 - s[3];
                    for (c, s) in c.iter_mut().zip(s) {
                        *c = s + *c * keep;
                    }
                }
                for (a, c) in sum.iter_mut().zip(c) {
                    *a += c;
                }
            }
        }
        let count = (n * n) as f32;
        let a = sum[3] / count;
        // straight alpha, as PNG keeps it
        for (p, v) in px.iter_mut().zip(sum) {
            let v = v / count;
            let straight = if a > 0.0 { v / a } else { 0.0 };
            *p = (straight * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        px[3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    out
}

/// Writes the project file.
pub(super) fn project(p: &Project, state: &EditState, unix_seconds: i64) -> Result<Vec<u8>, Error> {
    let ids = &p.file;
    let now = date(unix_seconds);
    let created = ids.created.clone().unwrap_or_else(|| now.clone());
    let scenes: Vec<String> = p.scenes.iter().map(|c| ids.uuid(Kind::Object, c.id)).collect();
    let mut files = Files { textures: Vec::new(), shared: Vec::new() };
    let mut animations = Vec::with_capacity(p.scenes.len());
    let mut thumbnails = Vec::with_capacity(p.scenes.len());
    let (tw, th) = thumbnail_size(p.width, p.height);
    for (clip, uuid) in p.scenes.iter().zip(&scenes) {
        animations.push((uuid, scene(p, clip, &now, &created, &mut files)?));
        let png = png::encode(tw, th, &render_frame(p, clip, THUMBNAIL_FRAME, tw, th)).unwrap_or_default();
        thumbnails.push((uuid, png));
    }
    let data = data(p, state, &scenes, std::mem::take(&mut files.shared), &now, &created);
    // the folder is named after the project
    let folder = if is_plain(&ids.project) { ids.project.clone() } else { random_uuid() };
    let mut zip = ZipWriter::new(unix_seconds);
    zip.folder(&folder);
    zip.file(&format!("{folder}/data"), &data);
    zip.folder(&format!("{folder}/Animations"));
    for (uuid, db) in &animations {
        zip.file(&format!("{folder}/Animations/{uuid}.tsanim"), db);
    }
    zip.folder(&format!("{folder}/Textures"));
    for (uuid, container) in &files.textures {
        zip.file(&format!("{folder}/Textures/{uuid}"), container);
    }
    zip.folder(&format!("{folder}/Thumbnails"));
    for (uuid, png) in &thumbnails {
        zip.file(&format!("{folder}/Thumbnails/{uuid}.png"), png);
    }
    zip.folder(&format!("{folder}/Audio"));
    zip.folder(&format!("{folder}/Videos"));
    Ok(zip.finish())
}
