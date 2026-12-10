//! A row's or drawing layer's own keys as plugins reach them (`layers.keys`, `layers.set_keys`,
//! `layers.key`): its transform, opacity, a symbol layer's Time and a path layer's points; and the
//! points of a vector or path layer (`vector.points`, `vector.set`).

use serde_json::{Map, Value, json};
use tooncraft_engine::easing::Easing;
use tooncraft_engine::geom::Vec2;
use tooncraft_engine::keyframes::{self, FLOAT, INT, KeyValue, Keyframes, POINT};
use tooncraft_engine::project::DrawingLayer;
use tooncraft_engine::symbol::TIME;
use tooncraft_engine::transform::Transform;
use tooncraft_engine::vector::path::{PathPoint, Subpath};
use tooncraft_engine::vector::path_layer;

use super::{Call, layer_kind};
use crate::plugins::api::{Answer, ApiError, arg, number, opt_number, text, whole};

/// The longest channel id `layers.key` takes.
const MOST_CHANNEL: usize = 64;

/// The values a layer's transform, opacity and (a symbol layer's) Time take, by their channels'
/// names: `x`, `y`, `rot`, `sX`, `sY`, `op`, `ti`.
fn values(t: &Transform, opacity: f32, time: Option<i64>) -> Map<String, Value> {
    let mut m = Map::new();
    for (k, v) in [
        (keyframes::POSITION_X, t.position.x),
        (keyframes::POSITION_Y, t.position.y),
        (keyframes::ROTATION, t.rotation),
        (keyframes::SCALE_X, t.scale.x),
        (keyframes::SCALE_Y, t.scale.y),
        (keyframes::OPACITY, opacity),
    ] {
        m.insert(k.into(), json!(v));
    }
    if let Some(time) = time {
        m.insert(TIME.into(), json!(time));
    }
    m
}

/// A symbol layer's Time at `local` as its keys say (its plain Time where they say nothing).
fn time_at(l: &DrawingLayer, keys: &Keyframes, local: i64) -> Option<i64> {
    let plain = i64::from(l.symbol.as_ref()?.time);
    Some(keys.float_at(TIME, local).map_or(plain, |t| keyframes::whole(t) as i64))
}

/// `layers.keys { layer, frame? }`: a row's or drawing layer's own keys as the project file keeps
/// them, the frame they count from (`start`) and its drawing's `length` (null for a row), the
/// `plain` values they override, and with `frame` (from 1) the `values` they give there.
pub(super) fn keys_list(state: &Call<'_>, args: &Value) -> Answer {
    let id = whole(args, "layer")?;
    let frame = opt_number(args, "frame")?;
    if frame.is_some_and(|f| f.abs() > 1e9) {
        return Err(ApiError::bad("`frame` is a number"));
    }
    let found = state
        .read(|st| {
            let k = st.editor.plugin_keys(id)?;
            let kind = k.layer.map_or("row", layer_kind);
            let plain_time = k.layer.and_then(|l| l.symbol.as_ref()).map(|s| i64::from(s.time));
            let mut out = json!({
                "keys": k.keys.json(),
                "start": k.start,
                "length": k.length,
                "kind": kind,
                "plain": values(&k.transform, k.opacity, plain_time),
            });
            if let (Some(f), Value::Object(m)) = (frame, &mut out) {
                let local = f.round() as i64 - i64::from(k.start);
                let t = k.transform.tweened(k.keys, local);
                let op = k.keys.float_at(keyframes::OPACITY, local).unwrap_or(k.opacity).clamp(0.0, 1.0);
                let time = k.layer.and_then(|l| time_at(l, k.keys, local));
                m.insert("values".into(), Value::Object(values(&t, op, time)));
            }
            Some(out)
        })
        .ok_or_else(ApiError::no_document)?;
    found.ok_or_else(|| ApiError::not_found("no such layer or row"))
}

/// `layers.set_keys { layer, keys }`: its own keys replaced by `keys` (as `layers.keys` gives
/// them): `{ "done" }`.
pub(super) fn set_keys(state: &mut Call<'_>, args: &Value) -> Answer {
    let id = whole(args, "layer")?;
    let keys = match arg(args, "keys") {
        Some(v @ Value::Array(_)) => Keyframes::read(Some(v)),
        _ => return Err(ApiError::bad("`keys` is a list")),
    };
    there(state, id)?;
    let done = state
        .change(|st| {
            st.editor.plugin_edit_keys(id, |k| {
                let changed = *k != keys;
                *k = keys;
                changed
            })
        })
        .ok_or_else(ApiError::no_document)?;
    Ok(json!({ "done": done }))
}

