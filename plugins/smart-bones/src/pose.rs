//! Poses kept at a bone's angles, and how they blend as it turns.
//!
//! Each way a smart bone turns from rest is a timeline of keys: rest first (nothing moved), then
//! its poses on that side in the order the bone reaches them. The bone's turn is a time on it: between
//! two keys it is as far along as it has turned from the one to the other, and the pose it turns
//! towards eases in by its own curve. Past the last pose that pose holds; turned the other way
//! with no poses there, nothing moves.
//!
//! A pose holds what moves from rest: mesh points, path points (with their handles), and the
//! transform and opacity of the layers the bone drives; and which frame a symbol layer shows,
//! which switches (never blends) once the bone reaches the pose.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use tooncraft_plugin::serde_json::{Map, Value, json};

/// How far each point of a mesh moves from where it rests (pixels, in the mesh's own space), by
/// its number.
pub type Moves = BTreeMap<u32, [f32; 2]>;

/// A mesh: the layer or row it is on, and its effect.
pub type MeshId = (u64, u64);

/// An id kept as the project keeps ids in what a plugin keeps, `{ "$id": id }`, so it still names
/// the same layer or effect once the project is reopened; 0 once it names nothing.
pub mod marked {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Marked {
        #[serde(rename = "$id")]
        id: Option<u64>,
    }

    pub fn serialize<S: Serializer>(id: &u64, s: S) -> Result<S::Ok, S::Error> {
        Marked { id: Some(*id) }.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
        Ok(Marked::deserialize(d)?.id.unwrap_or(0))
    }
}

/// How a pose eases in as the bone turns towards it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ease {
    #[default]
    Linear,
    #[serde(rename = "ease_in")]
    In,
    #[serde(rename = "ease_out")]
    Out,
    #[serde(rename = "ease_in_out")]
    InOut,
    /// Stays at the pose before until the bone reaches this one.
    Hold,
}

impl Ease {
    pub const ALL: [Ease; 5] = [Ease::Linear, Ease::In, Ease::Out, Ease::InOut, Ease::Hold];

    pub fn label(self) -> &'static str {
        match self {
            Ease::Linear => "Linear",
            Ease::In => "Ease In",
            Ease::Out => "Ease Out",
            Ease::InOut => "Ease In and Out",
            Ease::Hold => "Hold",
        }
    }

    /// How much of the pose shows `u` (0 to 1) of the way to it.
    pub fn at(self, u: f32) -> f32 {
        let u = if u.is_finite() { u.clamp(0.0, 1.0) } else { 0.0 };
        match self {
            Ease::Linear => u,
            Ease::In => u * u,
            Ease::Out => u * (2.0 - u),
            Ease::InOut => u * u * (3.0 - 2.0 * u),
            Ease::Hold => {
                if u >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }
}

/// How far a path point and its handles move: `[dx, dy, inward dx, inward dy, outward dx,
/// outward dy]`.
pub type PointMove = [f32; 6];

/// The points of a path layer a pose moves: `[subpath, point, move]` each.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathMoves {
    #[serde(with = "marked")]
    pub layer: u64,
    pub points: Vec<(u32, u32, PointMove)>,
}

/// What a pose does to a layer it drives: how far each of its transform's and opacity's channels
/// moves (`x`, `y`, `rot`, `sX`, `sY`, `op`), and the frame a symbol layer shows (`ti`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LayerMoves {
    #[serde(with = "marked")]
    pub layer: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub by: BTreeMap<String, f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<i64>,
}

/// A layer or row a smart bone drives, and its name when it was picked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Driven {
    #[serde(with = "marked")]
    pub layer: u64,
    #[serde(default)]
    pub name: String,
}

/// The points of one mesh a pose moves: `[point, dx, dy]` each.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MeshMoves {
    #[serde(with = "marked")]
    pub layer: u64,
    #[serde(with = "marked")]
    pub effect: u64,
    pub points: Vec<(u32, f32, f32)>,
}

/// A pose: the meshes' points as they are with the bone turned `turn` (radians from rest).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    pub name: String,
    pub turn: f32,
    #[serde(default)]
    pub ease: Ease,
    #[serde(default)]
    pub meshes: Vec<MeshMoves>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<PathMoves>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<LayerMoves>,
}

