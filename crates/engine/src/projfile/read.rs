//! Reading a project folder into our model, from either form: SQLite databases holding JSON, or
//! the older plain JSON files.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::Value;

use super::ids::{FileIds, Kind, is_plain};
use super::json::{array_at, bool_at, f64_at, first_number, get, i64_at, int, number, str_at};
use super::sqlite::{self, Table, Value as Cell};
use super::{EditState, Error, Opened, Source};
use crate::colour::Rgba;
use crate::onion::{MAX_COUNT, OnionMode, OnionOrder, OnionSkin};
use crate::playback::{Loop, LoopMode};
use crate::project::{AnimationLayer, Clip, Drawing, DrawingLayer, Id, MAX_FPS, MAX_SIDE, MIN_FPS, MIN_SIDE, Project};
use crate::raster::Raster;
use crate::texture;

/// The newest versions we read: the project database's, the project record's, the older JSON
/// project's, a scene's, a drawing's, a layer's common part's and the editor state's.
const DATABASE_VERSION: i64 = 1;
const RECORD_VERSION: i64 = 1;
const JSON_PROJECT_VERSION: i64 = 3;
const SCENE_DATABASE_VERSION: i64 = 1;
const CLIP_VERSION: i64 = 5;
const DRAWING_VERSION: i64 = 3;
const LAYER_VERSION: i64 = 3;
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

/// What `data` says of the project.
struct Head {
    id: String,
    name: String,
    size: (u32, u32),
    fps: u32,
    created: Option<String>,
    /// The scenes' UUIDs, in order.
    scenes: Vec<String>,
    /// How many clips the project has in all (scenes and the symbols' own).
    clips: usize,
    /// Each painted pixel layer's picture, by the layer's UUID.
    shared: HashMap<String, Shared>,
    edit: Option<Value>,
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

/// The rows of `table` as maps of column to value.
fn rows(table: &Table) -> impl Iterator<Item = HashMap<String, &Cell>> {
    table
        .rows
        .iter()
        .map(|row| table.columns.iter().zip(row).map(|(c, v)| (c.to_ascii_lowercase(), v)).collect::<HashMap<_, _>>())
}

fn text<'a>(row: &HashMap<String, &'a Cell>, column: &str) -> Option<&'a str> {
    row.get(column).and_then(|v| v.as_text())
}

fn integer(row: &HashMap<String, &Cell>, column: &str) -> Option<i64> {
    row.get(column).and_then(|v| v.as_int())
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
        scenes: Vec::new(),
        clips: 0,
        shared: HashMap::new(),
        edit: None,
    }
}

fn head_from_database(bytes: &[u8]) -> Result<Head, Error> {
    let db = sqlite::open(bytes).ok_or_else(|| Error::Damaged("the project database can't be read".into()))?;
    let ints: HashMap<String, i64> = db
        .table("meta_i")
        .map(|t| rows(&t).filter_map(|r| Some((text(&r, "key")?.to_owned(), integer(&r, "value")?))).collect())
        .unwrap_or_default();
    let version = *ints.get("v").ok_or_else(|| Error::Damaged("the project database has no version".into()))?;
    if version > DATABASE_VERSION {
        return Err(Error::Unsupported(format!("project database version {version}")));
    }
    let mut blobs: HashMap<String, Value> = db
        .table("meta_d")
        .map(|t| {
            rows(&t).filter_map(|r| Some((text(&r, "key")?.to_owned(), parse(r.get("value")?.as_bytes()?)?))).collect()
        })
        .unwrap_or_default();
    let record = blobs.get("me").ok_or_else(|| Error::Damaged("the project has no record".into()))?;
    let record_version = i64_at(record, "v").unwrap_or(1);
    if record_version > RECORD_VERSION {
        return Err(Error::Unsupported(format!("project record version {record_version}")));
    }
    let mut head = head_fields(record);
    if let Some(t) = db.table("scenes") {
        let mut scenes: Vec<(i64, String)> =
            rows(&t).filter_map(|r| Some((integer(&r, "index").unwrap_or(0), text(&r, "id")?.to_owned()))).collect();
        scenes.sort_by_key(|s| s.0);
        head.scenes = scenes.into_iter().map(|s| s.1).collect();
    }
    head.clips = db.table("res_anim_clips").map_or(0, |t| t.rows.len());
    if let Some(t) = db.table("res_shared_textures") {
        for r in rows(&t) {
            if integer(&r, "ownertype").is_some_and(|k| k != 1) {
                continue;
            }
            let (Some(owner), Some(texture)) = (text(&r, "ownerid"), text(&r, "textureid")) else { continue };
            let area = (integer(&r, "x"), integer(&r, "y"), integer(&r, "w"), integer(&r, "h"));
            let size = (integer(&r, "width"), integer(&r, "height"));
            head.shared.insert(owner.to_owned(), shared(texture, area, size));
        }
    }
    head.edit = blobs.remove("eS");
    Ok(head)
}

