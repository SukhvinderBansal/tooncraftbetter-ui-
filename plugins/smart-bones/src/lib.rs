//! Smart Bones: a bone's turn drives mesh points.
//!
//! - **Poses** (the editor's menu, Smart Bones): pick a bone of the selected layer's rig (or its
//!   row's), turn it, move the points of the Mesh effects it should bend, and add a pose at that
//!   angle: the meshes' points as they are then, kept as moves from where they rest. Poses are
//!   listed by name and angle; each can be renamed (from a list of names), given a curve to ease in
//!   by, updated from the meshes, deleted, or shown by turning the bone to it.
//! - **Driving**: as the bone's keys change, the driven points' keys are written again across the
//!   frames the rig is keyed over, from the poses either side of the bone's angle at each frame,
//!   as part of the same undo step.
//! - **Several smart bones, and the order things happen in**, at each frame:
//!   1. each bone's turn is read as the rig shows it, after its keys, limits and IK;
//!   2. each smart bone's poses are blended by its own turn, into how far it moves each point;
//!   3. the moves of all the smart bones on the same points are added, in the order the bones
//!      were made smart (adding, the order changes nothing);
//!   4. the sum is written into the mesh's point keys: where the points rest before the bones bend
//!      the layer, so the bones' skinning then carries the posed points.
//!
//!   A pose is taken as the meshes show less what the other smart bones move there, so it holds
//!   what this bone alone adds.
//!
//! Everything it keeps is kept in the project itself, so a project brings its smart bones with it.

mod pose;

use std::collections::{BTreeMap, BTreeSet};

use pose::{Ease, MeshId, MeshMoves, Moves, Pose, SmartBone, combine, moves, placed};
use serde::{Deserialize, Serialize};
use tooncraft_plugin::serde_json::{self, Value, json};
use tooncraft_plugin::{Id, Plugin, Result, call, commands, document, events, layers, ui};

/// The panel's id.
const PANEL: &str = "smart-bones";
/// The project's smart bones, under this key of what the plugin keeps in it.
const BONES_KEY: &str = "bones";
/// What was last written into the meshes' keys, under this key.
const BAKED_KEY: &str = "baked";
/// The least turn (radians, about half a degree) a pose is kept at; two poses nearer than it are one.
const LEAST_TURN: f32 = 0.009;
/// The least move (pixels) a pose keeps for a point.
const LEAST_MOVE: f32 = 0.01;
/// The most frames written in one go.
const MOST_FRAMES: i64 = 20_000;

/// The names a pose can have.
const NAMES: [&str; 16] = [
    "Up",
    "Down",
    "Left",
    "Right",
    "Forward",
    "Back",
    "Bent",
    "Straight",
    "Open",
    "Closed",
    "Raised",
    "Lowered",
    "Twisted",
    "Stretched",
    "Squashed",
    "Pose",
];

/// What was last written into the meshes: the fingerprint of what it was written from, and each
/// mesh's points keyed and the frames (as its keys count them) they were keyed over.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Baked {
    print: String,
    meshes: Vec<BakedMesh>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct BakedMesh {
    #[serde(with = "pose::marked")]
    layer: u64,
    #[serde(with = "pose::marked")]
    effect: u64,
    points: Vec<u32>,
    from: i64,
    to: i64,
}

/// A rig's bones as `bones.list` gives them, posed at a frame.
#[derive(Clone, Debug, Deserialize)]
struct Rig {
    effect: u64,
    #[serde(default)]
    bones: Vec<RigBone>,
}

#[derive(Clone, Debug, Deserialize)]
struct RigBone {
    name: String,
    #[serde(default)]
    rotation: f32,
    #[serde(default)]
    turn: f32,
}

/// The rig the panel works on: on layer or row `layer`, the drawings on row `row`.
#[derive(Clone, Debug)]
struct Found {
    layer: Id,
    row: Id,
    rig: Rig,
}

#[derive(Default)]
struct SmartBones {
    /// The panel shows.
    open: bool,
    /// The bone picked on the panel, by its rig's layer, effect and number.
    picked: Option<(Id, u64, usize)>,
    /// The pose picked on the panel, by its place in the bone's poses.
    pose: usize,
}