fn yes() -> bool {
    true
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// A bone whose turn drives meshes: bone `bone` of the Bones effect `effect` on layer or row
/// `layer`, and its poses in the order of their turns.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmartBone {
    #[serde(with = "marked")]
    pub layer: u64,
    #[serde(with = "marked")]
    pub effect: u64,
    pub bone: usize,
    #[serde(default)]
    pub name: String,
    #[serde(default = "yes")]
    pub on: bool,
    #[serde(default)]
    pub poses: Vec<Pose>,
    /// A dial: a control that bends nothing itself (its strength 0) and only drives its poses.
    #[serde(default, skip_serializing_if = "is_false")]
    pub dial: bool,
    /// The strength it had before it was made a dial, given back when it stops being one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strength: Option<f32>,
    /// The layers and rows whose transform, opacity and shown frame its poses hold.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drives: Vec<Driven>,
}

impl SmartBone {
    /// A bone's record with nothing in it yet.
    pub fn new(layer: u64, effect: u64, bone: usize, name: String) -> SmartBone {
        SmartBone {
            layer,
            effect,
            bone,
            name,
            on: true,
            poses: Vec::new(),
            dial: false,
            strength: None,
            drives: Vec::new(),
        }
    }

    /// Whether it still holds anything worth keeping.
    pub fn kept(&self) -> bool {
        !self.poses.is_empty() || self.dial || !self.drives.is_empty()
    }

    pub fn is(&self, layer: u64, effect: u64, bone: usize) -> bool {
        (self.layer, self.effect, self.bone) == (layer, effect, bone)
    }

    /// Its poses in the order of their turns.
    pub fn sort(&mut self) {
        self.poses.sort_by(|a, b| a.turn.total_cmp(&b.turn));
    }
}

/// How much each pose shows (by its place in `poses`) with the bone turned `turn` from rest.
pub fn weights(poses: &[Pose], turn: f32) -> Vec<(usize, f32)> {
    if !turn.is_finite() || turn == 0.0 {
        return Vec::new();
    }
    // the poses on the side it turns to, nearest rest first
    let mut keys: Vec<(f32, usize)> =
        poses.iter().enumerate().filter(|(_, p)| p.turn * turn > 0.0).map(|(i, p)| (p.turn.abs(), i)).collect();
    keys.sort_by(|a, b| a.0.total_cmp(&b.0));
    let along = turn.abs();
    let mut before: Option<(f32, usize)> = None;
    for (at, i) in keys {
        if along < at {
            let from = before.map_or(0.0, |(f, _)| f);
            let span = at - from;
            let u = if span > 0.0 { (along - from) / span } else { 1.0 };
            let e = poses.get(i).map_or(u, |p| p.ease.at(u));
            let mut out = vec![(i, e)];
            if let Some((_, j)) = before {
                out.push((j, 1.0 - e));
            }
            out.retain(|(_, w)| *w > 0.0);
            return out;
        }
        before = Some((at, i));
    }
    // past the last pose it holds
    before.map(|(_, i)| vec![(i, 1.0)]).unwrap_or_default()
}

/// Everything smart bones move at a frame: mesh points, path points by layer and `(subpath,
/// point)`, driven layers' channels, and the frames symbol layers show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Posed {
    pub meshes: BTreeMap<MeshId, Moves>,
    pub paths: BTreeMap<u64, BTreeMap<(u32, u32), PointMove>>,
    pub layers: BTreeMap<u64, BTreeMap<String, f32>>,
    pub times: BTreeMap<u64, i64>,
}

impl Posed {
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.meshes.is_empty() && self.paths.is_empty() && self.layers.is_empty() && self.times.is_empty()
    }
}

/// The frames symbol layers show with the bone turned `turn`: each the one of the furthest pose
/// on that side the bone has reached that sets it (a frame shown switches, it never blends).
fn times(poses: &[Pose], turn: f32) -> BTreeMap<u64, i64> {
    let mut out = BTreeMap::new();
    if !turn.is_finite() || turn == 0.0 {
        return out;
    }
    let mut reached: Vec<&Pose> = poses.iter().filter(|p| p.turn * turn > 0.0 && p.turn.abs() <= turn.abs()).collect();
    reached.sort_by(|a, b| a.turn.abs().total_cmp(&b.turn.abs()));
    for p in reached {
        for l in &p.layers {
            if let Some(t) = l.time {
                out.insert(l.layer, t);
            }
        }
    }
    out
}

