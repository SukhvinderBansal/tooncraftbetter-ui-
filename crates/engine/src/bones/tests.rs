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
