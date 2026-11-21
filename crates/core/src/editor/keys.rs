//! The editor's keyframes: the property rows keyframe mode shows under the selected row (the
//! selected bone's first while the bone tool is in hand, then a Control Points row for each Warp,
//! Mesh and Perspective effect of the layer and of its row, each effect's rows under a header with
//! its name, the layer's own under one with its kind while there are any), picking a row or a key,
//! Add Keyframe and Delete Keyframe, the easing of the keys picked, and the opacity slider keying
//! where keys are kept.

use tooncraft_engine::easing::Easing;
use tooncraft_engine::effects::EffectKind;
use tooncraft_engine::geom::Vec2;
use tooncraft_engine::keyframes::{self, KeyValue, Keyframes};
use tooncraft_engine::project::DrawingLayer;
use tooncraft_engine::text;
use tooncraft_engine::transform::Transform;
use tooncraft_engine::vector::path_layer;

use super::Editor;
use super::bone_tool::{RigHost, bone_value};

/// A property row: its label, the channels it stands for, the effect whose keys they are (none: the
/// layer's own, or the camera's), and the header shown above it (on a group's first row).
struct KeySpec {
    label: String,
    channels: Vec<String>,
    rig: Option<RigHost>,
    header: Option<String>,
}

/// The label of an effect's row standing for all its points' channels.
pub const CONTROL_POINTS: &str = "Control Points";

/// The header over a layer's own rows (shown when effects' rows are above them).
fn kind_name(l: &DrawingLayer) -> &'static str {
    if l.is_text() {
        "Text Layer"
    } else if l.is_path() {
        "Path Layer"
    } else if l.is_vector() {
        "Vector Layer"
    } else if l.is_symbol() {
        "Symbol Layer"
    } else if l.is_group() {
        "Group"
    } else {
        "Pixel Layer"
    }
}

/// The property rows a pixel or vector layer shows, top to bottom: their names and the channels
/// each stands for (Scale both of its own).
pub const KEY_ROWS: [(&str, &[&str]); 4] = [
    ("Position", &[keyframes::POSITION]),
    ("Rotation", &[keyframes::ROTATION]),
    ("Scale", &[keyframes::SCALE_X, keyframes::SCALE_Y]),
    ("Opacity", &[keyframes::OPACITY]),
];

/// The camera's property rows: Position, Rotation and Scale.
fn camera_key_rows() -> Vec<(String, Vec<String>)> {
    KEY_ROWS
        .iter()
        .take(3)
        .map(|(label, ids)| ((*label).to_owned(), ids.iter().map(|c| (*c).to_owned()).collect()))
        .collect()
}

/// The property rows `layer` shows, top to bottom: their names and the channels each stands for.
/// A path layer adds Control Points and Corner Radius (one row each for all its points; an older
/// file's whole-path keys as Control Points alone), Fill Color, Stroke Color, Stroke Width, Start
/// Trim and End Trim after Opacity; a text layer Font Size, Line Spacing, Letter Spacing, Color,
/// Stroke Color, Stroke Width and Trim.
fn key_row_specs(layer: Option<&DrawingLayer>) -> Vec<(String, Vec<String>)> {
    let own = |label: &str, ids: &[&str]| (label.to_owned(), ids.iter().map(|c| (*c).to_owned()).collect::<Vec<_>>());
    let mut rows: Vec<(String, Vec<String>)> = KEY_ROWS.iter().map(|(label, ids)| own(label, ids)).collect();
    let Some(layer) = layer else { return rows };
    if let Some(art) = &layer.path {
        if layer.keyframes.channel(path_layer::LEGACY_PATH).is_some() {
            rows.push(own("Control Points", &[path_layer::LEGACY_PATH]));
        } else {
            let points = art.points();
            rows.push((
                "Control Points".to_owned(),
                points.iter().map(|&(s, p)| path_layer::point_channel(s, p)).collect(),
            ));
            rows.push((
                "Corner Radius".to_owned(),
                points.iter().map(|&(s, p)| path_layer::corner_channel(s, p)).collect(),
            ));
        }
        for (label, id) in [
            ("Fill Color", path_layer::FILL),
            ("Stroke Color", path_layer::STROKE),
            ("Stroke Width", path_layer::STROKE_WIDTH),
            ("Start Trim", path_layer::START_TRIM),
            ("End Trim", path_layer::END_TRIM),
        ] {
            rows.push(own(label, &[id]));
        }
    }
    if layer.text.is_some() {
        for (label, id) in [
            ("Font Size", text::FONT_SIZE),
            ("Line Spacing", text::LINE_SPACING),
            ("Letter Spacing", text::LETTER_SPACING),
            ("Color", text::COLOUR),
            ("Stroke Color", text::STROKE_COLOUR),
            ("Stroke Width", text::STROKE_WIDTH),
            ("Trim", text::END_TRIM),
        ] {
            rows.push(own(label, &[id]));
        }
    }
    rows
}

