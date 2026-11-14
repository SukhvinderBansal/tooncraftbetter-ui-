//! Reading a project folder into our model, from either form: SQLite databases holding JSON, or
//! the older plain JSON files. What our model doesn't hold is kept (see `kept`), each part tied to
//! the object of ours it belongs to, for saving to put back.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{Map, Value, json};

use super::ids::{FileIds, Kind, is_plain};
use super::json::{array_at, bool_at, f64_at, first_key, first_number, get, i64_at, int, number, str_at};
use super::kept::{
    self, Extra, Inherit, Kept, MetaD, Owner, ProjectKept, RawTable, Record, SceneKept, SceneTable, Snap, opacity,
};
use super::sqlite::{self, Table, Value as Cell};
use super::{EditState, Error, Opened, Source, is_safe_path};
use crate::colour::Rgba;
use crate::effects::{self, Effect, EffectKind};
use crate::geom::{Affine, Vec2};
use crate::keyframes::{Keyframes, OPACITY};
use crate::onion::{MAX_COUNT, OnionMode, OnionOrder, OnionSkin};
use crate::playback::{Loop, LoopMode};
use crate::project::{AnimationLayer, Clip, Drawing, DrawingLayer, Id, MAX_FPS, MAX_SIDE, MIN_FPS, MIN_SIDE, Project};
use crate::raster::Raster;
use crate::texture;
use crate::vector::path::{PathPoint, Subpath};
use crate::vector::{Paint, VectorArt, VectorShape};

/// The newest versions we read: the project database's, the project record's, the older JSON
/// project's, a scene's, a drawing's, a layer's common part's and the editor state's.
const DATABASE_VERSION: i64 = 1;
const RECORD_VERSION: i64 = 1;
const JSON_PROJECT_VERSION: i64 = 3;
const SCENE_DATABASE_VERSION: i64 = 1;
pub(super) const CLIP_VERSION: i64 = 5;
const DRAWING_VERSION: i64 = 3;
const LAYER_VERSION: i64 = 3;
pub(super) const VECTOR_VERSION: i64 = 3;
const EDIT_VERSION: i64 = 6;

/// The most JSON read from one file or row.
const MOST_JSON: usize = 64 << 20;
/// The last frame a drawing may reach.
pub const MOST_FRAMES: i64 = 100_000;
/// The most drawing layers read (each keeps a canvas-sized table of tiles).
const MOST_LAYERS: usize = 100_000;
/// The largest picture read, in pixels.
const MOST_PIXELS: usize = 4096 * 4096;
/// How deep groups may nest.
const MOST_NESTING: usize = 16;
/// How deep a kept part's own parts are followed; deeper ones stay with the scene.
const MOST_KEPT_DEPTH: usize = 64;

/// The keys of the older form's resources record that become tables or the deletion lists.
const RESOURCE_KEYS: [&str; 12] = ["v", "tx", "an", "vi", "au", "sT", "tO", "dRI", "txD", "anD", "viD", "auD"];

/// What `data` says of the project.
struct Head {
    id: String,
    name: String,
    size: (u32, u32),
    fps: u32,
    created: Option<String>,
    /// When it was last opened, and the scene whose picture stands for it.
    opened: Option<String>,
    thumbnail: Option<String>,
    /// The scenes' UUIDs, in order, as listed.
    scenes: Vec<String>,
    /// Every clip's UUID (the scenes and the symbols' own).
    clips: Vec<String>,
    /// The rows of `res_shared_textures`, in our columns' order.
    shared: Vec<Vec<Cell>>,
    edit: Option<Value>,
    /// The rest of the project's own parts.
    kept: ProjectKept,
}