fn shared(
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

fn head_from_json(bytes: &[u8]) -> Result<Head, Error> {
    let d = parse(bytes)
        .filter(Value::is_object)
        .ok_or_else(|| Error::NotAProject("the project data is neither a database nor JSON".into()))?;
    let version = i64_at(&d, "v").unwrap_or(1);
    if version > JSON_PROJECT_VERSION {
        return Err(Error::Unsupported(format!("project version {version}")));
    }
    let mut head = head_fields(&d);
    head.scenes =
        array_at(&d, "sc").iter().filter_map(|s| s.as_str().or_else(|| str_at(s, "id")).map(str::to_owned)).collect();
    let resources = get(&d, "rs").cloned().unwrap_or(Value::Null);
    head.clips = array_at(&resources, "an").len();
    // owners and their pictures, one after the other
    for [owner, value] in array_at(&resources, "sT").as_chunks::<2>().0 {
        if i64_at(owner, "t").is_some_and(|k| k != 1) {
            continue;
        }
        let (Some(layer), Some(tx)) = (str_at(owner, "l"), get(value, "tx")) else { continue };
        let Some(texture) = str_at(tx, "id") else { continue };
        let area = get(value, "cA");
        let o = area.and_then(|a| get(a, "o"));
        let s = area.and_then(|a| get(a, "s"));
        let sz = get(tx, "sz");
        let at = |v: Option<&Value>, k: &str| v.and_then(|v| i64_at(v, k));
        head.shared.insert(
            layer.to_owned(),
            shared(texture, (at(o, "x"), at(o, "y"), at(s, "x"), at(s, "y")), (at(sz, "x"), at(sz, "y"))),
        );
    }
    head.edit = get(&d, "eS").cloned();
    Ok(head)
}

/// A scene's records: the clip itself, its layers (kind and JSON) and drawings, by UUID.
struct RawClip {
    clip: Value,
    layers: HashMap<String, (i64, Value)>,
    drawings: HashMap<String, Value>,
}

/// Why a scene was left out.
enum ClipError {
    Newer,
    Damaged,
}

fn raw_clip(bytes: &[u8]) -> Result<RawClip, ClipError> {
    let raw = if sqlite::is_database(bytes) {
        let db = sqlite::open(bytes).ok_or(ClipError::Damaged)?;
        let version = db
            .table("meta_i")
            .and_then(|t| rows(&t).find(|r| text(r, "key") == Some("v")).and_then(|r| integer(&r, "value")));
        if version.is_some_and(|v| v > SCENE_DATABASE_VERSION) {
            return Err(ClipError::Newer);
        }
        let clip = db
            .table("animationClip")
            .and_then(|t| rows(&t).find_map(|r| parse(r.get("data")?.as_bytes()?)))
            .ok_or(ClipError::Damaged)?;
        let mut layers = HashMap::new();
        if let Some(t) = db.table("layers") {
            for r in rows(&t) {
                let (Some(kind), Some(json)) = (integer(&r, "type"), r.get("data").and_then(|v| parse(v.as_bytes()?)))
                else {
                    continue;
                };
                let Some(id) = text(&r, "id").or_else(|| str_at(&json, "Id")).map(str::to_owned) else { continue };
                layers.insert(id, (kind, json));
            }
        }
        let mut drawings = HashMap::new();
        if let Some(t) = db.table("drawings") {
            for r in rows(&t) {
                let Some(json) = r.get("data").and_then(|v| parse(v.as_bytes()?)) else { continue };
                let Some(id) = text(&r, "id").or_else(|| str_at(&json, "id")).map(str::to_owned) else { continue };
                drawings.insert(id, json);
            }
        }
        RawClip { clip, layers, drawings }
    } else {
        let clip = parse(bytes).filter(Value::is_object).ok_or(ClipError::Damaged)?;
        let mut layers = HashMap::new();
        for wrapper in array_at(&clip, "ly") {
            let (Some(kind), Some(json)) = (i64_at(wrapper, "t"), get(wrapper, "l")) else { continue };
            let Some(id) = str_at(json, "Id") else { continue };
            layers.insert(id.to_owned(), (kind, json.clone()));
        }
        let mut drawings = HashMap::new();
        for d in array_at(&clip, "dr") {
            if let Some(id) = str_at(d, "id") {
                drawings.insert(id.to_owned(), d.clone());
            }
        }
        RawClip { clip, layers, drawings }
    };
    if i64_at(&raw.clip, "v").is_some_and(|v| v > CLIP_VERSION) {
        return Err(ClipError::Newer);
    }
    Ok(raw)
}

/// What a group passes down to the layers in it.
#[derive(Clone, Copy)]
struct Inherit {
    visible: bool,
    locked: bool,
    opacity: f32,
}

impl Inherit {
    const NONE: Inherit = Inherit { visible: true, locked: false, opacity: 1.0 };

    /// Within group `g`, itself within this.
    fn within(self, g: &Value) -> Inherit {
        Inherit {
            visible: self.visible && bool_at(g, "Vi").unwrap_or(true),
            locked: self.locked || bool_at(g, "Lo").unwrap_or(false),
            opacity: self.opacity * opacity(get(g, "op")),
        }
    }
}

/// An opacity, plain or keyframed (at its first key), within 0..1.
fn opacity(v: Option<&Value>) -> f32 {
    v.and_then(first_number).map_or(1.0, |o| o.clamp(0.0, 1.0) as f32)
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
struct Placement {
    x: f64,
    y: f64,
    pivot_x: f64,
    pivot_y: f64,
    rotation: f64,
    scale_x: f64,
    scale_y: f64,
}

impl Placement {
    /// From a transform's JSON, each part at its first key.
    fn of(tf: Option<&Value>) -> Placement {
        let tf = tf.cloned().unwrap_or(Value::Null);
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
    fn is_move(&self) -> bool {
        self.rotation.abs() < 1e-9 && (self.scale_x - 1.0).abs() < 1e-9 && (self.scale_y - 1.0).abs() < 1e-9
    }

    /// Where the canvas point `(px, py)` of the layer's content shows.
    fn forward(&self, px: f64, py: f64) -> (f64, f64) {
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

struct Reader<'a> {
    src: &'a dyn Source,
    project: Project,
    shared: HashMap<String, Shared>,
    uuids: HashMap<(Kind, Id), String>,
    /// UUIDs given out already: one the file repeats names only the first thing it names.
    used: HashSet<String>,
    skipped: BTreeMap<String, usize>,
    layers_read: usize,
}

impl Reader<'_> {
    fn skip(&mut self, what: impl Into<String>) {
        *self.skipped.entry(what.into()).or_default() += 1;
    }

    fn name(&mut self, kind: Kind, id: Id, uuid: Option<&str>) {
        if let Some(u) = uuid.filter(|u| !u.is_empty())
            && self.used.insert(format!("{kind:?}{u}"))
        {
            self.uuids.insert((kind, id), u.to_owned());
        }
    }

    fn clip(&mut self, uuid: &str, raw: &RawClip, fps: u32, number: usize) -> Clip {
        let id = self.project.new_id();
        self.name(Kind::Object, id, Some(uuid));
        let mut rows = Vec::new();
        let mut background = None;
        let mut seen = HashSet::new();
        for layer in array_at(&raw.clip, "lO").iter().filter_map(Value::as_str) {
            self.animation_layer(raw, layer, Inherit::NONE, 0, &mut seen, &mut rows, &mut background, id);
        }
        // our rows are top first
        rows.reverse();
        if rows.is_empty() {
            rows.push(self.project.new_animation_layer("Layer 1"));
        }
        let (background, background_visible) = background.unwrap_or((Rgba::WHITE, false));
        Clip {
            id,
            name: str_at(&raw.clip, "na").map_or_else(|| format!("Scene {number}"), str::to_owned),
            fps: f64_at(&raw.clip, "fr").map_or(fps, fps_of),
            layers: rows,
            background,
            background_visible,
        }
    }

    /// Reads the clip's layer `uuid` (and, for a group, those in it) onto `rows`, bottom first.
    fn animation_layer(
        &mut self,
        raw: &RawClip,
        uuid: &str,
        inherit: Inherit,
        depth: usize,
        seen: &mut HashSet<String>,
        rows: &mut Vec<AnimationLayer>,
        background: &mut Option<(Rgba, bool)>,
        clip: Id,
    ) {
        if depth > MOST_NESTING || !seen.insert(uuid.to_owned()) {
            self.skip("layer listed twice or nested too deep");
            return;
        }
        let Some((kind, layer)) = raw.layers.get(uuid) else {
            self.skip("missing layer");
            return;
        };
        if i64_at(layer, "V").is_some_and(|v| v > LAYER_VERSION) {
            self.skip(format!("{} from a newer version", kind_name(*kind)));
            return;
        }
        match kind {
            11 if background.is_none() => {
                let colour = get(layer, "co").and_then(super::json::first_key).map_or(Rgba::WHITE, rgb);
                *background = Some((colour, bool_at(layer, "Vi").unwrap_or(true)));
                self.name(Kind::Background, clip, Some(uuid));
            }
            11 => self.skip("second background"),
            10 if bool_at(layer, "iA") == Some(true) => self.skip("sound row"),
            10 => {
                let row = self.row(raw, layer, inherit);
                rows.push(row);
            }
            5 => {
                let within = inherit.within(layer);
                for child in array_at(layer, "ch").iter().filter_map(Value::as_str) {
                    self.animation_layer(raw, child, within, depth + 1, seen, rows, background, clip);
                }
                self.skip("group (its rows kept)");
            }
            k => self.skip(kind_name(*k)),
        }
    }

    fn row(&mut self, raw: &RawClip, layer: &Value, inherit: Inherit) -> AnimationLayer {
        let id = self.project.new_id();
        self.name(Kind::Object, id, str_at(layer, "Id"));
        let mut drawings = Vec::new();
        let listed: Vec<&str> = array_at(layer, "dr").iter().filter_map(Value::as_str).collect();
        let mine: Vec<&Value> = if listed.is_empty() {
            // older drawings name their row instead
            let me = str_at(layer, "Id");
            raw.drawings.values().filter(|d| me.is_some() && str_at(d, "l") == me).collect()
        } else {
            listed.iter().filter_map(|d| raw.drawings.get(*d)).collect()
        };
        if mine.len() < listed.len() {
            for _ in mine.len()..listed.len() {
                self.skip("missing drawing");
            }
        }
        for d in mine {
            if let Some(drawing) = self.drawing(raw, d) {
                drawings.push(drawing);
            }
        }
        // in order, never overlapping: a drawing starting inside the one before cuts it short
        drawings.sort_by_key(|d| d.start);
        let mut tidy: Vec<Drawing> = Vec::with_capacity(drawings.len());
        for d in drawings {
            if let Some(prev) = tidy.last_mut()
                && d.start <= prev.end()
            {
                if d.start == prev.start {
                    self.skip("drawing on the same frame as another");
                    continue;
                }
                prev.length = d.start - prev.start;
            }
            tidy.push(d);
        }
        AnimationLayer {
            id,
            name: str_at(layer, "Na").unwrap_or("Layer").to_owned(),
            visible: inherit.visible && bool_at(layer, "Vi").unwrap_or(true),
            locked: inherit.locked || bool_at(layer, "Lo").unwrap_or(false),
            onion_skin: bool_at(layer, "oS").unwrap_or(false),
            opacity: (inherit.opacity * opacity(get(layer, "op"))).clamp(0.0, 1.0),
            drawings: tidy,
        }
    }

    fn drawing(&mut self, raw: &RawClip, d: &Value) -> Option<Drawing> {
        if i64_at(d, "v").is_some_and(|v| v > DRAWING_VERSION) {
            self.skip("drawing from a newer version");
            return None;
        }
        let start = i64_at(d, "s").unwrap_or(1).clamp(1, MOST_FRAMES);
        let end = i64_at(d, "e").unwrap_or(start).clamp(start, MOST_FRAMES);
        let id = self.project.new_id();
        self.name(Kind::Object, id, str_at(d, "id"));
        let mut layers = Vec::new();
        let mut seen = HashSet::new();
        for uuid in array_at(d, "ly").iter().filter_map(Value::as_str) {
            self.content_layer(raw, uuid, Inherit::NONE, 0, &mut seen, &mut layers);
        }
        // our layers are top first
        layers.reverse();
        if layers.is_empty() {
            layers.push(self.project.new_drawing_layer("Layer 1"));
        }
        Some(Drawing { id, start: start as u32, length: (end - start + 1) as u32, layers })
    }

    /// Reads a drawing's layer `uuid` (and, for a group, those in it) onto `out`, bottom first.
    fn content_layer(
        &mut self,
        raw: &RawClip,
        uuid: &str,
        inherit: Inherit,
        depth: usize,
        seen: &mut HashSet<String>,
        out: &mut Vec<DrawingLayer>,
    ) {
        if depth > MOST_NESTING || !seen.insert(uuid.to_owned()) {
            self.skip("layer listed twice or nested too deep");
            return;
        }
        let Some((kind, layer)) = raw.layers.get(uuid) else {
            self.skip("missing layer");
            return;
        };
        if i64_at(layer, "V").is_some_and(|v| v > LAYER_VERSION) {
            self.skip(format!("{} from a newer version", kind_name(*kind)));
            return;
        }
        match kind {
            0 if self.layers_read >= MOST_LAYERS => self.skip("pixel layer past the most read"),
            0 => {
                self.layers_read += 1;
                let l = self.pixel_layer(layer, inherit);
                out.push(l);
            }
            5 => {
                let within = inherit.within(layer);
                for child in array_at(layer, "ch").iter().filter_map(Value::as_str) {
                    self.content_layer(raw, child, within, depth + 1, seen, out);
                }
                self.skip("group (its layers kept)");
            }
            k => self.skip(kind_name(*k)),
        }
    }

    fn pixel_layer(&mut self, layer: &Value, inherit: Inherit) -> DrawingLayer {
        let id = self.project.new_id();
        let uuid = str_at(layer, "Id");
        self.name(Kind::Object, id, uuid);
        let mut pixels = Raster::new(self.project.width, self.project.height);
        if let Some(shared) = uuid.and_then(|u| self.shared.get(u)).cloned() {
            self.paint(&mut pixels, &shared, get(layer, "tf"));
            if is_plain(&shared.texture) {
                self.name(Kind::Texture, id, Some(&shared.texture));
            }
        }
        if i64_at(layer, "bM").is_some_and(|b| b != 0) {
            self.skip("blend mode (drawn as normal)");
        }
        if get(layer, "MD").and_then(|m| bool_at(m, "cl")) == Some(true) {
            self.skip("clipping mask (drawn unclipped)");
        }
        DrawingLayer {
            id,
            name: str_at(layer, "Na").unwrap_or("Layer").to_owned(),
            visible: inherit.visible && bool_at(layer, "Vi").unwrap_or(true),
            locked: inherit.locked || bool_at(layer, "Lo").unwrap_or(false),
            opacity: (inherit.opacity * opacity(get(layer, "op"))).clamp(0.0, 1.0),
            pixels,
        }
    }

    /// Paints a layer's picture where it belongs.
    fn paint(&mut self, pixels: &mut Raster, shared: &Shared, tf: Option<&Value>) {
        if !is_plain(&shared.texture) {
            self.skip("picture with an unusable name");
            return;
        }
        let Some(bytes) = self.src.file(&format!("Textures/{}", shared.texture)) else {
            self.skip("missing picture");
            return;
        };
        // its size first: a damaged or crafted file could claim a huge one
        let (w, h) = match bytes.get(6..10) {
            Some(&[a, b, c, d]) => (u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d])),
            _ => (0, 0),
        };
        if usize::from(w) * usize::from(h) > MOST_PIXELS {
            self.skip("picture too large");
            return;
        }
        let Some(t) = texture::decode(&bytes) else {
            self.skip("damaged picture");
            return;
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
            let (dx, dy) = ((placed.x - placed.pivot_x).round(), (placed.y - placed.pivot_y).round());
            let clamp = |v: f64| v.clamp(-1.0e7, 1.0e7) as i32;
            let (x, y) = (shared.x.saturating_add(clamp(dx)), shared.y.saturating_add(clamp(dy)));
            pixels.paste(x, y, aw, ah, &px);
        } else {
            let canvas = (pixels.width(), pixels.height());
            if let Some((x, y, bw, bh, out)) = placed.resample(&px, aw, ah, shared.x, shared.y, canvas) {
                pixels.paste(x, y, bw, bh, &out);
            }
            self.skip("turned or scaled layer (redrawn in place)");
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
        st
    }
}

/// A colour from `{"r","g","b"}` (0..1 each), opaque.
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

/// Reads the project in `src`.
pub(super) fn project(src: &dyn Source) -> Result<Opened, Error> {
    let data = src.file("data").ok_or_else(|| Error::NotAProject("no project data".into()))?;
    let head = if sqlite::is_database(&data) { head_from_database(&data)? } else { head_from_json(&data)? };
    let mut r = Reader {
        src,
        project: Project::blank(&head.name, head.size.0, head.size.1),
        shared: head.shared.clone(),
        uuids: HashMap::new(),
        used: HashSet::new(),
        skipped: BTreeMap::new(),
        layers_read: 0,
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
    for _ in head.scenes.len()..head.clips {
        r.skip("symbol (a scene of its own inside scenes)");
    }
    let state = head.edit.as_ref().map(|e| r.edit_state(e, &scenes)).unwrap_or_default();
    let mut project = r.project;
    project.file = FileIds::read(head.id, head.created, r.uuids);
    Ok(Opened { project, state, skipped: r.skipped.into_iter().collect() })
}