/// One property row of keyframe mode.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct KeyRowInfo {
    pub label: String,
    /// The frames (of the scene, from 1) its keys are on.
    pub keys: Vec<u32>,
    pub selected: bool,
    /// The frame of its picked key, if one is.
    pub picked: Option<u32>,
    /// The header on the line above it (the first row of an effect's rows: the effect's name; of
    /// the layer's own while effects' rows are shown: its kind).
    pub header: Option<String>,
    /// The line it is on under the selected row, headers counted (a row is a line tall).
    pub line: u32,
}

/// The row and key picked in keyframe mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct KeyPick {
    pub row: Option<usize>,
    /// The picked key's frame, counted from the drawing's first (0).
    pub key: Option<i64>,
}

/// The value a property holds where it has no keys: the plain value (`t` the transform, with
/// `opacity`).
fn plain(t: &Transform, opacity: f32, channel: &str) -> Option<KeyValue> {
    match channel {
        keyframes::POSITION => Some(KeyValue::Point { at: t.position, inward: Vec2::ZERO, outward: Vec2::ZERO }),
        keyframes::POSITION_X => Some(KeyValue::Float(t.position.x)),
        keyframes::POSITION_Y => Some(KeyValue::Float(t.position.y)),
        keyframes::ROTATION => Some(KeyValue::Float(t.rotation)),
        keyframes::SCALE_X => Some(KeyValue::Float(t.scale.x)),
        keyframes::SCALE_Y => Some(KeyValue::Float(t.scale.y)),
        keyframes::OPACITY => Some(KeyValue::Float(opacity)),
        _ => None,
    }
}

/// The value of `channel` at `local`: its keys' there, else the plain value. A position keeps
/// its motion path's handles where a key sits.
pub(super) fn value_at(layer: &DrawingLayer, channel: &str, local: i64) -> Option<KeyValue> {
    if let Some(v) = layer.path.as_ref().and_then(|art| art.value_at(&layer.keyframes, channel, local)) {
        return Some(v);
    }
    if let Some(v) = layer.text.as_ref().and_then(|art| art.value_at(&layer.keyframes, channel, local)) {
        return Some(v);
    }
    value_of(&layer.transform, layer.opacity, &layer.keyframes, channel, local)
}

/// The value of `channel` at `local` in `keys` over the plain transform `t` and `opacity`.
pub(super) fn value_of(t: &Transform, opacity: f32, keys: &Keyframes, channel: &str, local: i64) -> Option<KeyValue> {
    let plain = || plain(t, opacity, channel);
    let Some(c) = keys.channel(channel) else { return plain() };
    if c.kind == keyframes::POINT {
        if let Some(k) = c.keys.iter().find(|k| k.frame == local) {
            return Some(k.value.clone());
        }
        return c
            .point_at(local)
            .map(|at| KeyValue::Point { at, inward: Vec2::ZERO, outward: Vec2::ZERO })
            .or_else(plain);
    }
    c.float_at(local).map(KeyValue::Float).or_else(plain)
}