/// The kind of value channel `channel` keeps: a position or a path point is a point, a symbol's
/// Time a whole number, the rest numbers; none for one a plugin can't key here (colours).
fn kind_of(channel: &str) -> Option<u8> {
    match channel {
        keyframes::POSITION => Some(POINT),
        TIME => Some(INT),
        path_layer::FILL | path_layer::STROKE | path_layer::LEGACY_PATH => None,
        c if c.starts_with("cp,") => Some(POINT),
        _ => Some(FLOAT),
    }
}

/// `[x, y]` (or `[x, y, inward x, inward y, outward x, outward y]`, the handles from the point) as
/// a point key.
fn point_value(v: &Value) -> Option<KeyValue> {
    let n: Vec<f32> = v.as_array()?.iter().map(|n| n.as_f64().map(|n| n as f32)).collect::<Option<_>>()?;
    if !n.iter().all(|n| n.is_finite() && n.abs() <= 1e7) {
        return None;
    }
    let at = |i: usize| Some(Vec2::new(*n.get(i)?, *n.get(i + 1)?));
    match n.len() {
        2 => Some(KeyValue::Point { at: at(0)?, inward: Vec2::ZERO, outward: Vec2::ZERO }),
        6 => Some(KeyValue::Point { at: at(0)?, inward: at(2)?, outward: at(4)? }),
        _ => None,
    }
}

/// The row or drawing layer `id`, once known to be there.
fn there(state: &Call<'_>, id: u64) -> Result<(), ApiError> {
    let found = state.read(|st| st.editor.plugin_keys(id).is_some()).ok_or_else(ApiError::no_document)?;
    if found { Ok(()) } else { Err(ApiError::not_found("no such layer or row")) }
}

/// `layers.key { layer, channel, frame, value? }`: its own channel `channel` keyed at `frame` (as
/// its keys count frames: `start` of `layers.keys` is their 0), or the key there taken out with no
/// `value`. A number for most; a whole number for `ti`; `[x, y]` for `pos`, and for a path point
/// `cp,s,p` `[x, y]` or `[x, y, ix, iy, ox, oy]` (its handles from it).
pub(super) fn key(state: &mut Call<'_>, args: &Value) -> Answer {
    let id = whole(args, "layer")?;
    let channel = text(args, "channel")?.to_owned();
    if channel.is_empty() || channel.len() > MOST_CHANNEL {
        return Err(ApiError::bad("`channel` is 1 to 64 characters"));
    }
    let Some(kind) = kind_of(&channel) else { return Err(ApiError::bad("that channel isn't keyed here")) };
    let frame = number(args, "frame")?;
    if frame.fract() != 0.0 || frame.abs() > 1e9 {
        return Err(ApiError::bad("`frame` is a whole number"));
    }
    let frame = frame as i64;
    let value = match (arg(args, "value"), kind) {
        (None, _) => None,
        (Some(v), POINT) => Some(point_value(v).ok_or_else(|| ApiError::bad("`value` is [x, y] or six numbers"))?),
        (Some(v), INT) => match v.as_f64() {
            Some(n) if n.fract() == 0.0 && n.abs() <= 1e9 => Some(KeyValue::Int(n as i64)),
            _ => return Err(ApiError::bad("`value` is a whole number")),
        },
        (Some(v), _) => match v.as_f64() {
            Some(n) if n.is_finite() && n.abs() <= 1e9 => Some(KeyValue::Float(n as f32)),
            _ => return Err(ApiError::bad("`value` is a number")),
        },
    };
    there(state, id)?;
    let done = state
        .change(|st| {
            st.editor.plugin_edit_keys(id, |keys| match value {
                Some(v) => {
                    if keys.channel(&channel).is_some_and(|c| c.kind != kind) {
                        return false;
                    }
                    let Some(c) = keys.channel_mut(&channel, kind) else { return false };
                    let before = c.keys.clone();
                    c.set(frame, v, &Easing::default());
                    c.keys != before
                }
                None => keys.channels.iter_mut().find(|c| c.id == channel).is_some_and(|c| c.remove(frame)),
            })
        })
        .ok_or_else(ApiError::no_document)?;
    Ok(json!({ "done": done }))
}

// ---- A vector or path layer's points

/// A point as `[x, y, inward x, inward y, outward x, outward y]`, its handles from it (0, 0 for
/// none).
fn point_json(p: &PathPoint) -> Value {
    let rel = |h: Option<Vec2>| h.map_or(Vec2::ZERO, |h| h - p.at);
    let (i, o) = (rel(p.inward), rel(p.outward));
    json!([p.at.x, p.at.y, i.x, i.y, o.x, o.y])
}

fn subpath_json(shape: usize, s: &Subpath) -> Value {
    json!({ "shape": shape, "closed": s.closed, "points": s.points.iter().map(point_json).collect::<Vec<_>>() })
}

