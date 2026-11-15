//! The transform (pointer) tool: the box round the selected layer's content with its eight handles,
//! the rotation handle and the pivot; dragging moves the layer, a handle scales it about its pivot
//! (both ways in Uniform mode, each way in Freeform), the rotation handle turns it about its pivot
//! and, with pivot editing on, the pivot moves (the content stays). Snapping (the magnet) pulls the
//! box's edges and middles to the canvas's and the other layers', points to the same lines, and
//! turns to every eighth of a turn. A tap on the box opens its menu. The Properties panel's
//! Transform card shows and sets the same values.
//!
//! With a selection on a pixel layer the tool works on the selected pixels instead (see
//! `selection`): the box frames them, a handle scales them about the opposite handle and the
//! rotation handle turns them about the box's middle (both about their temporary pivot while
//! that is on), and nothing is keyed: they are dropped back as one undo step. In Perspective
//! mode the box's four corners move one by one; in Warp mode the sixteen points of a grid over
//! it bend it (a pixel layer without a selection is asked whether to edit its whole content).
//!
//! Every change goes through the keyframe rules: a property with keys gets a key at the frame;
//! one without keys gets one in keyframe mode with Automatically Add Keyframes on (and one on the
//! drawing's first frame holding the value before, with that option on); otherwise the plain value
//! changes. The pivot is never keyed.

use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_4, PI, TAU};

use tooncraft_engine::distort::{Distortion, square_to_quad};
use tooncraft_engine::geom::{Affine, IRect, Vec2};
use tooncraft_engine::keyframes::{self, KeyValue, Keyframes};
use tooncraft_engine::project::{DrawingLayer, Id};
use tooncraft_engine::transform::{CHANNELS, Transform, mapped_bounds};

use super::keys::{key, value_at};
use super::{Editor, Snapshot};

// ---- the gizmo's looks (interface units, colours as 0xRRGGBB) ----

/// Each handle's disc: its side, its outer ring, dark ring and light middle.
pub const HANDLE: f32 = 16.0;
pub const HANDLE_OUTER: u32 = 0x979797;
pub const HANDLE_RING: u32 = 0x181818;
pub const HANDLE_MIDDLE: u32 = 0xF0F0F0;
/// The light middle's side within the disc, and each ring's width.
pub const HANDLE_MIDDLE_SIDE: f32 = 10.0;
pub const HANDLE_RING_WIDTH: f32 = 1.5;
/// The box's lines and the rotation handle's stem: black, one unit wide (a third as strong while
/// the pivot is dragged).
pub const BOX_LINE: u32 = 0x000000;
pub const BOX_LINE_WIDTH: f32 = 1.0;
pub const BOX_LINE_DIMMED: f32 = 0.3;
/// The pivot's mark: a light grey circle with a cross, this wide.
pub const PIVOT_MARK: f32 = 16.0;
pub const PIVOT_COLOUR: u32 = 0xCBCBCB;
/// Snapping's guides.
pub const GUIDE_COLOUR: u32 = 0xF55445;
pub const GUIDE_WIDTH: f32 = 1.5;
/// The turn's label while the rotation handle is dragged: its size, corner, fill, the text's
/// size and strength (of the foreground), and how far below the canvas area's top it sits.
pub const ANGLE_LABEL_WIDTH: f32 = 90.0;
pub const ANGLE_LABEL_HEIGHT: f32 = 40.0;
pub const ANGLE_LABEL_RADIUS: f32 = 10.0;
pub const ANGLE_LABEL_FILL: u32 = 0x1E1E1E;
pub const ANGLE_LABEL_TEXT: f32 = 18.0;
pub const ANGLE_LABEL_ALPHA: f32 = 0.9;
pub const ANGLE_LABEL_Y: f32 = 20.0;
/// The warp's grid lines on the bent box: the edges', then the lines between them, widths
/// (interface units); black over light, white over dark.
pub const WARP_EDGE_WIDTH: f32 = 2.0;
pub const WARP_LINE_WIDTH: f32 = 1.0;
/// The motion path: a dot per frame and a diamond on each position key.
pub const PATH_DOT: f32 = 8.0;
pub const PATH_DOT_COLOUR: u32 = 0xC8C8C8;
pub const PATH_KEY: f32 = 10.0;

// ---- the gizmo's rules (interface units) ----

/// The rotation handle sits this far beyond the handle it leaves from.
pub const ROTATION_DISTANCE: f32 = 50.0;
/// The box's smaller side on the screen below which the edge handles hide, the handles' touch
/// areas shrink to the handles, and the pivot hides (when inside the box).
const EDGES_FROM: f32 = 40.0;
const BIG_HITS_FROM: f32 = 50.0;
const PIVOT_FROM: f32 = 60.0;
/// A handle's touch area reaches this far round it (when the box is large enough).
const HIT_PADDING: f32 = 12.0;
/// Snapping pulls within this distance on the screen; turns to every eighth of a turn within
/// this angle.
pub const SNAP_DISTANCE: f32 = 6.0;
const TURN_STEP: f32 = FRAC_PI_4;
const TURN_SNAP: f32 = 0.06;
/// A press moving less than this (interface units) in less than this long (seconds) is a tap.
const TAP_SLOP: f32 = 10.0;
const TAP_TIME: f64 = 0.35;

/// How the box's handles scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ScalingMode {
    /// Both ways by the same amount, never mirrored.
    Uniform,
    /// Each way on its own (an edge handle one way only), mirrored past the pivot.
    Freeform,
    /// The box's corners moved one by one, straight lines kept straight (a selection's pixels,
    /// or a pixel layer's whole content).
    Perspective,
    /// A grid of 4 × 4 points over the box bending it smoothly (the same).
    Warp,
}

impl ScalingMode {
    pub const ALL: [ScalingMode; 4] =
        [ScalingMode::Uniform, ScalingMode::Freeform, ScalingMode::Perspective, ScalingMode::Warp];

    pub fn label(self) -> &'static str {
        match self {
            ScalingMode::Uniform => "Uniform",
            ScalingMode::Freeform => "Freeform",
            ScalingMode::Perspective => "Perspective",
            ScalingMode::Warp => "Warp",
        }
    }

    /// Whether it bends the box rather than scaling it.
    pub fn bends(self) -> bool {
        matches!(self, ScalingMode::Perspective | ScalingMode::Warp)
    }
}

/// A point on the screen, interface units.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct GizmoPoint {
    pub x: f32,
    pub y: f32,
}

/// A snapping guide on the screen, interface units.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct GizmoLine {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

/// A line through points on the screen, interface units: its width and colour (`0xRRGGBB`).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct GizmoPolyline {
    pub points: Vec<GizmoPoint>,
    pub width: f32,
    pub colour: u32,
}

/// What the transform tool shows over the canvas, in interface units from the screen's top left.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct TransformGizmo {
    /// The box's corners in turn (top left, top right, bottom right, bottom left of the content).
    pub corners: Vec<GizmoPoint>,
    /// The handles shown: the corners, then the edges' middles while the box is large enough.
    pub handles: Vec<GizmoPoint>,
    /// The rotation handle and where its stem leaves the box.
    pub stem: GizmoPoint,
    pub rotation: GizmoPoint,
    pub pivot: Option<GizmoPoint>,
    /// The lines are drawn faint (the pivot is being dragged).
    pub dimmed: bool,
    pub guides: Vec<GizmoLine>,
    /// The turn while the rotation handle is dragged ("12.5°").
    pub angle: Option<String>,
    /// The motion path: where the pivot is on each frame of the drawing, and on its position keys.
    pub path: Vec<GizmoPoint>,
    pub path_keys: Vec<GizmoPoint>,
    /// The box's lines show (not while warping), and the rotation handle with its stem (not while
    /// bending the box).
    pub box_shown: bool,
    pub rotation_shown: bool,
    /// Warp mode: the grid's sixteen points (across, then down) and its lines on the bent box.
    pub warp_points: Vec<GizmoPoint>,
    pub warp_lines: Vec<GizmoPolyline>,
}

/// What the transform menu offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum TransformAction {
    TogglePivotEditing,
    /// With a selection: the lifted pixels' temporary pivot shown and used, or not.
    ToggleTemporaryPivot,
    ResetTransform,
    Duplicate,
}

/// The transform menu: where it points (interface units) and its groups of actions with labels.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct TransformMenu {
    pub x: f32,
    pub y: f32,
    pub groups: Vec<Vec<TransformMenuItem>>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct TransformMenuItem {
    pub action: TransformAction,
    pub label: String,
}