/// What the plugin keeps in the project under `key`.
fn kept<T: for<'de> Deserialize<'de>>(key: &str) -> Option<T> {
    let reply = call("document.data", &json!({ "key": key })).ok()?;
    serde_json::from_value(reply.get("value")?.clone()).ok()
}

fn keep<T: Serialize>(key: &str, value: &T) {
    if let Ok(value) = serde_json::to_value(value) {
        let _ = call("document.set_data", &json!({ "key": key, "value": value }));
    }
}

fn smart_bones() -> Vec<SmartBone> {
    kept(BONES_KEY).unwrap_or_default()
}

/// The effects of layer or row `layer`, with their values at `frame` (from 1) if given.
fn effects(layer: Id, frame: Option<u32>) -> Vec<Value> {
    let mut args = json!({ "layer": layer });
    if let (Some(f), Some(m)) = (frame, args.as_object_mut()) {
        m.insert("frame".into(), json!(f));
    }
    match call("effects.list", &args) {
        Ok(Value::Array(list)) => list,
        _ => Vec::new(),
    }
}

/// The rig on layer or row `layer`, posed at `frame` (the current one if none).
fn rig_at(layer: Id, frame: Option<i64>) -> Option<Rig> {
    let mut args = json!({ "layer": layer });
    if let (Some(f), Some(m)) = (frame, args.as_object_mut()) {
        m.insert("frame".into(), json!(f));
    }
    serde_json::from_value(call("bones.list", &args).ok()?).ok()
}

/// How far `bone` is turned from rest at `frame` (the current one if none).
fn turn_of(bone: &SmartBone, frame: Option<i64>) -> Option<f32> {
    let rig = rig_at(bone.layer, frame)?;
    rig.bones.get(bone.bone).filter(|_| rig.effect == bone.effect).map(|b| b.turn)
}

/// A number setting's pair at `i` of list `v` (`[x, y]` each).
fn pair(v: &Value, i: usize) -> Option<[f32; 2]> {
    let p = v.get(i)?;
    Some([p.get(0)?.as_f64()? as f32, p.get(1)?.as_f64()? as f32])
}

fn effect_id(e: &Value) -> u64 {
    e.get("id").and_then(Value::as_u64).unwrap_or(0)
}

/// The frame span (from 1) a Bones effect's keys cover: none for no keys.
fn keyed_span(effect: &Value) -> Option<(i64, i64)> {
    let start = effect.get("start").and_then(Value::as_i64).unwrap_or(1);
    let keys = effect.get("keys")?.as_array()?;
    let frames = keys.as_chunks::<2>().0.iter().filter_map(|[_, c]| c.get("f")?.as_array().cloned()).flatten();
    let (lo, hi) = frames.filter_map(|f| f.as_i64()).fold((i64::MAX, i64::MIN), |(lo, hi), f| (lo.min(f), hi.max(f)));
    (lo <= hi).then_some((lo + start, hi + start))
}