/// A layer's picture: its texture's UUID and the area it covers on the canvas.
#[derive(Clone, Debug)]
struct Shared {
    texture: String,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

fn parse(bytes: &[u8]) -> Option<Value> {
    if bytes.len() > MOST_JSON {
        return None;
    }
    serde_json::from_slice(bytes).ok()
}

fn text(s: &str) -> Cell {
    Cell::Text(s.to_owned())
}

/// The rows of `table` in the order of `columns` (found by name, in any case); a column it lacks
/// reads as null.
fn normalised(table: &Table, columns: &[(&str, &str)]) -> Vec<Vec<Cell>> {
    let at: Vec<Option<usize>> =
        columns.iter().map(|(n, _)| table.columns.iter().position(|c| c.eq_ignore_ascii_case(n))).collect();
    table
        .rows
        .iter()
        .map(|row| at.iter().map(|i| i.and_then(|i| row.get(i)).cloned().unwrap_or(Cell::Null)).collect())
        .collect()
}

fn text_of(row: &[Cell], at: usize) -> Option<&str> {
    row.get(at).and_then(Cell::as_text)
}

fn int_of(row: &[Cell], at: usize) -> Option<i64> {
    row.get(at).and_then(Cell::as_int)
}

/// The JSON object in cell `at` of `row`.
fn json_of(row: &[Cell], at: usize) -> Option<Value> {
    row.get(at).and_then(Cell::as_bytes).and_then(parse).filter(Value::is_object)
}

/// The rows of table `table` of `db`, in the order of `columns`.
fn table_rows(db: &sqlite::Database, table: &str, columns: &[(&str, &str)]) -> Vec<Vec<Cell>> {
    db.table(table).map(|t| normalised(&t, columns)).unwrap_or_default()
}

/// The tables of `db` we don't read (all but `known`), to write back as they are.
fn other_tables(db: &sqlite::Database, known: &[&str]) -> Vec<RawTable> {
    db.tables()
        .into_iter()
        .filter(|(n, _)| !known.iter().any(|k| k.eq_ignore_ascii_case(n)))
        .filter_map(|(name, sql)| {
            let rows = db.table(&name)?.rows;
            Some(RawTable { name, sql, rows })
        })
        .collect()
}

fn side(v: Option<i64>) -> u32 {
    v.unwrap_or(1920).clamp(i64::from(MIN_SIDE), i64::from(MAX_SIDE)) as u32
}

fn fps_of(f: f64) -> u32 {
    (f.round() as i64).clamp(i64::from(MIN_FPS), i64::from(MAX_FPS)) as u32
}

/// The fields the project record and the older JSON project share.
fn head_fields(record: &Value) -> Head {
    let re = get(record, "re");
    Head {
        id: str_at(record, "id").filter(|s| !s.is_empty()).map_or_else(super::ids::random_uuid, str::to_owned),
        name: str_at(record, "na").unwrap_or("Unnamed").to_owned(),
        size: (side(re.and_then(|r| i64_at(r, "w"))), side(re.and_then(|r| i64_at(r, "h")).or(Some(1080)))),
        fps: f64_at(record, "fr").map_or(crate::project::DEFAULT_FPS, fps_of),
        created: str_at(record, "cD").map(str::to_owned),
        opened: str_at(record, "oD").map(str::to_owned),
        thumbnail: get(record, "tC").and_then(handle_id).map(str::to_owned),
        scenes: Vec::new(),
        clips: Vec::new(),
        shared: Vec::new(),
        edit: None,
        kept: ProjectKept::default(),
    }
}

fn head_from_database(bytes: &[u8]) -> Result<Head, Error> {
    let db = sqlite::open(bytes).ok_or_else(|| Error::Damaged("the project database can't be read".into()))?;
    let meta_i = table_rows(&db, "meta_i", &kept::META_I);
    let version = meta_i
        .iter()
        .find(|r| text_of(r, 0) == Some("v"))
        .and_then(|r| int_of(r, 1))
        .ok_or_else(|| Error::Damaged("the project database has no version".into()))?;
    if version > DATABASE_VERSION {
        return Err(Error::Unsupported(format!("project database version {version}")));
    }
    let (mut record, mut edit, mut meta_d) = (None, None, Vec::new());
    for row in table_rows(&db, "meta_d", &kept::META_D) {
        let key = text_of(&row, 0).map(str::to_owned);
        match key.as_deref() {
            Some("me") if record.is_none() => match json_of(&row, 1) {
                Some(v) => {
                    record = Some(v);
                    meta_d.push(MetaD::Record);
                }
                None => meta_d.push(MetaD::Raw(row)),
            },
            // a damaged editor state gives way to ours
            Some("eS") if edit.is_none() => {
                if let Some(v) = json_of(&row, 1) {
                    edit = Some(v);
                    meta_d.push(MetaD::Edit);
                }
            }
            _ => meta_d.push(MetaD::Raw(row)),
        }
    }
    let record = record.ok_or_else(|| Error::Damaged("the project has no record".into()))?;
    let record_version = i64_at(&record, "v").unwrap_or(1);
    if record_version > RECORD_VERSION {
        return Err(Error::Unsupported(format!("project record version {record_version}")));
    }
    let mut head = head_fields(&record);
    let mut scenes: Vec<(i64, String)> = table_rows(&db, "scenes", &kept::SCENES)
        .iter()
        .filter_map(|r| Some((int_of(r, 1).unwrap_or(0), text_of(r, 0)?.to_owned())))
        .collect();
    scenes.sort_by_key(|s| s.0);
    head.scenes = scenes.into_iter().map(|s| s.1).collect();
    let anim_clips = table_rows(&db, "res_anim_clips", &kept::CLIPS);
    head.clips = anim_clips.iter().filter_map(|r| text_of(r, 0).map(str::to_owned)).collect();
    head.shared = table_rows(&db, "res_shared_textures", &kept::SHARED);
    head.edit = edit;
    head.kept = ProjectKept {
        meta_i,
        meta_d,
        record,
        anim_clips,
        video_clips: table_rows(&db, "res_video_clips", &kept::CLIPS),
        audio_clips: table_rows(&db, "res_audio_clips", &kept::AUDIO),
        owners: table_rows(&db, "res_shared_owners", &kept::OWNERS),
        tables: other_tables(&db, &kept::PROJECT_TABLES),
        ..ProjectKept::default()
    };
    Ok(head)
}

fn shared_of(
    texture: &str,
    area: (Option<i64>, Option<i64>, Option<i64>, Option<i64>),
    size: (Option<i64>, Option<i64>),
) -> Shared {
    let coord = |v: Option<i64>| v.unwrap_or(0).clamp(-(1 << 24), 1 << 24) as i32;
    let len = |v: Option<i64>| v.unwrap_or(0).clamp(0, 1 << 16) as u32;
    Shared {
        texture: texture.to_owned(),
        x: coord(area.0),
        y: coord(area.1),
        w: len(area.2.or(size.0)),
        h: len(area.3.or(size.1)),
    }
}

/// A handle's UUID: `{"v":1,"id":…}`, or a plain string.
fn handle_id(h: &Value) -> Option<&str> {
    h.as_str().or_else(|| str_at(h, "id"))
}

fn head_from_json(bytes: &[u8]) -> Result<Head, Error> {
    let d = parse(bytes)
        .filter(Value::is_object)
        .ok_or_else(|| Error::NotAProject("the project data is neither a database nor JSON".into()))?;
    let version = i64_at(&d, "v").unwrap_or(1);
    if version > JSON_PROJECT_VERSION {
        return Err(Error::Unsupported(format!("project version {version}")));
    }
    let mut head = head_fields(&d);
    head.scenes = array_at(&d, "sc").iter().filter_map(handle_id).map(str::to_owned).collect();
    let resources = get(&d, "rs").cloned().unwrap_or(Value::Null);
    let ids = |key: &str| -> Vec<String> {
        array_at(&resources, key).iter().filter_map(handle_id).map(str::to_owned).collect()
    };
    head.clips = ids("an");
    // owners and their pictures, one after the other: the rows of the database form
    let mut used = HashSet::new();
    for [owner, value] in array_at(&resources, "sT").as_chunks::<2>().0 {
        let tx = get(value, "tx");
        let (Some(layer), Some(texture)) = (str_at(owner, "l"), tx.and_then(|t| str_at(t, "id"))) else { continue };
        let area = get(value, "cA");
        let (o, s) = (area.and_then(|a| get(a, "o")), area.and_then(|a| get(a, "s")));
        let sz = tx.and_then(|t| get(t, "sz"));
        let at = |v: Option<&Value>, k: &str| v.and_then(|v| i64_at(v, k));
        let n = |v: Option<i64>| Cell::Int(v.unwrap_or(0));
        head.shared.push(vec![
            text(layer),
            Cell::Int(i64_at(owner, "t").unwrap_or(1)),
            text(texture),
            n(at(sz, "x").or(at(s, "x"))),
            n(at(sz, "y").or(at(s, "y"))),
            n(at(o, "x")),
            n(at(o, "y")),
            n(at(s, "x").or(at(sz, "x"))),
            n(at(s, "y").or(at(sz, "y"))),
        ]);
        used.insert(texture.to_owned());
    }
    // pictures shared by several layers: each picture, then the list of its owners
    let mut owners = Vec::new();
    for [texture, list] in array_at(&resources, "tO").as_chunks::<2>().0 {
        let Some(texture) = handle_id(texture) else { continue };
        for (i, owner) in list.as_array().map_or(&[][..], Vec::as_slice).iter().enumerate() {
            let Some(layer) = str_at(owner, "l") else { continue };
            owners.push(vec![
                text(layer),
                Cell::Int(i64_at(owner, "t").unwrap_or(1)),
                text(texture),
                Cell::Int(i as i64),
            ]);
        }
    }
    let audio_clips = array_at(&resources, "au")
        .iter()
        .filter_map(|h| {
            let kind = match get(h, "fT") {
                Some(Value::String(s)) => Cell::Text(s.clone()),
                Some(v) => int(v).map_or_else(|| Cell::Text(String::new()), Cell::Int),
                None => Cell::Text(String::new()),
            };
            Some(vec![text(handle_id(h)?), kind])
        })
        .collect();
    let rows = |key: &str| -> Vec<Vec<Cell>> { ids(key).iter().map(|id| vec![text(id)]).collect() };
    // the deletion lists; what else the resources record holds, and the pictures it lists that
    // no layer uses, go with them (their record passes over what it doesn't know)
    let list = |key: &str| get(&resources, key).filter(|v| v.is_array()).cloned().unwrap_or_else(|| json!([]));
    let mut others = Map::new();
    others.insert("v".into(), json!(1));
    for key in ["dRI", "txD"] {
        others.insert(key.into(), list(key));
    }
    others.insert("tSD".into(), json!([]));
    for key in ["anD", "viD", "auD"] {
        others.insert(key.into(), list(key));
    }
    if let Some(m) = resources.as_object() {
        for (k, v) in m.iter().filter(|(k, _)| !RESOURCE_KEYS.contains(&k.as_str())) {
            others.insert(k.clone(), v.clone());
        }
    }
    let unused: Vec<Value> = array_at(&resources, "tx")
        .iter()
        .filter(|t| !handle_id(t).is_some_and(|id| used.contains(id)))
        .cloned()
        .collect();
    if !unused.is_empty() {
        others.insert("tx".into(), Value::Array(unused));
    }
    // the project record: the same keys but the lists, which are tables here, and the
    // thumbnail's clip by its UUID
    let mut record = d.as_object().cloned().unwrap_or_default();
    for key in ["sc", "rs", "eS"] {
        record.remove(key);
    }
    record.insert("v".into(), json!(RECORD_VERSION));
    if let Some(clip) = record.get("tC").and_then(handle_id).map(str::to_owned) {
        record.insert("tC".into(), Value::String(clip));
    }
    head.edit = get(&d, "eS").filter(|e| e.is_object()).cloned();
    let mut meta_d = vec![MetaD::Record];
    if head.edit.is_some() {
        meta_d.push(MetaD::Edit);
    }
    meta_d.push(MetaD::Raw(vec![text("oR"), Cell::Blob(serde_json::to_vec(&others).unwrap_or_default())]));
    head.kept = ProjectKept {
        meta_d,
        record: Value::Object(record),
        anim_clips: rows("an"),
        video_clips: rows("vi"),
        audio_clips,
        owners,
        ..ProjectKept::default()
    };
    Ok(head)
}

/// A scene's records: the clip itself, its layers (kind and JSON) and drawings, by UUID, in the
/// order read.
#[derive(Default)]
struct RawClip {
    clip: Value,
    layers: Vec<(String, i64, Value)>,
    layer_at: HashMap<String, usize>,
    drawings: Vec<(String, Value)>,
    drawing_at: HashMap<String, usize>,
    /// Rows of its tables we couldn't read.
    rows: Vec<(SceneTable, Vec<Cell>)>,
    /// Records of the older form that can't be kept (no UUID, or one taken).
    lost: usize,
    /// Its database beyond those (nothing, for the older form).
    kept: SceneKept,
}

impl RawClip {
    fn layer(&self, uuid: &str) -> Option<(i64, &Value)> {
        self.layer_at.get(uuid).and_then(|&i| self.layers.get(i)).map(|(_, k, v)| (*k, v))
    }

    fn drawing(&self, uuid: &str) -> Option<&Value> {
        self.drawing_at.get(uuid).and_then(|&i| self.drawings.get(i)).map(|(_, v)| v)
    }

    /// Adds a layer; false if its UUID is taken.
    fn add_layer(&mut self, id: String, kind: i64, json: Value) -> bool {
        if self.layer_at.contains_key(&id) {
            return false;
        }
        self.layer_at.insert(id.clone(), self.layers.len());
        self.layers.push((id, kind, json));
        true
    }