/// The kind of value `channel` keeps.
fn kind_of(channel: &str) -> u8 {
    match channel {
        keyframes::POSITION => keyframes::POINT,
        tooncraft_engine::symbol::TIME => keyframes::INT,
        path_layer::FILL | path_layer::STROKE => keyframes::FILL,
        path_layer::LEGACY_PATH => keyframes::LEGACY_PATH,
        c if c.starts_with("cp,") => keyframes::POINT,
        _ => keyframes::FLOAT,
    }
}

/// Keys `channel` at `local` with `value` (the first key also on frame 0 when `first` asks and
/// the channel had none).
pub(super) fn key(
    k: &mut Keyframes,
    channel: &str,
    local: i64,
    value: KeyValue,
    easing: &Easing,
    first: Option<KeyValue>,
) {
    // a colour (`{"r", "g", "b", "a"}`: a text layer's) is kept as one, whatever its channel's id
    let kind = match &value {
        KeyValue::Other(v) if v.get("r").is_some() => keyframes::RGBA,
        _ => kind_of(channel),
    };
    let Some(c) = k.channel_mut(channel, kind) else { return };
    if c.keys.is_empty()
        && local != 0
        && let Some(base) = first
    {
        c.set(0, base, easing);
    }
    c.set(local, value, easing);
}

impl Editor {
    /// Settings › General › Keyframes: whether changes add keys, whether a first key also goes
    /// on the drawing's first frame.
    pub fn set_keyframe_settings(&mut self, auto: bool, first_frame: bool) {
        self.auto_keys = auto;
        self.first_frame_key = first_frame;
    }

    /// The selected drawing layer and its drawing's first frame.
    fn keyed_layer(&self) -> Option<(&DrawingLayer, u32)> {
        if self.camera_selected() {
            return None;
        }
        let d = self.current_drawing()?;
        Some((d.layers.get(self.selected_drawing_layer())?, d.start))
    }

    /// The selected row when it is the camera: its index (its keys count frames from the scene's
    /// first, at 0).
    fn keyed_camera(&self) -> Option<usize> {
        self.camera_selected().then_some(self.layer)
    }

    /// The keys keyframe mode shows and the scene frame their 0 is.
    fn keyed(&self) -> Option<(&Keyframes, u32)> {
        if let Some(i) = self.keyed_camera() {
            return Some((&self.clip()?.layers.get(i)?.keyframes, 1));
        }
        let (l, start) = self.keyed_layer()?;
        Some((&l.keyframes, start))
    }

    /// The property rows of the selected layer of the current drawing (the plain four on an empty
    /// frame): the selected bone's while the bone tool is in hand, then a Control Points row for
    /// each Warp, Mesh and Perspective effect of the layer and of its row, then the layer's own
    /// (each group headed while effects' rows are shown); the camera's Position, Rotation and Scale.
    fn key_specs(&self) -> Vec<KeySpec> {
        let mut out = Vec::new();
        let name_of = |host: RigHost| {
            self.effect_list(host.row).and_then(|l| l.iter().find(|e| e.id == host.effect)).map(|e| e.name.clone())
        };
        if let Some((host, rows)) = self.bone_key_specs() {
            for (k, (label, channels)) in rows.into_iter().enumerate() {
                let header = if k == 0 { name_of(host) } else { None };
                out.push(KeySpec { label, channels, rig: Some(host), header });
            }
        }
        let camera = self.keyed_camera().is_some();
        for row in [false, true].into_iter().filter(|_| !camera) {
            for e in self.effect_list(row).into_iter().flatten() {
                let Some(channels) = e.kind.point_channels() else { continue };
                let rig = Some(RigHost { row, effect: e.id });
                out.push(KeySpec { label: CONTROL_POINTS.to_owned(), channels, rig, header: Some(e.name.clone()) });
            }
        }
        let (own, kind) = if camera {
            (camera_key_rows(), "Camera")
        } else {
            let l = self.keyed_layer().map(|(l, _)| l);
            (key_row_specs(l), l.map_or("Pixel Layer", kind_name))
        };
        let headed = !out.is_empty();
        for (k, (label, channels)) in own.into_iter().enumerate() {
            let header = (headed && k == 0).then(|| kind.to_owned());
            out.push(KeySpec { label, channels, rig: None, header });
        }
        out
    }