/// The smart bones' poses written into their meshes' keys across the frames their rigs are keyed
/// over, if anything they're written from changed since they last were: as part of the person's
/// undo step when `join` (it follows from their change).
fn bake(join: bool) {
    let Some(bones) = kept::<Vec<SmartBone>>(BONES_KEY) else { return };
    let baked: Baked = kept(BAKED_KEY).unwrap_or_default();
    // the rigs, as they are now
    let mut rigs: BTreeMap<(u64, u64), Value> = BTreeMap::new();
    for b in &bones {
        if rigs.contains_key(&(b.layer, b.effect)) {
            continue;
        }
        let found = effects(b.layer, None).into_iter().find(|e| effect_id(e) == b.effect);
        rigs.insert((b.layer, b.effect), found.unwrap_or(Value::Null));
    }
    let mut written_from = serde_json::to_string(&bones).unwrap_or_default();
    for ((layer, effect), e) in &rigs {
        let part = json!([layer, effect, e.get("keys"), e.get("settings"), e.get("start")]);
        written_from.push_str(&part.to_string());
    }
    let print = pose::fingerprint(written_from.as_bytes());
    if print == baked.print {
        return;
    }
    if join {
        let _ = call("document.join_step", &Value::Null);
    }
    let driving: Vec<&SmartBone> = bones
        .iter()
        .filter(|b| b.on && !b.poses.is_empty() && rigs.get(&(b.layer, b.effect)).is_some_and(|e| !e.is_null()))
        .collect();
    // the frames written: those any driving bone's rig is keyed over
    let mut span: Option<(i64, i64)> = None;
    for b in &driving {
        if let Some((lo, hi)) = rigs.get(&(b.layer, b.effect)).and_then(keyed_span) {
            span = Some(span.map_or((lo, hi), |(a, z)| (a.min(lo), z.max(hi))));
        }
    }
    let span = span.map(|(lo, hi)| (lo, hi.min(lo.saturating_add(MOST_FRAMES))));
    // every bone's moves at each of those frames, added up
    let mut at_frames: Vec<(i64, BTreeMap<MeshId, Moves>)> = Vec::new();
    if let Some((lo, hi)) = span {
        for frame in lo..=hi {
            let mut posed: BTreeMap<u64, Option<Rig>> = BTreeMap::new();
            let mut all = BTreeMap::new();
            for b in &driving {
                let rig = posed.entry(b.layer).or_insert_with(|| rig_at(b.layer, Some(frame)));
                let turn =
                    rig.as_ref().filter(|r| r.effect == b.effect).and_then(|r| r.bones.get(b.bone)).map(|r| r.turn);
                combine(&mut all, moves(b, turn.unwrap_or(0.0)));
            }
            at_frames.push((frame, all));
        }
    }
    // each mesh driven now or written into last time
    let mut driven: BTreeMap<MeshId, BTreeSet<u32>> = BTreeMap::new();
    for b in &driving {
        for m in b.poses.iter().flat_map(|p| &p.meshes) {
            driven.entry((m.layer, m.effect)).or_default().extend(m.points.iter().map(|p| p.0));
        }
    }
    let meshes: BTreeSet<MeshId> =
        driven.keys().copied().chain(baked.meshes.iter().map(|m| (m.layer, m.effect))).collect();
    let mut now = Baked { print, meshes: Vec::new() };
    for (layer, effect) in meshes {
        let Some(e) = effects(layer, None).into_iter().find(|e| effect_id(e) == effect) else { continue };
        let start = e.get("start").and_then(Value::as_i64).unwrap_or(1);
        let rest = e.get("settings").and_then(|s| s.get("cp")).cloned().unwrap_or(Value::Null);
        let mut keys = pose::Keys::read(e.get("keys").unwrap_or(&Value::Null));
        let before = keys.clone();
        // what it wrote last time, taken out
        for old in baked.meshes.iter().filter(|m| (m.layer, m.effect) == (layer, effect)) {
            for &p in &old.points {
                let (x, y) = pose::point_channels(p);
                keys.clear(&x, old.from, old.to);
                keys.clear(&y, old.from, old.to);
            }
        }
        let points: Vec<u32> = driven
            .get(&(layer, effect))
            .map(|s| s.iter().copied().filter(|p| pair(&rest, *p as usize).is_some()).collect())
            .unwrap_or_default();
        if let (Some((lo, hi)), false) = (span, points.is_empty()) {
            for (frame, all) in &at_frames {
                let mesh = all.get(&(layer, effect));
                for &p in &points {
                    let Some(r) = pair(&rest, p as usize) else { continue };
                    let moved = mesh.and_then(|m| m.get(&p)).copied().unwrap_or([0.0; 2]);
                    let [x, y] = placed(r, moved);
                    let (cx, cy) = pose::point_channels(p);
                    keys.set(&cx, frame - start, x);
                    keys.set(&cy, frame - start, y);
                }
            }
            now.meshes.push(BakedMesh { layer, effect, points, from: lo - start, to: hi - start });
        }
        if keys != before {
            let _ = call("effects.set", &json!({ "layer": layer, "effect": effect, "keys": keys.json() }));
        }
    }
    keep(BAKED_KEY, &now);
}

