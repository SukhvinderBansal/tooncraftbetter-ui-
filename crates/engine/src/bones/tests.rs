//! Bones: the rig's record, read and written as the file keeps it.

use serde_json::{Value, json};

use super::*;
use crate::effects::{BONES, Effect, EffectKind};
use crate::keyframes::Keyframes;

/// A two-bone arm and a loose target bone, as the file writes them (keys in the file's order of
/// our writer: sorted).
const ARM: &str = r#"{"b":[{"n":"B1","p":[400,300],"r":0,"s":200},{"cs":{"ikT":2,"maR":1.0471975803375244,"miR":-1.0471975803375244},"n":"B2","p":[1,0],"pa":0,"r":0.25,"s":150},{"bl":["C0FFEE00-0000-4000-8000-000000000001"],"n":"B3","p":[700,380],"r":0,"s":40,"st":0}],"io":2}"#;

/// The record's own keys as written, as one object.
fn written(rig: &Bones) -> Value {
    let mut m = serde_json::Map::new();
    for (k, v) in rig.keys() {
        if let Some(v) = v {
            m.insert(k.to_owned(), v);
        }
    }
    Value::Object(m)
}

#[test]
fn a_rig_reads_every_key_and_writes_back_byte_for_byte() {
    let v: Value = serde_json::from_str(ARM).unwrap();
    let rig = Bones::read(&v);
    assert_eq!(rig.vector_skinning, VectorSkinning::Smooth);
    assert_eq!(rig.bones.len(), 3);
    let [b1, b2, b3] = [&rig.bones[0], &rig.bones[1], &rig.bones[2]];
    assert_eq!(
        (b1.name.as_str(), b1.parent, b1.position, b1.rotation, b1.length),
        ("B1", NONE, Vec2::new(400.0, 300.0), 0.0, 200.0)
    );
    assert_eq!((b2.parent, b2.position, b2.rotation, b2.length), (0, Vec2::new(1.0, 0.0), 0.25, 150.0));
    assert_eq!(b2.constraints.limits, Some((-DEFAULT_LIMIT, DEFAULT_LIMIT)));
    assert_eq!(b2.constraints.ik_target, 2);
    assert!(!b2.constraints.independent_rotation && !b2.constraints.ignored_by_ik);
    assert_eq!(b2.constraints.max_ik_stretching, 1.0);
    assert_eq!((b3.strength, b3.bound_layers.clone()), (0.0, vec!["C0FFEE00-0000-4000-8000-000000000001".to_owned()]));
    assert!(b1.constraints.is_default() && b1.bound_layers.is_empty() && b1.strength == 1.0);
    // written again: the same text, and again from that
    let out = serde_json::to_string(&written(&rig)).unwrap();
    assert_eq!(out, ARM);
    assert_eq!(Bones::read(&serde_json::from_str(&out).unwrap()), rig);
    // who parents whom, and who targets whom
    assert_eq!((b1.parent_index(0), b2.parent_index(1), b3.parent_index(2)), (None, Some(0), None));
    assert_eq!((b2.ik_target_index(1, 3), b1.ik_target_index(0, 3)), (Some(2), None));
}

#[test]
fn missing_keys_read_as_the_file_leaves_them_out() {
    let b = Bone::read(&json!({}));
    assert_eq!(b.name, "");
    assert_eq!(b.parent, NONE);
    assert_eq!(b.position, Vec2::ZERO);
    assert_eq!((b.rotation, b.length, b.strength), (0.0, 1.0, 1.0));
    assert!(b.constraints.is_default() && b.bound_layers.is_empty() && b.extra.is_empty());
    // and written: only the position, rotation and length
    assert_eq!(b.json(), json!({"p": [0, 0], "r": 0, "s": 1}));
    // nulls and wrong kinds read as missing
    let odd = Bone::read(&json!({"n": 5, "pa": null, "p": [3], "r": "x", "s": null, "bl": [7, "L"]}));
    assert_eq!(
        (odd.name.as_str(), odd.parent, odd.position, odd.rotation, odd.length),
        ("", NONE, Vec2::new(3.0, 0.0), 0.0, 1.0)
    );
    assert_eq!(odd.bound_layers, vec!["L".to_owned()]);
    // a rig with no list has no bones; entries that aren't objects are passed over
    assert!(Bones::read(&json!({})).bones.is_empty());
    assert_eq!(Bones::read(&json!({"b": [1, {}, "x"]})).bones.len(), 1);
}