    /// The effect `host` names.
    fn effect_of(&self, host: RigHost) -> Option<&tooncraft_engine::effects::Effect> {
        self.effect_list(host.row)?.iter().find(|e| e.id == host.effect)
    }

    /// The keys of a row's channels (the effect's, else those keyframe mode shows) and the scene
    /// frame their 0 is.
    fn keys_of(&self, rig: Option<RigHost>) -> Option<(&Keyframes, u32)> {
        let Some(host) = rig else { return self.keyed() };
        let start = if host.row { 1 } else { self.current_drawing()?.start };
        Some((&self.effect_of(host)?.keyframes, start))
    }

    /// The current frame as a row's keys count it.
    fn local_of(&self, rig: Option<RigHost>) -> Option<i64> {
        match rig {
            Some(host) => Some(self.effect_frame(host.row)),
            None => self.keyed_local(),
        }
    }

    /// As [`Editor::edit_keyed`], on a row's keys: the effect's (a bone's value where a channel has
    /// no keys its rest value, a point's its plain place), else those keyframe mode shows.
    fn edit_keys_of(
        &mut self,
        rig: Option<RigHost>,
        mut f: impl FnMut(&mut Keyframes, &dyn Fn(&Keyframes, &str, i64) -> Option<KeyValue>) -> bool,
    ) -> bool {
        let Some(host) = rig else { return self.edit_keyed(f) };
        let Some(kind) = self.effect_of(host).map(|e| e.kind.clone()) else { return false };
        let value = move |k: &Keyframes, c: &str, local: i64| match &kind {
            EffectKind::Bones(bones) => bone_value(bones, k, c, local),
            other => k.float_at(c, local).or_else(|| other.point_value(c)).map(KeyValue::Float),
        };
        self.step(|e| {
            let Some(x) = e.effect_list_mut(host.row).and_then(|l| l.iter_mut().find(|x| x.id == host.effect)) else {
                return false;
            };
            f(&mut x.keyframes, &value)
        })
    }

    /// Runs `f` on the keys keyframe mode shows (with the value of a channel at a frame there), one
    /// undo step when it changes something.
    fn edit_keyed(
        &mut self,
        mut f: impl FnMut(&mut Keyframes, &dyn Fn(&Keyframes, &str, i64) -> Option<KeyValue>) -> bool,
    ) -> bool {
        if let Some(i) = self.keyed_camera() {
            return self.step(|e| {
                let Some(r) = e.clip_mut().and_then(|c| c.layers.get_mut(i)) else { return false };
                let t = r.transform;
                f(&mut r.keyframes, &|k: &Keyframes, c: &str, local: i64| value_of(&t, 1.0, k, c, local))
            });
        }
        let index = self.selected_drawing_layer();
        self.edit_drawing_layer(index, |l| {
            let probe = std::cell::RefCell::new(l.clone());
            let mut keys = std::mem::take(&mut l.keyframes);
            let changed = f(&mut keys, &|k: &Keyframes, c: &str, local: i64| {
                let mut probe = probe.borrow_mut();
                probe.keyframes = k.clone();
                value_at(&probe, c, local)
            });
            l.keyframes = keys;
            redraw_path(l, changed);
            changed
        })
    }