    fn add_drawing(&mut self, id: String, json: Value) -> bool {
        if self.drawing_at.contains_key(&id) {
            return false;
        }
        self.drawing_at.insert(id.clone(), self.drawings.len());
        self.drawings.push((id, json));
        true
    }
}

/// Why a scene was left out.
enum ClipError {
    Newer,
    Damaged,
}

fn raw_clip(bytes: &[u8]) -> Result<RawClip, ClipError> {
    let mut raw = RawClip::default();
    if sqlite::is_database(bytes) {
        let db = sqlite::open(bytes).ok_or(ClipError::Damaged)?;
        raw.kept.meta_i = table_rows(&db, "meta_i", &kept::META_I);
        let version = raw.kept.meta_i.iter().find(|r| text_of(r, 0) == Some("v")).and_then(|r| int_of(r, 1));
        if version.is_some_and(|v| v > SCENE_DATABASE_VERSION) {
            return Err(ClipError::Newer);
        }
        let mut clip = None;
        for row in table_rows(&db, "animationClip", &kept::CLIP_ROW) {
            match json_of(&row, 1) {
                Some(v) if clip.is_none() => clip = Some(v),
                _ => raw.rows.push((SceneTable::AnimationClip, row)),
            }
        }
        raw.clip = clip.ok_or(ClipError::Damaged)?;
        for row in table_rows(&db, "layers", &kept::LAYERS) {
            let read = match (int_of(&row, 1), json_of(&row, 2)) {
                (Some(kind), Some(json)) => {
                    let id = text_of(&row, 0).or_else(|| str_at(&json, "Id")).map(str::to_owned);
                    id.map(|id| (id, kind, json))
                }
                _ => None,
            };
            let added = read.is_some_and(|(id, kind, json)| raw.add_layer(id, kind, json));
            if !added {
                raw.rows.push((SceneTable::Layers, row));
            }
        }
        for row in table_rows(&db, "drawings", &kept::DRAWINGS) {
            let read = json_of(&row, 1).and_then(|json| {
                let id = text_of(&row, 0).or_else(|| str_at(&json, "id")).map(str::to_owned)?;
                Some((id, json))
            });
            let added = read.is_some_and(|(id, json)| raw.add_drawing(id, json));
            if !added {
                raw.rows.push((SceneTable::Drawings, row));
            }
        }
        raw.kept.tables = other_tables(&db, &kept::SCENE_TABLES);
    } else {
        let mut clip = parse(bytes).filter(Value::is_object).ok_or(ClipError::Damaged)?;
        // the layers and drawings sit in the clip here; in the database form they are tables
        let (ly, dr) = match clip.as_object_mut() {
            Some(m) => (m.remove("ly"), m.remove("dr")),
            None => (None, None),
        };
        for wrapper in ly.as_ref().and_then(Value::as_array).map_or(&[][..], Vec::as_slice) {
            let layer = get(wrapper, "l").filter(|l| l.is_object());
            let added = match (i64_at(wrapper, "t"), layer, layer.and_then(|l| str_at(l, "Id"))) {
                (Some(kind), Some(l), Some(id)) => raw.add_layer(id.to_owned(), kind, l.clone()),
                _ => false,
            };
            raw.lost += usize::from(!added);
        }
        for d in dr.as_ref().and_then(Value::as_array).map_or(&[][..], Vec::as_slice) {
            let added = d.is_object() && str_at(d, "id").is_some_and(|id| raw.add_drawing(id.to_owned(), d.clone()));
            raw.lost += usize::from(!added);
        }
        raw.clip = clip;
    }
    if i64_at(&raw.clip, "v").is_some_and(|v| v > CLIP_VERSION) {
        return Err(ClipError::Newer);
    }
    Ok(raw)
}

/// A clip of the older form, if it can go into the database form whole: every layer and drawing
/// with a UUID of its own.
fn legacy_clip(bytes: &[u8]) -> Option<Value> {
    if sqlite::is_database(bytes) {
        return None;
    }
    let clip = parse(bytes).filter(Value::is_object)?;
    if i64_at(&clip, "v").is_some_and(|v| v > CLIP_VERSION) {
        return None;
    }
    if ["ly", "dr"].iter().any(|k| clip.get(*k).is_some_and(|x| !x.is_array() && !x.is_null())) {
        return None;
    }
    let mut seen = HashSet::new();
    for w in array_at(&clip, "ly") {
        let plain = w.as_object().is_some_and(|m| m.keys().all(|k| ["v", "t", "l"].contains(&k.as_str())));
        let id = get(w, "l").filter(|l| l.is_object()).and_then(|l| str_at(l, "Id"));
        let kind = get(w, "t").and_then(Value::as_i64);
        if !plain || kind.is_none() || !id.is_some_and(|id| seen.insert(id.to_owned())) {
            return None;
        }
    }
    seen.clear();
    for d in array_at(&clip, "dr") {
        if !d.is_object() || !str_at(d, "id").is_some_and(|id| seen.insert(id.to_owned())) {
            return None;
        }
    }
    Some(clip)
}

/// What a layer's raw kind is, in our words.
fn kind_name(kind: i64) -> String {
    match kind {
        0 => "pixel layer".into(),
        1 => "vector layer".into(),
        2 => "text layer".into(),
        3 => "path layer".into(),
        4 => "symbol layer".into(),
        5 => "group".into(),
        6 => "camera".into(),
        7 => "placeholder layer".into(),
        8 => "transform layer".into(),
        9 => "sound clip".into(),
        10 => "row".into(),
        11 => "background".into(),
        12 => "video layer".into(),
        100..=106 | 120..=128 => "effect".into(),
        k => format!("layer of unknown kind {k}"),
    }
}

/// A layer's own placement: its position, pivot, rotation (radians) and scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Placement {
    x: f64,
    y: f64,
    pivot_x: f64,
    pivot_y: f64,
    rotation: f64,
    scale_x: f64,
    scale_y: f64,
}

impl Placement {
    /// From a transform's JSON, each part at its first key: the keyframed form (`pX pY r sX sY
    /// pi`) or the short one newer layers have (`p r s pv`).
    pub(super) fn of(tf: Option<&Value>) -> Placement {
        let tf = tf.cloned().unwrap_or(Value::Null);
        let at = |a: &[Value], i: usize| a.get(i).and_then(number);
        let short = array_at(&tf, "p");
        if let (Some(x), Some(y)) = (at(short, 0), at(short, 1)) {
            let pivot = array_at(&tf, "pv");
            let scale = array_at(&tf, "s");
            // without a pivot the layer turns and scales about its own origin
            return Placement {
                x,
                y,
                pivot_x: at(pivot, 0).unwrap_or(0.0),
                pivot_y: at(pivot, 1).unwrap_or(0.0),
                rotation: get(&tf, "r").and_then(first_number).unwrap_or(0.0),
                scale_x: at(scale, 0).unwrap_or(1.0),
                scale_y: at(scale, 1).unwrap_or(1.0),
            };
        }
        let pivot = array_at(&tf, "pi");
        let p = |i: usize| pivot.get(i).and_then(number).unwrap_or(0.0);
        let (pivot_x, pivot_y) = (p(0), p(1));
        let part = |k: &str| get(&tf, k).and_then(first_number);
        Placement {
            x: part("pX").unwrap_or(pivot_x),
            y: part("pY").unwrap_or(pivot_y),
            pivot_x,
            pivot_y,
            rotation: part("r").unwrap_or(0.0),
            scale_x: part("sX").unwrap_or(1.0),
            scale_y: part("sY").unwrap_or(1.0),
        }
    }

    /// Only moved, if at all.
    pub(super) fn is_move(&self) -> bool {
        self.rotation.abs() < 1e-9 && (self.scale_x - 1.0).abs() < 1e-9 && (self.scale_y - 1.0).abs() < 1e-9
    }

    /// Leaves its content where it is.
    pub(super) fn is_identity(&self) -> bool {
        self.is_move() && (self.x - self.pivot_x).abs() < 1e-9 && (self.y - self.pivot_y).abs() < 1e-9
    }

    /// The map from the content's points to where they show.
    pub(super) fn affine(&self) -> Affine {
        let f = |v: f64| if v.is_finite() { v as f32 } else { 0.0 };
        Affine::translate(Vec2::new(-f(self.pivot_x), -f(self.pivot_y)))
            .then(Affine { a: f(self.scale_x), b: 0.0, c: 0.0, d: f(self.scale_y), e: 0.0, f: 0.0 })
            .then(Affine::rotate(f(self.rotation)))
            .then(Affine::translate(Vec2::new(f(self.x), f(self.y))))
    }

    /// How far it moves its content, in whole pixels.
    pub(super) fn offset(&self) -> (i32, i32) {
        let whole = |v: f64| if v.is_finite() { v.round().clamp(-1.0e7, 1.0e7) as i32 } else { 0 };
        (whole(self.x - self.pivot_x), whole(self.y - self.pivot_y))
    }

    /// Where the canvas point `(px, py)` of the layer's content shows.
    pub(super) fn forward(&self, px: f64, py: f64) -> (f64, f64) {
        let (c, s) = (self.rotation.cos(), self.rotation.sin());
        let (dx, dy) = ((px - self.pivot_x) * self.scale_x, (py - self.pivot_y) * self.scale_y);
        (self.x + c * dx - s * dy, self.y + s * dx + c * dy)
    }