/// A field of the Properties panel's Transform card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum TransformField {
    X,
    Y,
    Rotation,
    ScaleX,
    ScaleY,
}

/// The Transform card's values at the current frame: the position, the turn in degrees, the
/// scale; and how each shows.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct TransformValues {
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub texts: Vec<String>,
}

/// A value as the card shows it: whole when whole, else up to `places` decimals.
pub fn number_text(v: f32, places: usize) -> String {
    let s = format!("{:.*}", places, v);
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_owned() } else { s };
    if s == "-0" { "0".to_owned() } else { s }
}

/// What the press took hold of.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    /// The box (or the canvas round it): moves the layer.
    Move {
        on_box: bool,
    },
    /// Resize handle `i` (0–3 corners, 4–7 edges).
    Handle(usize),
    Rotate,
    Pivot,
    /// Perspective: corner `k` (top left, top right, bottom left, bottom right).
    Corner(usize),
    /// Warp: grid point `k` (across, then down).
    WarpPoint(usize),
}

/// A press of the transform tool under way.
#[derive(Clone, Debug)]
struct Drag {
    grab: Grab,
    /// Where it went down (screen units) and when.
    from: Vec2,
    time: Option<f64>,
    moved: bool,
    before: Snapshot,
    layer: Id,
    /// It holds lifted pixels, not the layer.
    lift: bool,
    /// The layer's transform at the frame (keys over plain values) as the press began, and the
    /// same about the pivot the gizmo shows (its box's middle when it had none).
    was: Transform,
    start: Transform,
    /// The map from the layer's parent (its drawing's space) to the screen, and from the layer's
    /// content to the screen, as the press began.
    parent: Affine,
    full: Affine,
    /// The content's box (its own coordinates).
    bounds: [f32; 4],
    /// Lifted pixels' perspective and warp as the press began, and where the finger was then on
    /// the box (in fractions of it; a warp's points: before the perspective).
    distortion: Distortion,
    grabbed: Vec2,
}

/// The transform tool's state in the editor.
#[derive(Clone, Debug)]
pub(super) struct TransformState {
    pub snapping: bool,
    pub scaling: ScalingMode,
    pub pivot_editing: bool,
    pub motion_path: bool,
    drag: Option<Drag>,
    menu: bool,
    guides: Vec<(Vec2, Vec2)>,
    angle: Option<f32>,
    /// Each layer's content box, by its id and the version of its pixels.
    bounds: HashMap<Id, (u64, IRect)>,
}

impl Default for TransformState {
    fn default() -> TransformState {
        TransformState {
            snapping: true,
            scaling: ScalingMode::Uniform,
            pivot_editing: false,
            motion_path: true,
            drag: None,
            menu: false,
            guides: Vec::new(),
            angle: None,
            bounds: HashMap::new(),
        }
    }
}

/// The content's box: its painted part (a vector layer's shapes').
fn content_bounds(cache: &mut HashMap<Id, (u64, IRect)>, l: &DrawingLayer) -> IRect {
    if let Some(art) = &l.vector {
        return art.bounds();
    }
    let version = tooncraft_engine::thumbnail::layer_version(l);
    if let Some((v, r)) = cache.get(&l.id)
        && *v == version
    {
        return *r;
    }
    let r = l.pixels.painted_bounds();
    if cache.len() > 256 {
        cache.clear();
    }
    cache.insert(l.id, (version, r));
    r
}

/// The angle `a` brought into (−π, π].
fn wrapped(a: f32) -> f32 {
    let r = a.rem_euclid(TAU);
    if r > PI { r - TAU } else { r }
}

/// The points of a box `[x0, y0, x1, y1]` handle `i` stands on: corners, then edge middles.
fn handle_point(b: [f32; 4], i: usize) -> Vec2 {
    let [x0, y0, x1, y1] = b;
    let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    match i {
        0 => Vec2::new(x0, y0),
        1 => Vec2::new(x1, y0),
        2 => Vec2::new(x1, y1),
        3 => Vec2::new(x0, y1),
        4 => Vec2::new(mx, y0),
        5 => Vec2::new(x1, my),
        6 => Vec2::new(mx, y1),
        _ => Vec2::new(x0, my),
    }
}

/// Point `q` (fractions of box `b`) in the box's own coordinates.
fn box_point(b: [f32; 4], q: Vec2) -> Vec2 {
    let [x0, y0, x1, y1] = b;
    Vec2::new(x0 + q.x * (x1 - x0), y0 + q.y * (y1 - y0))
}

/// The handle across the box from handle `i`.
fn opposite(i: usize) -> usize {
    match i {
        0 => 2,
        1 => 3,
        2 => 0,
        3 => 1,
        4 => 6,
        5 => 7,
        6 => 4,
        _ => 5,
    }
}

/// What the gizmo frames: the content's box and pivot (its own coordinates), the maps from its
/// parent and from it to the screen, its transform as it is, its layer, and whether it is lifted
/// pixels.
struct Framed {
    bounds: [f32; 4],
    pivot: Vec2,
    parent: Affine,
    full: Affine,
    was: Transform,
    layer: Id,
    lift: bool,
}

/// The screen-space box of points.
fn aabb(points: &[Vec2]) -> [f32; 4] {
    let mut b = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
    for p in points {
        b = [b[0].min(p.x), b[1].min(p.y), b[2].max(p.x), b[3].max(p.y)];
    }
    b
}

/// The gizmo's places on the screen (screen units) for content box `b` shown through `full`
/// about pivot `pivot` (content coordinates), at `density` screen units an interface unit.
struct Places {
    handles: [Vec2; 8],
    edges: bool,
    padding: f32,
    stem: Vec2,
    rotation: Vec2,
    pivot: Vec2,
    pivot_shown: bool,
}