#[test]
fn the_vector_mode_reads_as_the_legacy_one_when_missing_and_is_written_unless_it_is() {
    let legacy = Bones::read(&json!({"b": []}));
    assert_eq!(legacy.vector_skinning, VectorSkinning::SmoothLegacy);
    assert_eq!(written(&legacy), json!({"b": []}));
    for (raw, mode) in [(0, VectorSkinning::SmoothLegacy), (1, VectorSkinning::Localized), (2, VectorSkinning::Smooth)]
    {
        let rig = Bones::read(&json!({"b": [], "io": raw}));
        assert_eq!(rig.vector_skinning, mode);
        let io = written(&rig).get("io").cloned();
        assert_eq!(io, (raw != 0).then(|| json!(raw)));
    }
    // a number the app doesn't have reads as missing
    assert_eq!(Bones::read(&json!({"io": 9})).vector_skinning, VectorSkinning::SmoothLegacy);
    // a new rig: no bones, the smooth mode, both written
    let EffectKind::Bones(new) = EffectKind::new(BONES) else { panic!() };
    assert_eq!(new, Bones { bones: Vec::new(), vector_skinning: VectorSkinning::Smooth });
    assert_eq!(written(&new), json!({"b": [], "io": 2}));
}

#[test]
fn constraints_are_written_only_where_they_differ_from_a_new_bones() {
    let mut b = Bone::new("B1", NONE, Vec2::new(10.0, 20.0));
    assert!(b.json().get("cs").is_none());
    b.constraints.independent_rotation = true;
    assert_eq!(b.json()["cs"], json!({"iR": true}));
    b.constraints = Constraints { ignored_by_ik: true, max_ik_stretching: 2.5, ..Constraints::default() };
    assert_eq!(b.json()["cs"], json!({"igIK": true, "ikSt": 2.5}));
    b.constraints = Constraints { limits: Some((-0.5, 0.75)), ik_target: 0, ..Constraints::default() };
    assert_eq!(b.json()["cs"], json!({"miR": -0.5, "maR": 0.75, "ikT": 0}));
    // limits are on only with both ends
    assert_eq!(Constraints::read(&json!({"miR": -1})).limits, None);
    assert_eq!(Constraints::read(&json!({"miR": -1, "maR": null})).limits, None);
    assert_eq!(Constraints::read(&json!({"miR": 1, "maR": -1})).limits, Some((1.0, -1.0)));
    // the rest of a new bone, as the tool lays one
    assert_eq!((b.rotation, b.length, b.strength, b.parent), (0.0, 0.0, 1.0, NONE));
    assert_eq!(b.json()["s"], json!(0));
}

#[test]
fn a_rotation_or_length_that_isnt_a_number_is_written_as_the_files_default() {
    let mut b = Bone::new("", 3, Vec2::new(f32::NAN, 1.5));
    b.rotation = f32::NAN;
    b.length = f32::INFINITY;
    b.strength = 0.5;
    assert_eq!(b.json(), json!({"pa": 3, "p": [0, 1.5], "r": 0, "s": 1, "st": 0.5}));
    b.rotation = f32::NEG_INFINITY;
    b.length = f32::NAN;
    assert_eq!((b.json()["r"].clone(), b.json()["s"].clone()), (json!(0), json!(1)));
}