    /// The current frame as the keys keyframe mode shows count it.
    fn keyed_local(&self) -> Option<i64> {
        if self.keyed_camera().is_some() {
            return Some(i64::from(self.frame) - 1);
        }
        self.local_frame()
    }

    /// The current frame counted from the current drawing's first.
    pub(super) fn local_frame(&self) -> Option<i64> {
        self.current_drawing().map(|d| i64::from(self.frame) - i64::from(d.start))
    }

    /// Keyframe mode's property rows for the selected layer of the current drawing (none on an
    /// empty frame).
    pub fn key_rows(&self) -> Vec<KeyRowInfo> {
        if self.keyed().is_none() {
            return Vec::new();
        }
        let mut line = 0;
        self.key_specs()
            .into_iter()
            .enumerate()
            .map(|(i, KeySpec { label, channels, rig, header })| {
                line += u32::from(header.is_some());
                let at = line;
                line += 1;
                let shown = self.keys_of(rig);
                let start = shown.map_or(1, |(_, s)| s);
                let clip_frame = |f: i64| u32::try_from(f + i64::from(start)).ok().filter(|f| *f >= 1);
                let mut keys: Vec<u32> = channels
                    .iter()
                    .filter_map(|c| shown.and_then(|(k, _)| k.channel(c)))
                    .flat_map(|c| c.keys.iter().filter_map(|k| clip_frame(k.frame)))
                    .collect();
                keys.sort_unstable();
                keys.dedup();
                let selected = self.key_pick.row == Some(i);
                KeyRowInfo {
                    label,
                    keys,
                    selected,
                    picked: if selected { self.key_pick.key.and_then(clip_frame) } else { None },
                    header,
                    line: at,
                }
            })
            .collect()
    }

    /// How many lines keyframe mode's rows take under the selected row, their headers counted.
    pub fn key_lines(&self) -> u32 {
        self.key_rows().last().map_or(0, |r| r.line + 1)
    }

    /// Picks property row `row` (no key), or none.
    pub fn pick_key_row(&mut self, row: Option<usize>) {
        let row = row.filter(|r| *r < self.key_specs().len());
        if self.key_pick.row != row || self.key_pick.key.is_some() {
            self.key_pick = KeyPick { row, key: None };
            self.changed();
        }
    }

    /// Picks the key of row `row` on scene frame `frame` (and goes to that frame).
    pub fn pick_key(&mut self, row: usize, frame: u32) -> bool {
        let specs = self.key_specs();
        let Some(spec) = specs.get(row) else { return false };
        let Some((keyframes, start)) = self.keys_of(spec.rig) else { return false };
        let local = i64::from(frame) - i64::from(start);
        let found = spec.channels.iter().filter_map(|c| keyframes.channel(c)).any(|c| c.key_at(local).is_some());
        if !found {
            return false;
        }
        self.key_pick = KeyPick { row: Some(row), key: Some(local) };
        self.go_to_frame(frame);
        self.changed();
        true
    }

    /// Whether a key is picked (the curves and Delete Keyframe show).
    pub fn key_picked(&self) -> bool {
        self.key_pick.key.is_some()
    }

    /// Add Keyframe: a key on the current frame in the picked row's channels, holding the value
    /// there. One undo step.
    pub fn add_keyframe(&mut self) -> bool {
        let Some(row) = self.key_pick.row else { return false };
        let Some(KeySpec { channels, rig, .. }) = self.key_specs().into_iter().nth(row) else { return false };
        let Some(local) = self.local_of(rig) else { return false };
        let (easing, first) = (self.default_easing.clone(), self.first_frame_key);
        let done = self.edit_keys_of(rig, |keys, value_at| {
            let mut changed = false;
            for c in &channels {
                let Some(value) = value_at(keys, c, local) else { continue };
                let had = keys.channel(c).and_then(|ch| ch.key_at(local)).is_some();
                let base = first.then(|| value_at(keys, c, 0)).flatten();
                key(keys, c, local, value, &easing, base);
                changed |= !had;
            }
            changed
        });
        if done {
            self.key_pick.key = Some(local);
        }
        done
    }