fn places(full: Affine, b: [f32; 4], pivot: Vec2, density: f32) -> Places {
    let handles: [Vec2; 8] = std::array::from_fn(|i| full.apply(handle_point(b, i)));
    let [h0, h1, _, h3, ..] = handles;
    let small = h0.distance(h1).min(h0.distance(h3)) / density;
    let pivot_screen = full.apply(pivot);
    // the stem leaves the bottom middle while the pivot is near the middle, else the handle
    // furthest from the pivot
    let [x0, y0, x1, y1] = b;
    let centre = Vec2::new((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let from = if pivot.distance(centre) < 0.1 * (x1 - x0).abs() {
        6
    } else {
        let mut best = (0, -1.0f32);
        for i in 0..8 {
            let d = handle_point(b, i).distance(pivot);
            if d > best.1 {
                best = (i, d);
            }
        }
        best.0
    };
    let stem = handles.get(from).copied().unwrap_or(h0);
    let away = (stem - pivot_screen).normalized_or(Vec2::new(0.0, 1.0));
    let rotation = stem + away * (ROTATION_DISTANCE * density);
    // the pivot hides on a small box when it lies inside it
    let grown = 15.0 * density;
    let inside = {
        let q = full.inverse().map(|inv| inv.apply(pivot_screen));
        q.is_some_and(|_| {
            let bb = aabb(&handles[..4]);
            pivot_screen.x >= bb[0] - grown
                && pivot_screen.x <= bb[2] + grown
                && pivot_screen.y >= bb[1] - grown
                && pivot_screen.y <= bb[3] + grown
        })
    };
    Places {
        handles,
        edges: small >= EDGES_FROM,
        padding: if small >= BIG_HITS_FROM { HIT_PADDING } else { 0.0 },
        stem,
        rotation,
        pivot: pivot_screen,
        pivot_shown: !(small < PIVOT_FROM && inside),
    }
}

/// The lines things snap to: x positions and y positions, each with the extent across.
#[derive(Default)]
struct Targets {
    xs: Vec<(f32, f32, f32)>,
    ys: Vec<(f32, f32, f32)>,
}

impl Targets {
    fn add_box(&mut self, b: [f32; 4]) {
        let [x0, y0, x1, y1] = b;
        if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
            return;
        }
        for x in [x0, (x0 + x1) / 2.0, x1] {
            self.xs.push((x, y0, y1));
        }
        for y in [y0, (y0 + y1) / 2.0, y1] {
            self.ys.push((y, x0, x1));
        }
    }

    /// The nearest target to any of `values` within `reach`: (the shift, the target, which value).
    fn nearest(list: &[(f32, f32, f32)], values: &[f32], reach: f32) -> Option<(f32, (f32, f32, f32), usize)> {
        let mut best: Option<(f32, (f32, f32, f32), usize)> = None;
        for t in list {
            for (i, v) in values.iter().enumerate() {
                let d = t.0 - v;
                if d.abs() <= reach && best.is_none_or(|b| d.abs() < b.0.abs()) {
                    best = Some((d, *t, i));
                }
            }
        }
        best
    }
}

/// The guide a snap draws: along the target from the snapped box's or point's extent to the
/// target's.
fn guide_x(x: f32, (_, t0, t1): (f32, f32, f32), (a0, a1): (f32, f32)) -> (Vec2, Vec2) {
    (Vec2::new(x, t0.min(a0)), Vec2::new(x, t1.max(a1)))
}

fn guide_y(y: f32, (_, t0, t1): (f32, f32, f32), (a0, a1): (f32, f32)) -> (Vec2, Vec2) {
    (Vec2::new(t0.min(a0), y), Vec2::new(t1.max(a1), y))
}

impl Editor {
    // ---- options ----

    pub fn transform_snapping(&self) -> bool {
        self.xf.snapping
    }

    pub fn set_transform_snapping(&mut self, on: bool) {
        if self.xf.snapping != on {
            self.xf.snapping = on;
            self.changed();
        }
    }

    pub fn scaling_mode(&self) -> ScalingMode {
        self.xf.scaling
    }

    /// Picks how handles scale. Perspective and Warp bend a selection's pixels; on a pixel layer
    /// without a selection they first ask whether to edit its whole content
    /// ([`Editor::scaling_prompt`]); on other layers they aren't offered.
    pub fn set_scaling_mode(&mut self, mode: ScalingMode) -> bool {
        if self.xf.scaling == mode || !self.scaling_mode_usable(mode) {
            return false;
        }
        if mode.bends() && self.lift_target().is_none() {
            self.sel.asking = Some(mode);
            self.changed();
            return false;
        }
        self.xf.scaling = mode;
        self.changed();
        true
    }

    /// Whether `mode` can be picked now: Perspective and Warp only for a pixel layer.
    pub fn scaling_mode_usable(&self, mode: ScalingMode) -> bool {
        if !mode.bends() {
            return true;
        }
        let Some(i) = self.transform_target() else { return false };
        self.current_drawing().and_then(|d| d.layers.get(i)).is_some_and(|l| !l.is_vector())
    }

    /// The mode waiting for the answer to whether to edit the layer's whole content.
    pub fn scaling_prompt(&self) -> Option<ScalingMode> {
        self.sel.asking
    }

    /// The answer: edit the layer's content (selecting round it, as the tool's second tap does,
    /// lifting it and picking the mode), or not.
    pub fn answer_scaling_prompt(&mut self, edit: bool) -> bool {
        let Some(mode) = self.sel.asking.take() else { return false };
        self.changed();
        if !edit || !self.select_layer_contents() {
            return false;
        }
        if self.ensure_lift().is_none() {
            return false;
        }
        self.xf.scaling = mode;
        true
    }

    pub fn pivot_editing(&self) -> bool {
        self.xf.pivot_editing
    }

    /// Settings › Tools › Layer Pivot Editing Enabled (the menu's Enable Pivot Editing too).
    pub fn set_pivot_editing(&mut self, on: bool) {
        if self.xf.pivot_editing != on {
            self.xf.pivot_editing = on;
            self.settings_changed = true;
            self.changed();
        }
    }

    /// Settings › Tools › Show Motion Path.
    pub fn set_motion_path(&mut self, on: bool) {
        if self.xf.motion_path != on {
            self.xf.motion_path = on;
            self.changed();
        }
    }

    // ---- what the tool works on ----

    /// The layer the tool moves: the selected layer of the current drawing, if it shows and isn't
    /// locked (and its row neither); its index.
    pub(super) fn transform_target(&self) -> Option<usize> {
        let row = self.clip()?.layers.get(self.layer)?;
        if !row.visible || row.locked {
            return None;
        }
        let i = self.selected_drawing_layer();
        let l = self.current_drawing()?.layers.get(i)?;
        (l.visible && !l.locked).then_some(i)
    }

    /// The maps from the target's parent and from its content to the screen.
    fn target_maps(&self, index: usize) -> Option<(Affine, Affine)> {
        let world = self.drawing_layer_world(index)?;
        let l = self.current_drawing()?.layers.get(index)?;
        let local = self.local_frame()?;
        let own = l.transform_at(local, self.fps(), self.effects_enabled).matrix();
        let screen = self.view.to_screen();
        // the parent's map: the world with the layer's own transform taken off
        let parent = own.inverse().map_or(Affine::IDENTITY, |inv| inv.then(world));
        Some((parent.then(screen), world.then(screen)))
    }

    /// The target's content box and pivot (its own coordinates), its pivot set to its box's
    /// middle when it has none.
    fn target_box(&mut self, index: usize) -> Option<([f32; 4], Vec2)> {
        let row = self.project.scenes.get(self.scene)?.layers.get(self.layer)?;
        let l = row.drawings.get(row.drawing_at(self.frame)?)?.layers.get(index)?;
        let r = content_bounds(&mut self.xf.bounds, l);
        if r.is_empty() {
            return None;
        }
        let b = [r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32];
        let pivot = l.transform.pivot.unwrap_or(Vec2::new((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0));
        Some((b, pivot))
    }

    /// What the gizmo frames: the selected pixels lifted out of the selected layer while there is
    /// a selection, else the layer.
    fn framed(&mut self) -> Option<Framed> {
        let screen = self.view.to_screen();
        if self.lift_target().is_some() {
            let lift = self.ensure_lift()?;
            let (bounds, middle, transform, matrix, layer) =
                (lift.frame_bounds(), lift.middle(), lift.transform, lift.matrix(), lift.layer);
            let parent = self.lift_world()?.then(screen);
            let pivot = if self.sel.temporary_pivot { self.sel.pivot.unwrap_or(middle) } else { middle };
            return Some(Framed {
                bounds,
                pivot,
                parent,
                full: matrix.then(parent),
                was: transform,
                layer,
                lift: true,
            });
        }
        let index = self.transform_target()?;
        let (bounds, pivot) = self.target_box(index)?;
        let (parent, full) = self.target_maps(index)?;
        let local = self.local_frame()?;
        let l = self.current_drawing()?.layers.get(index)?;
        let (layer, was) = (l.id, l.transform.tweened(&l.keyframes, local));
        Some(Framed { bounds, pivot, parent, full, was, layer, lift: false })
    }

    /// What the transform tool shows over the canvas now (none when the tool isn't picked or the
    /// selected layer, or the selection on it, is empty).
    pub fn transform_gizmo(&mut self) -> Option<TransformGizmo> {
        if self.tool != super::Tool::Pointer || self.playing() {
            return None;
        }
        let f = self.framed()?;
        if f.lift && self.xf.scaling.bends() {
            return self.bent_gizmo(&f);
        }
        let (b, pivot, full) = (f.bounds, f.pivot, f.full);
        let index = self.selected_drawing_layer();
        let density = self.viewport.density.max(1e-3);
        let pl = places(full, b, pivot, density);
        let pt = |p: Vec2| GizmoPoint { x: p.x / density, y: p.y / density };
        let mut handles: Vec<GizmoPoint> = pl.handles.iter().take(4).map(|p| pt(*p)).collect();
        if pl.edges {
            handles.extend(pl.handles.iter().skip(4).map(|p| pt(*p)));
        }
        let dragging_pivot = self.xf.drag.as_ref().is_some_and(|d| d.grab == Grab::Pivot && d.moved);
        let (path, path_keys) =
            if self.xf.motion_path && !f.lift { self.motion_path(index, density) } else { (Vec::new(), Vec::new()) };
        // lifted pixels have no pivot of their own unless the temporary one is on
        let pivot_shown = pl.pivot_shown && (!f.lift || self.sel.temporary_pivot);
        Some(TransformGizmo {
            corners: pl.handles.iter().take(4).map(|p| pt(*p)).collect(),
            handles,
            stem: pt(pl.stem),
            rotation: pt(pl.rotation),
            pivot: pivot_shown.then(|| pt(pl.pivot)),
            dimmed: dragging_pivot,
            guides: self
                .xf
                .guides
                .iter()
                .map(|(a, b)| GizmoLine { x0: a.x / density, y0: a.y / density, x1: b.x / density, y1: b.y / density })
                .collect(),
            angle: self.xf.angle.map(|deg| format!("{}°", number_text(deg, 1))),
            path,
            path_keys,
            box_shown: true,
            rotation_shown: true,
            warp_points: Vec::new(),
            warp_lines: Vec::new(),
        })
    }

    /// The gizmo bending lifted pixels: the bent box's corners as handles (Perspective), or the
    /// warp grid's points and lines on the bent box (Warp).
    fn bent_gizmo(&self, f: &Framed) -> Option<TransformGizmo> {
        let lift = self.sel.lift.as_ref()?;
        let density = self.viewport.density.max(1e-3);
        let full = lift.matrix().then(f.parent);
        let (d, b) = (lift.distortion, lift.bounds);
        let pt = |p: Vec2| {
            let s = full.apply(p);
            GizmoPoint { x: s.x / density, y: s.y / density }
        };
        let corners: Vec<GizmoPoint> =
            [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].iter().map(|&(u, v)| pt(d.place(b, u, v))).collect();
        let first = corners.first().copied().unwrap_or(GizmoPoint { x: 0.0, y: 0.0 });
        let warp = self.xf.scaling == ScalingMode::Warp;
        let guides = self
            .xf
            .guides
            .iter()
            .map(|(a, c)| GizmoLine { x0: a.x / density, y0: a.y / density, x1: c.x / density, y1: c.y / density })
            .collect();
        let (warp_points, warp_lines) = if warp {
            let points = (0..16).map(|k| pt(box_point(b, d.perspective.at(d.warp.point(k))))).collect();
            (points, self.warp_lines(full, &d, b, density))
        } else {
            (Vec::new(), Vec::new())
        };
        Some(TransformGizmo {
            handles: if warp { Vec::new() } else { corners.clone() },
            corners,
            stem: first,
            rotation: first,
            pivot: None,
            dimmed: false,
            guides,
            angle: None,
            path: Vec::new(),
            path_keys: Vec::new(),
            box_shown: !warp,
            rotation_shown: false,
            warp_points,
            warp_lines,
        })
    }

    /// The warp grid's lines on the bent box (at its edges and thirds, across and down), each
    /// black or white against what shows under its middle.
    fn warp_lines(&self, full: Affine, d: &Distortion, b: [f32; 4], density: f32) -> Vec<GizmoPolyline> {
        let mut out = Vec::new();
        for k in 0..4 {
            let t = k as f32 / 3.0;
            let width = if k == 0 || k == 3 { WARP_EDGE_WIDTH } else { WARP_LINE_WIDTH };
            for across in [true, false] {
                let at = |s: f32| {
                    let (u, v) = if across { (s, t) } else { (t, s) };
                    full.apply(d.place(b, u, v))
                };
                let points = (0..=24)
                    .map(|i| {
                        let p = at(i as f32 / 24.0);
                        GizmoPoint { x: p.x / density, y: p.y / density }
                    })
                    .collect();
                out.push(GizmoPolyline { points, width, colour: self.line_colour_at(at(0.5)) });
            }
        }
        out
    }

    /// Black over a light part of the canvas, white over a dark one (or the surround).
    fn line_colour_at(&self, at: Vec2) -> u32 {
        let (w, h) = self.canvas_size();
        let on_page = self
            .view
            .screen_to_canvas(at)
            .is_some_and(|p| p.x >= 0.0 && p.y >= 0.0 && p.x < w as f32 && p.y < h as f32);
        let light = on_page && self.sample(at).is_some_and(|c| 0.299 * c.r + 0.587 * c.g + 0.114 * c.b >= 0.5);
        if light { 0x000000 } else { 0xFFFFFF }
    }

    /// Where screen point `at` lies on lifted pixels' box, in fractions of it (a warp's points:
    /// before the perspective).
    fn bent_at(&self, parent: Affine, at: Vec2, warp: bool) -> Option<Vec2> {
        let lift = self.sel.lift.as_ref()?;
        let q = lift.matrix().then(parent).inverse()?.apply(at);
        let [x0, y0, x1, y1] = lift.bounds;
        let fr = Vec2::new((q.x - x0) / (x1 - x0), (q.y - y0) / (y1 - y0));
        if !fr.is_finite() {
            return None;
        }
        if warp { lift.distortion.perspective.back(fr) } else { Some(fr) }
    }

    /// The motion path of the target (when its position is keyed): where its pivot shows on each
    /// frame of its drawing, and on the frames with position keys.
    fn motion_path(&self, index: usize, density: f32) -> (Vec<GizmoPoint>, Vec<GizmoPoint>) {
        let none = (Vec::new(), Vec::new());
        let (Some(clip), Some(d)) = (self.clip(), self.current_drawing()) else { return none };
        let Some(row) = clip.layers.get(self.layer) else { return none };
        let Some(l) = d.layers.get(index) else { return none };
        let keyed = [keyframes::POSITION, keyframes::POSITION_X, keyframes::POSITION_Y]
            .iter()
            .filter_map(|c| l.keyframes.channel(c))
            .flat_map(|c| c.keys.iter().map(|k| k.frame))
            .collect::<Vec<i64>>();
        if keyed.is_empty() {
            return none;
        }
        let screen = self.view.to_screen();
        let pivot = l.transform.pivot_point();
        let at = |local: i64| {
            let frame = u32::try_from(i64::from(d.start) + local).unwrap_or(d.start);
            let p = screen.apply(row.world_of(l, frame, local, clip.fps, self.effects_enabled).apply(pivot));
            GizmoPoint { x: p.x / density, y: p.y / density }
        };
        let dots = (0..i64::from(d.length.max(1))).map(at).collect();
        let mut keys: Vec<i64> = keyed;
        keys.sort_unstable();
        keys.dedup();
        (dots, keys.into_iter().map(at).collect())
    }

    // ---- presses ----

    /// The transform tool goes down at screen point `at`: takes hold of a handle, the pivot (with
    /// pivot editing on), the rotation handle, or the layer. False when there's nothing to move.
    pub(super) fn transform_begin(&mut self, at: Vec2) -> bool {
        self.xf.drag = None;
        let was_open = std::mem::replace(&mut self.xf.menu, false);
        if was_open {
            self.changed();
        }
        let Some(f) = self.framed() else {
            // a selection that lifts nothing: a press lets it go
            if self.has_selection() {
                self.clear_selection();
            }
            return false;
        };
        let (b, pivot, parent, full) = (f.bounds, f.pivot, f.parent, f.full);
        let density = self.viewport.density.max(1e-3);
        let pl = places(full, b, pivot, density);
        let near = |p: Vec2, reach: f32| (at.x - p.x).abs() <= reach && (at.y - p.y).abs() <= reach;
        let half = HANDLE / 2.0 * density;
        let handle = (0..8)
            .filter(|i| *i < 4 || pl.edges)
            .find(|i| pl.handles.get(*i).is_some_and(|p| near(*p, half + pl.padding * density)));
        let on_box = full.inverse().map(|inv| inv.apply(at)).is_some_and(|q| {
            let [x0, y0, x1, y1] = b;
            q.x >= x0.min(x1) && q.x <= x0.max(x1) && q.y >= y0.min(y1) && q.y <= y0.max(y1)
        });
        // the pivot only moves with pivot editing on (lifted pixels': their temporary pivot on);
        // else a press there takes the layer
        let pivot_moves = if f.lift { self.sel.temporary_pivot } else { self.xf.pivot_editing };
        let bent = if f.lift && self.xf.scaling.bends() { self.bent_grab(&f, at) } else { None };
        let grab = if let Some(g) = bent {
            g
        } else if f.lift && self.xf.scaling.bends() {
            Grab::Move { on_box }
        } else if let Some(i) = handle {
            Grab::Handle(i)
        } else if pivot_moves && pl.pivot_shown && near(pl.pivot, half + HIT_PADDING * density) {
            Grab::Pivot
        } else if near(pl.rotation, half + HIT_PADDING * density) {
            Grab::Rotate
        } else {
            Grab::Move { on_box }
        };
        let (layer, was) = (f.layer, f.was);
        // lifted pixels scale about the opposite handle and turn about their box's middle (both
        // about the temporary pivot while it is on)
        let anchor = match grab {
            Grab::Handle(i) if f.lift && !self.sel.temporary_pivot => handle_point(b, opposite(i)),
            _ => pivot,
        };
        let start = if f.lift || was.pivot.is_none() { was.with_pivot(anchor) } else { was };
        // a warp point dragged comes to the front
        if let (Grab::WarpPoint(k), Some(lift)) = (grab, self.sel.lift.as_mut()) {
            lift.distortion.warp.bring_to_front(k);
        }
        let distortion = self.sel.lift.as_ref().map(|l| l.distortion).unwrap_or_default();
        let grabbed = match grab {
            Grab::Corner(_) | Grab::WarpPoint(_) => {
                self.bent_at(parent, at, matches!(grab, Grab::WarpPoint(_))).unwrap_or(Vec2::ZERO)
            }
            _ => Vec2::ZERO,
        };
        self.xf.drag = Some(Drag {
            grab,
            from: at,
            time: self.pen_time,
            moved: false,
            before: self.snapshot(),
            layer,
            lift: f.lift,
            was,
            start,
            parent,
            full,
            bounds: b,
            distortion,
            grabbed,
        });
        self.changed();
        true
    }

    /// The corner (Perspective) or warp point (Warp) of lifted pixels' bent box under screen
    /// point `at`.
    fn bent_grab(&self, f: &Framed, at: Vec2) -> Option<Grab> {
        let lift = self.sel.lift.as_ref()?;
        let density = self.viewport.density.max(1e-3);
        let full = lift.matrix().then(f.parent);
        let (d, b) = (lift.distortion, lift.bounds);
        let reach = (HANDLE / 2.0 + HIT_PADDING) * density;
        // the nearest handle within reach
        let nearest = |points: Vec<(usize, Vec2)>| {
            points
                .into_iter()
                .filter(|(_, p)| (at.x - p.x).abs() <= reach && (at.y - p.y).abs() <= reach)
                .min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at)))
                .map(|(k, _)| k)
        };
        if self.xf.scaling == ScalingMode::Warp {
            let points = (0..16).map(|k| (k, full.apply(box_point(b, d.perspective.at(d.warp.point(k)))))).collect();
            return nearest(points).map(Grab::WarpPoint);
        }
        // the offsets' order: top left, top right, bottom left, bottom right
        let corners = [(0, 0.0, 0.0), (1, 1.0, 0.0), (2, 0.0, 1.0), (3, 1.0, 1.0)]
            .iter()
            .map(|&(k, u, v)| (k, full.apply(d.place(b, u, v))))
            .collect();
        nearest(corners).map(Grab::Corner)
    }

    /// The press goes on to screen point `at`.
    pub(super) fn transform_to(&mut self, at: Vec2) {
        let density = self.viewport.density.max(1e-3);
        let Some(drag) = self.xf.drag.as_mut() else { return };
        if !drag.moved && at.distance(drag.from) < TAP_SLOP * density {
            return;
        }
        drag.moved = true;
        let drag = drag.clone();
        self.xf.guides.clear();
        self.xf.angle = None;
        if let Grab::Corner(k) | Grab::WarpPoint(k) = drag.grab {
            self.bend(&drag, k, at);
            return;
        }
        let new = self.dragged(&drag, at, density);
        if drag.lift {
            if drag.grab == Grab::Pivot {
                self.sel.pivot = new.pivot;
            }
            if let Some(lift) = self.sel.lift.as_mut() {
                lift.transform = new;
            }
            self.changed();
            return;
        }
        // each move starts again from the project as the press found it
        self.project = drag.before.project.clone();
        self.set_target_transform(drag.layer, &drag.was, &new);
        self.changed();
    }

    /// A corner or warp point of lifted pixels' box dragged to screen point `at`: its offset
    /// moves as far as the finger has on the box (a perspective folding the box flat is refused).
    fn bend(&mut self, drag: &Drag, k: usize, at: Vec2) {
        let warp = matches!(drag.grab, Grab::WarpPoint(_));
        let Some(now) = self.bent_at(drag.parent, at, warp) else { return };
        let delta = now - drag.grabbed;
        let mut d = drag.distortion;
        let slot = if warp { d.warp.offsets.get_mut(k) } else { d.perspective.offsets.get_mut(k) };
        if let Some(o) = slot {
            *o = *o + delta;
        }
        let quad = [0, 1, 3, 2].map(|i| d.perspective.corner(i));
        if !warp && square_to_quad(quad).is_none() {
            return;
        }
        if let Some(lift) = self.sel.lift.as_mut() {
            lift.distortion = d;
        }
        self.changed();
    }

    /// The press ends: a drag becomes one undo step; a tap on the box opens its menu.
    pub(super) fn transform_end(&mut self) {
        let Some(drag) = self.xf.drag.take() else { return };
        self.xf.guides.clear();
        self.xf.angle = None;
        let quick = match (drag.time, self.pen_time) {
            (Some(a), Some(b)) => b - a < TAP_TIME,
            _ => true,
        };
        if !drag.moved {
            let on_gizmo = !matches!(drag.grab, Grab::Move { on_box: false });
            if quick && on_gizmo {
                self.xf.menu = true;
            } else if quick && self.has_selection() {
                // a tap round the box drops what the selection lifted, and lets the selection go
                self.clear_selection();
            }
            self.changed();
            return;
        }
        // lifted pixels wait to be dropped: nothing to record yet
        if drag.lift {
            self.changed();
            return;
        }
        if self.project != drag.before.project {
            self.history.record(drag.before);
            self.merging = None;
        }
        self.changed();
    }

    /// The press is called off: the layer goes back.
    pub(super) fn transform_cancel(&mut self) {
        if let Some(drag) = self.xf.drag.take() {
            if drag.lift {
                if let Some(lift) = self.sel.lift.as_mut() {
                    lift.transform = drag.was;
                    lift.distortion = drag.distortion;
                }
                self.xf.guides.clear();
                self.xf.angle = None;
                self.changed();
                return;
            }
            self.project = drag.before.project;
            self.xf.guides.clear();
            self.xf.angle = None;
            self.changed();
        }
    }

    pub(super) fn transform_pressing(&self) -> bool {
        self.xf.drag.is_some()
    }

    /// The transform the press makes of the layer at screen point `at`.
    fn dragged(&mut self, drag: &Drag, at: Vec2, density: f32) -> Transform {
        let start = drag.start;
        let from_parent = drag.parent.inverse().unwrap_or(Affine::IDENTITY);
        let reach = SNAP_DISTANCE * density;
        let targets = if self.xf.snapping { self.snap_targets(drag.layer) } else { Targets::default() };
        let pivot = start.pivot_point();
        let pivot_screen = drag.full.apply(pivot);
        match drag.grab {
            Grab::Move { .. } => {
                let mut shift = at - drag.from;
                if self.xf.snapping {
                    let corners: Vec<Vec2> =
                        (0..4).map(|i| drag.full.apply(handle_point(drag.bounds, i)) + shift).collect();
                    let [x0, y0, x1, y1] = aabb(&corners);
                    let xs = [x0, (x0 + x1) / 2.0, x1];
                    let ys = [y0, (y0 + y1) / 2.0, y1];
                    let across = Targets::nearest(&targets.xs, &xs, reach);
                    let down = Targets::nearest(&targets.ys, &ys, reach);
                    let (dx, dy) = (across.map_or(0.0, |s| s.0), down.map_or(0.0, |s| s.0));
                    shift = shift + Vec2::new(dx, dy);
                    if let Some((d, t, i)) = across {
                        let x = xs.get(i).copied().unwrap_or(0.0) + d;
                        self.xf.guides.push(guide_x(x, t, (y0 + dy, y1 + dy)));
                    }
                    if let Some((d, t, i)) = down {
                        let y = ys.get(i).copied().unwrap_or(0.0) + d;
                        self.xf.guides.push(guide_y(y, t, (x0 + dx, x1 + dx)));
                    }
                }
                // the shift in the parent's space
                let p = from_parent.apply(pivot_screen + shift);
                Transform { position: p, ..start }
            }
            Grab::Rotate => {
                let a0 = (drag.from - pivot_screen).y.atan2((drag.from - pivot_screen).x);
                let a1 = (at - pivot_screen).y.atan2((at - pivot_screen).x);
                // a mirrored view turns the other way
                let sign = if drag.parent.determinant() < 0.0 { -1.0 } else { 1.0 };
                let mut r = start.rotation + sign * wrapped(a1 - a0);
                if self.xf.snapping {
                    let snapped = (r / TURN_STEP).round() * TURN_STEP;
                    if (r - snapped).abs() <= TURN_SNAP {
                        r = snapped;
                    }
                }
                self.xf.angle = Some(r.to_degrees());
                Transform { rotation: r, ..start }
            }
            Grab::Pivot => {
                let mut q = at;
                if self.xf.snapping {
                    let mut targets = targets;
                    let corners: Vec<Vec2> = (0..4).map(|i| drag.full.apply(handle_point(drag.bounds, i))).collect();
                    targets.add_box(aabb(&corners));
                    if let Some((d, t, _)) = Targets::nearest(&targets.xs, &[q.x], reach) {
                        q.x += d;
                        self.xf.guides.push(guide_x(q.x, t, (q.y, q.y)));
                    }
                    if let Some((d, t, _)) = Targets::nearest(&targets.ys, &[q.y], reach) {
                        q.y += d;
                        self.xf.guides.push(guide_y(q.y, t, (q.x, q.x)));
                    }
                }
                let Some(inv) = drag.full.inverse() else { return start };
                Transform { auto_pivot: false, ..start.with_pivot(inv.apply(q)) }
            }
            Grab::Handle(i) => self.scaled(drag, i, at, &targets, reach),
            Grab::Corner(_) | Grab::WarpPoint(_) => start,
        }
    }

    /// The transform a drag of handle `i` to `at` makes: scaled about the pivot.
    fn scaled(&mut self, drag: &Drag, i: usize, at: Vec2, targets: &Targets, reach: f32) -> Transform {
        let start = drag.start;
        let anchor = drag.full.apply(start.pivot_point());
        let handle = drag.full.apply(handle_point(drag.bounds, i));
        let mut finger = handle + (at - drag.from);
        if self.xf.snapping {
            if let Some((d, t, _)) = Targets::nearest(&targets.xs, &[finger.x], reach) {
                finger.x += d;
                self.xf.guides.push(guide_x(finger.x, t, (finger.y, finger.y)));
            }
            if let Some((d, t, _)) = Targets::nearest(&targets.ys, &[finger.y], reach) {
                finger.y += d;
                self.xf.guides.push(guide_y(finger.y, t, (finger.x, finger.x)));
            }
        }
        let edge = i >= 4;
        match self.xf.scaling {
            ScalingMode::Uniform | ScalingMode::Perspective | ScalingMode::Warp => {
                let along = handle - anchor;
                let len2 = along.dot(along);
                if len2 <= 1e-6 {
                    return start;
                }
                let k = ((finger - anchor).dot(along) / len2).max(1e-3);
                Transform { scale: Vec2::new(start.scale.x * k, start.scale.y * k), ..start }
            }
            ScalingMode::Freeform => {
                // the layer's own axes on the screen
                let l = drag.full;
                let (ax, ay) = (
                    Vec2::new(l.a, l.b).normalized_or(Vec2::new(1.0, 0.0)),
                    Vec2::new(l.c, l.d).normalized_or(Vec2::new(0.0, 1.0)),
                );
                let (h, f) = (handle - anchor, finger - anchor);
                let factor = |axis: Vec2, other: Vec2| {
                    let den = h.dot(axis);
                    if den.abs() < h.dot(other).abs() / 200.0 || den.abs() < 1e-6 { 1.0 } else { f.dot(axis) / den }
                };
                let (mut kx, mut ky) = (factor(ax, ay), factor(ay, ax));
                if edge {
                    if i == 4 || i == 6 {
                        kx = 1.0;
                    } else {
                        ky = 1.0;
                    }
                }
                let keep = |s: f32, k: f32| {
                    let v = s * k;
                    if v.abs() < tooncraft_engine::transform::MIN_SCALE {
                        tooncraft_engine::transform::MIN_SCALE.copysign(v)
                    } else {
                        v
                    }
                };
                Transform { scale: Vec2::new(keep(start.scale.x, kx), keep(start.scale.y, ky)), ..start }
            }
        }
    }

    /// The boxes snapping pulls to (screen units): the canvas's and every other visible layer's
    /// on the frame.
    fn snap_targets(&mut self, except: Id) -> Targets {
        let mut t = Targets::default();
        let screen = self.view.to_screen();
        let (w, h) = self.canvas_size();
        let page: Vec<Vec2> = [(0.0, 0.0), (w as f32, 0.0), (w as f32, h as f32), (0.0, h as f32)]
            .iter()
            .map(|&(x, y)| screen.apply(Vec2::new(x, y)))
            .collect();
        t.add_box(aabb(&page));
        let frame = self.frame;
        let fx = self.effects_enabled;
        let Some(clip) = self.project.scenes.get(self.scene) else { return t };
        let mut boxes = Vec::new();
        for row in clip.layers.iter().filter(|r| r.visible) {
            let Some(d) = row.drawing_at(frame).and_then(|i| row.drawings.get(i)) else { continue };
            let local = i64::from(frame) - i64::from(d.start);
            for l in d.layers.iter().filter(|l| l.visible && l.id != except) {
                let r = content_bounds(&mut self.xf.bounds, l);
                if r.is_empty() {
                    continue;
                }
                let m = row.world_of(l, frame, local, clip.fps, fx).then(screen);
                let b = mapped_bounds(m, r);
                boxes.push([b.x0 as f32, b.y0 as f32, b.x1 as f32, b.y1 as f32]);
            }
        }
        for b in boxes {
            t.add_box(b);
        }
        t
    }

    // ---- changing the transform ----

    /// Writes `new` over the layer `layer` of the current drawing (whose transform at the frame
    /// was `was`) through the keyframe rules, part by part: only the parts that changed.
    fn set_target_transform(&mut self, layer: Id, was: &Transform, new: &Transform) {
        let Some(local) = self.local_frame() else { return };
        let (auto, first, easing) =
            (self.auto_keys && self.keyframe_mode, self.first_frame_key, self.default_easing.clone());
        let Some(l) = self.current_drawing_mut().and_then(|d| d.layers.iter_mut().find(|l| l.id == layer)) else {
            return;
        };
        if new.pivot != was.pivot || new.auto_pivot != was.auto_pivot {
            // the pivot is never keyed
            l.transform.pivot = new.pivot;
            l.transform.auto_pivot = new.auto_pivot;
        }
        let rule = Rule { local, auto, first, easing: &easing };
        if new.position != was.position {
            rule.position(l, new.position);
        }
        if new.rotation != was.rotation {
            rule.float(l, keyframes::ROTATION, new.rotation, |t, v| t.rotation = v);
        }
        if new.scale.x != was.scale.x {
            rule.float(l, keyframes::SCALE_X, new.scale.x, |t, v| t.scale.x = v);
        }
        if new.scale.y != was.scale.y {
            rule.float(l, keyframes::SCALE_Y, new.scale.y, |t, v| t.scale.y = v);
        }
    }

    /// The Transform card's values for the selected layer at the current frame (none on an empty
    /// frame).
    pub fn transform_values(&self) -> Option<TransformValues> {
        let d = self.current_drawing()?;
        let l = d.layers.get(self.selected_drawing_layer())?;
        let t = l.transform.tweened(&l.keyframes, self.local_frame()?);
        let deg = t.rotation.to_degrees();
        let texts = vec![
            number_text(t.position.x, 1),
            number_text(t.position.y, 1),
            format!("{}°", number_text(deg, 1)),
            number_text(t.scale.x, 2),
            number_text(t.scale.y, 2),
        ];
        Some(TransformValues {
            x: t.position.x,
            y: t.position.y,
            rotation: deg,
            scale_x: t.scale.x,
            scale_y: t.scale.y,
            texts,
        })
    }

    /// Sets one of the Transform card's fields (degrees for the turn). One undo step.
    pub fn set_transform_field(&mut self, field: TransformField, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        let Some(local) = self.local_frame() else { return false };
        let i = self.selected_drawing_layer();
        let Some(l) = self.current_drawing().and_then(|d| d.layers.get(i)) else { return false };
        let (id, was) = (l.id, l.transform.tweened(&l.keyframes, local));
        let mut new = was;
        match field {
            TransformField::X => new.position.x = value,
            TransformField::Y => new.position.y = value,
            TransformField::Rotation => new.rotation = value.to_radians(),
            TransformField::ScaleX => new.scale.x = value,
            TransformField::ScaleY => new.scale.y = value,
        }
        if new == was {
            return false;
        }
        self.step(|e| {
            let before = e.project.clone();
            e.set_target_transform(id, &was, &new);
            e.project != before
        })
    }

    /// Flips the selected layer across (or up and down) about its pivot: its scale that way turned
    /// round. One undo step.
    pub fn flip_layer(&mut self, horizontally: bool) -> bool {
        if self.lift_target().is_some() {
            // lifted pixels flip about their box's middle (their temporary pivot while it is on)
            let temporary = self.sel.temporary_pivot.then_some(self.sel.pivot).flatten();
            let Some(lift) = self.ensure_lift() else { return false };
            let about = temporary.unwrap_or(lift.middle());
            let mut t = lift.transform.with_pivot(about);
            if horizontally {
                t.scale.x = -t.scale.x;
            } else {
                t.scale.y = -t.scale.y;
            }
            if let Some(lift) = self.sel.lift.as_mut() {
                lift.transform = t;
            }
            self.changed();
            return true;
        }
        let Some(index) = self.transform_target() else { return false };
        let Some(local) = self.local_frame() else { return false };
        let Some((_, pivot)) = self.target_box(index) else { return false };
        let Some(l) = self.current_drawing().and_then(|d| d.layers.get(index)) else { return false };
        let id = l.id;
        let was = Transform { pivot: Some(pivot), ..l.transform.tweened(&l.keyframes, local) };
        let had_pivot = l.transform.pivot.is_some();
        let mut new = was;
        if horizontally {
            new.scale.x = -new.scale.x;
        } else {
            new.scale.y = -new.scale.y;
        }
        self.step(|e| {
            if !had_pivot
                && let Some(l) = e.current_drawing_mut().and_then(|d| d.layers.iter_mut().find(|l| l.id == id))
            {
                l.transform = l.transform.with_pivot(pivot);
            }
            e.set_target_transform(id, &was, &new);
            true
        })
    }

    // ---- the menu ----

    /// The transform menu while it is open: it points at the pivot (or the canvas area's middle
    /// when the pivot is off the screen).
    pub fn transform_menu(&mut self) -> Option<TransformMenu> {
        if !self.xf.menu || self.tool != super::Tool::Pointer {
            return None;
        }
        let gizmo = self.transform_gizmo()?;
        let index = self.transform_target()?;
        let density = self.viewport.density.max(1e-3);
        let f = self.framed()?;
        let vp = self.viewport;
        let [left, top, right, bottom] = vp.insets;
        let centre = GizmoPoint {
            x: (left + (vp.width - left - right) / 2.0) / density,
            y: (top + (vp.height - top - bottom) / 2.0) / density,
        };
        let pivot_point = {
            let p = f.full.apply(f.pivot);
            GizmoPoint { x: p.x / density, y: p.y / density }
        };
        let l = self.current_drawing()?.layers.get(index)?;
        let on_screen = pivot_point.x >= left / density
            && pivot_point.x <= (vp.width - right) / density
            && pivot_point.y >= top / density
            && pivot_point.y <= (vp.height - bottom) / density;
        let anchor = if on_screen { gizmo.pivot.unwrap_or(pivot_point) } else { centre };
        if f.lift {
            let pivot = TransformMenuItem {
                action: TransformAction::ToggleTemporaryPivot,
                label: if self.sel.temporary_pivot { "Disable Pivot" } else { "Enable Pivot" }.to_owned(),
            };
            let duplicate = TransformMenuItem { action: TransformAction::Duplicate, label: "Duplicate".to_owned() };
            return Some(TransformMenu { x: anchor.x, y: anchor.y, groups: vec![vec![pivot], vec![duplicate]] });
        }
        let mut first = vec![TransformMenuItem {
            action: TransformAction::TogglePivotEditing,
            label: if self.xf.pivot_editing { "Disable Pivot Editing" } else { "Enable Pivot Editing" }.to_owned(),
        }];
        let keyed = CHANNELS.iter().any(|c| l.keyframes.channel(c).is_some());
        if !l.is_vector() && (keyed || !l.transform.is_identity()) {
            first.push(TransformMenuItem {
                action: TransformAction::ResetTransform,
                label: "Reset Transform".to_owned(),
            });
        }
        let groups =
            vec![first, vec![TransformMenuItem { action: TransformAction::Duplicate, label: "Duplicate".to_owned() }]];
        Some(TransformMenu { x: anchor.x, y: anchor.y, groups })
    }

    pub fn close_transform_menu(&mut self) {
        if std::mem::replace(&mut self.xf.menu, false) {
            self.changed();
        }
    }

    /// Does what the transform menu's `action` says, and closes the menu.
    pub fn transform_action(&mut self, action: TransformAction) -> bool {
        self.close_transform_menu();
        match action {
            TransformAction::TogglePivotEditing => {
                self.set_pivot_editing(!self.xf.pivot_editing);
                true
            }
            TransformAction::ToggleTemporaryPivot => {
                self.set_temporary_pivot(!self.sel.temporary_pivot);
                true
            }
            TransformAction::ResetTransform => self.reset_transform(),
            TransformAction::Duplicate => {
                let i = self.selected_drawing_layer();
                self.duplicate_drawing_layer(i)
            }
        }
    }

    /// Reset Transform: the selected layer back where its content was drawn, its transform's keys
    /// gone, its pivot following its content again. One undo step.
    pub fn reset_transform(&mut self) -> bool {
        let i = self.selected_drawing_layer();
        self.edit_drawing_layer(i, |l| {
            let before = (l.transform, l.keyframes.clone());
            l.transform = Transform::default();
            l.keyframes.channels.retain(|c| !CHANNELS.contains(&c.id.as_str()));
            l.settle_pivot();
            (l.transform, l.keyframes.clone()) != before
        })
    }
}

