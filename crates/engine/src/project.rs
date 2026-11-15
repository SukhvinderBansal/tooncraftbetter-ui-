//! The document: a project of scenes; a scene (a clip) of animation layers over a paper colour; an
//! animation layer of drawings placed along the frames; a drawing of its own stack of drawing
//! layers, each a picture.
//!
//! Frames are numbered from 1. A drawing shows from its `start` frame for `length` frames.

use crate::blending::{self, Blend};
use crate::colour::Rgba;
use crate::effects::Effect;
use crate::geom::{Affine, Vec2};
use crate::groups::{self, Group, Nested};
use crate::keyframes::{Keyframes, OPACITY, POSITION_X, POSITION_Y, ROTATION, SCALE_X, SCALE_Y};
use crate::mask::Masking;
use crate::projfile::FileIds;
use crate::raster::Raster;
use crate::transform::{Parent, Transform, parents_at};
use crate::vector::VectorArt;

/// Ids are unique within a project.
pub type Id = u64;

/// The project's sizes and rates, kept within what the app allows.
pub const MIN_SIDE: u32 = 1;
pub const MAX_SIDE: u32 = 4096;
pub const MIN_FPS: u32 = 1;
pub const MAX_FPS: u32 = 60;
pub const DEFAULT_FPS: u32 = 24;
pub const DEFAULT_SIZE: (u32, u32) = (1920, 1080);

/// One layer of a drawing: a picture, or vector shapes (drawn into the picture for showing).
#[derive(Clone, Debug, PartialEq)]
pub struct DrawingLayer {
    pub id: Id,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    /// 0..1.
    pub opacity: f32,
    /// The fill tool finds its areas on this layer (one at most in a drawing).
    pub fill_reference: bool,
    /// The picture: what is painted, or a vector layer's shapes as drawn.
    pub pixels: Raster,
    /// A vector layer's shapes; none for a pixel layer.
    pub vector: Option<VectorArt>,
    /// Its properties' keyframes, at frames counted from 0 at its drawing's first frame.
    pub keyframes: Keyframes,
    /// Its effects, run first to last.
    pub effects: Vec<Effect>,
    /// Where its content shows (its plain values; keys in `keyframes` override them).
    pub transform: Transform,
    /// The groups it is in within its drawing, outermost first: their transforms and keys (kept
    /// from the list by `Drawing::settle_groups`).
    pub groups: Vec<Parent>,
    /// Masked by the layer under it, or used as a mask.
    pub masking: Masking,
    /// How it meets what is under it (Normal; a vector layer or a group can be Pass Through).
    pub blend: Blend,
    /// A group of the layers right after it that are deeper (it has no picture of its own).
    pub group: Option<Group>,
    /// 0 at the drawing's top level, one more inside each group.
    pub depth: usize,
}

impl Nested for DrawingLayer {
    fn depth(&self) -> usize {
        self.depth
    }
    fn set_depth(&mut self, depth: usize) {
        self.depth = depth;
    }
    fn is_group(&self) -> bool {
        self.group.is_some()
    }
    fn is_collapsed(&self) -> bool {
        self.group.is_some_and(|g| g.collapsed)
    }
}

impl Nested for AnimationLayer {
    fn depth(&self) -> usize {
        self.depth
    }
    fn set_depth(&mut self, depth: usize) {
        self.depth = depth;
    }
    fn is_group(&self) -> bool {
        self.group.is_some()
    }
    fn is_collapsed(&self) -> bool {
        self.group.is_some_and(|g| g.collapsed)
    }
}

/// Each entry's groups' transforms and keys, outermost first, from where it sits in `list`.
fn parents_in<T: Nested>(list: &[T], place: impl Fn(&T) -> Parent) -> Vec<Vec<Parent>> {
    (0..list.len())
        .map(|i| groups::ancestors(list, i).into_iter().filter_map(|g| list.get(g)).map(&place).collect())
        .collect()
}

impl DrawingLayer {
    pub fn is_vector(&self) -> bool {
        self.vector.is_some()
    }

    pub fn is_group(&self) -> bool {
        self.group.is_some()
    }