    /// Delete Keyframe: the picked key goes (from each channel of its row). One undo step.
    pub fn delete_keyframe(&mut self) -> bool {
        let (Some(row), Some(local)) = (self.key_pick.row, self.key_pick.key) else { return false };
        let Some(KeySpec { channels, rig, .. }) = self.key_specs().into_iter().nth(row) else { return false };
        let done = self.edit_keys_of(rig, |keys, _| {
            let mut changed = false;
            for c in &channels {
                if let Some(ch) = keys.channels.iter_mut().find(|ch| ch.id == *c) {
                    changed |= ch.remove(local);
                }
            }
            keys.channels.retain(|c| !c.keys.is_empty());
            changed
        });
        if done {
            self.key_pick.key = None;
        }
        done
    }

    /// Moves the picked key to scene frame `to` (a key there gives way). One undo step.
    pub fn move_picked_key(&mut self, to: u32) -> bool {
        let (Some(row), Some(local)) = (self.key_pick.row, self.key_pick.key) else { return false };
        let Some(KeySpec { channels, rig, .. }) = self.key_specs().into_iter().nth(row) else { return false };
        let Some(start) = self.keys_of(rig).map(|(_, s)| i64::from(s)) else { return false };
        let target = (i64::from(to) - start).max(0);
        if target == local {
            return false;
        }
        let done = self.edit_keys_of(rig, |keys, _| {
            let mut moved = false;
            for c in &channels {
                if let Some(ch) = keys.channels.iter_mut().find(|ch| ch.id == *c) {
                    moved |= ch.move_key(local, target);
                }
            }
            moved
        });
        if done {
            self.key_pick.key = Some(target);
        }
        done
    }

    /// The picked key's easing.
    pub fn picked_easing(&self) -> Option<Easing> {
        let (row, local) = (self.key_pick.row?, self.key_pick.key?);
        let KeySpec { channels, rig, .. } = self.key_specs().into_iter().nth(row)?;
        let (keyframes, _) = self.keys_of(rig)?;
        channels
            .iter()
            .filter_map(|c| keyframes.channel(c))
            .find_map(|c| c.keys.iter().find(|k| k.frame == local))
            .map(|k| k.easing.clone())
    }

    /// Gives the picked key (in each channel of its row) `easing`. Changes in a row make one undo
    /// step (a slider dragged).
    pub fn set_picked_easing(&mut self, easing: Easing) -> bool {
        let (Some(row), Some(local)) = (self.key_pick.row, self.key_pick.key) else { return false };
        let Some(KeySpec { channels, rig, .. }) = self.key_specs().into_iter().nth(row) else { return false };
        if let Some(host) = rig {
            return self.step_merging(("easing", host.effect), |e| {
                e.effect_list_mut(host.row)
                    .and_then(|l| l.iter_mut().find(|x| x.id == host.effect))
                    .is_some_and(|x| ease_keys(&mut x.keyframes, &channels, local, &easing))
            });
        }
        if let Some(i) = self.keyed_camera() {
            let Some(id) = self.clip().and_then(|c| c.layers.get(i)).map(|r| r.id) else { return false };
            return self.step_merging(("easing", id), |e| {
                let Some(r) = e.clip_mut().and_then(|c| c.layers.get_mut(i)) else { return false };
                ease_keys(&mut r.keyframes, &channels, local, &easing)
            });
        }
        let index = self.selected_drawing_layer();
        let Some(id) = self.keyed_layer().map(|(l, _)| l.id) else { return false };
        self.step_merging(("easing", id), |e| {
            let Some(l) = e.current_drawing_mut().and_then(|d| d.layers.get_mut(index)) else { return false };
            let changed = ease_keys(&mut l.keyframes, &channels, local, &easing);
            redraw_path(l, changed);
            changed
        })
    }