#[test]
fn keys_we_dont_know_are_kept_in_bones_and_their_constraints() {
    let v = json!({"b": [{"n": "B1", "p": [1, 2], "r": 0, "s": 5, "zz": [1, 2], "cs": {"ikT": 0, "q": true}}]});
    let rig = Bones::read(&v);
    assert_eq!(rig.bones[0].extra.get("zz"), Some(&json!([1, 2])));
    assert_eq!(rig.bones[0].constraints.extra.get("q"), Some(&json!(true)));
    assert_eq!(written(&rig)["b"], v["b"]);
    // a constraint kept for its unknown key alone is still written
    let only = Bones::read(&json!({"b": [{"cs": {"q": 1}}]}));
    assert_eq!(written(&only)["b"][0]["cs"], json!({"q": 1}));
}

#[test]
fn new_bones_are_named_after_the_count_past_names_taken() {
    let mut rig = Bones::default();
    assert_eq!(rig.next_name(), "B1");
    rig.bones.push(Bone::new("B1", NONE, Vec2::ZERO));
    assert_eq!(rig.next_name(), "B2");
    rig.bones.push(Bone::new("B3", 0, Vec2::new(1.0, 0.0)));
    assert_eq!(rig.next_name(), "B4");
    rig.bones[1].name = "B4".into();
    assert_eq!(rig.next_name(), "B3");
    assert_eq!(rig.longest(), 0.0);
    rig.bones[0].length = 120.0;
    rig.bones[1].length = 80.0;
    assert_eq!(rig.longest(), 120.0);
}

#[test]
fn a_rig_effect_reads_and_writes_with_its_bones_channels() {
    assert_eq!(channel(ROTATION, 1), "brot,1");
    assert_eq!(CHANNELS.map(|c| channel(c, 12)), ["bx,12", "by,12", "brot,12", "bs,12", "bpos,12"]);
    let v: Value = serde_json::from_str(ARM).unwrap();
    let mut record = v.clone();
    record["Na"] = json!("Bones");
    record["K"] = json!(["brot,1", {"f": [0, 12], "e": [{"tp": 0}, {"tp": 0}], "t": 0, "v": [0, 1.2]}]);
    let e = Effect::read(9, BONES, &record);
    assert_eq!(e.kind, EffectKind::Bones(Bones::read(&v)));
    assert_eq!(e.name, "Bones");
    assert!(!e.kind.draws() && e.kind.is_identity());
    let k: &Keyframes = &e.keyframes;
    assert!((k.float_at(&channel(ROTATION, 1), 6).unwrap() - 0.6).abs() < 1e-6);
    assert_eq!(k.float_at(&channel(ROTATION, 0), 6), None);
    // a new record: its keys, with the rig's
    let j = e.json("FX", "HOST", "2026-11-20T00:00:00Z");
    assert_eq!((j["b"].clone(), j["io"].clone(), j["LI"].clone()), (v["b"].clone(), json!(2), json!("HOST")));
    assert_eq!(Effect::read(9, BONES, &j), e);
    let fresh = Effect::new(1, BONES).json("FX", "HOST", "2026-11-20T00:00:00Z");
    assert_eq!((fresh["b"].clone(), fresh["io"].clone(), fresh["Na"].clone()), (json!([]), json!(2), json!("Bones")));
}

// ---- the pose ----

use super::pose::{Local, Placed, Pose, limited, wrap};
use crate::easing::Easing;
use crate::keyframes::{FLOAT, KeyValue};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_3, PI};

fn near(a: Vec2, b: Vec2) -> bool {
    a.distance(b) < 1e-3
}

/// A three-bone chain: B1 from (100, 100) along x, 100 long; B2 on its tail turned down, 50
/// long; B3 on B2's tail turned back, 20 long.
fn chain() -> Bones {
    let mut b1 = Bone::new("B1", NONE, Vec2::new(100.0, 100.0));
    b1.length = 100.0;
    let mut b2 = Bone::new("B2", 0, Vec2::new(1.0, 0.0));
    (b2.rotation, b2.length) = (FRAC_PI_2, 50.0);
    let mut b3 = Bone::new("B3", 1, Vec2::new(1.0, 0.0));
    (b3.rotation, b3.length) = (-FRAC_PI_2, 20.0);
    Bones { bones: vec![b1, b2, b3], vector_skinning: VectorSkinning::Smooth }
}