/// How an edit of the transform lands: a key at `local` where the property has keys or keyframe
/// mode adds them (`auto`), with the first-frame key `first` asks for; else the plain value.
struct Rule<'a> {
    local: i64,
    auto: bool,
    first: bool,
    easing: &'a tooncraft_engine::easing::Easing,
}

impl Rule<'_> {
    fn keyed(&self, k: &Keyframes, channel: &str) -> bool {
        k.channel(channel).is_some() || self.auto
    }

    fn float(&self, l: &mut DrawingLayer, channel: &str, v: f32, set: impl FnOnce(&mut Transform, f32)) {
        if self.keyed(&l.keyframes, channel) {
            let base = self.first.then(|| value_at(l, channel, 0)).flatten();
            key(&mut l.keyframes, channel, self.local, KeyValue::Float(v), self.easing, base);
        } else {
            set(&mut l.transform, v);
        }
    }

    /// A move: the position channel (keeping a key's motion path handles), or across and down
    /// where only those are keyed, or the plain position.
    fn position(&self, l: &mut DrawingLayer, p: Vec2) {
        let k = &l.keyframes;
        let split = k.channel(keyframes::POSITION).is_none()
            && (k.channel(keyframes::POSITION_X).is_some() || k.channel(keyframes::POSITION_Y).is_some());
        if split {
            self.float(l, keyframes::POSITION_X, p.x, |t, v| t.position.x = v);
            self.float(l, keyframes::POSITION_Y, p.y, |t, v| t.position.y = v);
            return;
        }
        if self.keyed(k, keyframes::POSITION) {
            let (inward, outward) = match value_at(l, keyframes::POSITION, self.local) {
                Some(KeyValue::Point { inward, outward, .. }) => (inward, outward),
                _ => (Vec2::ZERO, Vec2::ZERO),
            };
            let base = self.first.then(|| value_at(l, keyframes::POSITION, 0)).flatten();
            let value = KeyValue::Point { at: p, inward, outward };
            key(&mut l.keyframes, keyframes::POSITION, self.local, value, self.easing, base);
        } else {
            l.transform.position = p;
        }
    }
}