    /// Its opacity at `local` (frames from its drawing's first): its keys', where it has any.
    pub fn opacity_at(&self, local: i64) -> f32 {
        self.keyframes.float_at(OPACITY, local).unwrap_or(self.opacity).clamp(0.0, 1.0)
    }

    /// Its transform at `local` (frames from its drawing's first): its keys' values over its plain
    /// ones, then (with `modifiers`, while effects show) its Noise and Spin effects, in order; `fps`
    /// is the scene's rate.
    pub fn transform_at(&self, local: i64, fps: u32, modifiers: bool) -> Transform {
        let mut t = self.transform.tweened(&self.keyframes, local);
        if modifiers && self.effects.iter().any(|e| e.visible) {
            let m = |channel: &str, v: f32| crate::effects::modifiers::modified(&self.effects, channel, v, local, fps);
            t.position = Vec2::new(m(POSITION_X, t.position.x), m(POSITION_Y, t.position.y));
            t.rotation = m(ROTATION, t.rotation);
            t.scale = Vec2::new(m(SCALE_X, t.scale.x), m(SCALE_Y, t.scale.y));
        }
        t
    }

    /// The map from its content to its drawing's space (the canvas, unless its row is in a group)
    /// at `local`: its own transform, then its groups'.
    pub fn matrix_at(&self, local: i64, fps: u32, modifiers: bool) -> Affine {
        self.transform_at(local, fps, modifiers).matrix().then(parents_at(&self.groups, local))
    }

    /// The middle of what it shows (its own coordinates), none when it is empty.
    pub fn content_centre(&self) -> Option<Vec2> {
        let r = match &self.vector {
            Some(art) => art.bounds(),
            None => self.pixels.painted_bounds(),
        };
        (!r.is_empty()).then(|| Vec2::new((r.x0 + r.x1) as f32 / 2.0, (r.y0 + r.y1) as f32 / 2.0))
    }

    /// Keeps the pivot on the middle of its content while it follows it and no transform keys are
    /// kept, moving the position so nothing shows moved. Whether it changed.
    pub fn settle_pivot(&mut self) -> bool {
        if !self.transform.auto_pivot || crate::transform::has_keys(&self.keyframes) {
            return false;
        }
        let Some(centre) = self.content_centre() else { return false };
        if self.transform.pivot == Some(centre) {
            return false;
        }
        self.transform = self.transform.with_pivot(centre);
        true
    }

    /// A vector layer's picture drawn again from its shapes.
    pub fn redraw(&mut self) {
        if let Some(art) = &self.vector {
            self.pixels = art.render(self.pixels.width(), self.pixels.height());
        }
    }

    /// Whether nothing is drawn on it (a group: always).
    pub fn is_clear(&self) -> bool {
        match &self.vector {
            Some(art) => art.is_empty(),
            None => self.pixels.is_clear(),
        }
    }

    /// Its transform and keys, as a group passes them on.
    pub fn as_parent(&self) -> Parent {
        Parent { transform: self.transform, keyframes: self.keyframes.clone() }
    }
}

/// One drawing on an animation layer, showing from `start` for `length` frames.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    pub id: Id,
    pub start: u32,
    pub length: u32,
    /// Its own layers, the top one first.
    pub layers: Vec<DrawingLayer>,
}

impl Drawing {
    /// The last frame it shows on.
    pub fn end(&self) -> u32 {
        self.start.saturating_add(self.length.max(1) - 1)
    }

    pub fn covers(&self, frame: u32) -> bool {
        self.start <= frame && frame <= self.end()
    }

    /// Whether nothing is drawn on any of its layers.
    pub fn is_clear(&self) -> bool {
        self.layers.iter().all(DrawingLayer::is_clear)
    }

    /// Moves layer `from` (counted from the top) to place `to` (counted once it has moved); whether
    /// it moved.
    pub fn move_layer(&mut self, from: usize, to: usize) -> bool {
        move_item(&mut self.layers, from, to)
    }

    /// Keeps each layer's groups' transforms (`DrawingLayer::groups`) as the list has them.
    pub fn settle_groups(&mut self) {
        groups::normalise(&mut self.layers);
        let parents = parents_in(&self.layers, DrawingLayer::as_parent);
        for (l, p) in self.layers.iter_mut().zip(parents) {
            l.groups = p;
        }
    }
}

