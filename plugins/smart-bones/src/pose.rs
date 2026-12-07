//! Poses kept at a bone's angles, and how they blend as it turns.
//!
//! Each way a smart bone turns from rest is a timeline of keys: rest first (nothing moved), then
//! its poses on that side in the order the bone reaches them. The bone's turn is a time on it: between
//! two keys it is as far along as it has turned from the one to the other, and the pose it turns
//! towards eases in by its own curve. Past the last pose that pose holds; turned the other way
//! with no poses there, nothing moves.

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
}

fn yes() -> bool {
    true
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
}

impl SmartBone {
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

/// What `bone`'s poses move with it turned `turn`: each mesh's points' moves (none while it is off).
pub fn moves(bone: &SmartBone, turn: f32) -> BTreeMap<MeshId, Moves> {
    let mut out: BTreeMap<MeshId, Moves> = BTreeMap::new();
    if !bone.on {
        return out;
    }
    for (i, w) in weights(&bone.poses, turn) {
        let Some(pose) = bone.poses.get(i) else { continue };
        for m in &pose.meshes {
            let mesh = out.entry((m.layer, m.effect)).or_default();
            for &(point, dx, dy) in &m.points {
                let d = mesh.entry(point).or_insert([0.0; 2]);
                d[0] += dx * w;
                d[1] += dy * w;
            }
        }
    }
    out
}

// ---- How several smart bones meet, and where in the bending their moves come: each decided
// ---- here alone, so either is one change.

/// Several smart bones moving the same points: their moves added up, in the order the bones were
/// made smart (adding, the order changes nothing).
pub fn combine(into: &mut BTreeMap<MeshId, Moves>, more: BTreeMap<MeshId, Moves>) {
    for (mesh, moves) in more {
        let to = into.entry(mesh).or_default();
        for (point, [dx, dy]) in moves {
            let d = to.entry(point).or_insert([0.0; 2]);
            d[0] += dx;
            d[1] += dy;
        }
    }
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
        let at = match self.channels.iter().position(|(n, _)| n == name) {
            Some(at) => at,
            None => {
                self.channels.push((name.to_owned(), Channel { kind: json!(0), keys: BTreeMap::new() }));
                self.channels.len() - 1
            }
        };
        if let Some((_, c)) = self.channels.get_mut(at) {
            c.keys.insert(frame, (straight(), json!(value)));
        }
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
        }
    }

    fn bone(poses: Vec<Pose>) -> SmartBone {
        SmartBone { layer: 1, effect: 2, bone: 0, name: "Arm".into(), on: true, poses }
    }

    /// Point `point`'s move with `b` turned `turn`.
    fn moved(b: &SmartBone, turn: f32, point: u32) -> [f32; 2] {
        moves(b, turn).get(&(LAYER, MESH)).and_then(|m| m.get(&point)).copied().unwrap_or([0.0; 2])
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
        let mut all = BTreeMap::new();
        combine(&mut all, moves(&a, 1.0));
        combine(&mut all, moves(&b, 0.5));
        let mesh = all.get(&(LAYER, MESH)).unwrap();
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
}
