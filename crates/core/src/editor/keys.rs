//! The editor's keyframes: the property rows keyframe mode shows under the selected row (each effect
//! of the row and then of the layer, in their order, under a header with the effect's kind: its
//! keyable settings, a rig's selected bone's while the bone tool is in hand; then the layer's own,
//! under a header with its kind while it or its row has effects; with Settings' Only Show
//! Properties of the Selected Effect, the layer's selected effect's alone), groups (Scale, a
//! shadow's Offset, Control Points and each point) opened into their rows and closed again from the
//! row's menu, selecting rows and keys (see [`select`]), Add Keyframe, Delete Keyframe and Delete
//! Keyframes, the easing of the keys selected, and the opacity slider keying where keys are kept.
//! The camera's and the paper's rows show their own (Position, Rotation, Scale; Color) under their
//! effects', their keys counting the scene's frames from 0.
//!
//! Rows and keys are selected apart: a tap on a row's label selects it alone (on a selected row it
//! opens the row's menu instead), as a tap on one of its keys does; the keys keep their selection
//! through a label's tap. A tap on a header selects it and every row under it (again: the header's
//! menu); a header is selected as a row is, so a swipe puts it alone among the selected or takes it
//! out.
//! Add Keyframe keys every selected row at the current frame; Delete Keyframe takes each selected
//! row's selected keys (a row without any: its key at the current frame); the easing popover shows
//! the first selected key's curve and sets every selected key's (a selected row without any: its key
//! at or before the current frame); with no key to show, the curves button brings an alert. A change
//! in how many keys the layer has lets the selected keys go; another effect selected lets the
//! selected rows go; undo and redo bring back the rows and keys selected with the step.
//!
//! Rows can be hidden (the row's "×", or Hide in its menu; a header's Hide hides every row under
//! it), by the timeline row they show under, until Show All Properties. A layer's Position opens
//! into Position X and Position Y (Expand X and Y, an undo step), and closes again while both keep
//! keys on the same frames with the same easings (Collapse X and Y).

use std::collections::BTreeSet;

use tooncraft_engine::easing::Easing;
use tooncraft_engine::effects::{EffectKind, TimelineEntry, default_name};
use tooncraft_engine::geom::Vec2;
use tooncraft_engine::keyframes::{self, KeyValue, Keyframes};
use tooncraft_engine::project::{DrawingLayer, Id, PAPER_COLOUR};
use tooncraft_engine::projfile::KeptTrack;
use tooncraft_engine::text;
use tooncraft_engine::transform::Transform;
use tooncraft_engine::vector::path_layer;

use super::Editor;
use super::bone_tool::{RigHost, bone_value};

mod select;
mod swipe;

#[cfg(test)]
mod rows_tests;

pub(crate) use select::{CopiedKeys, KeyDrag};
pub use select::{KeyMenuAction, key_menu_action_label};
pub(crate) use swipe::LabelPress;
pub use swipe::{KeyLabelRelease, KeyLabelSlide};

/// A property row: its label, the channels it stands for, the effect whose keys they are (none: the
/// layer's own, or the camera's), the header shown above it (on a section's first row), the group
/// it stands for when it opens, the open group it came from, whose keys they are (the effect's, else
/// the shown layer's or the camera's id) and the header its section shows (none: no header).
struct KeySpec {
    label: String,
    channels: Vec<String>,
    rig: Option<RigHost>,
    header: Option<String>,
    group: Option<KeyGroup>,
    parent: Option<KeyGroup>,
    owner: Option<Id>,
    section: Option<String>,
}

impl KeySpec {
    /// A row of `owner`'s keys in a section headed `section`, standing for `channels`.
    fn plain(
        label: String,
        channels: Vec<String>,
        rig: Option<RigHost>,
        owner: Option<Id>,
        section: &Option<String>,
    ) -> Self {
        KeySpec { label, channels, rig, header: None, group: None, parent: None, owner, section: section.clone() }
    }

    /// What the row is, for hiding and for following it as rows come and go: whose keys and its
    /// id there (a group's, else its channel's; a row of several channels by their stem).
    fn track(&self) -> KeyTrack {
        let id = match (&self.group, self.channels.as_slice()) {
            (Some(g), _) => g.id.clone(),
            (None, [one]) => one.clone(),
            (None, [first, ..]) => match first.split_once(',') {
                // a bone's position: its group
                Some(("bx", bone)) => format!("bpos,{bone}"),
                Some((stem, _)) => stem.to_owned(),
                None => first.clone(),
            },
            (None, []) => self.label.clone(),
        };
        KeyTrack { owner: self.owner, id }
    }
}

/// A row of keyframe mode as the project keeps it: whose keys (an effect's, else the shown layer's
/// or the camera's id) and its id there (a channel, a group, or [`HEADER_TRACK`] for a section's
/// header).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeyTrack {
    pub owner: Option<Id>,
    pub id: String,
}

/// Rows of keyframe mode as a project file keeps them, by the timeline row they show under.
pub(super) type KeptRows = Vec<(Id, Vec<KeptTrack>)>;

/// The id a section's header goes by.
pub const HEADER_TRACK: &str = "property_group";

impl KeyTrack {
    fn header(owner: Option<Id>) -> KeyTrack {
        KeyTrack { owner, id: HEADER_TRACK.to_owned() }
    }
}

/// A group of property rows that can be opened: the timeline row it shows under, the effect or
/// layer it belongs to, and its id there (`s`, `os`, `c`, `c,1,2` …).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct KeyGroup {
    row: Id,
    owner: Id,
    id: String,
}

/// What a property row's menu offers (the second tap on a picked row or header).
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum KeyRowAction {
    /// The row (or the header and every row under it) hidden.
    Hide,
    /// Every row hidden under the timeline row shown again.
    ShowAllProperties,
    /// Position made Position X and Position Y.
    ExpandXY,
    /// Position X and Position Y made one Position again.
    CollapseXY,
    /// The open group the row came from closed back into one row.
    CollapseGroup,
    /// The row's group opened into its rows.
    ExpandGroup,
    /// Every key of every selected row put on the clipboard.
    Copy,
    /// The copied keys pasted into the selected rows on their own frames.
    Paste,
    /// Every key of every selected row deleted.
    DeleteKeyframes,
    /// An older file's keys of a path layer's whole paths made keys of each point (asked first).
    MigrateLegacyKeyframes,
}

#[uniffi::export]
pub fn key_row_action_label(action: KeyRowAction) -> String {
    match action {
        KeyRowAction::Hide => "Hide",
        KeyRowAction::ShowAllProperties => "Show All Properties",
        KeyRowAction::ExpandXY => "Expand X and Y",
        KeyRowAction::CollapseXY => "Collapse X and Y",
        KeyRowAction::CollapseGroup => "Collapse Property Group",
        KeyRowAction::ExpandGroup => "Expand Property Group",
        KeyRowAction::Copy => "Copy",
        KeyRowAction::Paste => "Paste",
        KeyRowAction::DeleteKeyframes => "Delete Keyframes",
        KeyRowAction::MigrateLegacyKeyframes => "Migrate Legacy Keyframes",
    }
    .to_owned()
}

/// The title of the alert the curves button brings when no key is selected to show.
pub const NO_KEY_TO_EASE: &str = "Select a keyframe to change its curve.";

/// The header over a layer's own rows (shown while it or its row has effects).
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
        "Group Layer"
    } else {
        "Pixel Layer"
    }
}