/// A row of the timeline: drawings placed along the frames, in order, never overlapping.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimationLayer {
    pub id: Id,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    /// Shows its neighbouring drawings faintly while another layer is selected.
    pub onion_skin: bool,
    /// 0..1, over every drawing on it.
    pub opacity: f32,
    /// The fill tool finds its areas on this row (one at most in a scene).
    pub fill_reference: bool,
    pub drawings: Vec<Drawing>,
    /// Its effects, run first to last over everything on it.
    pub effects: Vec<Effect>,
    /// The groups it is in, outermost first: their transforms and keys (kept from the list by
    /// `Clip::settle_groups`).
    pub groups: Vec<Parent>,
    /// Masked by the row under it, or used as a mask.
    pub masking: Masking,
    /// How it meets what is under it: Pass Through (its layers each with their own, at full
    /// opacity), or laid together first with a mode of its own.
    pub blend: Blend,
    /// A group of the rows right after it that are deeper (it has no drawings of its own).
    pub group: Option<Group>,
    /// 0 at the scene's top level, one more inside each group.
    pub depth: usize,
    /// A group's transform and keys, which it passes on to the rows in it (at frames from the
    /// scene's first, counted from 0).
    pub transform: Transform,
    pub keyframes: Keyframes,
}

impl AnimationLayer {
    pub fn is_group(&self) -> bool {
        self.group.is_some()
    }

    /// Whether it shows at scene frame `frame` (from 1): a group only within its frames.
    pub fn shows_on(&self, frame: u32) -> bool {
        self.group.is_none_or(|g| g.start.is_none_or(|s| frame >= s) && g.end.is_none_or(|e| frame <= e))
    }

    /// Its opacity at scene frame `frame` (from 1): a group's keys', where it has any.
    pub fn opacity_at(&self, frame: u32) -> f32 {
        self.keyframes.float_at(OPACITY, i64::from(frame) - 1).unwrap_or(self.opacity).clamp(0.0, 1.0)
    }

    /// The map from drawing layer `layer`'s content to the canvas at scene frame `frame` (from 1),
    /// `local` frames into its drawing: the layer's own, then its row's groups'.
    pub fn world_of(&self, layer: &DrawingLayer, frame: u32, local: i64, fps: u32, modifiers: bool) -> Affine {
        let m = layer.matrix_at(local, fps, modifiers);
        if self.groups.is_empty() { m } else { m.then(parents_at(&self.groups, i64::from(frame) - 1)) }
    }
}

/// A scene: its own timeline of animation layers over a paper colour.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub id: Id,
    pub name: String,
    pub fps: u32,
    /// The timeline's rows, the top one first.
    pub layers: Vec<AnimationLayer>,
    /// The "Background" row: the paper's colour, and whether it shows.
    pub background: Rgba,
    pub background_visible: bool,
    /// The frame (from 1) the project's thumbnail shows of it.
    pub thumbnail_frame: u32,
}

impl Clip {
    /// The number of frames: up to the last frame any drawing shows on, at least one.
    pub fn length(&self) -> u32 {
        self.layers.iter().flat_map(|l| l.drawings.iter().map(Drawing::end)).max().unwrap_or(1).max(1)
    }

    /// Moves row `from` (counted from the top) to place `to` (counted once it has moved), with its
    /// drawings; whether it moved.
    pub fn move_row(&mut self, from: usize, to: usize) -> bool {
        move_item(&mut self.layers, from, to)
    }

    /// Keeps each row's groups' transforms, and each drawing layer's, as the lists have them.
    pub fn settle_groups(&mut self) {
        groups::normalise(&mut self.layers);
        let place = |r: &AnimationLayer| Parent { transform: r.transform, keyframes: r.keyframes.clone() };
        let parents = parents_in(&self.layers, place);
        for (r, p) in self.layers.iter_mut().zip(parents) {
            r.groups = p;
            for d in &mut r.drawings {
                d.settle_groups();
            }
        }
    }
}