    /// The content point showing at `(qx, qy)`.
    fn back(&self, qx: f64, qy: f64) -> (f64, f64) {
        let (c, s) = (self.rotation.cos(), self.rotation.sin());
        let (dx, dy) = (qx - self.x, qy - self.y);
        let (ux, uy) = (c * dx + s * dy, -s * dx + c * dy);
        (self.pivot_x + ux / self.scale_x, self.pivot_y + uy / self.scale_y)
    }

    /// `px` (`w` × `h` premultiplied RGBA with its top-left at `ox`, `oy`) as it shows placed,
    /// sampled between pixels, cut to a `canvas`: its top-left, size and pixels.
    fn resample(
        &self,
        px: &[u8],
        w: u32,
        h: u32,
        ox: i32,
        oy: i32,
        canvas: (u32, u32),
    ) -> Option<(i32, i32, u32, u32, Vec<u8>)> {
        let finite = [self.x, self.y, self.pivot_x, self.pivot_y, self.rotation, self.scale_x, self.scale_y];
        if !finite.iter().all(|v| v.is_finite()) || self.scale_x.abs() < 1e-6 || self.scale_y.abs() < 1e-6 {
            return None;
        }
        let (x0, y0, x1, y1) =
            (f64::from(ox), f64::from(oy), f64::from(ox) + f64::from(w), f64::from(oy) + f64::from(h));
        let corners = [self.forward(x0, y0), self.forward(x1, y0), self.forward(x0, y1), self.forward(x1, y1)];
        let lo_x = corners.iter().map(|c| c.0).fold(f64::INFINITY, f64::min).floor().max(0.0);
        let lo_y = corners.iter().map(|c| c.1).fold(f64::INFINITY, f64::min).floor().max(0.0);
        let hi_x = corners.iter().map(|c| c.0).fold(f64::NEG_INFINITY, f64::max).ceil().min(f64::from(canvas.0));
        let hi_y = corners.iter().map(|c| c.1).fold(f64::NEG_INFINITY, f64::max).ceil().min(f64::from(canvas.1));
        if hi_x <= lo_x || hi_y <= lo_y {
            return None;
        }
        let (bw, bh) = ((hi_x - lo_x) as u32, (hi_y - lo_y) as u32);
        let mut out = vec![0u8; bw as usize * bh as usize * 4];
        let at = |x: i64, y: i64| -> [f32; 4] {
            if x < 0 || y < 0 || x >= i64::from(w) || y >= i64::from(h) {
                return [0.0; 4];
            }
            let i = (y as usize * w as usize + x as usize) * 4;
            match px.get(i..i + 4) {
                Some(&[r, g, b, a]) => [f32::from(r), f32::from(g), f32::from(b), f32::from(a)],
                _ => [0.0; 4],
            }
        };
        for (i, dst) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (qx, qy) = (lo_x + (i as u32 % bw) as f64 + 0.5, lo_y + (i as u32 / bw) as f64 + 0.5);
            let (sx, sy) = self.back(qx, qy);
            let (fx, fy) = (sx - x0 - 0.5, sy - y0 - 0.5);
            let (ix, iy) = (fx.floor(), fy.floor());
            let (tx, ty) = ((fx - ix) as f32, (fy - iy) as f32);
            let (ix, iy) = (ix as i64, iy as i64);
            let (a, b, c, d) = (at(ix, iy), at(ix + 1, iy), at(ix, iy + 1), at(ix + 1, iy + 1));
            for (k, v) in dst.iter_mut().enumerate() {
                let get = |p: [f32; 4]| p.get(k).copied().unwrap_or(0.0);
                let top = get(a) + (get(b) - get(a)) * tx;
                let bottom = get(c) + (get(d) - get(c)) * tx;
                *v = (top + (bottom - top) * ty).round().clamp(0.0, 255.0) as u8;
            }
        }
        Some((lo_x as i32, lo_y as i32, bw, bh, out))
    }
}

/// One scene being read: its records, which of them are taken, and to whom each belongs.
struct Cx<'r> {
    raw: &'r RawClip,
    clip: Id,
    layers: HashSet<String>,
    drawings: HashSet<String>,
    /// Our rows and drawings in it (each its own owner), and the owner of each part kept, by UUID.
    owners: HashMap<String, Owner>,
}

struct Reader {
    project: Project,
    /// Each layer's picture (owner kind 1), by the layer's UUID: where it goes, and its row.
    shared: HashMap<String, (Shared, usize)>,
    /// Every picture row, in our columns' order.
    shared_rows: Vec<Vec<Cell>>,
    /// The picture rows layers of ours hold.
    claimed: HashSet<usize>,
    /// Every picture file a row names, by its UUID.
    textures: BTreeMap<String, Vec<u8>>,
    uuids: HashMap<(Kind, Id), String>,
    /// UUIDs given out already: one the file repeats names only the first thing it names.
    used: HashSet<String>,
    skipped: BTreeMap<String, usize>,
    layers_read: usize,
    kept: Kept,
    /// The owner of each part kept, by UUID, across the scenes (for their pictures' rows).
    owner_of: HashMap<String, Owner>,
}

impl Reader {
    fn skip(&mut self, what: impl Into<String>) {
        *self.skipped.entry(what.into()).or_default() += 1;
    }

    /// Gives object `id` the UUID `uuid`; false if there is none or the file named another thing
    /// with it first.
    fn name(&mut self, kind: Kind, id: Id, uuid: Option<&str>) -> bool {
        match uuid.filter(|u| !u.is_empty()) {
            Some(u) if self.used.insert(format!("{kind:?}{u}")) => {
                self.uuids.insert((kind, id), u.to_owned());
                true
            }
            _ => false,
        }
    }

    fn record(&mut self, id: (Kind, Id), json: &Value, kind: i64, path: &[String], inherit: Inherit, snap: Snap) {
        self.kept.records.insert(id, Record { json: json.clone(), kind, path: path.to_vec(), inherit, snap });
    }

    fn clip(&mut self, uuid: &str, raw: &RawClip, fps: u32, number: usize) -> Clip {
        let id = self.project.new_id();
        let named = self.name(Kind::Object, id, Some(uuid));
        let mut cx = Cx { raw, clip: id, layers: HashSet::new(), drawings: HashSet::new(), owners: HashMap::new() };
        let mut rows = Vec::new();
        let mut background = None;
        for layer in array_at(&raw.clip, "lO").iter().filter_map(Value::as_str) {
            self.animation_layer(&mut cx, layer, Inherit::NONE, &[], &mut rows, &mut background);
        }
        // our rows are top first
        rows.reverse();
        let from_file: Vec<Id> = rows.iter().map(|r| r.id).collect();
        if rows.is_empty() {
            let row = self.project.new_animation_layer("Layer 1");
            self.made_row(&row, id);
            rows.push(row);
        }
        let (background, background_visible) = background.unwrap_or((Rgba::WHITE, false));
        let name = str_at(&raw.clip, "na").map_or_else(|| format!("Scene {number}"), str::to_owned);
        let fps = f64_at(&raw.clip, "fr").map_or(fps, fps_of);
        // the thumbnail's frame is kept from the third version of the record on (from 1)
        let thumbnail_frame = if i64_at(&raw.clip, "v").is_some_and(|v| v >= 3) {
            i64_at(&raw.clip, "tF").map_or(1, |f| u32::try_from(f.clamp(1, i64::from(u32::MAX))).unwrap_or(1))
        } else {
            1
        };
        self.orphans(&mut cx);
        for (table, cells) in &raw.rows {
            self.kept.extras.push((Owner::Scene(id), Extra::Row { table: *table, cells: cells.clone() }));
        }
        for _ in 0..raw.lost {
            self.skip("unreadable record (not kept)");
        }
        self.kept.scenes.insert(id, raw.kept.clone());
        self.owner_of.extend(cx.owners);
        if named {
            let size = (self.project.width, self.project.height);
            let snap = Snap::Clip {
                name: name.clone(),
                fps,
                size,
                rows: from_file,
                background,
                background_visible,
                thumbnail_frame,
            };
            self.record((Kind::Object, id), &raw.clip, 0, &[], Inherit::NONE, snap);
        }
        Clip { id, name, fps, layers: rows, background, background_visible, thumbnail_frame }
    }

    /// Notes a row reading made up (with its drawings and layers), as made.
    fn made_row(&mut self, row: &AnimationLayer, scene: Id) {
        for d in &row.drawings {
            for l in &d.layers {
                self.made_layer(l, d.id);
            }
            let layers = d.layers.iter().map(|l| l.id).collect();
            self.kept.made.insert(d.id, Snap::Drawing { row: row.id, start: d.start, length: d.length, layers });
        }
        let snap = Snap::Row {
            scene,
            name: row.name.clone(),
            visible: row.visible,
            locked: row.locked,
            onion: row.onion_skin,
            opacity: row.opacity,
            fill_reference: row.fill_reference,
            drawings: row.drawings.iter().map(|d| d.id).collect(),
            effects: Vec::new(),
        };
        self.kept.made.insert(row.id, snap);
    }