/// Scale's row, opening into Scale X and Scale Y.
fn scale_group() -> TimelineEntry {
    TimelineEntry::group(
        "s",
        "Scale",
        vec![TimelineEntry::leaf(keyframes::SCALE_X, "Scale X"), TimelineEntry::leaf(keyframes::SCALE_Y, "Scale Y")],
    )
}

/// The property rows a pixel or vector layer shows, top to bottom: their names and the channels
/// each stands for (Scale both of its own).
pub const KEY_ROWS: [(&str, &[&str]); 4] = [
    ("Position", &[keyframes::POSITION]),
    ("Rotation", &[keyframes::ROTATION]),
    ("Scale", &[keyframes::SCALE_X, keyframes::SCALE_Y]),
    ("Opacity", &[keyframes::OPACITY]),
];

/// Whether `keys` keep their position as Position X and Position Y (Expand X and Y): a channel of
/// either, even without keys, while Position itself has none.
pub(super) fn position_split(keys: &Keyframes) -> bool {
    keys.channel(keyframes::POSITION).is_none()
        && keys.channels.iter().any(|c| c.id == keyframes::POSITION_X || c.id == keyframes::POSITION_Y)
}

/// The transform's rows (`take` of Position, Rotation, Scale and Opacity), Position as Position X
/// and Position Y when `split`.
fn transform_rows(take: usize, split: bool) -> Vec<(String, Vec<String>)> {
    let mut rows = Vec::new();
    for (label, ids) in KEY_ROWS.iter().take(take) {
        if split && **ids == [keyframes::POSITION] {
            rows.push(("Position X".to_owned(), vec![keyframes::POSITION_X.to_owned()]));
            rows.push(("Position Y".to_owned(), vec![keyframes::POSITION_Y.to_owned()]));
        } else {
            rows.push(((*label).to_owned(), ids.iter().map(|c| (*c).to_owned()).collect()));
        }
    }
    rows
}

/// The camera's property rows: Position (or Position X and Y), Rotation and Scale.
fn camera_key_rows(keys: Option<&Keyframes>) -> Vec<(String, Vec<String>)> {
    transform_rows(3, keys.is_some_and(position_split))
}

/// The property rows `layer` shows, top to bottom: their names and the channels each stands for.
/// A path layer adds Control Points and Corner Radius (one row each for all its points; an older
/// file's whole-path keys as Control Points alone), Fill Color, Stroke Color, Stroke Width, Start
/// Trim and End Trim after Opacity; a text layer Font Size, Line Spacing, Letter Spacing, Color,
/// Stroke Color, Stroke Width and Trim.
fn key_row_specs(layer: Option<&DrawingLayer>) -> Vec<(String, Vec<String>)> {
    let own = |label: &str, ids: &[&str]| (label.to_owned(), ids.iter().map(|c| (*c).to_owned()).collect::<Vec<_>>());
    let mut rows = transform_rows(KEY_ROWS.len(), layer.is_some_and(|l| position_split(&l.keyframes)));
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
    /// The frames of its selected keys (where they are being dragged to while a drag moves them).
    pub picked: Vec<u32>,
    /// The header on the line above it (the first row of an effect's rows: the effect's name; of
    /// the layer's own while effects' rows are shown: its kind).
    pub header: Option<String>,
    /// Its header is selected.
    pub header_selected: bool,
    /// The line it is on under the selected row, headers counted (a row is a line tall).
    pub line: u32,
    /// Its "×" shows (it hides the row): on every row while there are two lines or more.
    pub closable: bool,
}

/// The property rows and keys selected in keyframe mode.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct KeyPick {
    /// The row tapped last (its label's menu acts on it), one of `rows`.
    pub row: Option<usize>,
    /// `row`'s header was tapped last (its menu acts on the header and every row under it).
    pub header: bool,
    /// Every selected row (by place among the rows shown), while the timeline row they were
    /// selected under (`rows_on`, its id) is the selected one.
    pub rows: BTreeSet<usize>,
    /// The rows whose header is selected (the first row of each such section), on the same terms.
    pub headers: BTreeSet<usize>,
    pub rows_on: Option<Id>,
    /// The selected keys: each its row and its frame as that row's keys count (from the drawing's
    /// first, 0).
    pub keys: BTreeSet<(usize, i64)>,
    /// The timeline row and the current drawing (their ids) the keys were selected on: on another,
    /// none are. Another timeline row selected lets them go.
    pub of: Option<(Option<Id>, Option<Id>)>,
    /// The key menu, due after a tap (see [`select`]).
    pub menu: Option<select::KeyMenuOn>,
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

/// The value of a channel at a frame in a row's keys (the plain value where it has none).
type ValueAt<'a> = dyn Fn(&Keyframes, &str, i64) -> Option<KeyValue> + 'a;