/// Moves the item at `from` in `list` to `to`, its place once moved; whether it moved (not when
/// they are the same or either is outside the list).
pub fn move_item<T>(list: &mut Vec<T>, from: usize, to: usize) -> bool {
    if from == to || from >= list.len() || to >= list.len() {
        return false;
    }
    let item = list.remove(from);
    list.insert(to, item);
    true
}

/// A project: its name, canvas size and scenes.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub scenes: Vec<Clip>,
    /// Its own UUID and those its objects have in its file.
    pub file: FileIds,
    next_id: Id,
}

impl Project {
    /// A new project as the app makes one: "Scene 1" holding "Layer 1" with one empty drawing at
    /// frame 1, over a white paper.
    pub fn new(name: &str, width: u32, height: u32, fps: u32) -> Project {
        let mut p = Project::blank(name, width, height);
        let scene = p.new_scene("Scene 1", fps);
        p.scenes.push(scene);
        p
    }

    /// A project with no scenes yet (to fill, as reading a file does).
    pub fn blank(name: &str, width: u32, height: u32) -> Project {
        Project {
            name: name.to_owned(),
            width: width.clamp(MIN_SIDE, MAX_SIDE),
            height: height.clamp(MIN_SIDE, MAX_SIDE),
            scenes: Vec::new(),
            file: FileIds::new(),
            next_id: 1,
        }
    }

    /// A new id, unique in this project.
    pub fn new_id(&mut self) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// A new scene with one layer holding one empty drawing at frame 1.
    pub fn new_scene(&mut self, name: &str, fps: u32) -> Clip {
        let layer = self.new_animation_layer("Layer 1");
        Clip {
            id: self.new_id(),
            name: name.to_owned(),
            fps: fps.clamp(MIN_FPS, MAX_FPS),
            layers: vec![layer],
            background: Rgba::WHITE,
            background_visible: true,
            thumbnail_frame: 1,
        }
    }

    /// A new animation layer with one empty drawing at frame 1.
    pub fn new_animation_layer(&mut self, name: &str) -> AnimationLayer {
        let drawing = self.new_drawing(1, 1);
        AnimationLayer {
            id: self.new_id(),
            name: name.to_owned(),
            visible: true,
            locked: false,
            onion_skin: false,
            opacity: 1.0,
            fill_reference: false,
            drawings: vec![drawing],
            effects: Vec::new(),
            groups: Vec::new(),
            masking: Masking::default(),
            blend: Blend::PassThrough,
            group: None,
            depth: 0,
            transform: Transform::default(),
            keyframes: Keyframes::default(),
        }
    }

    /// A new empty group of rows (Pass Through, open).
    pub fn new_row_group(&mut self, name: &str) -> AnimationLayer {
        let mut g = self.new_animation_layer(name);
        g.drawings.clear();
        g.group = Some(Group::default());
        g
    }

    /// A new empty drawing with one pixel layer.
    pub fn new_drawing(&mut self, start: u32, length: u32) -> Drawing {
        let layer = self.new_drawing_layer("Layer 1");
        Drawing { id: self.new_id(), start: start.max(1), length: length.max(1), layers: vec![layer] }
    }

    /// A new clear pixel layer the canvas's size.
    pub fn new_drawing_layer(&mut self, name: &str) -> DrawingLayer {
        DrawingLayer {
            id: self.new_id(),
            name: name.to_owned(),
            visible: true,
            locked: false,
            opacity: 1.0,
            fill_reference: false,
            pixels: Raster::new(self.width, self.height),
            vector: None,
            keyframes: Keyframes::default(),
            effects: Vec::new(),
            transform: Transform::default(),
            groups: Vec::new(),
            masking: Masking::default(),
            blend: blending::NORMAL,
            group: None,
            depth: 0,
        }
    }

    /// A new empty group of layers (Pass Through, open).
    pub fn new_layer_group(&mut self, name: &str) -> DrawingLayer {
        DrawingLayer { group: Some(Group::default()), blend: Blend::PassThrough, ..self.new_drawing_layer(name) }
    }