    fn made_layer(&mut self, l: &DrawingLayer, drawing: Id) {
        let snap = Snap::Pixel {
            drawing,
            name: l.name.clone(),
            visible: l.visible,
            locked: l.locked,
            opacity: l.opacity,
            fill_reference: l.fill_reference,
            pixels: l.pixels.clone(),
            shared: None,
            vector: l.vector.clone(),
            keyframes: l.keyframes.clone(),
            effects: Vec::new(),
        };
        self.kept.made.insert(l.id, snap);
    }

    /// Reads the clip's layer `uuid` (and, for a group, those in it) onto `rows`, bottom first;
    /// keeps what isn't a row.
    fn animation_layer(
        &mut self,
        cx: &mut Cx,
        uuid: &str,
        inherit: Inherit,
        path: &[String],
        rows: &mut Vec<AnimationLayer>,
        background: &mut Option<(Rgba, bool)>,
    ) {
        let raw = cx.raw;
        if path.len() > MOST_NESTING || !cx.layers.insert(uuid.to_owned()) {
            self.skip("layer listed twice or nested too deep");
            return;
        }
        let Some((kind, layer)) = raw.layer(uuid) else {
            self.skip("missing layer");
            return;
        };
        let owner = Owner::Scene(cx.clip);
        if i64_at(layer, "V").is_some_and(|v| v > LAYER_VERSION) {
            self.skip(format!("{} from a newer version", kind_name(kind)));
            self.keep_layer(cx, uuid, owner, path, 0);
            return;
        }
        match kind {
            11 if background.is_none() => {
                let colour = get(layer, "co").and_then(first_key).map_or(Rgba::WHITE, rgb);
                let visible = bool_at(layer, "Vi").unwrap_or(true);
                *background = Some((colour, visible));
                if self.name(Kind::Background, cx.clip, Some(uuid)) {
                    let snap = Snap::Background { colour, visible };
                    self.record((Kind::Background, cx.clip), layer, kind, path, inherit, snap);
                } else {
                    self.keep_layer(cx, uuid, owner, path, 0);
                }
            }
            11 => {
                self.skip("second background");
                self.keep_layer(cx, uuid, owner, path, 0);
            }
            10 if bool_at(layer, "iA") == Some(true) => {
                self.skip("sound row");
                self.keep_layer(cx, uuid, owner, path, 0);
            }
            10 => {
                let row = self.row(cx, uuid, layer, inherit, path);
                rows.push(row);
            }
            5 => {
                self.keep_one(cx, uuid, kind, layer, owner, path);
                let within = inherit.within(layer);
                let inner = [path, &[uuid.to_owned()]].concat();
                for child in array_at(layer, "ch").iter().filter_map(Value::as_str) {
                    self.animation_layer(cx, child, within, &inner, rows, background);
                }
                self.skip("group (its rows kept)");
            }
            k => {
                self.skip(kind_name(k));
                self.keep_layer(cx, uuid, owner, path, 0);
            }
        }
    }

    /// Keeps layer `uuid`'s record as it is, for `owner`.
    fn keep_one(&mut self, cx: &mut Cx, uuid: &str, kind: i64, json: &Value, owner: Owner, path: &[String]) {
        cx.owners.insert(uuid.to_owned(), owner);
        let layer = Extra::Layer { uuid: uuid.to_owned(), kind, json: json.clone(), path: path.to_vec() };
        self.kept.extras.push((owner, layer));
    }

    /// Keeps layer `uuid` (taken already) and what hangs from it: a row's drawings and their
    /// layers, a group's children.
    fn keep_layer(&mut self, cx: &mut Cx, uuid: &str, owner: Owner, path: &[String], depth: usize) {
        let raw = cx.raw;
        let Some((kind, json)) = raw.layer(uuid) else { return };
        self.keep_one(cx, uuid, kind, json, owner, path);
        if depth > MOST_KEPT_DEPTH {
            return;
        }
        for d in array_at(json, "dr").iter().filter_map(Value::as_str) {
            if cx.drawings.insert(d.to_owned()) {
                self.keep_drawing(cx, d, owner, depth + 1);
            }
        }
        let inner = [path, &[uuid.to_owned()]].concat();
        for c in array_at(json, "ch").iter().filter_map(Value::as_str) {
            if cx.layers.insert(c.to_owned()) {
                self.keep_layer(cx, c, owner, &inner, depth + 1);
            }
        }
    }

    /// Keeps drawing `uuid` (taken already) and its layers.
    fn keep_drawing(&mut self, cx: &mut Cx, uuid: &str, owner: Owner, depth: usize) {
        let raw = cx.raw;
        let Some(json) = raw.drawing(uuid) else { return };
        cx.owners.insert(uuid.to_owned(), owner);
        self.kept.extras.push((owner, Extra::Drawing { uuid: uuid.to_owned(), json: json.clone() }));
        if depth > MOST_KEPT_DEPTH {
            return;
        }
        for l in array_at(json, "ly").iter().filter_map(Value::as_str) {
            if cx.layers.insert(l.to_owned()) {
                self.keep_layer(cx, l, owner, &[], depth + 1);
            }
        }
    }

    fn row(&mut self, cx: &mut Cx, uuid: &str, layer: &Value, inherit: Inherit, path: &[String]) -> AnimationLayer {
        let raw = cx.raw;
        let id = self.project.new_id();
        let named = self.name(Kind::Object, id, Some(uuid));
        let owner = Owner::Row(id);
        if named {
            cx.owners.insert(uuid.to_owned(), owner);
        }
        let listed: Vec<&str> = array_at(layer, "dr").iter().filter_map(Value::as_str).collect();
        let mut candidates: Vec<(&str, &Value)> = Vec::new();
        if listed.is_empty() {
            // older drawings name their row instead
            for (d_uuid, d) in &raw.drawings {
                if str_at(d, "l") == Some(uuid) && !cx.drawings.contains(d_uuid) {
                    candidates.push((d_uuid, d));
                }
            }
        } else {
            for d_uuid in listed {
                match raw.drawing(d_uuid) {
                    Some(d) => candidates.push((d_uuid, d)),
                    None => self.skip("missing drawing"),
                }
            }
        }
        let mut accepted: Vec<(&str, &Value, i64)> = Vec::new();
        for (d_uuid, d) in candidates {
            if !cx.drawings.insert(d_uuid.to_owned()) {
                self.skip("drawing listed twice");
                continue;
            }
            if i64_at(d, "v").is_some_and(|v| v > DRAWING_VERSION) {
                self.skip("drawing from a newer version");
                self.keep_drawing(cx, d_uuid, owner, 0);
                continue;
            }
            accepted.push((d_uuid, d, i64_at(d, "s").unwrap_or(1).clamp(1, MOST_FRAMES)));
        }
        // in order, never overlapping
        accepted.sort_by_key(|a| a.2);
        let mut drawings: Vec<Drawing> = Vec::with_capacity(accepted.len());
        for (d_uuid, d, start) in accepted {
            if drawings.last().is_some_and(|prev| i64::from(prev.start) == start) {
                self.skip("drawing on the same frame as another");
                self.keep_drawing(cx, d_uuid, owner, 0);
                continue;
            }
            let drawing = self.drawing(cx, d_uuid, d, id);
            drawings.push(drawing);
        }
        // a drawing starting inside the one before cuts it short
        for i in 1..drawings.len() {
            let start = drawings.get(i).map(|d| d.start);
            if let (Some(start), Some(prev)) = (start, drawings.get_mut(i - 1))
                && start <= prev.end()
            {
                prev.length = start.saturating_sub(prev.start).max(1);
                if let Some(Record { snap: Snap::Drawing { length, .. }, .. }) =
                    self.kept.records.get_mut(&(Kind::Object, prev.id))
                {
                    *length = prev.length;
                }
            }
        }
        let effects = self.effects(cx, layer, owner, id);
        let row = AnimationLayer {
            id,
            name: str_at(layer, "Na").unwrap_or("Layer").to_owned(),
            visible: inherit.visible && bool_at(layer, "Vi").unwrap_or(true),
            locked: inherit.locked || bool_at(layer, "Lo").unwrap_or(false),
            onion_skin: bool_at(layer, "oS").unwrap_or(false),
            opacity: (inherit.opacity * opacity(get(layer, "op"))).clamp(0.0, 1.0),
            fill_reference: bool_at(layer, "Fr").unwrap_or(false),
            drawings,
            effects,
        };
        if named {
            let snap = Snap::Row {
                scene: cx.clip,
                name: row.name.clone(),
                visible: row.visible,
                locked: row.locked,
                onion: row.onion_skin,
                opacity: row.opacity,
                fill_reference: row.fill_reference,
                drawings: row.drawings.iter().map(|d| d.id).collect(),
                effects: row.effects.iter().map(|e| e.id).collect(),
            };
            self.record((Kind::Object, id), layer, 10, path, inherit, snap);
        }
        row
    }