    /// How the opacity slider changes a layer now: keying (at the current frame counted from the
    /// drawing's first) where the layer has opacity keys or keyframe mode adds them, with the
    /// easing new keys take and whether a first key also goes on frame 0.
    pub(super) fn opacity_keying(&self) -> OpacityKeying {
        OpacityKeying {
            local: self.local_frame().unwrap_or(0),
            add: self.auto_keys && self.keyframe_mode,
            first: self.first_frame_key,
            easing: self.default_easing.clone(),
        }
    }
}

/// Gives the keys of `channels` on frame `local` `easing`; whether any changed.
fn ease_keys(keys: &mut Keyframes, channels: &[String], local: i64, easing: &Easing) -> bool {
    let mut changed = false;
    for c in channels {
        let Some(ch) = keys.channels.iter_mut().find(|ch| ch.id == *c) else { continue };
        if let Some(k) = ch.keys.iter_mut().find(|k| k.frame == local)
            && k.easing != *easing
        {
            k.easing = easing.clone();
            changed = true;
        }
    }
    changed
}

/// A path layer whose keys changed draws its picture again (for the frame it shows).
fn redraw_path(l: &mut DrawingLayer, changed: bool) {
    if changed && (l.is_path() || l.is_text()) {
        l.redraw();
    }
}

/// See [`Editor::opacity_keying`].
pub(super) struct OpacityKeying {
    local: i64,
    add: bool,
    first: bool,
    easing: Easing,
}

impl OpacityKeying {
    /// Whether keyframe mode adds keys.
    pub(super) fn adds(&self) -> bool {
        self.add
    }

    /// Whether a channel's first key also goes on the drawing's first frame.
    pub(super) fn first_key(&self) -> bool {
        self.first
    }

    /// Keys `channel` at the current frame with `value` (and `first` on frame 0 for a new one).
    pub(super) fn key_at(&self, k: &mut Keyframes, channel: &str, value: KeyValue, first: Option<KeyValue>) {
        key(k, channel, self.local, value, &self.easing, first);
    }

    /// Sets `l`'s opacity to `opacity`: a key, or its plain value. Whether anything changed.
    pub fn apply(&self, l: &mut DrawingLayer, opacity: f32) -> bool {
        let keyed = l.keyframes.channel(keyframes::OPACITY).is_some();
        if keyed || self.add {
            let before = l.keyframes.clone();
            let base = self.first.then_some(KeyValue::Float(l.opacity));
            key(&mut l.keyframes, keyframes::OPACITY, self.local, KeyValue::Float(opacity), &self.easing, base);
            return l.keyframes != before;
        }
        std::mem::replace(&mut l.opacity, opacity) != opacity
    }
}

#[cfg(test)]
mod tests {
    use tooncraft_engine::easing::{EaseKind, Easing};
    use tooncraft_engine::geom::Vec2;
    use tooncraft_engine::keyframes::OPACITY;
    use tooncraft_engine::project::Project;

    use crate::editor::{Editor, Viewport};

    fn frames(c: &tooncraft_engine::keyframes::Channel) -> Vec<i64> {
        c.keys.iter().map(|k| k.frame).collect()
    }

    fn editor() -> Editor {
        let mut e = Editor::new(Project::new("t", 200, 100, 24));
        e.set_viewport(Viewport { width: 300.0, height: 200.0, density: 1.0, insets: [0.0; 4] });
        // a drawing over frames 1 to 10, painted
        let v = e.view().to_screen();
        assert!(e.stroke_begin(v.apply(Vec2::new(50.0, 50.0)), 1.0));
        e.stroke_to(v.apply(Vec2::new(150.0, 50.0)), 1.0);
        e.stroke_end();
        for _ in 0..9 {
            e.extend_drawing();
        }
        e
    }