    /// A new empty vector layer.
    pub fn new_vector_layer(&mut self, name: &str) -> DrawingLayer {
        DrawingLayer { vector: Some(VectorArt::default()), ..self.new_drawing_layer(name) }
    }

    /// A copy of `drawing` with new ids (its pictures shared until either changes).
    pub fn copy_drawing(&mut self, drawing: &Drawing) -> Drawing {
        let mut copy = drawing.clone();
        copy.id = self.new_id();
        for layer in &mut copy.layers {
            layer.id = self.new_id();
            self.renew_effects(&mut layer.effects);
        }
        copy
    }

    /// Gives copied effects new ids.
    pub fn renew_effects(&mut self, effects: &mut [Effect]) {
        for e in effects {
            e.id = self.new_id();
        }
    }

    /// A name like `base` + " N" not yet used by any of `taken`: the lowest N from 1.
    pub fn free_name<'a>(base: &str, taken: impl Iterator<Item = &'a str> + Clone) -> String {
        (1..10_000)
            .map(|n| format!("{base} {n}"))
            .find(|name| !taken.clone().any(|t| t == name))
            .unwrap_or_else(|| base.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_project_has_one_scene_one_layer_and_one_drawing() {
        let p = Project::new("Unnamed", 1920, 1080, 24);
        assert_eq!(p.scenes.len(), 1);
        let clip = &p.scenes[0];
        assert_eq!((clip.name.as_str(), clip.fps, clip.length()), ("Scene 1", 24, 1));
        assert_eq!(clip.layers.len(), 1);
        assert_eq!(clip.layers[0].name, "Layer 1");
        let d = &clip.layers[0].drawings[0];
        assert_eq!((d.start, d.length, d.end()), (1, 1, 1));
        assert_eq!(d.layers[0].pixels.width(), 1920);
        assert!(d.is_clear());
        assert_eq!(clip.background, Rgba::WHITE);
    }

    #[test]
    fn sizes_and_rates_are_kept_in_range_and_ids_unique() {
        let mut p = Project::new("x", 0, 99_999, 500);
        assert_eq!((p.width, p.height, p.scenes[0].fps), (1, 4096, 60));
        let (a, b) = (p.new_id(), p.new_id());
        assert_ne!(a, b);
        let d = p.new_drawing(3, 2);
        let copy = p.copy_drawing(&d);
        assert_ne!(copy.id, d.id);
        assert_ne!(copy.layers[0].id, d.layers[0].id);
        assert_eq!(copy.layers[0].pixels, d.layers[0].pixels);
    }

    #[test]
    fn layers_and_rows_move_to_their_new_place() {
        let mut p = Project::new("x", 8, 8, 24);
        let mut d = p.new_drawing(1, 1);
        d.layers = ["A", "B", "C", "D"].iter().map(|n| p.new_drawing_layer(n)).collect();
        let order = |d: &Drawing| d.layers.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
        // down past two, then the bottom one up to the top
        assert!(d.move_layer(0, 2));
        assert_eq!(order(&d), ["B", "C", "A", "D"]);
        assert!(d.move_layer(3, 0));
        assert_eq!(order(&d), ["D", "B", "C", "A"]);
        // to where it is, or outside the list: nothing moves
        assert!(!d.move_layer(1, 1));
        assert!(!d.move_layer(4, 0));
        assert!(!d.move_layer(0, 4));
        assert_eq!(order(&d), ["D", "B", "C", "A"]);
        // a row takes its drawings along
        let second = p.new_animation_layer("Layer 2");
        let clip = &mut p.scenes[0];
        clip.layers.insert(0, second);
        let ids: Vec<Id> = clip.layers.iter().map(|r| r.drawings[0].id).collect();
        assert!(clip.move_row(0, 1));
        assert_eq!((clip.layers[0].name.as_str(), clip.layers[1].name.as_str()), ("Layer 1", "Layer 2"));
        assert_eq!((clip.layers[0].drawings[0].id, clip.layers[1].drawings[0].id), (ids[1], ids[0]));
    }

    #[test]
    fn free_names_count_up() {
        let taken = ["Layer 1", "Layer 3"];
        assert_eq!(Project::free_name("Layer", taken.iter().copied()), "Layer 2");
    }
}