#[cfg(test)]
mod tests {
    use tooncraft_engine::geom::Vec2;
    use tooncraft_engine::keyframes::{POSITION, ROTATION, SCALE_X};
    use tooncraft_engine::project::Project;

    use super::*;
    use crate::editor::{Editor, Tool, Viewport};

    /// An editor on a 200 × 100 canvas shown 1:1 at the screen's top left, with a square painted
    /// at (40..60, 40..60) on frame 1 of a drawing ten frames long.
    fn editor() -> Editor {
        let mut e = Editor::new(Project::new("t", 200, 100, 24));
        e.set_viewport(Viewport { width: 300.0, height: 200.0, density: 1.0, insets: [0.0; 4] });
        e.view = tooncraft_engine::view::View::from_affine(Affine::IDENTITY);
        let black: Vec<u8> = [0, 0, 0, 255].repeat(20 * 20);
        if let Some(l) = e.current_drawing_mut().and_then(|d| d.layers.get_mut(0)) {
            l.pixels.paste(40, 40, 20, 20, &black);
            l.settle_pivot();
        }
        for _ in 0..9 {
            e.extend_drawing();
        }
        e.tap_tool(Tool::Pointer);
        e
    }

    fn layer(e: &Editor) -> &DrawingLayer {
        &e.current_drawing().unwrap().layers[0]
    }