fn key(k: &mut Keyframes, name: &str, bone: usize, frame: i64, v: f32) {
    k.channel_mut(&channel(name, bone), FLOAT).unwrap().set(frame, KeyValue::Float(v), &Easing::default());
}

#[test]
fn a_chain_rests_each_bone_on_its_parents_frame() {
    let pose = Pose::rest(&chain());
    let heads: Vec<Vec2> = pose.rest.iter().map(|p| p.head).collect();
    let tails: Vec<Vec2> = pose.rest.iter().map(Placed::tail).collect();
    for (got, want) in heads.iter().zip([(100.0, 100.0), (200.0, 100.0), (200.0, 150.0)]) {
        assert!(near(*got, Vec2::new(want.0, want.1)), "{got:?}");
    }
    for (got, want) in tails.iter().zip([(200.0, 100.0), (200.0, 150.0), (220.0, 150.0)]) {
        assert!(near(*got, Vec2::new(want.0, want.1)), "{got:?}");
    }
    assert!((pose.rest[2].rotation - 0.0).abs() < 1e-6);
    // at rest it is posed where it rests: each bone's pull moves nothing
    assert_eq!(pose.posed, pose.rest);
    for m in pose.skinning.iter().map(|m| m.unwrap()) {
        let p = m.apply(Vec2::new(123.0, -45.0));
        assert!(near(p, Vec2::new(123.0, -45.0)), "{m:?}");
    }
    assert_eq!(pose.longest, 100.0);
    // a child off its parent's axis: x in parent lengths, y in pixels
    let mut rig = chain();
    rig.bones[1].position = Vec2::new(0.5, 10.0);
    rig.bones[0].rotation = FRAC_PI_2;
    let p = Pose::rest(&rig);
    assert!(near(p.rest[1].head, Vec2::new(90.0, 150.0)), "{:?}", p.rest[1].head);
}

#[test]
fn keys_pose_the_bones_and_children_follow_their_parents() {
    let rig = chain();
    let mut k = Keyframes::default();
    key(&mut k, ROTATION, 0, 0, FRAC_PI_2);
    let pose = Pose::at(&rig, &k, 0);
    let want = [((100.0, 100.0), (100.0, 200.0)), ((100.0, 200.0), (50.0, 200.0)), ((50.0, 200.0), (50.0, 220.0))];
    for (p, (h, t)) in pose.posed.iter().zip(want) {
        assert!(near(p.head, Vec2::new(h.0, h.1)) && near(p.tail(), Vec2::new(t.0, t.1)), "{p:?}");
    }
    // the rest pose stays where it was laid
    assert_eq!(pose.rest, Pose::rest(&rig).rest);
    // each bone's pull takes its rest frame onto its posed one
    for j in 0..3 {
        let m = pose.skinning[j].unwrap();
        assert!(near(m.apply(pose.rest[j].head), pose.posed[j].head));
        assert!(near(m.apply(pose.rest[j].tail()), pose.posed[j].tail()));
    }
    // a parent made longer carries the child on its tail; the child keeps its own length
    let mut k = Keyframes::default();
    key(&mut k, LENGTH, 0, 0, 200.0);
    let pose = Pose::at(&rig, &k, 3);
    assert!(near(pose.posed[1].head, Vec2::new(300.0, 100.0)));
    assert_eq!(pose.posed[1].length, 50.0);
    // the longest length is the rest one's
    assert_eq!(pose.longest, 100.0);
    // keys between keys: eased between them, at the host's own frame
    let mut k = Keyframes::default();
    key(&mut k, X, 0, 0, 100.0);
    key(&mut k, X, 0, 10, 200.0);
    key(&mut k, Y, 0, 0, 40.0);
    assert!(near(Pose::at(&rig, &k, 5).posed[0].head, Vec2::new(150.0, 40.0)));
    assert!(near(Pose::at(&rig, &k, 20).posed[0].head, Vec2::new(200.0, 40.0)));
    assert_eq!(Local::at(&rig.bones[1], 1, &k, 5), Local::rest(&rig.bones[1]));
}