/// The kind of value a channel keeping `value` keeps: a colour (`{"r", "g", "b"}` with `"a"` for one
/// with alpha: a text layer's, an effect's) as one, a whole number (a pixelate's size) as one,
/// whatever its channel's id; else as `channel` says.
fn value_kind(value: &KeyValue, channel: &str) -> u8 {
    match value {
        KeyValue::Other(v) if v.get("r").is_some() && v.get("a").is_none() => keyframes::RGB,
        KeyValue::Other(v) if v.get("r").is_some() => keyframes::RGBA,
        KeyValue::Int(_) => keyframes::INT,
        _ => kind_of(channel),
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
    let Some(c) = k.channel_mut(channel, value_kind(&value, channel)) else { return };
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
        if self.paper_selected() {
            return Some((&self.clip()?.paper.keyframes, 1));
        }
        let (l, start) = self.keyed_layer()?;
        Some((&l.keyframes, start))
    }

    /// Settings › General › Only Show Properties of the Selected Effect.
    pub fn set_only_selected_effect(&mut self, on: bool) {
        if self.only_selected_effect != on {
            self.only_selected_effect = on;
            self.changed();
        }
    }

    /// The property rows of the selected layer of the current drawing (the plain four on an empty
    /// frame), or of the camera: each effect of the row and then of the layer, in their order,
    /// under a header with the effect's kind (a rig's: its selected bone's while the bone tool is
    /// in hand; one without rows shows nothing), then the layer's own, headed with its kind while
    /// it or its row has effects. With Only Show Properties of the Selected Effect on and the
    /// layer's own effect selected, that effect's rows alone, unheaded. Open groups show their rows
    /// in their place. Rows hidden under the selected timeline row are left out (a hidden group with
    /// its rows, a hidden header with its section), and a section left without rows loses its header.
    fn key_specs(&self) -> Vec<KeySpec> {
        let mut out = Vec::new();
        let hidden = self.key_hidden_here();
        let hides = |owner: Option<Id>, section: &Option<String>| {
            section.is_some() && hidden.contains(&KeyTrack::header(owner))
        };
        let camera = self.keyed_camera().is_some();
        let paper = self.paper_selected();
        let row_id = self.timeline_row_id();
        let bones = self.bone_key_specs();
        // the layer shown: the drawing layer, or the camera or the paper itself
        let shown_list = camera || paper;
        let alone = self
            .effect_pick
            .filter(|_| self.only_selected_effect)
            .filter(|id| self.effect_list(shown_list).is_some_and(|l| l.iter().any(|e| e.id == *id)));
        let mut effects = false;
        for row in [true, false] {
            for e in self.effect_list(row).into_iter().flatten() {
                effects = true;
                if alone.is_some_and(|id| id != e.id) {
                    continue;
                }
                let host = RigHost { row, effect: e.id };
                let section = alone.is_none().then(|| default_name(e.kind.file_kind()).to_owned());
                if hides(Some(e.id), &section) {
                    continue;
                }
                match bones.as_ref().filter(|(h, _)| *h == host) {
                    Some((_, rows)) => {
                        for (label, channels) in rows.iter().cloned() {
                            out.push(KeySpec::plain(label, channels, Some(host), Some(e.id), &section));
                        }
                    }
                    None => {
                        let entries = e.kind.timeline();
                        self.push_entries(&mut out, &entries, Some(host), (row_id, e.id), (None, &section), &hidden);
                    }
                }
            }
        }
        if alone.is_none() {
            let (own, kind, owner) = if camera {
                (camera_key_rows(self.keyed().map(|(k, _)| k)), "Camera Layer", row_id)
            } else if paper {
                let colour = vec![PAPER_COLOUR.to_owned()];
                (vec![("Color".to_owned(), colour)], "Background Layer", row_id)
            } else {
                let l = self.keyed_layer().map(|(l, _)| l);
                (key_row_specs(l), l.map_or("Pixel Layer", kind_name), l.map(|l| l.id))
            };
            let section = effects.then(|| kind.to_owned());
            if !hides(owner, &section) {
                for (label, channels) in own {
                    match owner.filter(|_| label == "Scale" && channels.len() == 2) {
                        Some(id) => {
                            self.push_entries(&mut out, &[scale_group()], None, (row_id, id), (None, &section), &hidden)
                        }
                        None => out.push(KeySpec::plain(label, channels, None, owner, &section)),
                    }
                }
            }
        }
        out.retain(|s| !hidden.contains(&s.track()));
        // each section's header over its first row left
        let mut last = None;
        for s in &mut out {
            s.header = if last != Some(s.owner) { s.section.clone() } else { None };
            last = Some(s.owner);
        }
        out
    }

    /// The rows hidden under the selected timeline row.
    fn key_hidden_here(&self) -> BTreeSet<KeyTrack> {
        self.timeline_row_id().and_then(|id| self.key_hidden.get(&id)).cloned().unwrap_or_default()
    }

    /// Adds the rows of `entries` (an effect's, `rig`, or the layer's own) to `out`: a group that
    /// is open (under timeline row `row`, belonging to `owner`) as its own rows, else one row; each
    /// row from an open group knowing it as its `parent`; in the section headed `section`. A group
    /// `hidden` holds is left out with what it holds.
    fn push_entries(
        &self,
        out: &mut Vec<KeySpec>,
        entries: &[TimelineEntry],
        rig: Option<RigHost>,
        (row, owner): (Option<Id>, Id),
        (parent, section): (Option<KeyGroup>, &Option<String>),
        hidden: &BTreeSet<KeyTrack>,
    ) {
        for e in entries {
            if e.opens() && hidden.contains(&KeyTrack { owner: Some(owner), id: e.id.clone() }) {
                continue;
            }
            let group = row.filter(|_| e.opens()).map(|row| KeyGroup { row, owner, id: e.id.clone() });
            if let Some(g) = group.as_ref().filter(|g| self.key_groups_open.contains(*g)) {
                self.push_entries(out, &e.children, rig, (row, owner), (Some(g.clone()), section), hidden);
                continue;
            }
            out.push(KeySpec {
                label: e.label.clone(),
                channels: e.channels(),
                rig,
                header: None,
                group,
                parent: parent.clone(),
                owner: Some(owner),
                section: section.clone(),
            });
        }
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

    /// Runs `f` on a row's keys (with the value of a channel at a frame there): the effect's (a
    /// bone's value where a channel has no keys its rest value, a point's its plain place), else
    /// those keyframe mode shows (the camera's, or the selected layer's of the current drawing). No
    /// undo step; whether it changed them.
    fn change_keys_of(
        &mut self,
        rig: Option<RigHost>,
        f: &mut dyn FnMut(&mut Keyframes, &ValueAt<'_>) -> bool,
    ) -> bool {
        if let Some(host) = rig {
            let Some(kind) = self.effect_of(host).map(|e| e.kind.clone()) else { return false };
            let value = move |k: &Keyframes, c: &str, local: i64| match &kind {
                EffectKind::Bones(bones) => bone_value(bones, k, c, local),
                other => other.keyed(k, local).channel_value(c),
            };
            let Some(x) = self.effect_list_mut(host.row).and_then(|l| l.iter_mut().find(|x| x.id == host.effect))
            else {
                return false;
            };
            return f(&mut x.keyframes, &value);
        }
        if let Some(i) = self.keyed_camera() {
            let Some(r) = self.clip_mut().and_then(|c| c.layers.get_mut(i)) else { return false };
            let t = r.transform;
            return f(&mut r.keyframes, &|k: &Keyframes, c: &str, local: i64| value_of(&t, 1.0, k, c, local));
        }
        if self.paper_selected() {
            let Some(clip) = self.clip_mut() else { return false };
            let plain = clip.background;
            return f(&mut clip.paper.keyframes, &|k: &Keyframes, c: &str, local: i64| {
                super::paper::paper_value(k, c, local, plain)
            });
        }
        let index = self.selected_drawing_layer();
        let Some(l) = self.current_drawing_mut().and_then(|d| d.layers.get_mut(index)) else { return false };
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
    }

    /// As [`Editor::change_keys_of`] on each of `rigs`' keys in turn (`f` told whose), all one undo
    /// step.
    fn edit_rows_keys(
        &mut self,
        rigs: &[Option<RigHost>],
        mut f: impl FnMut(Option<RigHost>, &mut Keyframes, &dyn Fn(&Keyframes, &str, i64) -> Option<KeyValue>) -> bool,
    ) -> bool {
        self.step(|e| {
            let mut changed = false;
            for &rig in rigs {
                changed |= e.change_keys_of(rig, &mut |k, v| f(rig, k, v));
            }
            changed
        })
    }

    /// The current frame as the keys keyframe mode shows count it.
    fn keyed_local(&self) -> Option<i64> {
        if self.keyed_camera().is_some() || self.paper_selected() {
            return Some(i64::from(self.frame) - 1);
        }
        self.local_frame()
    }

    /// The current frame counted from the current drawing's first.
    pub(super) fn local_frame(&self) -> Option<i64> {
        self.current_drawing().map(|d| i64::from(self.frame) - i64::from(d.start))
    }

    /// Keyframe mode's property rows for the selected layer of the current drawing (none on an
    /// empty frame). While a drag moves keys they show where they would land.
    pub fn key_rows(&self) -> Vec<KeyRowInfo> {
        if self.keyed().is_none() {
            return Vec::new();
        }
        let picked = self.picked_keys();
        let rows = self.picked_rows();
        let headers = self.picked_headers();
        let drag = self.key_drag_now();
        let mut line = 0;
        let mut out: Vec<KeyRowInfo> = self
            .key_specs()
            .into_iter()
            .enumerate()
            .map(|(i, KeySpec { label, channels, rig, header, .. })| {
                line += u32::from(header.is_some());
                let at = line;
                line += 1;
                let shown = self.keys_of(rig);
                let start = shown.map_or(1, |(_, s)| s);
                let clip_frame = |f: i64| u32::try_from(f + i64::from(start)).ok().filter(|f| *f >= 1);
                let mut locals: Vec<i64> = channels
                    .iter()
                    .filter_map(|c| shown.and_then(|(k, _)| k.channel(c)))
                    .flat_map(|c| c.keys.iter().map(|k| k.frame))
                    .collect();
                // the keys a drag moves, where they would land (in place of keys there)
                let (moved, shift) = drag.as_ref().map_or((Vec::new(), 0), |(keys, shift)| {
                    (keys.iter().filter(|(r, _)| *r == i).map(|(_, l)| *l).collect::<Vec<i64>>(), *shift)
                });
                if shift != 0 && !moved.is_empty() {
                    locals.retain(|l| !moved.contains(l) && !moved.iter().any(|m| m + shift == *l));
                    locals.extend(moved.iter().map(|m| m + shift));
                }
                let mut keys: Vec<u32> = locals.into_iter().filter_map(clip_frame).collect();
                keys.sort_unstable();
                keys.dedup();
                let mut picked: Vec<u32> = picked
                    .iter()
                    .filter(|(r, _)| *r == i)
                    .map(|(_, l)| if moved.contains(l) { l + shift } else { *l })
                    .filter_map(clip_frame)
                    .collect();
                picked.sort_unstable();
                picked.dedup();
                let header_selected = header.is_some() && headers.contains(&i);
                let selected = rows.contains(&i);
                KeyRowInfo { label, keys, selected, picked, header, header_selected, line: at, closable: false }
            })
            .collect();
        // the "×" on every row while there are two lines or more
        let closable = line >= 2;
        for r in &mut out {
            r.closable = closable;
        }
        out
    }

    /// The selected timeline row's id (the paper's: its clip's).
    fn timeline_row_id(&self) -> Option<Id> {
        self.row_id_at(self.layer)
    }

    /// The selected keys, as long as they were selected on the selected row and the current drawing.
    pub(super) fn picked_keys(&self) -> BTreeSet<(usize, i64)> {
        if self.key_pick.of == Some((self.timeline_row_id(), self.current_drawing_id())) {
            self.key_pick.keys.clone()
        } else {
            BTreeSet::new()
        }
    }

    /// The selected property rows, as long as they were selected under the selected timeline row.
    pub(super) fn picked_rows(&self) -> BTreeSet<usize> {
        if self.key_pick.rows_on.is_some() && self.key_pick.rows_on == self.timeline_row_id() {
            self.key_pick.rows.clone()
        } else {
            BTreeSet::new()
        }
    }

    /// The property rows whose header is selected, as long as they were selected under the selected
    /// timeline row.
    pub(super) fn picked_headers(&self) -> BTreeSet<usize> {
        if self.key_pick.rows_on.is_some() && self.key_pick.rows_on == self.timeline_row_id() {
            self.key_pick.headers.clone()
        } else {
            BTreeSet::new()
        }
    }

    /// Selects property rows `rows` (under the selected timeline row) and no header, `row` the one
    /// tapped last.
    pub(super) fn set_picked_rows(&mut self, row: Option<usize>, rows: BTreeSet<usize>) {
        self.key_pick.row = row;
        self.key_pick.header = false;
        self.key_pick.rows = rows;
        self.key_pick.headers.clear();
        self.key_pick.rows_on = self.timeline_row_id();
    }

    /// Selects `keys` (on the selected row and the current drawing).
    pub(super) fn set_picked_keys(&mut self, keys: BTreeSet<(usize, i64)>) {
        self.key_pick.of = Some((self.timeline_row_id(), self.current_drawing_id()));
        self.key_pick.keys = keys;
    }

    /// The selected rows that are shown, with what they stand for.
    fn picked_specs(&self) -> Vec<(usize, KeySpec)> {
        let rows = self.picked_rows();
        self.key_specs().into_iter().enumerate().filter(|(i, _)| rows.contains(i)).collect()
    }

    /// How many keys the rows shown keep, every effect's counted.
    pub(super) fn keys_total(&self) -> usize {
        rigs_of(&self.key_specs())
            .into_iter()
            .filter_map(|rig| self.keys_of(rig))
            .map(|(k, _)| k.channels.iter().map(|c| c.keys.len()).sum::<usize>())
            .sum()
    }

    /// How many lines keyframe mode's rows take under the selected row, their headers counted.
    pub fn key_lines(&self) -> u32 {
        self.key_rows().last().map_or(0, |r| r.line + 1)
    }

    /// A tap on property row `row`'s label: a row not selected becomes the only one selected (the
    /// keys kept); on a selected row its menu is due (true).
    pub fn tap_key_row(&mut self, row: usize) -> bool {
        if row >= self.key_specs().len() {
            return false;
        }
        let due = self.picked_rows().contains(&row);
        if due {
            self.key_pick.row = Some(row);
            self.key_pick.header = false;
        } else {
            self.key_row_step(row);
        }
        self.changed();
        due
    }

    /// A tap on the header over property row `row`: it and every row under it become the selected
    /// ones (the keys kept); on a selected header its menu is due (true), the selection kept.
    pub fn tap_key_header(&mut self, row: usize) -> bool {
        let specs = self.key_specs();
        let Some(owner) = specs.get(row).filter(|s| s.header.is_some()).map(|s| s.owner) else { return false };
        let due = self.picked_headers().contains(&row);
        if !due {
            let under: BTreeSet<usize> =
                specs.iter().enumerate().filter(|(_, s)| s.owner == owner).map(|(i, _)| i).collect();
            self.set_picked_rows(Some(row), under);
            self.key_pick.headers.insert(row);
        }
        self.key_pick.row = Some(row);
        self.key_pick.header = true;
        self.changed();
        due
    }

    /// What the row's menu offers (the row or header tapped last), in its groups: Hide, Show All
    /// Properties while rows are hidden under the timeline row, then on a row Expand X and Y on a
    /// Position, Collapse X and Y on Position X or Y while they can be one again, else Collapse
    /// Property Group on a row from an open group and Expand Property Group on a group's row; Copy,
    /// and Paste while copied keys fit a selected row; Delete Keyframes.
    pub fn key_row_menu(&self) -> Vec<Vec<KeyRowAction>> {
        let Some(spec) = self.key_pick.row.and_then(|r| self.key_specs().into_iter().nth(r)) else {
            return Vec::new();
        };
        let mut first = vec![KeyRowAction::Hide];
        if !self.key_hidden_here().is_empty() {
            first.push(KeyRowAction::ShowAllProperties);
        }
        if !self.key_pick.header {
            let own = spec.rig.is_none();
            match spec.channels.as_slice() {
                [c] if own && c == keyframes::POSITION => first.push(KeyRowAction::ExpandXY),
                [c] if own && (c == keyframes::POSITION_X || c == keyframes::POSITION_Y) => {
                    if self.can_collapse_xy() {
                        first.push(KeyRowAction::CollapseXY);
                    }
                }
                _ => {
                    if spec.parent.is_some() {
                        first.push(KeyRowAction::CollapseGroup);
                    }
                    if spec.group.is_some() {
                        first.push(KeyRowAction::ExpandGroup);
                    }
                }
            }
            // a path layer's keys of whole paths (an older file's)
            let legacy = spec.channels.len() == 1 && spec.channels.iter().all(|c| c == path_layer::LEGACY_PATH);
            if own && legacy && self.keyed_layer().is_some_and(|(l, _)| l.is_path()) {
                first.push(KeyRowAction::MigrateLegacyKeyframes);
            }
        }
        let mut clip = vec![KeyRowAction::Copy];
        if self.can_paste_keys() {
            clip.push(KeyRowAction::Paste);
        }
        vec![first, clip, vec![KeyRowAction::DeleteKeyframes]]
    }

    /// Runs the row's menu action. Hide and Show All Properties change what shows, not the
    /// project; opening or closing a group selects the row in its place alone (not an undo step);
    /// Expand and Collapse X and Y are an undo step each, selecting the row in its place; Copy takes
    /// every key of every selected row; Paste and Delete Keyframes (every key of every selected row)
    /// are one undo step each.
    pub fn key_row_action(&mut self, action: KeyRowAction) -> bool {
        let Some(row) = self.key_pick.row else { return false };
        let Some(spec) = self.key_specs().into_iter().nth(row) else { return false };
        match action {
            KeyRowAction::Hide => {
                let track = if self.key_pick.header { KeyTrack::header(spec.owner) } else { spec.track() };
                self.hide_key_track(track)
            }
            KeyRowAction::ShowAllProperties => self.show_all_key_rows(),
            KeyRowAction::ExpandXY => self.expand_xy(),
            KeyRowAction::CollapseXY => self.collapse_xy(),
            KeyRowAction::ExpandGroup => {
                let Some(g) = spec.group else { return false };
                self.key_groups_open.insert(g);
                self.pick_key_row(Some(row));
                self.changed();
                true
            }
            KeyRowAction::CollapseGroup => {
                let Some(g) = spec.parent else { return false };
                self.key_groups_open.remove(&g);
                let at = self.key_specs().iter().position(|s| s.group.as_ref() == Some(&g));
                self.pick_key_row(at);
                self.changed();
                true
            }
            KeyRowAction::Copy => {
                let rows: Vec<usize> = self.picked_rows().into_iter().collect();
                self.copy_keys(&rows, None);
                true
            }
            KeyRowAction::Paste => self.paste_keys(None),
            KeyRowAction::DeleteKeyframes => {
                let specs = self.picked_specs();
                let done = self.edit_rows_keys(&rigs_of_picked(&specs), |rig, keys, _| {
                    let gone: Vec<&String> =
                        specs.iter().filter(|(_, s)| s.rig == rig).flat_map(|(_, s)| &s.channels).collect();
                    let mut changed = false;
                    for c in keys.channels.iter_mut().filter(|c| gone.contains(&&c.id)) {
                        changed |= !c.keys.is_empty();
                        c.keys.clear();
                    }
                    prune(keys);
                    changed
                });
                if done {
                    self.key_pick.keys.clear();
                    self.keys_settled();
                }
                done
            }
            KeyRowAction::MigrateLegacyKeyframes => {
                self.migrate_asking = true;
                self.changed();
                true
            }
        }
    }

    /// Whether Migrate Legacy Keyframes is asking first.
    pub fn migrate_prompt(&self) -> bool {
        self.migrate_asking
    }

    /// Migrate Legacy Keyframes answered: going ahead, the selected path layer's keys of whole
    /// paths become keys of each of its points (see [`path_layer::migrate_legacy`]), one undo step.
    /// Whether they did.
    pub fn answer_migrate_prompt(&mut self, go: bool) -> bool {
        if !std::mem::take(&mut self.migrate_asking) {
            return false;
        }
        self.changed();
        if !go {
            return false;
        }
        let k = self.selected_drawing_layer();
        self.step(|e| {
            let Some(l) = e.current_drawing_mut().and_then(|d| d.layers.get_mut(k)) else { return false };
            let Some(art) = l.path.clone() else { return false };
            if !path_layer::migrate_legacy(&mut l.keyframes, &art) {
                return false;
            }
            l.redraw();
            true
        })
    }

    /// The rows and keys selected now are those the undo step just taken brings back when redone
    /// (for a change of the selection that follows the step).
    pub(super) fn keys_settled(&mut self) {
        let now = self.keys_now();
        if let Some(step) = self.history.last_undo_mut() {
            step.keys_other = Some(now);
        }
    }

    /// The "×" of property row `row`: the row hidden. Whether it was shown.
    pub fn hide_key_row(&mut self, row: usize) -> bool {
        let Some(track) = self.key_specs().get(row).map(KeySpec::track) else { return false };
        self.hide_key_track(track)
    }

    /// Hides `track` under the selected timeline row (it leaves the selection; the others stay).
    fn hide_key_track(&mut self, track: KeyTrack) -> bool {
        let Some(at) = self.timeline_row_id() else { return false };
        let before = self.key_tracks();
        if !self.key_hidden.entry(at).or_default().insert(track) {
            return false;
        }
        self.follow_key_rows(&before);
        self.changed();
        true
    }

    /// Show All Properties: every row hidden under the selected timeline row shown again.
    pub fn show_all_key_rows(&mut self) -> bool {
        self.show_all_key_rows_of(self.layer)
    }

    /// The row menu's Show All Properties: every property row hidden under timeline row `index`
    /// shown again (the selection following).
    pub(crate) fn show_all_key_rows_of(&mut self, index: usize) -> bool {
        let Some(row) = self.row_id_at(index) else { return false };
        let before = self.key_tracks();
        if self.key_hidden.remove(&row).is_none_or(|h| h.is_empty()) {
            return false;
        }
        self.follow_key_rows(&before);
        self.changed();
        true
    }

    /// Whether property rows are hidden under timeline row `index` (its menu offers Show All
    /// Properties).
    pub(crate) fn key_rows_hidden_under(&self, index: usize) -> bool {
        let row = self.row_id_at(index);
        row.and_then(|id| self.key_hidden.get(&id)).is_some_and(|h| !h.is_empty())
    }

    /// Keyframe mode's hidden rows and open groups as the project file keeps them, by row.
    pub(super) fn kept_tracks(&self) -> (KeptRows, KeptRows) {
        let mut hidden: KeptRows = self
            .key_hidden
            .iter()
            .map(|(row, set)| {
                let kept = set.iter().filter_map(|t| Some(KeptTrack { owner: t.owner?, channel: t.id.clone() }));
                (*row, kept.collect::<Vec<_>>())
            })
            .filter(|(_, t)| !t.is_empty())
            .collect();
        hidden.sort();
        let mut open: std::collections::BTreeMap<Id, Vec<KeptTrack>> = std::collections::BTreeMap::new();
        for g in &self.key_groups_open {
            open.entry(g.row).or_default().push(KeptTrack { owner: g.owner, channel: g.id.clone() });
        }
        let open = open
            .into_iter()
            .map(|(row, mut t)| {
                t.sort();
                (row, t)
            })
            .collect();
        (hidden, open)
    }

    /// Takes keyframe mode's hidden rows and open groups from a project file's.
    pub(super) fn take_kept_tracks(&mut self, hidden: &KeptRows, open: &KeptRows) {
        self.key_hidden = hidden
            .iter()
            .map(|(row, t)| {
                (*row, t.iter().map(|k| KeyTrack { owner: Some(k.owner), id: k.channel.clone() }).collect())
            })
            .collect();
        self.key_groups_open = open
            .iter()
            .flat_map(|(row, t)| t.iter().map(|k| KeyGroup { row: *row, owner: k.owner, id: k.channel.clone() }))
            .collect();
    }

    /// What each property row shown is, in their order.
    pub(super) fn key_tracks(&self) -> Vec<KeyTrack> {
        self.key_specs().iter().map(KeySpec::track).collect()
    }

    /// The rows and keys selected when the rows shown were `before` follow their rows to where
    /// they show now (those no longer shown let go).
    pub(super) fn follow_key_rows(&mut self, before: &[KeyTrack]) {
        let now = self.key_tracks();
        if now == before {
            return;
        }
        let to = |i: usize| before.get(i).and_then(|t| now.iter().position(|n| n == t));
        // a header goes with its section, over that section's first row now
        let specs = self.key_specs();
        let header_to = |i: usize| {
            let owner = before.get(i)?.owner;
            specs.iter().position(|s| s.header.is_some() && s.owner == owner)
        };
        let p = &mut self.key_pick;
        p.row = if p.header { p.row.and_then(header_to) } else { p.row.and_then(to) };
        p.header &= p.row.is_some();
        p.rows = p.rows.iter().filter_map(|r| to(*r)).collect();
        p.headers = p.headers.iter().filter_map(|r| header_to(*r)).collect();
        p.keys = p.keys.iter().filter_map(|(r, l)| to(*r).map(|r| (r, *l))).collect();
        p.menu = None;
    }

    /// Whether the keys keyframe mode shows keep Position X and Position Y that can be one
    /// Position again: both there, keeping numbers, their keys on the same frames with the same
    /// easings.
    fn can_collapse_xy(&self) -> bool {
        let Some((keys, _)) = self.keyed() else { return false };
        let find = |id: &str| keys.channels.iter().find(|c| c.id == id);
        let (Some(x), Some(y)) = (find(keyframes::POSITION_X), find(keyframes::POSITION_Y)) else { return false };
        x.kind == keyframes::FLOAT
            && y.kind == keyframes::FLOAT
            && x.keys.len() == y.keys.len()
            && x.keys.iter().zip(&y.keys).all(|(a, b)| a.frame == b.frame && a.easing == b.easing)
    }

    /// Expand X and Y: the Position's keys made Position X's and Position Y's (the same frames and
    /// easings, the motion path's handles left out), both kept even without keys. One undo step;
    /// Position X selected alone.
    fn expand_xy(&mut self) -> bool {
        let done = self.edit_rows_keys(&[None], |_, keys, _| {
            if position_split(keys) {
                return false;
            }
            let pos = keys.channels.iter().position(|c| c.id == keyframes::POSITION);
            let taken = pos.map(|i| keys.channels.remove(i));
            let mut x = keyframes::Channel::new(keyframes::POSITION_X, keyframes::FLOAT);
            let mut y = keyframes::Channel::new(keyframes::POSITION_Y, keyframes::FLOAT);
            for k in taken.iter().flat_map(|c| &c.keys) {
                if let KeyValue::Point { at, .. } = k.value {
                    let easing = k.easing.clone();
                    x.keys.push(keyframes::Key {
                        frame: k.frame,
                        value: KeyValue::Float(at.x),
                        easing: easing.clone(),
                    });
                    y.keys.push(keyframes::Key { frame: k.frame, value: KeyValue::Float(at.y), easing });
                }
            }
            keys.channels.retain(|c| c.id != keyframes::POSITION_X && c.id != keyframes::POSITION_Y);
            let at = pos.unwrap_or(keys.channels.len()).min(keys.channels.len());
            keys.channels.insert(at, y);
            keys.channels.insert(at, x);
            true
        });
        if done {
            let x = self.key_specs().iter().position(|s| s.rig.is_none() && s.channels == [keyframes::POSITION_X]);
            self.pick_key_row(x);
            self.keys_settled();
        }
        done
    }

    /// Collapse X and Y: Position X's and Position Y's keys made the Position's again (each key a
    /// point without handles). One undo step; Position selected alone.
    fn collapse_xy(&mut self) -> bool {
        if !self.can_collapse_xy() {
            return false;
        }
        let done = self.edit_rows_keys(&[None], |_, keys, _| {
            let find = |id: &str| keys.channels.iter().find(|c| c.id == id).cloned();
            let (Some(x), Some(y)) = (find(keyframes::POSITION_X), find(keyframes::POSITION_Y)) else { return false };
            let at = keys
                .channels
                .iter()
                .position(|c| c.id == keyframes::POSITION_X || c.id == keyframes::POSITION_Y)
                .unwrap_or(0);
            let mut pos = keyframes::Channel::new(keyframes::POSITION, keyframes::POINT);
            for (a, b) in x.keys.iter().zip(&y.keys) {
                let (KeyValue::Float(px), KeyValue::Float(py)) = (&a.value, &b.value) else { continue };
                let value = KeyValue::Point { at: Vec2::new(*px, *py), inward: Vec2::ZERO, outward: Vec2::ZERO };
                pos.keys.push(keyframes::Key { frame: a.frame, value, easing: a.easing.clone() });
            }
            keys.channels.retain(|c| c.id != keyframes::POSITION_X && c.id != keyframes::POSITION_Y);
            if !pos.keys.is_empty() {
                keys.channels.insert(at.min(keys.channels.len()), pos);
            }
            true
        });
        if done {
            let p = self.key_specs().iter().position(|s| s.rig.is_none() && s.channels == [keyframes::POSITION]);
            self.pick_key_row(p);
            self.keys_settled();
        }
        done
    }

    /// Selects property row `row` alone (no key), or none.
    pub fn pick_key_row(&mut self, row: Option<usize>) {
        let row = row.filter(|r| *r < self.key_specs().len());
        let rows: BTreeSet<usize> = row.into_iter().collect();
        let differs = self.key_pick.row != row
            || self.key_pick.header
            || self.picked_rows() != rows
            || !self.picked_headers().is_empty();
        if differs || !self.key_pick.keys.is_empty() {
            self.set_picked_rows(row, rows);
            self.key_pick.keys.clear();
            self.changed();
        }
    }

    /// Selects the key of row `row` on scene frame `frame` alone, with its row (and goes to that
    /// frame).
    pub fn pick_key(&mut self, row: usize, frame: u32) -> bool {
        let Some(local) = self.key_on(row, frame) else { return false };
        self.go_to_frame(frame);
        self.set_picked_rows(Some(row), BTreeSet::from([row]));
        self.set_picked_keys(BTreeSet::from([(row, local)]));
        self.changed();
        true
    }

    /// Whether a property row or a header is selected (the curves, Add Keyframe and Delete Keyframe
    /// show). A header alone has no keys of its own: those act on nothing, the curves bring their
    /// alert.
    pub fn key_picked(&self) -> bool {
        let n = self.key_specs().len();
        self.picked_rows().iter().chain(&self.picked_headers()).any(|r| *r < n)
    }

    /// The curves button: true when the easing popover opens (a selected key's curve to show, or a
    /// selected row's key on the current frame); with no row or header selected nothing happens;
    /// else the alert saying no keyframe is selected comes up.
    pub fn open_curves(&mut self) -> bool {
        if !self.key_picked() {
            return false;
        }
        if self.picked_easing().is_some() {
            return true;
        }
        self.curves_alert = true;
        self.changed();
        false
    }

    /// The alert the curves button brought, while it is up: its title.
    pub fn curves_alert(&self) -> Option<&'static str> {
        self.curves_alert.then_some(NO_KEY_TO_EASE)
    }

    /// The alert's OK.
    pub fn dismiss_curves_alert(&mut self) {
        if std::mem::take(&mut self.curves_alert) {
            self.changed();
        }
    }

    /// Add Keyframe: a key on the current frame in every selected row's channels, holding the value
    /// there. One undo step; the selected keys are let go (the layer has more).
    pub fn add_keyframe(&mut self) -> bool {
        let specs = self.picked_specs();
        let rigs = rigs_of_picked(&specs);
        let locals: Vec<(Option<RigHost>, Option<i64>)> = rigs.iter().map(|r| (*r, self.local_of(*r))).collect();
        let (easing, first) = (self.default_easing.clone(), self.first_frame_key);
        let done = self.edit_rows_keys(&rigs, |rig, keys, value_at| {
            let Some(local) = locals.iter().find(|(r, _)| *r == rig).and_then(|(_, l)| *l) else { return false };
            let mut changed = false;
            for c in specs.iter().filter(|(_, s)| s.rig == rig).flat_map(|(_, s)| &s.channels) {
                let Some(value) = value_at(keys, c, local) else { continue };
                let had = keys.channel(c).and_then(|ch| ch.key_at(local)).is_some();
                let base = first.then(|| value_at(keys, c, 0)).flatten();
                key(keys, c, local, value, &easing, base);
                changed |= !had;
            }
            changed
        });
        if done {
            self.key_pick.keys.clear();
            self.keys_settled();
        }
        done
    }

    /// Delete Keyframe: from each selected row its selected keys (a row without any: its key at the
    /// current frame), from each of its channels. One undo step; the selected keys are let go.
    pub fn delete_keyframe(&mut self) -> bool {
        let specs = self.picked_specs();
        let rigs = rigs_of_picked(&specs);
        let picked = self.picked_keys();
        let locals: Vec<(Option<RigHost>, Option<i64>)> = rigs.iter().map(|r| (*r, self.local_of(*r))).collect();
        let done = self.edit_rows_keys(&rigs, |rig, keys, _| {
            let local = locals.iter().find(|(r, _)| *r == rig).and_then(|(_, l)| *l);
            let mut changed = false;
            for (i, spec) in specs.iter().filter(|(_, s)| s.rig == rig) {
                let mine: Vec<i64> = picked.iter().filter(|(r, _)| r == i).map(|(_, l)| *l).collect();
                let frames: Vec<i64> = if mine.is_empty() { local.into_iter().collect() } else { mine };
                for ch in keys.channels.iter_mut().filter(|ch| spec.channels.contains(&ch.id)) {
                    for f in &frames {
                        changed |= ch.remove(*f);
                    }
                }
            }
            prune(keys);
            changed
        });
        if done {
            self.key_pick.keys.clear();
            self.keys_settled();
        }
        done
    }

    /// Moves the selected keys together by as many frames as takes the first of them to scene frame
    /// `to` (each kept within its drawing). One undo step.
    pub fn move_picked_key(&mut self, to: u32) -> bool {
        let picked: Vec<(usize, i64)> = self.picked_keys().into_iter().collect();
        let Some(&(row, local)) = picked.first() else { return false };
        let Some(start) = self.key_specs().get(row).and_then(|s| self.keys_of(s.rig)).map(|(_, s)| i64::from(s)) else {
            return false;
        };
        let shift = self.key_shift(&picked, i64::from(to) - start - local);
        self.move_keys(&picked, shift)
    }

    /// The curve new keys take (the easing popover's Set as Default; linear at first).
    pub fn default_easing(&self) -> &Easing {
        &self.default_easing
    }

    pub fn set_default_easing(&mut self, easing: Easing) {
        self.default_easing = easing;
    }

    /// The easing popover's Paste: `easing` on the selected keys, an undo step of its own.
    pub fn paste_easing(&mut self, easing: Easing) -> bool {
        self.merging = None;
        self.set_picked_easing(easing)
    }

    /// The easing the popover shows: the first selected key's, row by row (a selected row without
    /// selected keys: its key at the current frame).
    pub fn picked_easing(&self) -> Option<Easing> {
        let picked = self.picked_keys();
        for (i, spec) in self.picked_specs() {
            let Some((keys, _)) = self.keys_of(spec.rig) else { continue };
            let mine: Vec<i64> = picked.iter().filter(|(r, _)| *r == i).map(|(_, l)| *l).collect();
            let frames: Vec<i64> = if mine.is_empty() { self.local_of(spec.rig).into_iter().collect() } else { mine };
            let found = spec
                .channels
                .iter()
                .filter_map(|c| keys.channel(c))
                .find_map(|c| c.keys.iter().find(|k| frames.contains(&k.frame)));
            if let Some(k) = found {
                return Some(k.easing.clone());
            }
        }
        None
    }

    /// Gives every selected key of every selected row `easing` (a selected row without selected
    /// keys: its key at or before the current frame, in each channel). Changes in a row make one
    /// undo step (a slider dragged).
    pub fn set_picked_easing(&mut self, easing: Easing) -> bool {
        let picked = self.picked_keys();
        type Plan = (Option<RigHost>, Vec<String>, Vec<i64>, Option<i64>);
        let plan: Vec<Plan> = self
            .picked_specs()
            .into_iter()
            .map(|(i, s)| {
                let mine = picked.iter().filter(|(r, _)| *r == i).map(|(_, l)| *l).collect();
                (s.rig, s.channels, mine, self.local_of(s.rig))
            })
            .collect();
        let rigs = rigs_in(plan.iter().map(|p| p.0));
        let Some(id) = self.clip().and_then(|c| c.layers.get(self.layer)).map(|r| r.id) else { return false };
        self.step_merging(("easing", id), |e| {
            let mut changed = false;
            for &rig in &rigs {
                changed |= e.change_keys_of(rig, &mut |keys, _| {
                    let mut eased = false;
                    for (_, channels, frames, local) in plan.iter().filter(|p| p.0 == rig) {
                        for ch in keys.channels.iter_mut().filter(|ch| channels.contains(&ch.id)) {
                            let targets: Vec<i64> = if frames.is_empty() {
                                local
                                    .and_then(|l| ch.keys.iter().rev().find(|k| k.frame <= l))
                                    .map(|k| k.frame)
                                    .into_iter()
                                    .collect()
                            } else {
                                frames.clone()
                            };
                            for k in ch.keys.iter_mut().filter(|k| targets.contains(&k.frame)) {
                                if k.easing != easing {
                                    k.easing = easing.clone();
                                    eased = true;
                                }
                            }
                        }
                    }
                    eased
                });
            }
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

/// The containers `rigs` names, each once, in the order first named.
fn rigs_in(rigs: impl Iterator<Item = Option<RigHost>>) -> Vec<Option<RigHost>> {
    let mut out = Vec::new();
    for r in rigs {
        if !out.contains(&r) {
            out.push(r);
        }
    }
    out
}

/// The keys' containers of `specs`, each once.
fn rigs_of(specs: &[KeySpec]) -> Vec<Option<RigHost>> {
    rigs_in(specs.iter().map(|s| s.rig))
}

/// The keys' containers of selected rows, each once.
fn rigs_of_picked(specs: &[(usize, KeySpec)]) -> Vec<Option<RigHost>> {
    rigs_in(specs.iter().map(|(_, s)| s.rig))
}

/// Drops the channels left without keys, but Position X's and Position Y's (they keep the position
/// split while empty).
pub(super) fn prune(keys: &mut Keyframes) {
    keys.channels.retain(|c| !c.keys.is_empty() || c.id == keyframes::POSITION_X || c.id == keyframes::POSITION_Y);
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
        // the layer has more keys: none stays selected, the row does
        assert!(e.key_rows()[3].picked.is_empty() && e.key_rows()[3].selected);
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

    /// The rows as (label, header, line).
    fn seen(e: &Editor) -> Vec<(String, Option<String>, u32)> {
        e.key_rows().into_iter().map(|r| (r.label, r.header, r.line)).collect()
    }

    fn row(label: &str, header: Option<&str>, line: u32) -> (String, Option<String>, u32) {
        (label.to_owned(), header.map(str::to_owned), line)
    }

    fn effect_id(e: &Editor, row: bool, k: usize) -> tooncraft_engine::project::Id {
        let list =
            if row { &e.project.scenes[0].layers[0].effects } else { &e.current_drawing().unwrap().layers[0].effects };
        list[k].id
    }

    #[test]
    fn each_effect_shows_its_keyable_settings_under_its_kind_the_rows_effects_first() {
        use tooncraft_engine::effects;
        let mut e = editor();
        e.set_keyframe_mode(true);
        assert!(e.add_effect(false, effects::GAUSSIAN_BLUR));
        assert!(e.add_effect(false, effects::DROP_SHADOW));
        assert!(e.add_effect(true, effects::SHARPNESS));
        // renamed: the header still names the kind
        e.project.scenes[0].layers[0].drawings[0].layers[0].effects[0].name = "Soft".into();
        assert_eq!(
            seen(&e),
            vec![
                row("Sharpness", Some("Sharpness"), 1),
                row("Blur Radius", Some("Gaussian Blur"), 3),
                row("Blur Radius", Some("Drop Shadow"), 5),
                row("Color", None, 6),
                row("Opacity", None, 7),
                row("Offset", None, 8),
                row("Position", Some("Pixel Layer"), 10),
                row("Rotation", None, 11),
                row("Scale", None, 12),
                row("Opacity", None, 13),
            ]
        );
        assert_eq!(e.key_lines(), 14);
        // Add Keyframe on the shadow's colour and offset, the blur's radius: the settings there
        e.go_to_frame(5);
        for r in [3, 5, 1] {
            e.pick_key_row(Some(r));
            assert!(e.add_keyframe());
        }
        let l = &e.current_drawing().unwrap().layers[0];
        let shadow = &l.effects[1].keyframes;
        assert_eq!(shadow.channel("co").map(|c| c.kind), Some(tooncraft_engine::keyframes::RGB));
        assert_eq!(shadow.float_at("os.x", 4), Some(20.0));
        assert_eq!(shadow.float_at("os.y", 4), Some(20.0));
        assert_eq!(l.effects[0].keyframes.float_at("ra", 4), Some(20.0));
        assert_eq!(e.key_rows()[5].keys, vec![1, 5]);
        // a parallax keys nothing: no header of its own, but the layer's own rows headed
        let mut e = editor();
        e.set_keyframe_mode(true);
        assert!(e.add_effect(false, effects::PARALLAX));
        assert_eq!(seen(&e)[0], row("Position", Some("Pixel Layer"), 1));
        // a pixelate's size keyed whole
        assert!(e.add_effect(false, effects::PIXELATE));
        e.pick_key_row(Some(0));
        assert!(e.add_keyframe());
        let px = &e.current_drawing().unwrap().layers[0].effects[1].keyframes;
        assert_eq!(px.channel("cs").map(|c| c.kind), Some(tooncraft_engine::keyframes::INT));
    }

    #[test]
    fn only_the_selected_effects_rows_show_when_the_setting_asks() {
        use tooncraft_engine::effects;
        let mut e = editor();
        e.set_keyframe_mode(true);
        assert!(e.add_effect(false, effects::GAUSSIAN_BLUR));
        assert!(e.add_effect(false, effects::HALFTONE));
        assert!(e.add_effect(true, effects::SHARPNESS));
        e.select_effect(Some(effect_id(&e, false, 1)));
        assert_eq!(e.key_rows().len(), 9);
        e.set_only_selected_effect(true);
        // the halftone's alone, without a header
        assert_eq!(seen(&e), vec![row("Size", None, 0), row("Rotation", None, 1), row("Bleed", None, 2)]);
        // the row's own effect picked, or none: everything again
        e.select_effect(Some(effect_id(&e, true, 0)));
        assert_eq!(e.key_rows().len(), 9);
        e.select_effect(None);
        assert_eq!(e.key_rows().len(), 9);
    }

    #[test]
    fn groups_open_into_their_rows_from_the_rows_menu_and_close_again() {
        use crate::editor::KeyRowAction as A;
        use tooncraft_engine::effects;
        let mut e = editor();
        e.set_keyframe_mode(true);
        assert!(e.add_effect(false, effects::DROP_SHADOW));
        assert!(e.add_effect(false, effects::WARP));
        let labels = |e: &Editor| e.key_rows().into_iter().map(|r| r.label).collect::<Vec<_>>();
        // Hide and the row's own items, then Copy and Delete Keyframes
        let menu = |own: Vec<A>| {
            let mut first = vec![A::Hide];
            first.extend(own);
            vec![first, vec![A::Copy], vec![A::DeleteKeyframes]]
        };
        // a tap picks the shadow's Offset; a second tap opens its menu
        assert!(!e.tap_key_row(3));
        assert!(e.tap_key_row(3));
        assert_eq!(e.key_row_menu(), menu(vec![A::ExpandGroup]));
        assert!(e.key_row_action(A::ExpandGroup));
        assert_eq!(labels(&e)[3..6], ["Offset X", "Offset Y", "Control Points"]);
        // a row from the open group closes it
        e.pick_key_row(Some(4));
        assert_eq!(e.key_row_menu(), menu(vec![A::CollapseGroup]));
        assert!(e.key_row_action(A::CollapseGroup));
        assert_eq!(labels(&e)[3], "Offset");
        assert!(e.key_rows()[3].selected);
        // the warp's Control Points: sixteen points, the second across on the third line opening
        // into its X and Y
        e.pick_key_row(Some(4));
        assert!(e.key_row_action(A::ExpandGroup));
        assert_eq!(e.key_rows().len(), 4 + 16 + 4);
        assert_eq!(labels(&e)[4 + 9], "Control 2, 3");
        e.pick_key_row(Some(4 + 9));
        assert_eq!(e.key_row_menu(), menu(vec![A::CollapseGroup, A::ExpandGroup]));
        assert!(e.key_row_action(A::ExpandGroup));
        assert_eq!(labels(&e)[13..15], ["Control 2, 3 X", "Control 2, 3 Y"]);
        assert_eq!(e.key_rows().len(), 4 + 17 + 4);
        // a key on its Y: Delete Keyframes takes it (one undo step)
        e.go_to_frame(3);
        e.pick_key_row(Some(14));
        assert!(e.add_keyframe());
        let warp = |e: &Editor| e.current_drawing().unwrap().layers[0].effects[1].keyframes.clone();
        assert_eq!(warp(&e).channels.len(), 1);
        assert!(warp(&e).channel("cy,1,2").is_some());
        assert_eq!(e.key_row_menu(), menu(vec![A::CollapseGroup]));
        assert!(e.key_row_action(A::DeleteKeyframes));
        assert!(warp(&e).channels.is_empty());
        assert!(e.undo());
        assert_eq!(warp(&e).channels.len(), 1);
        // the point closed again; Scale opens into Scale X and Y
        e.pick_key_row(Some(13));
        assert!(e.key_row_action(A::CollapseGroup));
        assert_eq!(e.key_rows().len(), 4 + 16 + 4);
        let scale = e.key_rows().iter().position(|r| r.label == "Scale").unwrap();
        e.pick_key_row(Some(scale));
        assert!(e.key_row_action(A::ExpandGroup));
        assert_eq!(labels(&e)[scale..scale + 3], ["Scale X", "Scale Y", "Opacity"]);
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
        assert!(e.picked_keys().is_empty() && e.key_picked());
        assert!(!e.pick_key(3, 9));
    }
}