    fn drawing(&mut self, cx: &mut Cx, uuid: &str, d: &Value, row: Id) -> Drawing {
        let start = i64_at(d, "s").unwrap_or(1).clamp(1, MOST_FRAMES);
        let end = i64_at(d, "e").unwrap_or(start).clamp(start, MOST_FRAMES);
        let id = self.project.new_id();
        let named = self.name(Kind::Object, id, Some(uuid));
        if named {
            cx.owners.insert(uuid.to_owned(), Owner::Drawing(id));
        }
        let mut layers = Vec::new();
        for l in array_at(d, "ly").iter().filter_map(Value::as_str) {
            self.content_layer(cx, l, Inherit::NONE, &[], &mut layers, id);
        }
        // our layers are top first
        layers.reverse();
        let from_file: Vec<Id> = layers.iter().map(|l| l.id).collect();
        if layers.is_empty() {
            let l = self.project.new_drawing_layer("Layer 1");
            self.made_layer(&l, id);
            layers.push(l);
        }
        let drawing = Drawing { id, start: start as u32, length: (end - start + 1) as u32, layers };
        if named {
            let snap = Snap::Drawing { row, start: drawing.start, length: drawing.length, layers: from_file };
            self.record((Kind::Object, id), d, 0, &[], Inherit::NONE, snap);
        }
        drawing
    }

    /// Reads a drawing's layer `uuid` (and, for a group, those in it) onto `out`, bottom first;
    /// keeps what isn't a pixel layer.
    fn content_layer(
        &mut self,
        cx: &mut Cx,
        uuid: &str,
        inherit: Inherit,
        path: &[String],
        out: &mut Vec<DrawingLayer>,
        drawing: Id,
    ) {
        let raw = cx.raw;
        if path.len() > MOST_NESTING || !cx.layers.insert(uuid.to_owned()) {
            self.skip("layer listed twice or nested too deep");
            return;
        }
        let Some((kind, layer)) = raw.layer(uuid) else {
            self.skip("missing layer");
            return;
        };
        let owner = Owner::Drawing(drawing);
        if i64_at(layer, "V").is_some_and(|v| v > LAYER_VERSION) {
            self.skip(format!("{} from a newer version", kind_name(kind)));
            self.keep_layer(cx, uuid, owner, path, 0);
            return;
        }
        match kind {
            0 if self.layers_read >= MOST_LAYERS => {
                self.skip("pixel layer past the most read");
                self.keep_layer(cx, uuid, owner, path, 0);
            }
            0 => {
                self.layers_read += 1;
                let mut l = self.pixel_layer(uuid, layer, inherit, path, drawing);
                self.layer_effects(cx, layer, owner, &mut l);
                out.push(l);
            }
            1 if self.layers_read >= MOST_LAYERS || i64_at(layer, "v").is_some_and(|v| v > VECTOR_VERSION) => {
                self.skip("vector layer past the most read or from a newer version");
                self.keep_layer(cx, uuid, owner, path, 0);
            }
            1 => {
                self.layers_read += 1;
                let mut l = self.vector_layer(uuid, layer, inherit, path, drawing);
                self.layer_effects(cx, layer, owner, &mut l);
                out.push(l);
            }
            5 => {
                self.keep_one(cx, uuid, kind, layer, owner, path);
                let within = inherit.within(layer);
                let inner = [path, &[uuid.to_owned()]].concat();
                for child in array_at(layer, "ch").iter().filter_map(Value::as_str) {
                    self.content_layer(cx, child, within, &inner, out, drawing);
                }
                self.skip("group (its layers kept)");
            }
            k => {
                self.skip(kind_name(k));
                self.keep_layer(cx, uuid, owner, path, 0);
            }
        }
    }

    fn pixel_layer(
        &mut self,
        uuid: &str,
        layer: &Value,
        inherit: Inherit,
        path: &[String],
        drawing: Id,
    ) -> DrawingLayer {
        let id = self.project.new_id();
        let named = self.name(Kind::Object, id, Some(uuid));
        let mut pixels = Raster::new(self.project.width, self.project.height);
        let mut row = None;
        if let Some((shared, at)) = self.shared.get(uuid).cloned() {
            self.paint(&mut pixels, &shared, get(layer, "tf"));
            if is_plain(&shared.texture) {
                self.name(Kind::Texture, id, Some(&shared.texture));
            }
            if named && self.claimed.insert(at) {
                row = self.shared_rows.get(at).cloned();
            }
        }
        if i64_at(layer, "bM").is_some_and(|b| b != 0) {
            self.skip("blend mode (drawn as normal)");
        }
        if get(layer, "MD").and_then(|m| bool_at(m, "cl")) == Some(true) {
            self.skip("clipping mask (drawn unclipped)");
        }
        let l = DrawingLayer {
            id,
            name: str_at(layer, "Na").unwrap_or("Layer").to_owned(),
            visible: inherit.visible && bool_at(layer, "Vi").unwrap_or(true),
            locked: inherit.locked || bool_at(layer, "Lo").unwrap_or(false),
            opacity: (inherit.opacity * opacity(get(layer, "op"))).clamp(0.0, 1.0),
            fill_reference: bool_at(layer, "Fr").unwrap_or(false),
            pixels,
            vector: None,
            keyframes: layer_keyframes(layer, 4),
            effects: Vec::new(),
        };
        if named {
            let snap = Snap::Pixel {
                drawing,
                name: l.name.clone(),
                visible: l.visible,
                locked: l.locked,
                opacity: l.opacity,
                fill_reference: l.fill_reference,
                pixels: l.pixels.clone(),
                shared: row,
                vector: None,
                keyframes: l.keyframes.clone(),
                effects: Vec::new(),
            };
            self.record((Kind::Object, id), layer, 0, path, inherit, snap);
        }
        l
    }

    /// A vector layer: its shapes placed on the canvas by its transform (the older form's strokes
    /// become filled shapes).
    fn vector_layer(
        &mut self,
        uuid: &str,
        layer: &Value,
        inherit: Inherit,
        path: &[String],
        drawing: Id,
    ) -> DrawingLayer {
        let id = self.project.new_id();
        let named = self.name(Kind::Object, id, Some(uuid));
        let mut art = if i64_at(layer, "v").unwrap_or(VECTOR_VERSION) >= VECTOR_VERSION {
            VectorArt::read(array_at(layer, "s"))
        } else {
            VectorArt { shapes: array_at(layer, "st").iter().filter_map(legacy_stroke).collect() }
        };
        let placed = Placement::of(get(layer, "tf"));
        if !placed.is_identity() {
            art = art.mapped(placed.affine());
        }
        if i64_at(layer, "bM").is_some_and(|b| b != 0) {
            self.skip("blend mode (drawn as normal)");
        }
        if get(layer, "MD").and_then(|m| bool_at(m, "cl")) == Some(true) {
            self.skip("clipping mask (drawn unclipped)");
        }
        let mut l = DrawingLayer {
            id,
            name: str_at(layer, "Na").unwrap_or("Layer").to_owned(),
            visible: inherit.visible && bool_at(layer, "Vi").unwrap_or(true),
            locked: inherit.locked || bool_at(layer, "Lo").unwrap_or(false),
            opacity: (inherit.opacity * opacity(get(layer, "op"))).clamp(0.0, 1.0),
            fill_reference: bool_at(layer, "Fr").unwrap_or(false),
            pixels: Raster::new(self.project.width, self.project.height),
            vector: Some(art),
            keyframes: layer_keyframes(layer, VECTOR_VERSION),
            effects: Vec::new(),
        };
        l.redraw();
        if named {
            let snap = Snap::Pixel {
                drawing,
                name: l.name.clone(),
                visible: l.visible,
                locked: l.locked,
                opacity: l.opacity,
                fill_reference: l.fill_reference,
                pixels: Raster::new(1, 1),
                shared: None,
                vector: l.vector.clone(),
                keyframes: l.keyframes.clone(),
                effects: Vec::new(),
            };
            self.record((Kind::Object, id), layer, 1, path, inherit, snap);
        }
        l
    }