/// The subpaths of layer `l`, in order across its shapes, at `local` with its keys (a path layer's
/// before its corners are rounded and it is trimmed); none for a layer of another kind.
fn subpaths_of(l: &DrawingLayer, local: Option<i64>) -> Option<Vec<(usize, Subpath)>> {
    if let Some(p) = &l.path {
        let shape = match local {
            Some(at) => p.keyed_at(&l.keyframes, at).0,
            None => p.shape.clone(),
        };
        return Some(shape.subpaths.into_iter().map(|s| (0, s)).collect());
    }
    let art = l.vector.as_ref()?;
    Some(art.shapes.iter().enumerate().flat_map(|(i, s)| s.subpaths.iter().map(move |sub| (i, sub.clone()))).collect())
}

/// `vector.points { layer, frame? }`: a vector or path layer's points, `{ "kind", "start",
/// "subpaths" }`, each subpath `{ "shape", "closed", "points" }` in order across its shapes, each
/// point `[x, y, ix, iy, ox, oy]` (its handles from it, 0 for none) in the layer's own space. With
/// `frame` (from 1), a path layer's points where its keys put them there.
pub(super) fn points(state: &Call<'_>, args: &Value) -> Answer {
    let id = whole(args, "layer")?;
    let frame = opt_number(args, "frame")?;
    if frame.is_some_and(|f| f.abs() > 1e9) {
        return Err(ApiError::bad("`frame` is a number"));
    }
    let found = state
        .read(|st| {
            let k = st.editor.plugin_keys(id)?;
            let Some(l) = k.layer else { return Some(Err(ApiError::bad("a row has no points"))) };
            let local = frame.map(|f| f.round() as i64 - i64::from(k.start));
            let Some(subpaths) = subpaths_of(l, local) else {
                return Some(Err(ApiError::bad("not a vector or path layer")));
            };
            let listed: Vec<Value> = subpaths.iter().map(|(shape, s)| subpath_json(*shape, s)).collect();
            Some(Ok(json!({ "kind": layer_kind(l), "start": k.start, "subpaths": listed })))
        })
        .ok_or_else(ApiError::no_document)?;
    found.unwrap_or_else(|| Err(ApiError::not_found("no such layer")))
}

/// A point from `[x, y, ix, iy, ox, oy]` (or `[x, y]`, no handles).
fn read_point(v: &Value) -> Option<PathPoint> {
    let KeyValue::Point { at, inward, outward } = point_value(v)? else { return None };
    let handle = |d: Vec2| (d != Vec2::ZERO).then_some(at + d);
    Some(PathPoint { at, inward: handle(inward), outward: handle(outward) })
}

/// `vector.set { layer, subpaths }`: the plain places of a vector or path layer's points, as
/// `vector.points` lists them: `subpaths` a list of each subpath's `points` (or of objects holding
/// them), the same number of each as it has. `{ "done" }`.
pub(super) fn set_points(state: &mut Call<'_>, args: &Value) -> Answer {
    let id = whole(args, "layer")?;
    let Some(given) = arg(args, "subpaths").and_then(Value::as_array) else {
        return Err(ApiError::bad("`subpaths` is a list"));
    };
    let mut wanted: Vec<Vec<PathPoint>> = Vec::with_capacity(given.len());
    for s in given {
        let list = s.get("points").unwrap_or(s).as_array().ok_or_else(|| ApiError::bad("each subpath is a list"))?;
        let points: Option<Vec<PathPoint>> = list.iter().map(read_point).collect();
        wanted.push(points.ok_or_else(|| ApiError::bad("each point is [x, y] or six numbers"))?);
    }
    let fits = state
        .read(|st| {
            let k = st.editor.plugin_keys(id)?;
            let now = subpaths_of(k.layer?, None)?;
            Some(now.len() == wanted.len() && now.iter().zip(&wanted).all(|((_, s), w)| s.points.len() == w.len()))
        })
        .ok_or_else(ApiError::no_document)?;
    match fits {
        None => return Err(ApiError::not_found("no such vector or path layer")),
        Some(false) => return Err(ApiError::bad("as many subpaths and points as it has")),
        Some(true) => {}
    }
    let done = state
        .change(|st| {
            st.editor.plugin_edit_layer(id, |l| {
                let mut wanted = wanted.into_iter();
                let mut changed = false;
                let mut place = |s: &mut Subpath| {
                    if let Some(w) = wanted.next()
                        && s.points != w
                    {
                        s.points = w;
                        changed = true;
                    }
                };
                if let Some(p) = l.path.as_mut() {
                    p.shape.subpaths.iter_mut().for_each(&mut place);
                } else if let Some(art) = l.vector.as_mut() {
                    art.shapes.iter_mut().flat_map(|s| s.subpaths.iter_mut()).for_each(&mut place);
                }
                if changed {
                    l.redraw();
                }
                changed
            })
        })
        .ok_or_else(ApiError::no_document)?;
    Ok(json!({ "done": done }))
}