/// The meshes' points at `frame` (from 1) as moves from where they rest, less what the smart
/// bones other than `bone` move them by there: the Mesh effects of the rig's own layer, of row
/// `row` and of the layers of its drawing at that frame.
fn snapshot(bone: &SmartBone, row: Id, bones: &[SmartBone], frame: u32) -> Vec<MeshMoves> {
    let mut others = BTreeMap::new();
    for b in bones.iter().filter(|b| !b.is(bone.layer, bone.effect, bone.bone)) {
        combine(&mut others, moves(b, turn_of(b, Some(i64::from(frame))).unwrap_or(0.0)));
    }
    let mut layers_seen: Vec<Id> = vec![bone.layer, row];
    if let Ok(list) = layers::list(Some(row), Some(frame)) {
        layers_seen.extend(list.iter().map(|l| l.id));
    }
    let mut seen = BTreeSet::new();
    layers_seen.retain(|l| seen.insert(*l));
    let mut out = Vec::new();
    for layer in layers_seen {
        for e in effects(layer, Some(frame)) {
            if e.get("kind").and_then(Value::as_str) != Some("mesh") {
                continue;
            }
            let effect = effect_id(&e);
            let rest = e.get("settings").and_then(|s| s.get("cp")).cloned().unwrap_or(Value::Null);
            let values = e.get("values").cloned().unwrap_or(Value::Null);
            let other = others.get(&(layer, effect));
            let mut points = Vec::new();
            for (i, _) in rest.as_array().map_or(&[][..], Vec::as_slice).iter().enumerate() {
                let Some(r) = pair(&rest, i) else { continue };
                let (cx, cy) = pose::point_channels(i as u32);
                let shown =
                    |name: &str, plain: f32| values.get(name).and_then(Value::as_f64).map_or(plain, |v| v as f32);
                let by = other.and_then(|m| m.get(&(i as u32))).copied().unwrap_or([0.0; 2]);
                let (dx, dy) = (shown(&cx, r[0]) - r[0] - by[0], shown(&cy, r[1]) - r[1] - by[1]);
                if dx.abs() >= LEAST_MOVE || dy.abs() >= LEAST_MOVE {
                    points.push((i as u32, dx, dy));
                }
            }
            if !points.is_empty() {
                out.push(MeshMoves { layer, effect, points });
            }
        }
    }
    out
}

fn degrees(turn: f32) -> String {
    format!("{:+.0}°", turn.to_degrees())
}

impl SmartBones {
    /// The rig of the selected layer, else of its row.
    fn find(&self) -> Option<Found> {
        let current = layers::current().ok().flatten()?;
        for layer in [current.id, current.row] {
            if let Some(rig) = rig_at(layer, None).filter(|r| !r.bones.is_empty()) {
                return Some(Found { layer, row: current.row, rig });
            }
        }
        None
    }

    /// The bone picked on rig `found`: the first one if none of its is.
    fn bone_on(&mut self, found: &Found) -> usize {
        match self.picked {
            Some((layer, effect, i))
                if layer == found.layer && effect == found.rig.effect && i < found.rig.bones.len() =>
            {
                i
            }
            _ => {
                self.picked = Some((found.layer, found.rig.effect, 0));
                self.pose = 0;
                0
            }
        }
    }