/// What `bone`'s poses move with it turned `turn` (nothing while it is off).
pub fn moves(bone: &SmartBone, turn: f32) -> Posed {
    let mut out = Posed::default();
    if !bone.on {
        return out;
    }
    for (i, w) in weights(&bone.poses, turn) {
        let Some(pose) = bone.poses.get(i) else { continue };
        for m in &pose.meshes {
            let mesh = out.meshes.entry((m.layer, m.effect)).or_default();
            for &(point, dx, dy) in &m.points {
                let d = mesh.entry(point).or_insert([0.0; 2]);
                d[0] += dx * w;
                d[1] += dy * w;
            }
        }
        for m in &pose.paths {
            let path = out.paths.entry(m.layer).or_default();
            for &(s, p, by) in &m.points {
                let d = path.entry((s, p)).or_insert([0.0; 6]);
                for (d, by) in d.iter_mut().zip(by) {
                    *d += by * w;
                }
            }
        }
        for m in pose.layers.iter().filter(|m| !m.by.is_empty()) {
            let layer = out.layers.entry(m.layer).or_default();
            for (channel, by) in &m.by {
                *layer.entry(channel.clone()).or_insert(0.0) += by * w;
            }
        }
    }
    out.times = times(&bone.poses, turn);
    out
}

// ---- How several smart bones meet, and where in the bending their moves come: each decided
// ---- here alone, so either is one change.

/// Several smart bones moving the same points or channels: their moves added up, in the order the
/// bones were made smart (adding, the order changes nothing). Of several setting the frame a
/// symbol layer shows, the last one made smart wins.
pub fn combine(into: &mut Posed, more: Posed) {
    for (mesh, moves) in more.meshes {
        let to = into.meshes.entry(mesh).or_default();
        for (point, [dx, dy]) in moves {
            let d = to.entry(point).or_insert([0.0; 2]);
            d[0] += dx;
            d[1] += dy;
        }
    }
    for (layer, moves) in more.paths {
        let to = into.paths.entry(layer).or_default();
        for (at, by) in moves {
            let d = to.entry(at).or_insert([0.0; 6]);
            for (d, by) in d.iter_mut().zip(by) {
                *d += by;
            }
        }
    }
    for (layer, moves) in more.layers {
        let to = into.layers.entry(layer).or_default();
        for (channel, by) in moves {
            *to.entry(channel).or_insert(0.0) += by;
        }
    }
    into.times.extend(more.times);
}

/// Where a point resting at `rest` shows, moved by `moved`. This is written into the mesh's point
/// keys, which the app applies before the bones bend the layer: the poses come before the bones'
/// skinning, and the bones then carry them. The turn that drives them is read after the rig's keys,
/// limits and IK.
pub fn placed(rest: [f32; 2], moved: [f32; 2]) -> [f32; 2] {
    [rest[0] + moved[0], rest[1] + moved[1]]
}

// ---- A mesh's keys as the project file keeps them: each channel's name, then
// ---- `{ "f": frames, "e": curves, "t": kind, "v": values }`.

/// The curve a written key has on to the next: straight.
fn straight() -> Value {
    json!({ "tp": 0 })
}

/// A channel's kinds of value, as the file numbers them.
pub const NUMBER: u8 = 0;
pub const WHOLE: u8 = 1;
pub const POINT: u8 = 2;

/// One channel: its kind, and each key's curve and value by its frame.
#[derive(Clone, Debug, PartialEq)]
struct Channel {
    kind: Value,
    keys: BTreeMap<i64, (Value, Value)>,
}

/// An effect's keys, to change and write back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keys {
    channels: Vec<(String, Channel)>,
}