    /// Paints a layer's picture where it belongs.
    fn paint(&mut self, pixels: &mut Raster, shared: &Shared, tf: Option<&Value>) {
        if !is_plain(&shared.texture) {
            self.skip("picture with an unusable name");
            return;
        }
        let decoded = match self.textures.get(&shared.texture) {
            None => Err("missing picture"),
            Some(bytes) => {
                // its size first: a damaged or crafted file could claim a huge one
                let (w, h) = match bytes.get(6..10) {
                    Some(&[a, b, c, d]) => (u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d])),
                    _ => (0, 0),
                };
                if usize::from(w) * usize::from(h) > MOST_PIXELS {
                    Err("picture too large")
                } else {
                    texture::decode(bytes).ok_or("damaged picture")
                }
            }
        };
        let t = match decoded {
            Ok(t) => t,
            Err(why) => {
                self.skip(why);
                return;
            }
        };
        // the file keeps blue, green, red, alpha
        let mut px = t.pixels;
        for p in px.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        // an area smaller than the picture: its top-left part
        let (w, h) = (u32::from(t.width), u32::from(t.height));
        let (aw, ah) = (shared.w.min(w), shared.h.min(h));
        if aw == 0 || ah == 0 {
            return;
        }
        if (aw, ah) != (w, h) {
            px = px
                .chunks_exact(w as usize * 4)
                .take(ah as usize)
                .flat_map(|row| row.get(..aw as usize * 4).unwrap_or_default().iter().copied())
                .collect();
        }
        let placed = Placement::of(tf);
        if placed.is_move() {
            let (dx, dy) = placed.offset();
            pixels.paste(shared.x.saturating_add(dx), shared.y.saturating_add(dy), aw, ah, &px);
        } else {
            let canvas = (pixels.width(), pixels.height());
            if let Some((x, y, bw, bh, out)) = placed.resample(&px, aw, ah, shared.x, shared.y, canvas) {
                pixels.paste(x, y, bw, bh, &out);
            }
            self.skip("turned or scaled layer (redrawn in place)");
        }
    }

    /// The effects a layer's `Ef` lists, read in order, each recorded with `host` as the layer
    /// carrying it. Those of a newer version are kept for `owner` as they are; ids naming no
    /// effect stay in the list as they were.
    fn effects(&mut self, cx: &mut Cx, layer: &Value, owner: Owner, host: Id) -> Vec<Effect> {
        let raw = cx.raw;
        let mut out = Vec::new();
        for uuid in array_at(layer, "Ef").iter().filter_map(Value::as_str) {
            let Some((kind, json)) = raw.layer(uuid).filter(|(k, _)| effects::is_effect(*k)) else { continue };
            if !cx.layers.insert(uuid.to_owned()) {
                continue;
            }
            if i64_at(json, "V").is_some_and(|v| v > LAYER_VERSION) {
                self.skip("effect from a newer version");
                self.keep_one(cx, uuid, kind, json, owner, &[]);
                continue;
            }
            let id = self.project.new_id();
            let effect = Effect::read(id, kind, json);
            if matches!(effect.kind, EffectKind::Other { .. }) {
                self.skip(format!("{} effect (kept, not drawn)", effects::default_name(kind).to_lowercase()));
            }
            if self.name(Kind::Object, id, Some(uuid)) {
                cx.owners.insert(uuid.to_owned(), owner);
                let snap = Snap::Effect { host, effect: effect.clone() };
                self.record((Kind::Object, id), json, kind, &[], Inherit::NONE, snap);
            }
            out.push(effect);
        }
        out
    }

    /// Reads drawing layer `l`'s effects from its record `layer`.
    fn layer_effects(&mut self, cx: &mut Cx, layer: &Value, owner: Owner, l: &mut DrawingLayer) {
        l.effects = self.effects(cx, layer, owner, l.id);
        if let Some(Record { snap: Snap::Pixel { effects, .. }, .. }) = self.kept.records.get_mut(&(Kind::Object, l.id))
        {
            *effects = l.effects.iter().map(|e| e.id).collect();
        }
    }

    /// Keeps the scene's records nothing listed: each with the row (or drawing) it names, else
    /// with the scene.
    fn orphans(&mut self, cx: &mut Cx) {
        let raw = cx.raw;
        let scene = Owner::Scene(cx.clip);
        for (uuid, json) in &raw.drawings {
            if cx.drawings.insert(uuid.clone()) {
                let owner = str_at(json, "l").and_then(|l| cx.owners.get(l)).copied().unwrap_or(scene);
                cx.owners.insert(uuid.clone(), owner);
                self.kept.extras.push((owner, Extra::Drawing { uuid: uuid.clone(), json: json.clone() }));
            }
        }
        for (uuid, kind, json) in &raw.layers {
            if cx.layers.insert(uuid.clone()) {
                let owner = str_at(json, "DI").and_then(|d| cx.owners.get(d)).copied().unwrap_or(scene);
                self.keep_one(cx, uuid, *kind, json, owner, &[]);
            }
        }
    }

    /// The editor's state from the file's, with its UUIDs found among what was read.
    fn edit_state(&self, e: &Value, scenes: &[String]) -> EditState {
        let mut st = EditState::default();
        if i64_at(e, "v").is_some_and(|v| v > EDIT_VERSION) {
            return st;
        }
        let by_uuid: HashMap<&str, Id> = self
            .uuids
            .iter()
            .filter(|((kind, _), _)| *kind == Kind::Object)
            .map(|((_, id), u)| (u.as_str(), *id))
            .collect();
        st.frame = i64_at(e, "cF").unwrap_or(1).clamp(1, MOST_FRAMES) as u32;
        let open = str_at(e, "sC");
        st.scene = open.and_then(|s| scenes.iter().position(|x| x == s)).unwrap_or(0);
        if let Some(clip) = self.project.scenes.get(st.scene) {
            let row = str_at(e, "sAL")
                .and_then(|u| by_uuid.get(u))
                .and_then(|id| clip.layers.iter().position(|r| r.id == *id));
            st.layer = row.unwrap_or(0);
            let layer = str_at(e, "sCL").and_then(|u| by_uuid.get(u));
            if let (Some(row), Some(layer)) = (clip.layers.get(st.layer), layer) {
                let drawing = row.drawings.iter().find(|d| d.covers(st.frame));
                st.drawing_layer = drawing.and_then(|d| d.layers.iter().position(|l| l.id == *layer)).unwrap_or(0);
            }
        }
        if let Some(o) = get(e, "oS") {
            st.onion = onion(o);
        }
        st.magnetic = bool_at(e, "mT").unwrap_or(true);
        st.effects_enabled = bool_at(e, "eE").unwrap_or(true);
        // newer files keep these per scene (pairs of the scene's UUID and its state), older ones once
        let pairs = array_at(e, "pCS");
        let own = pairs
            .as_chunks::<2>()
            .0
            .iter()
            .find(|[scene, _]| scene.as_str().is_some_and(|s| Some(s) == open))
            .map(|[_, per]| per);
        let per = own.unwrap_or(e);
        st.onion_enabled = bool_at(per, "oSE").unwrap_or(false);
        if let Some(l) = get(per, "lo") {
            st.looping = looping(l);
        }
        st.keyframe_mode = i64_at(per, "tM") == Some(1);
        if let Some(x) = get(e, "exS") {
            let side =
                |k: &str| get(x, "re").and_then(|r| i64_at(r, k)).filter(|v| *v > 0).map(|v| v.min(1 << 16) as u32);
            let canvas = (self.project.width, self.project.height);
            st.export = super::ProjectExport {
                size: side("w").zip(side("h")).filter(|s| *s != canvas),
                audio: bool_at(x, "iA").unwrap_or(true),
                transparency: bool_at(x, "iT").unwrap_or(false),
                codec: i64_at(x, "vC").unwrap_or(0).clamp(0, 2) as u8,
            };
        }
        st
    }
}

/// A colour from `{"r","g","b"}` (0..1 each), opaque.
/// A layer's keyframes: its `K`, and in a record older than version `current`, an opacity kept
/// inline with more than one key (one key is only the plain value).
fn layer_keyframes(layer: &Value, current: i64) -> Keyframes {
    let mut k = Keyframes::read(get(layer, "K"));
    if i64_at(layer, "v").unwrap_or(current) < current
        && k.channel(OPACITY).is_none()
        && let Some(c) = Keyframes::from_inline(OPACITY, get(layer, "op"))
    {
        k.channels.retain(|c| c.id != OPACITY);
        k.channels.push(c);
    }
    k
}

/// A stroke of the older vector layers: runs of points (start, two handles, end, two handles,
/// end...) filled with one colour; a run of fewer than four points has no curve and is left out.
fn legacy_stroke(v: &Value) -> Option<VectorShape> {
    let point = |p: &Value| -> Option<Vec2> {
        let a = p.as_array()?;
        let v = Vec2::new(number(a.first()?)? as f32, number(a.get(1)?)? as f32);
        v.is_finite().then_some(v)
    };
    let mut subpaths = Vec::new();
    for run in array_at(v, "sp").iter().filter_map(Value::as_array) {
        let pts: Vec<Vec2> = run.iter().take(crate::vector::MOST_POINTS).filter_map(point).collect();
        let curves = pts.len().saturating_sub(1) / 3;
        if curves == 0 {
            continue;
        }
        let at = |i: usize| pts.get(i).copied().unwrap_or_default();
        let mut points = Vec::with_capacity(curves);
        for k in 0..curves {
            let start = at(3 * k);
            // the handle into this point is the previous curve's second (the last curve's, first)
            let inward = if k == 0 { at(3 * curves - 1) } else { at(3 * k - 1) };
            let outward = at(3 * k + 1);
            points.push(PathPoint {
                at: start,
                inward: (inward != start).then_some(inward),
                outward: (outward != start).then_some(outward),
            });
        }
        subpaths.push(Subpath { points, closed: true });
    }
    let colour = get(v, "co").map_or(Rgba::BLACK, |c| {
        let part = |k: &str, d: f64| f64_at(c, k).unwrap_or(d) as f32;
        Rgba::new(part("r", 0.0), part("g", 0.0), part("b", 0.0), part("a", 1.0)).clamped()
    });
    Some(VectorShape { subpaths, fill: Paint::Colour(colour), ..VectorShape::default() })
}