#[test]
fn an_independent_rotation_keeps_its_own_turn_while_riding_on_its_parent() {
    let mut rig = chain();
    rig.bones[1].constraints.independent_rotation = true;
    let mut k = Keyframes::default();
    key(&mut k, ROTATION, 0, 0, FRAC_PI_2);
    let pose = Pose::at(&rig, &k, 0);
    assert!(near(pose.posed[1].head, Vec2::new(100.0, 200.0)));
    assert!((pose.posed[1].rotation - FRAC_PI_2).abs() < 1e-6);
    // its child still turns with it
    assert!((pose.posed[2].rotation - 0.0).abs() < 1e-6);
}

#[test]
fn rotation_limits_hold_the_keyed_turn_to_the_nearer_end() {
    let lim = (-FRAC_PI_3, FRAC_PI_3);
    assert_eq!(limited(0.5, 0.0, lim), 0.5);
    assert_eq!(limited(2.0, 0.0, lim), FRAC_PI_3);
    assert_eq!(limited(-2.0, 0.0, lim), -FRAC_PI_3);
    // nearer by the way round: past π the lower end is nearer
    assert_eq!(limited(3.0, 0.0, lim), FRAC_PI_3);
    assert_eq!(limited(-3.0, 0.0, lim), -FRAC_PI_3);
    // limits round a rest turn near π: a turn on the arc a whole turn round stays as it is
    assert_eq!(limited(-3.0, 3.0, (-0.5, 0.5)), -3.0);
    assert_eq!(limited(-2.0, 3.0, (-0.5, 0.5)), 3.5);
    assert_eq!(limited(2.0, 3.0, (-0.5, 0.5)), 2.5);
    // the ends the wrong way round: the upper is the lower then
    assert_eq!(limited(1.0, 0.0, (0.25, -0.5)), 0.25);
    assert_eq!(limited(-1.0, 0.0, (0.25, -0.5)), 0.25);
    assert!((wrap(4.0) - (4.0 - 2.0 * PI)).abs() < 1e-5 && (wrap(-0.5) - -0.5).abs() < 1e-6);
    // in a pose, only the keyed turn is held in, from the rest turn
    let mut rig = chain();
    rig.bones[1].constraints.limits = Some(lim);
    let mut k = Keyframes::default();
    key(&mut k, ROTATION, 1, 0, FRAC_PI_2 + 1.5);
    let pose = Pose::at(&rig, &k, 0);
    assert!((pose.posed[1].rotation - (FRAC_PI_2 + FRAC_PI_3)).abs() < 1e-6);
    // the rest pose is never held in
    rig.bones[1].constraints.limits = Some((0.2, 0.4));
    assert!((Pose::rest(&rig).posed[1].rotation - FRAC_PI_2).abs() < 1e-6);
    assert!((Pose::at(&rig, &Keyframes::default(), 0).posed[1].rotation - (FRAC_PI_2 + 0.2)).abs() < 1e-6);
}

#[test]
fn a_parent_listed_after_its_child_or_naming_no_bone_leaves_it_on_its_own() {
    let mut rig = chain();
    rig.bones[0].parent = 2;
    rig.bones[1].parent = 1;
    rig.bones[2].parent = 7;
    let pose = Pose::rest(&rig);
    assert!(near(pose.rest[0].head, Vec2::new(100.0, 100.0)));
    assert!(near(pose.rest[1].head, Vec2::new(1.0, 0.0)));
    assert!(near(pose.rest[2].head, Vec2::new(1.0, 0.0)));
    assert!((pose.rest[2].rotation - -FRAC_PI_2).abs() < 1e-6);
    // a bone resting with no length pulls nothing
    rig.bones[1].length = 0.0;
    assert!(Pose::rest(&rig).skinning[1].is_none());
}