    fn opacity_keys(e: &Editor) -> Vec<i64> {
        e.current_drawing().and_then(|d| d.layers[0].keyframes.channel(OPACITY)).map(frames).unwrap_or_default()
    }

    #[test]
    fn property_rows_list_the_layers_keys_on_scene_frames() {
        let mut e = editor();
        let rows = e.key_rows();
        assert_eq!(
            rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(),
            ["Position", "Rotation", "Scale", "Opacity"]
        );
        assert!(rows.iter().all(|r| r.keys.is_empty()));
        // Add Keyframe on Opacity at frame 5: a key there and one on the drawing's first frame
        e.pick_key_row(Some(3));
        e.go_to_frame(5);
        assert!(e.add_keyframe());
        assert_eq!(opacity_keys(&e), vec![0, 4]);
        assert_eq!(e.key_rows()[3].keys, vec![1, 5]);
        assert_eq!(e.key_rows()[3].picked, Some(5));
        // again on the same frame: nothing new
        assert!(!e.add_keyframe());
        // Scale keys both of its channels; Position keys where the layer is
        e.pick_key_row(Some(2));
        assert!(e.add_keyframe());
        assert_eq!(e.key_rows()[2].keys, vec![1, 5]);
        e.pick_key_row(Some(0));
        assert!(e.add_keyframe());
        assert_eq!(e.key_rows()[0].keys, vec![1, 5]);
        let l = &e.current_drawing().unwrap().layers[0];
        let pos = l.keyframes.channel(tooncraft_engine::keyframes::POSITION).unwrap();
        assert_eq!(pos.point_at(4), Some(l.transform.position));
    }

    #[test]
    fn the_opacity_slider_keys_where_keys_are_kept_and_the_keys_tween() {
        let mut e = editor();
        e.set_keyframe_mode(true);
        e.go_to_frame(6);
        assert!(e.set_drawing_layer_opacity(0.2));
        assert_eq!(opacity_keys(&e), vec![0, 5]);
        // the plain value stays as it was; the frames between tween
        let layer = &e.current_drawing().unwrap().layers[0];
        assert_eq!(layer.opacity, 1.0);
        assert!((layer.opacity_at(0) - 1.0).abs() < 1e-6);
        assert!((layer.opacity_at(5) - 0.2).abs() < 1e-6);
        assert!((layer.opacity_at(2) - 0.68).abs() < 1e-5);
        // out of keyframe mode, a keyed property still keys
        e.set_keyframe_mode(false);
        e.go_to_frame(10);
        assert!(e.set_drawing_layer_opacity(0.5));
        assert_eq!(opacity_keys(&e), vec![0, 5, 9]);
        // and the frame drawn shows the keyed opacity
        let frame = e.render_frame();
        assert!((frame.leaves()[0].opacity - 0.5).abs() < 1e-6);
    }

    #[test]
    fn keys_are_picked_moved_eased_and_deleted() {
        let mut e = editor();
        e.pick_key_row(Some(3));
        e.go_to_frame(4);
        e.add_keyframe();
        assert!(e.pick_key(3, 1));
        assert_eq!(e.frame(), 1);
        assert!(e.key_picked());
        let bounce = Easing::new(EaseKind::Bounce);
        assert!(e.set_picked_easing(bounce.clone()));
        assert_eq!(e.picked_easing(), Some(bounce));
        // a second change of the easing joins the first undo step
        assert!(e.set_picked_easing(Easing::new(EaseKind::Sine)));
        assert!(e.undo());
        assert_eq!(e.picked_easing(), Some(Easing::new(EaseKind::Linear)));
        assert!(e.pick_key(3, 4));
        assert!(e.move_picked_key(7));
        assert_eq!(opacity_keys(&e), vec![0, 6]);
        assert!(e.delete_keyframe());
        assert_eq!(opacity_keys(&e), vec![0]);
        assert!(!e.key_picked());
        assert!(!e.pick_key(3, 9));
    }
}