fn rgb(v: &Value) -> Rgba {
    let c = |k: &str| f64_at(v, k).unwrap_or(1.0) as f32;
    Rgba::new(c("r"), c("g"), c("b"), 1.0).clamped()
}

fn onion(v: &Value) -> OnionSkin {
    let mut o = OnionSkin::default();
    let count = |k: &str, d: u32| i64_at(v, k).map_or(d, |n| n.clamp(0, i64::from(MAX_COUNT)) as u32);
    o.before = count("b", o.before);
    o.after = count("a", o.after);
    if let Some(c) = get(v, "bC") {
        o.before_colour = rgb(c);
    }
    if let Some(c) = get(v, "aC") {
        o.after_colour = rgb(c);
    }
    o.mode = if i64_at(v, "m") == Some(1) { OnionMode::Frames } else { OnionMode::Drawings };
    o.order = if i64_at(v, "o") == Some(1) { OnionOrder::InFront } else { OnionOrder::Behind };
    o.tinted = i64_at(v, "t") != Some(1);
    o.looped = bool_at(v, "l").unwrap_or(false);
    let ramp = |k: &str, out: &mut [f32; 5]| {
        for (o, x) in out.iter_mut().zip(array_at(v, k)) {
            if let Some(x) = number(x) {
                *o = x.clamp(0.0, 1.0) as f32;
            }
        }
    };
    ramp("bO", &mut o.before_opacity);
    ramp("aO", &mut o.after_opacity);
    o
}

fn looping(v: &Value) -> Loop {
    let frame = |k: &str| get(v, k).and_then(int).map(|f| f.clamp(1, MOST_FRAMES) as u32);
    Loop {
        enabled: bool_at(v, "en").unwrap_or(false),
        // the file always has a start: the first frame is the same as none
        start: frame("s").filter(|s| *s > 1),
        end: frame("e"),
        mode: if i64_at(v, "md") == Some(1) { LoopMode::Boomerang } else { LoopMode::Normal },
    }
}

/// Keeps the project folder's files we don't read or write anew, as they are: clips we don't
/// read (those of the older form to write in the database form), our scenes' thumbnails (for
/// scenes saved unchanged), and everything else. The pictures rows name are kept already.
fn other_files(src: &dyn Source, scenes: &[String], pk: &mut ProjectKept) {
    let ours: HashSet<&str> = scenes.iter().map(String::as_str).collect();
    for entry in src.list() {
        if let Some(dir) = entry.strip_suffix('/') {
            if is_safe_path(dir) {
                pk.folders.insert(dir.to_owned());
            }
            continue;
        }
        if !is_safe_path(&entry) {
            continue;
        }
        // a database's journal beside it would be wrong for the one written anew
        let (base, beside) = ["-journal", "-wal", "-shm"]
            .iter()
            .find_map(|s| entry.strip_suffix(s).map(|b| (b, true)))
            .unwrap_or((entry.as_str(), false));
        if base == "data" {
            continue;
        }
        if let Some(clip) = base.strip_prefix("Animations/").and_then(|n| n.strip_suffix(".tsanim")) {
            if ours.contains(clip) {
                continue;
            }
            if !beside {
                let Some(bytes) = src.file(&entry) else { continue };
                match legacy_clip(&bytes).filter(|_| is_plain(clip)) {
                    Some(json) => pk.legacy_clips.push((clip.to_owned(), json)),
                    None => {
                        pk.files.insert(entry, bytes);
                    }
                }
                continue;
            }
        }
        if !beside
            && let Some(scene) = base.strip_prefix("Thumbnails/").and_then(|n| n.strip_suffix(".png"))
            && ours.contains(scene)
        {
            if let Some(bytes) = src.file(&entry) {
                pk.thumbnails.insert(scene.to_owned(), bytes);
            }
            continue;
        }
        if !beside && base.strip_prefix("Textures/").is_some_and(|t| pk.textures.contains_key(t)) {
            continue;
        }
        if let Some(bytes) = src.file(&entry) {
            pk.files.insert(entry, bytes);
        }
    }
}

/// What the projects screen shows of the project in `src`, read from `data` and the picture of
/// the scene standing for it (never its scenes' pictures).
pub(super) fn summary(src: &dyn Source) -> Result<super::Summary, Error> {
    let data = src.file("data").ok_or_else(|| Error::NotAProject("no project data".into()))?;
    let head = if sqlite::is_database(&data) { head_from_database(&data)? } else { head_from_json(&data)? };
    let scene = head.thumbnail.filter(|t| head.scenes.contains(t)).or_else(|| head.scenes.first().cloned());
    let thumbnail = scene
        .filter(|s| is_plain(s))
        .and_then(|s| src.file(&format!("Thumbnails/{s}.png")))
        .and_then(|png| super::png::decode(&png));
    Ok(super::Summary {
        id: head.id,
        name: head.name,
        width: head.size.0,
        height: head.size.1,
        fps: head.fps,
        created: head.created.as_deref().and_then(super::json::parse_date),
        opened: head.opened.as_deref().and_then(super::json::parse_date),
        thumbnail,
    })
}

/// Reads the project in `src`.
pub(super) fn project(src: &dyn Source) -> Result<Opened, Error> {
    let data = src.file("data").ok_or_else(|| Error::NotAProject("no project data".into()))?;
    let head = if sqlite::is_database(&data) { head_from_database(&data)? } else { head_from_json(&data)? };
    let mut shared = HashMap::new();
    let mut textures = BTreeMap::new();
    for (at, row) in head.shared.iter().enumerate() {
        let Some(texture) = text_of(row, 2) else { continue };
        // every picture a row names, read once
        if is_plain(texture)
            && !textures.contains_key(texture)
            && let Some(bytes) = src.file(&format!("Textures/{texture}"))
        {
            textures.insert(texture.to_owned(), bytes);
        }
        if int_of(row, 1).is_some_and(|k| k != 1) {
            continue;
        }
        let Some(owner) = text_of(row, 0) else { continue };
        let area = (int_of(row, 5), int_of(row, 6), int_of(row, 7), int_of(row, 8));
        let size = (int_of(row, 3), int_of(row, 4));
        shared.entry(owner.to_owned()).or_insert((shared_of(texture, area, size), at));
    }
    let mut r = Reader {
        project: Project::blank(&head.name, head.size.0, head.size.1),
        shared,
        shared_rows: head.shared.clone(),
        claimed: HashSet::new(),
        textures,
        uuids: HashMap::new(),
        used: HashSet::new(),
        skipped: BTreeMap::new(),
        layers_read: 0,
        kept: Kept::default(),
        owner_of: HashMap::new(),
    };
    let mut scenes: Vec<String> = Vec::new();
    let mut newer = false;
    for (i, uuid) in head.scenes.iter().enumerate() {
        if !is_plain(uuid) {
            r.skip("scene with an unusable name");
            continue;
        }
        if scenes.contains(uuid) {
            continue;
        }
        let Some(bytes) = src.file(&format!("Animations/{uuid}.tsanim")) else {
            r.skip("missing scene");
            continue;
        };
        match raw_clip(&bytes) {
            Ok(raw) => {
                let clip = r.clip(uuid, &raw, head.fps, i + 1);
                r.project.scenes.push(clip);
                scenes.push(uuid.clone());
            }
            Err(ClipError::Newer) => {
                newer = true;
                r.skip("scene from a newer version");
            }
            Err(ClipError::Damaged) => r.skip("damaged scene"),
        }
    }
    if r.project.scenes.is_empty() {
        return Err(if newer {
            Error::Unsupported("its scenes are from a newer version".into())
        } else {
            Error::Damaged("no scene could be read".into())
        });
    }
    for _ in head.scenes.len()..head.clips.len() {
        r.skip("symbol (a scene of its own inside scenes)");
    }
    // picture rows no layer of ours holds: with the kept layer they belong to, else the project's
    for (at, row) in head.shared.iter().enumerate() {
        if r.claimed.contains(&at) {
            continue;
        }
        let owner = text_of(row, 0).and_then(|o| r.owner_of.get(o)).copied().unwrap_or(Owner::Project);
        r.kept.extras.push((owner, Extra::Shared(row.clone())));
    }
    let state = head.edit.as_ref().map(|e| r.edit_state(e, &scenes)).unwrap_or_default();
    let mut project = r.project;
    project.file = FileIds::read(head.id, head.created, r.uuids);
    let mut pk = head.kept;
    pk.name = project.name.clone();
    pk.size = (project.width, project.height);
    pk.edit_view = head.edit.is_some().then(|| kept::edit_view(&project, &state, &scenes));
    pk.edit = head.edit;
    pk.scenes = head.scenes;
    pk.textures = r.textures;
    other_files(src, &scenes, &mut pk);
    pk.scenes_read = scenes;
    let mut kept = r.kept;
    kept.project = Some(pk);
    project.file = project.file.with_kept(kept);
    Ok(Opened { project, state, skipped: r.skipped.into_iter().collect() })
}