    fn drag(e: &mut Editor, from: Vec2, to: Vec2) {
        assert!(e.stroke_begin(from, 1.0));
        e.stroke_to(from.lerp(to, 0.5), 1.0);
        e.stroke_to(to, 1.0);
        e.stroke_end();
    }

    #[test]
    fn the_gizmo_frames_the_content_with_its_handles_and_pivot() {
        let mut e = editor();
        let g = e.transform_gizmo().unwrap();
        assert_eq!(g.corners[0], GizmoPoint { x: 40.0, y: 40.0 });
        assert_eq!(g.corners[2], GizmoPoint { x: 60.0, y: 60.0 });
        // a 20-unit box: no edge handles, no pivot shown (it sits inside)
        assert_eq!(g.handles.len(), 4);
        assert_eq!(g.pivot, None);
        // the stem leaves the bottom middle (the pivot is the middle), the handle 50 below
        assert_eq!(g.stem, GizmoPoint { x: 50.0, y: 60.0 });
        assert_eq!(g.rotation, GizmoPoint { x: 50.0, y: 110.0 });
        // zoomed in four times: edges and pivot show
        e.view = tooncraft_engine::view::View::from_affine(Affine::scale(4.0));
        let g = e.transform_gizmo().unwrap();
        assert_eq!(g.handles.len(), 8);
        assert_eq!(g.pivot, Some(GizmoPoint { x: 200.0, y: 200.0 }));
        // no gizmo for another tool
        e.tap_tool(Tool::Brush);
        assert!(e.transform_gizmo().is_none());
    }