    fn show(&mut self) {
        let mut panel = ui::Panel::new(PANEL, "Smart Bones");
        match self.find() {
            None => {
                panel = panel.text(
                    "Select a layer with bones, or a layer on a row with bones, and its bones can bend its meshes as they turn.",
                );
            }
            Some(found) => {
                let i = self.bone_on(&found);
                let names: Vec<&str> = found.rig.bones.iter().map(|b| b.name.as_str()).collect();
                panel = panel.choice("bone", "Bone", &names, i as u32);
                let turn = found.rig.bones.get(i).map_or(0.0, |b| b.turn);
                let bones = smart_bones();
                let smart = bones.iter().find(|b| b.is(found.layer, found.rig.effect, i));
                if let Some(b) = smart {
                    panel = panel.switch("on", "Bends Meshes", b.on);
                }
                panel = panel.text(&format!("Turned {} from rest", degrees(turn)));
                panel = panel.button("add", &format!("Add Pose at {}", degrees(turn)));
                if let Some(b) = smart.filter(|b| !b.poses.is_empty()) {
                    self.pose = self.pose.min(b.poses.len() - 1);
                    let listed: Vec<String> =
                        b.poses.iter().map(|p| format!("{} ({})", p.name, degrees(p.turn))).collect();
                    let listed: Vec<&str> = listed.iter().map(String::as_str).collect();
                    panel = panel.choice("pose", "Pose", &listed, self.pose as u32);
                    if let Some(p) = b.poses.get(self.pose) {
                        let name = NAMES.iter().position(|n| *n == p.name).unwrap_or(NAMES.len() - 1);
                        panel = panel.choice("name", "Name", &NAMES, name as u32);
                        let eases: Vec<&str> = Ease::ALL.iter().map(|e| e.label()).collect();
                        let ease = Ease::ALL.iter().position(|e| *e == p.ease).unwrap_or(0);
                        panel = panel.choice("ease", "Ease In", &eases, ease as u32);
                        panel = panel.button("goto", "Turn the Bone to It");
                        panel = panel.button("update", "Update from the Meshes");
                        panel = panel.button("delete", "Delete Pose");
                    }
                }
            }
        }
        if panel.show().is_ok() && !self.open {
            self.open = true;
            let _ = events::subscribe(&[events::FRAME_CHANGE]);
        }
    }

    /// The picked bone's record changed by `f` (made if it has none) and kept, its poses in order,
    /// and the meshes written again.
    fn change(&mut self, f: impl FnOnce(&mut SmartBone, &Found, u32)) {
        let Some(found) = self.find() else { return };
        let i = self.bone_on(&found);
        let frame = document::info().map_or(1, |d| d.frame.max(1));
        let mut bones = smart_bones();
        let at = match bones.iter().position(|b| b.is(found.layer, found.rig.effect, i)) {
            Some(at) => at,
            None => {
                let name = found.rig.bones.get(i).map(|b| b.name.clone()).unwrap_or_default();
                bones.push(SmartBone {
                    layer: found.layer,
                    effect: found.rig.effect,
                    bone: i,
                    name,
                    on: true,
                    poses: Vec::new(),
                });
                bones.len() - 1
            }
        };
        let Some(bone) = bones.get_mut(at) else { return };
        f(bone, &found, frame);
        bone.sort();
        bones.retain(|b| !b.poses.is_empty());
        keep(BONES_KEY, &bones);
        bake(false);
    }

    fn add_pose(&mut self) {
        let Some(found) = self.find() else { return };
        let i = self.bone_on(&found);
        let turn = found.rig.bones.get(i).map_or(0.0, |b| b.turn);
        if turn.abs() < LEAST_TURN {
            let _ = ui::notice("Turn the bone away from rest, then add a pose");
            return;
        }
        let bones = smart_bones();
        let mut placed_at = 0;
        self.change(|bone, found, frame| {
            let meshes = snapshot(bone, found.row, &bones, frame);
            match bone.poses.iter_mut().find(|p| (p.turn - turn).abs() < LEAST_TURN) {
                Some(p) => p.meshes = meshes,
                None => {
                    let name = NAMES.iter().find(|n| !bone.poses.iter().any(|p| p.name == **n)).unwrap_or(&"Pose");
                    bone.poses.push(Pose { name: (*name).to_owned(), turn, ease: Ease::Linear, meshes });
                }
            }
            bone.sort();
            placed_at = bone.poses.iter().position(|p| (p.turn - turn).abs() < LEAST_TURN).unwrap_or(0);
        });
        self.pose = placed_at;
    }

    /// The picked pose changed by `f`.
    fn change_pose(&mut self, f: impl FnOnce(&mut Vec<Pose>, usize, &SmartBone, &Found, u32)) {
        let at = self.pose;
        self.change(|bone, found, frame| {
            if at < bone.poses.len() {
                let mut poses = std::mem::take(&mut bone.poses);
                f(&mut poses, at, bone, found, frame);
                bone.poses = poses;
            }
        });
    }