impl Keys {
    pub fn read(v: &Value) -> Keys {
        let mut channels = Vec::new();
        let items = v.as_array().map_or(&[][..], Vec::as_slice);
        for [name, data] in items.as_chunks::<2>().0 {
            let Some(name) = name.as_str() else { continue };
            let list = |k: &str| data.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
            let (frames, curves, values) = (list("f"), list("e"), list("v"));
            let mut keys = BTreeMap::new();
            for (i, f) in frames.iter().enumerate() {
                let Some(f) = f.as_i64() else { continue };
                let curve = curves.get(i).cloned().unwrap_or_else(straight);
                keys.insert(f, (curve, values.get(i).cloned().unwrap_or(Value::Null)));
            }
            let kind = data.get("t").cloned().unwrap_or_else(|| json!(0));
            channels.push((name.to_owned(), Channel { kind, keys }));
        }
        Keys { channels }
    }

    pub fn json(&self) -> Value {
        let mut out = Vec::with_capacity(self.channels.len() * 2);
        for (name, c) in &self.channels {
            let mut m = Map::new();
            m.insert("f".into(), c.keys.keys().map(|f| json!(f)).collect());
            m.insert("e".into(), c.keys.values().map(|(e, _)| e.clone()).collect());
            m.insert("t".into(), c.kind.clone());
            m.insert("v".into(), c.keys.values().map(|(_, v)| v.clone()).collect());
            out.push(Value::String(name.clone()));
            out.push(Value::Object(m));
        }
        Value::Array(out)
    }

    /// Channel `name`'s keys from frame `from` to `to` taken out (the channel too, once empty).
    pub fn clear(&mut self, name: &str, from: i64, to: i64) {
        for (n, c) in &mut self.channels {
            if n == name {
                c.keys.retain(|f, _| *f < from || *f > to);
            }
        }
        self.channels.retain(|(n, c)| n != name || !c.keys.is_empty());
    }

    /// Channel `name` (a number's) keyed `value` at `frame`, straight on to the next.
    pub fn set(&mut self, name: &str, frame: i64, value: f32) {
        self.set_value(name, NUMBER, frame, json!(value));
    }

    /// Channel `name` (of kind `kind`, made so when it is new) keyed `value` at `frame`, straight
    /// on to the next.
    pub fn set_value(&mut self, name: &str, kind: u8, frame: i64, value: Value) {
        let at = match self.channels.iter().position(|(n, _)| n == name) {
            Some(at) => at,
            None => {
                self.channels.push((name.to_owned(), Channel { kind: json!(kind), keys: BTreeMap::new() }));
                self.channels.len() - 1
            }
        };
        if let Some((_, c)) = self.channels.get_mut(at) {
            c.keys.insert(frame, (straight(), value));
        }
    }

    /// Its channels' names, keyed or not.
    pub fn named(&self) -> impl Iterator<Item = &str> {
        self.channels.iter().map(|(n, _)| n.as_str())
    }

    /// Whether channel `name` is there with keys.
    pub fn has(&self, name: &str) -> bool {
        self.channels.iter().any(|(n, c)| n == name && !c.keys.is_empty())
    }

    /// Channel `name`'s key at `frame`, if it has one there holding a number.
    #[cfg(test)]
    pub fn at(&self, name: &str, frame: i64) -> Option<f64> {
        let (_, c) = self.channels.iter().find(|(n, _)| n == name)?;
        c.keys.get(&frame)?.1.as_f64()
    }
}

/// The channels keying mesh point `point`'s x and y.
pub fn point_channels(point: u32) -> (String, String) {
    (format!("cx,{point}"), format!("cy,{point}"))
}

/// The channel keying point `point` of subpath `subpath` of a path layer.
pub fn path_channel(subpath: u32, point: u32) -> String {
    format!("cp,{subpath},{point}")
}

/// A path point's key: where it is, and its handles from it (left out when 0).
pub fn point_key(p: [f32; 6]) -> Value {
    let mut m = Map::new();
    m.insert("p".into(), json!([p[0], p[1]]));
    if p[2] != 0.0 || p[3] != 0.0 {
        m.insert("i".into(), json!([p[2], p[3]]));
    }
    if p[4] != 0.0 || p[5] != 0.0 {
        m.insert("o".into(), json!([p[4], p[5]]));
    }
    Value::Object(m)
}