    #[test]
    fn dragging_the_box_moves_the_layer_in_one_undo_step_and_snaps_to_the_canvas() {
        let mut e = editor();
        e.set_transform_snapping(false);
        drag(&mut e, Vec2::new(50.0, 50.0), Vec2::new(80.0, 45.0));
        let t = layer(&e).transform;
        assert_eq!(t.position, Vec2::new(80.0, 45.0));
        assert_eq!(t.pivot, Some(Vec2::new(50.0, 50.0)));
        assert!(layer(&e).keyframes.channels.is_empty());
        e.undo();
        assert_eq!(layer(&e).transform.position, Vec2::new(50.0, 50.0));
        // snapping: the box's left edge (40 + 57 = 97) pulls to the canvas's middle (100)
        e.set_transform_snapping(true);
        drag(&mut e, Vec2::new(50.0, 50.0), Vec2::new(107.0, 50.0));
        assert_eq!(layer(&e).transform.position, Vec2::new(110.0, 50.0));
    }

    #[test]
    fn handles_scale_and_the_rotation_handle_turns_about_the_pivot() {
        let mut e = editor();
        e.set_transform_snapping(false);
        // the bottom right corner (60, 60) dragged to (70, 70): twice as large, both ways
        drag(&mut e, Vec2::new(60.0, 60.0), Vec2::new(70.0, 70.0));
        let t = layer(&e).transform;
        assert!((t.scale.x - 2.0).abs() < 1e-4 && (t.scale.y - 2.0).abs() < 1e-4, "{t:?}");
        assert_eq!(t.position, Vec2::new(50.0, 50.0));
        e.undo();
        // freeform: the corner to (70, 55) doubles across and halves down
        assert!(e.set_scaling_mode(ScalingMode::Freeform));
        drag(&mut e, Vec2::new(60.0, 60.0), Vec2::new(70.0, 55.0));
        let t = layer(&e).transform;
        assert!((t.scale.x - 2.0).abs() < 1e-4 && (t.scale.y - 0.5).abs() < 1e-4, "{t:?}");
        e.undo();
        // the rotation handle (50, 110) round to (-10, 50): a quarter turn clockwise
        drag(&mut e, Vec2::new(50.0, 110.0), Vec2::new(-10.0, 50.0));
        let r = layer(&e).transform.rotation;
        assert!((r - std::f32::consts::FRAC_PI_2).abs() < 1e-4, "{r}");
        // with snapping, nearly an eighth of a turn becomes one
        e.undo();
        e.set_transform_snapping(true);
        let a = std::f32::consts::FRAC_PI_4 + 0.05;
        drag(&mut e, Vec2::new(50.0, 110.0), Vec2::new(50.0 - 60.0 * a.sin(), 50.0 + 60.0 * a.cos()));
        assert!((layer(&e).transform.rotation - std::f32::consts::FRAC_PI_4).abs() < 1e-5);
    }