    /// The picked bone turned to the picked pose's angle at the current frame (keyed there).
    fn go_to_pose(&mut self) {
        let Some(found) = self.find() else { return };
        let i = self.bone_on(&found);
        let bones = smart_bones();
        let Some(b) = bones.iter().find(|b| b.is(found.layer, found.rig.effect, i)) else { return };
        let Some(p) = b.poses.get(self.pose) else { return };
        let Some(now) = found.rig.bones.get(i) else { return };
        let frame = document::info().map_or(1, |d| d.frame.max(1));
        let start = effects(found.layer, None)
            .iter()
            .find(|e| effect_id(e) == found.rig.effect)
            .and_then(|e| e.get("start")?.as_i64())
            .unwrap_or(1);
        let value = now.rotation + (p.turn - now.turn);
        let args = json!({ "layer": found.layer, "effect": found.rig.effect, "channel": format!("brot,{i}"),
            "frame": i64::from(frame) - start, "value": value });
        if call("effects.key", &args).is_ok() {
            bake(false);
        }
    }
}

impl Plugin for SmartBones {
    fn start(&mut self) -> Result<()> {
        commands::register("smart_bones", "Smart Bones")?;
        ui::menu_item("smart_bones", "Smart Bones", "smart_bones", ui::Place::Menu)?;
        events::subscribe(&[events::LAYER_CHANGE, events::DOCUMENT_OPEN])?;
        Ok(())
    }

    fn command(&mut self, name: &str, _args: Value) {
        if name == "smart_bones" {
            self.show();
        }
    }

    fn event(&mut self, event: &str, _fields: Value) {
        if event == events::LAYER_CHANGE {
            bake(true);
        }
        if event == events::DOCUMENT_OPEN {
            self.picked = None;
            self.pose = 0;
        }
        if self.open {
            self.show();
        }
    }

    fn panel(&mut self, _panel: &str, key: Option<&str>, value: f64) {
        let Some(key) = key else { return };
        let index = value.max(0.0) as usize;
        match key {
            "bone" => {
                if let Some(found) = self.find()
                    && index < found.rig.bones.len()
                {
                    self.picked = Some((found.layer, found.rig.effect, index));
                    self.pose = 0;
                }
            }
            "on" => self.change(|bone, _, _| bone.on = value != 0.0),
            "add" => self.add_pose(),
            "pose" => self.pose = index,
            "name" => {
                if let Some(name) = NAMES.get(index) {
                    self.change_pose(|poses, at, _, _, _| {
                        if let Some(p) = poses.get_mut(at) {
                            p.name = (*name).to_owned();
                        }
                    });
                }
            }
            "ease" => {
                if let Some(ease) = Ease::ALL.get(index).copied() {
                    self.change_pose(|poses, at, _, _, _| {
                        if let Some(p) = poses.get_mut(at) {
                            p.ease = ease;
                        }
                    });
                }
            }
            "goto" => self.go_to_pose(),
            "update" => {
                let bones = smart_bones();
                self.change_pose(|poses, at, bone, found, frame| {
                    let turn = turn_of(bone, Some(i64::from(frame))).unwrap_or(0.0);
                    if turn.abs() < LEAST_TURN {
                        return;
                    }
                    let meshes = snapshot(bone, found.row, &bones, frame);
                    // another pose already at this angle gives way to it
                    let mine = poses.get(at).cloned();
                    poses.retain(|p| (p.turn - turn).abs() >= LEAST_TURN || Some(p) == mine.as_ref());
                    if let Some(p) = poses.iter_mut().find(|p| Some(&**p) == mine.as_ref()) {
                        p.turn = turn;
                        p.meshes = meshes;
                    }
                });
            }
            "delete" => {
                let at = self.pose;
                self.change(|bone, _, _| {
                    if at < bone.poses.len() {
                        bone.poses.remove(at);
                    }
                });
                self.pose = at.saturating_sub(1);
            }
            _ => return,
        }
        self.show();
    }

    fn panel_closed(&mut self, _panel: &str) {
        self.open = false;
        let _ = events::unsubscribe(&[events::FRAME_CHANGE]);
    }
}

tooncraft_plugin::export!(SmartBones);