/// A short fingerprint of `bytes` (64-bit FNV-1a, in hex).
pub fn fingerprint(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYER: u64 = 5;
    const MESH: u64 = 9;

    fn pose(name: &str, turn: f32, ease: Ease, points: &[(u32, f32, f32)]) -> Pose {
        Pose {
            name: name.into(),
            turn,
            ease,
            meshes: vec![MeshMoves { layer: LAYER, effect: MESH, points: points.to_vec() }],
            paths: Vec::new(),
            layers: Vec::new(),
        }
    }

    fn bone(poses: Vec<Pose>) -> SmartBone {
        SmartBone { poses, ..SmartBone::new(1, 2, 0, "Arm".into()) }
    }

    /// Point `point`'s move with `b` turned `turn`.
    fn moved(b: &SmartBone, turn: f32, point: u32) -> [f32; 2] {
        moves(b, turn).meshes.get(&(LAYER, MESH)).and_then(|m| m.get(&point)).copied().unwrap_or([0.0; 2])
    }

    fn near(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4
    }

    #[test]
    fn a_pose_shows_whole_at_its_turn_part_way_before_it_and_holds_past_it() {
        let b = bone(vec![pose("Up", 1.0, Ease::Linear, &[(3, 10.0, -4.0)])]);
        // at rest nothing moves
        assert!(moves(&b, 0.0).is_empty());
        // at the pose, all of it
        assert!(near(moved(&b, 1.0, 3), [10.0, -4.0]));
        // a quarter of the way, a quarter of it
        assert!(near(moved(&b, 0.25, 3), [2.5, -1.0]));
        // past it, it holds
        assert!(near(moved(&b, 2.5, 3), [10.0, -4.0]));
        // turned the other way, with no pose there: nothing
        assert!(near(moved(&b, -0.5, 3), [0.0, 0.0]));
        // a point the pose doesn't move doesn't move
        assert!(near(moved(&b, 1.0, 0), [0.0, 0.0]));
    }

    #[test]
    fn between_two_poses_it_blends_from_the_one_to_the_other_and_each_side_has_its_own() {
        let b = bone(vec![
            pose("Up", 1.0, Ease::Linear, &[(3, 10.0, 0.0)]),
            pose("Raised", 2.0, Ease::Linear, &[(3, 30.0, 0.0), (1, 0.0, 8.0)]),
            pose("Down", -1.0, Ease::Linear, &[(3, 0.0, 20.0)]),
        ]);
        assert!(near(moved(&b, 1.5, 3), [20.0, 0.0]));
        // a point only the further pose moves comes in from rest as it nears it
        assert!(near(moved(&b, 1.5, 1), [0.0, 4.0]));
        assert!(near(moved(&b, 2.0, 3), [30.0, 0.0]));
        assert!(near(moved(&b, 9.0, 1), [0.0, 8.0]));
        // the other way, the other side's pose
        assert!(near(moved(&b, -0.5, 3), [0.0, 10.0]));
        assert!(near(moved(&b, -1.0, 3), [0.0, 20.0]));
        assert!(near(moved(&b, -3.0, 3), [0.0, 20.0]));
        // weights add up to the whole between poses
        let w: f32 = weights(&b.poses, 1.7).iter().map(|(_, w)| w).sum();
        assert!((w - 1.0).abs() < 1e-5);
    }

    #[test]
    fn each_pose_eases_in_by_its_own_curve() {
        let at_half = |ease: Ease| moved(&bone(vec![pose("Up", 1.0, ease, &[(0, 100.0, 0.0)])]), 0.5, 0)[0];
        assert!((at_half(Ease::Linear) - 50.0).abs() < 1e-3);
        assert!((at_half(Ease::In) - 25.0).abs() < 1e-3);
        assert!((at_half(Ease::Out) - 75.0).abs() < 1e-3);
        assert!((at_half(Ease::InOut) - 50.0).abs() < 1e-3);
        assert!(at_half(Ease::Hold).abs() < 1e-3);
        // ease in and out is slow at both ends
        let b = bone(vec![pose("Up", 1.0, Ease::InOut, &[(0, 100.0, 0.0)])]);
        assert!(moved(&b, 0.1, 0)[0] < 10.0 && moved(&b, 0.9, 0)[0] > 90.0);
        // the second pose's own curve takes it from the first, the first's from rest
        let b = bone(vec![
            pose("Up", 1.0, Ease::Linear, &[(0, 100.0, 0.0)]),
            pose("Raised", 2.0, Ease::Hold, &[(0, 200.0, 0.0)]),
        ]);
        assert!((moved(&b, 0.5, 0)[0] - 50.0).abs() < 1e-3);
        assert!((moved(&b, 1.9, 0)[0] - 100.0).abs() < 1e-3);
        assert!((moved(&b, 2.0, 0)[0] - 200.0).abs() < 1e-3);
        for e in Ease::ALL {
            assert_eq!((e.at(0.0), e.at(1.0)), (0.0, 1.0), "{e:?}");
        }
    }

    #[test]
    fn two_bones_moving_one_point_add_up_and_a_bone_turned_off_moves_nothing() {
        let a = bone(vec![pose("Up", 1.0, Ease::Linear, &[(2, 10.0, 0.0)])]);
        let mut b =
            SmartBone { bone: 1, ..bone(vec![pose("Bent", 1.0, Ease::Linear, &[(2, 0.0, 6.0), (4, 1.0, 1.0)])]) };
        let mut all = Posed::default();
        combine(&mut all, moves(&a, 1.0));
        combine(&mut all, moves(&b, 0.5));
        let mesh = all.meshes.get(&(LAYER, MESH)).unwrap();
        assert!(near(*mesh.get(&2).unwrap(), [10.0, 3.0]));
        assert!(near(*mesh.get(&4).unwrap(), [0.5, 0.5]));
        assert!(near(placed([40.0, 40.0], *mesh.get(&2).unwrap()), [50.0, 43.0]));
        b.on = false;
        assert!(moves(&b, 1.0).is_empty());
    }

    #[test]
    fn keys_go_through_as_the_file_keeps_them_and_a_range_is_cleared_and_rewritten() {
        let file = json!([
            "cx,3", { "f": [0, 4, 9], "e": [{ "tp": 0 }, { "tp": 3 }, { "tp": 0 }], "t": 0, "v": [1.0, 2.0, 3.0] },
            "op", { "f": [2], "e": [{ "tp": 0 }], "t": 0, "v": [0.5] }
        ]);
        let mut keys = Keys::read(&file);
        assert_eq!(keys.json(), file);
        keys.clear("cx,3", 3, 9);
        assert_eq!(keys.at("cx,3", 0), Some(1.0));
        assert_eq!(keys.at("cx,3", 4), None);
        keys.set("cx,3", 5, 7.5);
        keys.set("cy,3", 5, -2.0);
        assert_eq!(keys.at("cx,3", 5), Some(7.5));
        assert_eq!(keys.at("cy,3", 5), Some(-2.0));
        // the other channel untouched
        assert_eq!(keys.at("op", 2), Some(0.5));
        // a channel cleared of all its keys goes
        keys.clear("cy,3", 0, 10);
        assert!(!keys.json().as_array().unwrap().iter().any(|v| v == "cy,3"));
        assert_ne!(fingerprint(b"a"), fingerprint(b"b"));
        assert_eq!(fingerprint(b"a"), fingerprint(b"a"));
    }

    #[test]
    fn what_is_kept_reads_back_and_old_records_read_with_defaults() {
        let b = bone(vec![pose("Up", 1.0, Ease::Out, &[(3, 10.0, -4.0)])]);
        let text = tooncraft_plugin::serde_json::to_string(&b).unwrap();
        assert!(text.contains("\"ease_out\""), "{text}");
        let back: SmartBone = tooncraft_plugin::serde_json::from_str(&text).unwrap();
        assert_eq!(back, b);
        let plain: SmartBone = tooncraft_plugin::serde_json::from_value(
            json!({ "layer": { "$id": 1 }, "effect": { "$id": null }, "bone": 0 }),
        )
        .unwrap();
        assert!(plain.on && plain.poses.is_empty());
        // ids kept marked, one naming nothing as 0
        assert_eq!((plain.layer, plain.effect), (1, 0));
        assert!(text.contains("\"layer\":{\"$id\":1}"), "{text}");
    }

    /// A pose moving path point (0, 1) of layer 7 and driving layer 8 (`x` by `dx`, shown frame
    /// `time`).
    fn driving(name: &str, turn: f32, dx: f32, time: Option<i64>) -> Pose {
        Pose {
            name: name.into(),
            turn,
            ease: Ease::Linear,
            meshes: Vec::new(),
            paths: vec![PathMoves { layer: 7, points: vec![(0, 1, [dx, 0.0, 0.0, 0.0, dx, 0.0])] }],
            layers: vec![LayerMoves { layer: 8, by: BTreeMap::from([("x".to_owned(), dx)]), time }],
        }
    }

    #[test]
    fn path_points_and_driven_layers_blend_like_mesh_points_and_a_shown_frame_switches_once_reached() {
        let b = bone(vec![driving("Open", 1.0, 10.0, Some(3)), driving("Wide", 2.0, 30.0, Some(5))]);
        let at = |turn: f32| moves(&b, turn);
        // half way to the first pose: half its moves, the handle with the point; the frame not yet
        let p = at(0.5);
        assert!(near([p.paths[&7][&(0, 1)][0], p.paths[&7][&(0, 1)][4]], [5.0, 5.0]));
        assert!((p.layers[&8]["x"] - 5.0).abs() < 1e-4);
        assert!(p.times.is_empty());
        // reached: its frame; between the two, the first's frame until the second is reached
        assert_eq!(at(1.0).times.get(&8), Some(&3));
        let p = at(1.5);
        assert!((p.layers[&8]["x"] - 20.0).abs() < 1e-4);
        assert_eq!(p.times.get(&8), Some(&3));
        assert_eq!(at(2.0).times.get(&8), Some(&5));
        assert_eq!(at(9.0).times.get(&8), Some(&5));
        // the other way, nothing
        assert!(at(-1.0).is_empty());
        // two bones: moves add, the last made smart sets the frame
        let other = SmartBone { bone: 1, ..bone(vec![driving("Up", 1.0, 1.0, Some(9))]) };
        let mut all = Posed::default();
        combine(&mut all, moves(&b, 1.0));
        combine(&mut all, moves(&other, 1.0));
        assert!((all.layers[&8]["x"] - 11.0).abs() < 1e-4);
        assert!((all.paths[&7][&(0, 1)][0] - 11.0).abs() < 1e-4);
        assert_eq!(all.times.get(&8), Some(&9));
        // a path point's key: its handles left out when 0
        assert_eq!(point_key([1.0, 2.0, 0.0, 0.0, 3.0, 0.0]), json!({ "p": [1.0, 2.0], "o": [3.0, 0.0] }));
        assert_eq!(path_channel(0, 4), "cp,0,4");
    }

    #[test]
    fn a_record_kept_before_bones_drove_more_than_meshes_reads_and_writes_back_the_same() {
        // as an earlier version kept it: meshes only, no dial or driven layers
        let old = json!({
            "layer": { "$id": 3 }, "effect": { "$id": 4 }, "bone": 1, "name": "Arm", "on": true,
            "poses": [{ "name": "Up", "turn": 0.5, "ease": "ease_in",
                "meshes": [{ "layer": { "$id": 3 }, "effect": { "$id": 5 }, "points": [[2, 1.5, -2.0]] }] }]
        });
        let b: SmartBone = tooncraft_plugin::serde_json::from_value(old.clone()).unwrap();
        assert!(!b.dial && b.drives.is_empty() && b.strength.is_none());
        assert!(b.poses[0].paths.is_empty() && b.poses[0].layers.is_empty());
        // written back the same, so what was baked from it stays as it was
        assert_eq!(tooncraft_plugin::serde_json::to_value(&b).unwrap(), old);
        let p = moves(&b, 0.25);
        assert!((p.meshes[&(3, 5)][&2][0] - 1.5 * 0.25).abs() < 1e-5, "eased in");
        // a dial or a driven layer is kept even with no poses
        let mut d = SmartBone::new(1, 2, 0, "Dial".into());
        assert!(!d.kept());
        d.dial = true;
        assert!(d.kept());
    }
}