    #[test]
    fn a_tap_opens_the_menu_and_reset_puts_the_layer_back() {
        let mut e = editor();
        assert!(e.stroke_begin(Vec2::new(50.0, 50.0), 1.0));
        e.stroke_end();
        let menu = e.transform_menu().unwrap();
        let labels: Vec<&str> = menu.groups.iter().flatten().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["Enable Pivot Editing", "Duplicate"]);
        assert!(e.transform_action(TransformAction::TogglePivotEditing));
        assert!(e.pivot_editing() && e.transform_menu().is_none());
        // turned by the card, then reset
        assert!(e.set_transform_field(TransformField::Rotation, 30.0));
        assert!((layer(&e).transform.rotation - 30f32.to_radians()).abs() < 1e-6);
        assert_eq!(e.transform_values().unwrap().texts[2], "30°");
        assert!(e.reset_transform());
        assert!(layer(&e).transform.is_identity());
        assert_eq!(layer(&e).transform.pivot, Some(Vec2::new(50.0, 50.0)));
    }

    #[test]
    fn in_keyframe_mode_changes_key_with_a_first_frame_key() {
        let mut e = editor();
        e.set_transform_snapping(false);
        e.set_keyframe_mode(true);
        e.go_to_frame(5);
        drag(&mut e, Vec2::new(50.0, 50.0), Vec2::new(90.0, 50.0));
        let l = layer(&e);
        assert_eq!(l.transform.position, Vec2::new(50.0, 50.0));
        let pos = l.keyframes.channel(POSITION).unwrap();
        assert_eq!(pos.keys.iter().map(|k| k.frame).collect::<Vec<_>>(), [0, 4]);
        assert_eq!(pos.point_at(2), Some(Vec2::new(70.0, 50.0)));
        // the card's rotation keys too; its value at frame 5
        assert!(e.set_transform_field(TransformField::Rotation, 90.0));
        assert!(layer(&e).keyframes.channel(ROTATION).is_some());
        // out of keyframe mode, a keyed property still keys; an unkeyed one changes plainly
        e.set_keyframe_mode(false);
        e.go_to_frame(8);
        assert!(e.set_transform_field(TransformField::X, 10.0));
        assert_eq!(layer(&e).keyframes.channel(POSITION).unwrap().keys.len(), 3);
        assert!(e.set_transform_field(TransformField::ScaleX, 2.0));
        assert!(layer(&e).keyframes.channel(SCALE_X).is_none());
        assert_eq!(layer(&e).transform.scale.x, 2.0);
    }

    #[test]
    fn strokes_on_a_moved_layer_land_in_its_own_pixels() {
        let mut e = editor();
        e.set_transform_snapping(false);
        drag(&mut e, Vec2::new(50.0, 50.0), Vec2::new(150.0, 50.0));
        e.tap_tool(Tool::Brush);
        // a dot at the canvas's (150, 80) lands at the layer's (50, 80)
        assert!(e.stroke_begin(Vec2::new(150.0, 80.0), 1.0));
        e.stroke_end();
        let l = layer(&e);
        assert!(l.pixels.pixel(50, 80)[3] > 0);
        assert_eq!(l.pixels.pixel(150, 80)[3], 0);
        // the pipette finds the square where it shows, and the paper where it was
        assert_eq!(e.sample(Vec2::new(150.0, 50.0)), Some(tooncraft_engine::colour::Rgba::BLACK));
        assert_eq!(e.sample(Vec2::new(50.0, 50.0)), Some(tooncraft_engine::colour::Rgba::WHITE));
        let frame = e.frame_layers();
        assert_eq!(frame.leaves().last().unwrap().transform, [1.0, 0.0, 0.0, 1.0, 100.0, 0.0]);
    }

    #[test]
    fn flips_turn_the_scale_round_about_the_pivot() {
        let mut e = editor();
        assert!(e.flip_layer(true));
        let t = layer(&e).transform;
        assert_eq!(t.scale, Vec2::new(-1.0, 1.0));
        assert_eq!(t.matrix().apply(Vec2::new(40.0, 45.0)), Vec2::new(60.0, 45.0));
        assert!(e.flip_layer(false));
        assert_eq!(layer(&e).transform.scale, Vec2::new(-1.0, -1.0));
    }

    #[test]
    fn numbers_show_as_the_card_shows_them() {
        assert_eq!(number_text(656.0, 1), "656");
        assert_eq!(number_text(626.5, 1), "626.5");
        assert_eq!(number_text(1.0, 2), "1");
        assert_eq!(number_text(-0.0001, 1), "0");
        assert_eq!(number_text(0.126, 2), "0.13");
    }
}
