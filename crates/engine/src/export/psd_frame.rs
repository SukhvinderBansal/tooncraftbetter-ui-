//! A scene as a layered PSD: one frame, a frame animation, or a video timeline.
//!
//! One frame: the rows, top first, as the timeline lists them: a group of rows is a folder named
//! after it (open unless folded); a row is a folder of its own only when it must be (a mode of its
//! own besides Normal and Pass Through, below full opacity, hidden) or when every row is asked to
//! be; otherwise its drawing's layers go straight into what holds it, and a drawing of one layer
//! (or one group) names everything from it after the row. A drawing's groups are folders too.
//! Every layer is its pixels where its transform puts them on the canvas, at its opacity there,
//! with its mode, clipping and lock; hidden ones are kept, hidden. The paper is an opaque layer at
//! the bottom. With effects rasterized, anything with effects is the picture they make of it: a
//! row's or a group's as one layer; without, effects are left out.
//!
//! A frame animation: every frame's records in a closed folder "Frame n" of their own, the last
//! frame's on top; all but the last frame's written hidden, each record shown on its own frame
//! only. A video timeline: each row a row of clips (an open folder) holding each of its drawings,
//! each lasting its frames; a drawing of several layers laid together as one.
//!
//! A scene with a camera is written through it: the canvas is the camera's picture, everything
//! carried into it as the camera frames it at each frame.

use super::psd::{PsdKind, PsdLayer, PsdShape, PsdStroke, PsdTimeline, Timing, psd};
use crate::brush::BlendMode;
use crate::effects::EffectCache;
use crate::geom::Affine;
use crate::group_loop::RowTime;
use crate::groups::block_end;
use crate::layered::{Layered, composite, drawing_items, lay};
use crate::project::{AnimationLayer, Clip, Drawing};
use crate::projfile::FileIds;
use crate::raster::Raster;
use crate::transform::{is_identity, place};

/// How frames go into a PSD.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PsdSettings {
    /// Anything with effects as the picture its effects make (else the effects are left out).
    pub rasterize_effects: bool,
    /// Every row as a folder of its own, its layers keeping their own names.
    pub rows_as_folders: bool,
    /// Vector layers as pixels (else each a closed folder of its shapes, kept as paths).
    pub rasterize_vectors: bool,
}

/// The word a frame animation's folders are named with, before their number.
pub const FRAME_FOLDER: &str = "Frame";

/// One record before it is written: its pixels owned.
enum Part {
    Pixels(Raster),
    Solid([u8; 3]),
    Shape(PsdShape),
    Start { open: bool, scene: bool },
    End,
}

struct Entry {
    name: String,
    part: Part,
    opacity: f32,
    visible: bool,
    blend: Option<BlendMode>,
    clipped: bool,
    alpha_locked: bool,
    timing: Option<Timing>,
}

impl Entry {
    fn end() -> Entry {
        Entry {
            name: String::new(),
            part: Part::End,
            opacity: 1.0,
            visible: true,
            blend: None,
            clipped: false,
            alpha_locked: false,
            timing: None,
        }
    }

    /// A picture at full opacity in Normal.
    fn plain(name: String, part: Part) -> Entry {
        Entry { name, part, blend: Some(BlendMode::Normal), ..Entry::end() }
    }
}

/// `entries` (top first) written as a PSD of a canvas `canvas` with the flattened picture
/// `composite`.
fn write(entries: &[Entry], canvas: (u32, u32), app: &str, composite: &[u8], timeline: PsdTimeline) -> Vec<u8> {
    let layers: Vec<PsdLayer<'_>> = entries
        .iter()
        .map(|e| PsdLayer {
            name: &e.name,
            kind: match &e.part {
                Part::Pixels(r) => PsdKind::Pixels(r),
                Part::Solid(c) => PsdKind::Solid(*c),
                Part::Shape(shape) => PsdKind::Shape(shape),
                Part::Start { open, scene } => PsdKind::GroupStart { open: *open, scene: *scene },
                Part::End => PsdKind::GroupEnd,
            },
            opacity: e.opacity,
            visible: e.visible,
            blend: e.blend,
            clipped: e.clipped,
            alpha_locked: e.alpha_locked,
            timing: e.timing,
        })
        .collect();
    psd(canvas.0, canvas.1, app, &layers, composite, timeline)
}

/// Frame `frame` of `clip` (its symbols shown) on a canvas `canvas` as a PSD's bytes, its flattened
/// picture `composite` (premultiplied RGBA, the canvas's size), `app` naming the program; effects
/// worked on within `cap` pixels a side.
#[allow(clippy::too_many_arguments)]
pub fn frame_psd(
    clip: &Clip,
    ids: &FileIds,
    frame: u32,
    canvas: (u32, u32),
    settings: PsdSettings,
    composite: &[u8],
    app: &str,
    cap: u32,
) -> Vec<u8> {
    write(&frame_entries(clip, ids, frame, canvas, settings, cap), canvas, app, composite, PsdTimeline::Still)
}

/// A frame animation of `frames` (each frame's scene, its symbols shown, and the frame), at `fps`,
/// as a PSD's bytes; the rest as for [`frame_psd`].
#[allow(clippy::too_many_arguments)]
pub fn frames_psd(
    frames: &[(Clip, u32)],
    ids: &FileIds,
    fps: u32,
    canvas: (u32, u32),
    settings: PsdSettings,
    composite: &[u8],
    app: &str,
    cap: u32,
) -> Vec<u8> {
    let count = u32::try_from(frames.len()).unwrap_or(u32::MAX);
    let mut all = Vec::new();
    // the last frame on top
    for (p, (clip, frame)) in frames.iter().enumerate().rev() {
        let own = u32::try_from(p).unwrap_or(u32::MAX).saturating_add(1);
        let mut entries =
            vec![Entry::plain(format!("{FRAME_FOLDER} {own}"), Part::Start { open: false, scene: false })];
        entries.extend(frame_entries(clip, ids, *frame, canvas, settings, cap));
        entries.push(Entry::end());
        for e in &mut entries {
            e.timing = Some(Timing::Frame { own, count, shown: e.visible });
            e.visible &= own == count;
        }
        all.extend(entries);
    }
    write(&all, canvas, app, composite, PsdTimeline::Frames { count, fps })
}

/// A video timeline of `scenes` (each scene, its symbols shown, and its first frame on the
/// timeline, from 0) laid end to end, `total` frames at `fps`, as a PSD's bytes; the rest as for
/// [`frame_psd`].
#[allow(clippy::too_many_arguments)]
pub fn video_psd(
    scenes: &[(Clip, u32)],
    ids: &FileIds,
    total: u32,
    fps: u32,
    canvas: (u32, u32),
    settings: PsdSettings,
    composite: &[u8],
    app: &str,
    cap: u32,
) -> Vec<u8> {
    let mut all = Vec::new();
    // the later scenes on top
    for (clip, offset) in scenes.iter().rev() {
        let fx = EffectCache::default();
        let times = clip.row_times(1);
        let w = Walk { clip, ids, times: &times, fx: &fx, canvas, settings, view: view_at(clip, 1) };
        w.video_rows(0..clip.layers.len(), *offset, cap, &mut all);
    }
    // the paper, all along
    let mut paper = paper(scenes.first().map(|(c, _)| c));
    paper.timing = Some(Timing::Span { start: 0, length: total, fps });
    all.push(paper);
    write(&all, canvas, app, composite, PsdTimeline::Video { total, fps })
}

/// Whether row `row` has a place in a PSD: a camera, a sound row and a video row have none (a
/// symbol showing a video's clip keeps its picture).
fn pictured(row: &AnimationLayer) -> bool {
    !(row.is_camera() || row.sound || row.video.is_some())
}

/// The paper's record: an opaque layer of its colour, shown as it is.
fn paper(clip: Option<&Clip>) -> Entry {
    let (colour, shown) = clip.map_or(([255; 3], true), |c| {
        let p = c.background.with_alpha(1.0).premultiplied_bytes();
        ([p[0], p[1], p[2]], c.background_visible)
    });
    Entry { visible: shown, ..Entry::plain("Background".to_owned(), Part::Solid(colour)) }
}

/// The records of frame `frame` of `clip`, top first.
fn frame_entries(
    clip: &Clip,
    ids: &FileIds,
    frame: u32,
    canvas: (u32, u32),
    settings: PsdSettings,
    cap: u32,
) -> Vec<Entry> {
    let mut fx = EffectCache::default();
    if settings.rasterize_effects {
        fx.update(clip, frame, cap, ids);
    }
    let times = clip.row_times(frame);
    let mut out = Vec::new();
    let w = Walk { clip, ids, times: &times, fx: &fx, canvas, settings, view: view_at(clip, frame) };
    w.rows(0..clip.layers.len(), &mut out);
    out.push(paper(Some(clip)));
    out
}

/// The map from `clip`'s canvas to the PSD's at frame `frame`: into its camera's picture, when it
/// has a camera (one that can't be undone, or none, leaves the canvas as it is).
fn view_at(clip: &Clip, frame: u32) -> Affine {
    clip.camera_at(frame).and_then(|(_, m)| m.inverse()).unwrap_or(Affine::IDENTITY)
}

/// The PSD's canvas for `clip` on a canvas of `canvas` pixels: its camera's picture's size when it
/// has a camera, else the canvas.
pub fn psd_canvas(clip: &Clip, canvas: (u32, u32)) -> (u32, u32) {
    clip.camera_at(1).map_or(canvas, |(c, _)| (c.width.max(1), c.height.max(1)))
}

struct Walk<'a> {
    clip: &'a Clip,
    ids: &'a FileIds,
    times: &'a [Option<RowTime>],
    fx: &'a EffectCache,
    canvas: (u32, u32),
    settings: PsdSettings,
    /// From the scene's canvas to the PSD's (through the camera, if any).
    view: Affine,
}

impl Walk<'_> {
    /// A picture on the PSD's canvas: `r` where `m` puts it on the scene's canvas, carried through
    /// the camera.
    fn placed(&self, r: &Raster, m: Affine) -> Raster {
        let m = m.then(self.view);
        if is_identity(m) && (r.width(), r.height()) == self.canvas {
            r.clone()
        } else {
            place(r, m, self.canvas.0, self.canvas.1, false)
        }
    }

    /// Rows `range` of the scene, top first.
    fn rows(&self, range: std::ops::Range<usize>, out: &mut Vec<Entry>) {
        let mut i = range.start;
        while let Some(row) = self.clip.layers.get(i).filter(|_| i < range.end) {
            let end = block_end(&self.clip.layers, i).min(range.end);
            if !pictured(row) {
                i = end.max(i + 1);
                continue;
            }
            let time = self.times.get(i).and_then(Option::as_ref);
            let frame = time.map_or(1, |t| t.frame);
            let opacity = row.opacity_at(frame);
            if let Some(picture) = self.fx.get(row.id) {
                out.push(self.effected(row, picture, opacity));
            } else if row.is_group() {
                out.push(self.folder(row, opacity, !row.group.is_some_and(|g| g.collapsed), false));
                self.rows(i + 1..end, out);
                out.push(Entry::end());
            } else {
                self.row(row, time, opacity, out);
            }
            i = end.max(i + 1);
        }
    }

    /// A row or group of rows as the picture its effects make, at `opacity`.
    fn effected(&self, row: &AnimationLayer, picture: &Raster, opacity: f32) -> Entry {
        Entry {
            name: row.name.clone(),
            part: Part::Pixels(self.placed(picture, Affine::IDENTITY)),
            opacity,
            visible: row.visible,
            blend: Some(row.blend.mode()),
            clipped: row.masking.clipped,
            alpha_locked: row.alpha_lock,
            timing: None,
        }
    }

    /// A folder's start for row `row` at `opacity`; `scene` a video timeline's row of clips.
    fn folder(&self, row: &AnimationLayer, opacity: f32, open: bool, scene: bool) -> Entry {
        Entry {
            name: row.name.clone(),
            part: Part::Start { open, scene },
            opacity,
            visible: row.visible,
            blend: if row.blend.is_pass_through() { None } else { Some(row.blend.mode()) },
            clipped: row.masking.clipped,
            alpha_locked: row.alpha_lock,
            timing: None,
        }
    }

    /// A row of drawings: a folder when it must be one, its drawing's layers.
    fn row(&self, row: &AnimationLayer, time: Option<&RowTime>, opacity: f32, out: &mut Vec<Entry>) {
        let plain = row.blend.is_pass_through() || row.blend.mode() == BlendMode::Normal;
        let folder = self.settings.rows_as_folders || !plain || opacity < 1.0 || !row.visible;
        if folder {
            out.push(self.folder(row, opacity, true, false));
        }
        let shown = time.and_then(|t| row.drawings.iter().find(|d| d.covers(t.frame)).map(|d| (t, d)));
        if let Some((t, d)) = shown {
            let alone = d.layers.iter().filter(|l| l.depth == 0).count() == 1;
            let name = (!folder && alone).then_some(row.name.as_str());
            self.layers(row, d, t, 0..d.layers.len(), name, out);
        }
        if folder {
            out.push(Entry::end());
        }
    }

    /// Layers `range` of drawing `d` (shown by `row` at `time`), top first, each named `name` if
    /// given (else its own).
    fn layers(
        &self,
        row: &AnimationLayer,
        d: &Drawing,
        time: &RowTime,
        range: std::ops::Range<usize>,
        name: Option<&str>,
        out: &mut Vec<Entry>,
    ) {
        let local = i64::from(time.frame) - i64::from(d.start);
        let mut i = range.start;
        while let Some(l) = d.layers.get(i).filter(|_| i < range.end) {
            let end = block_end(&d.layers, i).min(range.end);
            let entry = |part, blend| Entry {
                name: name.unwrap_or(&l.name).to_owned(),
                part,
                opacity: l.opacity_at(local),
                visible: l.visible,
                blend,
                clipped: l.masking.clipped,
                alpha_locked: l.alpha_lock,
                timing: None,
            };
            let effected = self.fx.get(l.id);
            if l.is_group() {
                match effected {
                    // a group with effects: their picture, on the canvas as it is
                    Some(picture) => {
                        out.push(entry(Part::Pixels(self.placed(picture, Affine::IDENTITY)), Some(l.blend.mode())))
                    }
                    None => {
                        let open = !l.group.is_some_and(|g| g.collapsed);
                        let blend = if l.blend.is_pass_through() { None } else { Some(l.blend.mode()) };
                        out.push(entry(Part::Start { open, scene: false }, blend));
                        self.layers(row, d, time, i + 1..end, name, out);
                        out.push(Entry::end());
                    }
                }
            } else if let Some(art) =
                l.vector.as_ref().filter(|_| !self.settings.rasterize_vectors && effected.is_none())
            {
                // a vector layer kept as its shapes: a closed folder of them, the top one first
                let m = self.fx.world(row, l, time, local, self.clip.fps, true);
                let blend = if l.blend.is_pass_through() { None } else { Some(l.blend.mode()) };
                out.push(entry(Part::Start { open: false, scene: false }, blend));
                for shape in art.shapes.iter().rev() {
                    let record = Entry {
                        opacity: 1.0,
                        clipped: false,
                        alpha_locked: false,
                        ..entry(Part::Shape(psd_shape(shape, m.then(self.view))), Some(BlendMode::Normal))
                    };
                    out.push(record);
                }
                out.push(Entry::end());
            } else {
                let m = self.fx.world(row, l, time, local, self.clip.fps, true);
                let pixels = self.placed(effected.unwrap_or(&l.pixels), m);
                out.push(entry(Part::Pixels(pixels), Some(l.blend.mode())));
            }
            i = end.max(i + 1);
        }
    }

    /// Drawing `d` (shown by `row` at `time`) laid together on the canvas: its layers where they
    /// show, at their opacity and mode, masks laid as they show.
    fn drawing_picture(&self, row: &AnimationLayer, d: &Drawing, time: &RowTime) -> Raster {
        let local = i64::from(time.frame) - i64::from(d.start);
        let items = drawing_items(d, local, |l| {
            let m = self.fx.world(row, l, time, local, self.clip.fps, true);
            vec![Layered::One((self.fx.get(l.id).unwrap_or(&l.pixels), l.opacity_at(local), m, l.blend.mode()))]
        });
        let mut out = Raster::new(self.canvas.0, self.canvas.1);
        type Shown<'s> = (&'s Raster, f32, Affine, BlendMode);
        composite(&items, &mut out, &|&(r, opacity, m, mode): &Shown<'_>, dst: &mut Raster| {
            lay(dst, &self.placed(r, m), opacity, mode);
        });
        out
    }

    /// Rows `range` of the scene as a video timeline's, top first, its frame 1 at timeline frame
    /// `offset` (from 0).
    fn video_rows(&self, range: std::ops::Range<usize>, offset: u32, cap: u32, out: &mut Vec<Entry>) {
        let fps = self.clip.fps;
        let span = |start: u32, length: u32| Some(Timing::Span { start: offset.saturating_add(start), length, fps });
        let all = span(0, self.clip.length());
        let mut i = range.start;
        while let Some(row) = self.clip.layers.get(i).filter(|_| i < range.end) {
            let end = block_end(&self.clip.layers, i).min(range.end);
            if !pictured(row) {
                i = end.max(i + 1);
                continue;
            }
            let opacity = row.opacity_at(1);
            let first = row.drawings.iter().map(|d| d.start).min();
            // a row with effects, rasterized: their picture where its first drawing starts, all along
            let effected = (self.settings.rasterize_effects && !row.effects.is_empty())
                .then(|| first.or(row.group.map(|_| 1)))
                .flatten()
                .and_then(|f| {
                    let mut fx = EffectCache::default();
                    fx.update(self.clip, f, cap, self.ids);
                    fx.get(row.id).cloned()
                });
            if let Some(picture) = effected {
                out.push(Entry { timing: all, ..self.effected(row, &picture, opacity) });
            } else if row.is_group() {
                let open = !row.group.is_some_and(|g| g.collapsed);
                out.push(Entry { timing: all, ..self.folder(row, opacity, open, false) });
                self.video_rows(i + 1..end, offset, cap, out);
                out.push(Entry { timing: all, ..Entry::end() });
            } else {
                out.push(Entry { timing: all, ..self.folder(row, opacity, true, true) });
                // the later drawings on top
                let mut drawings: Vec<&Drawing> = row.drawings.iter().collect();
                drawings.sort_by_key(|d| std::cmp::Reverse(d.start));
                for d in drawings {
                    let time = self.clip.row_times(d.start).get(i).cloned().flatten();
                    let time = time.unwrap_or(RowTime { frame: d.start, groups: Vec::new() });
                    let mut fx = EffectCache::default();
                    if self.settings.rasterize_effects && d.layers.iter().any(|l| !l.effects.is_empty()) {
                        fx.update(self.clip, d.start, cap, self.ids);
                    }
                    let w = Walk { fx: &fx, view: view_at(self.clip, d.start), ..*self };
                    let at = out.len();
                    if d.layers.iter().filter(|l| l.depth == 0).count() == 1 {
                        w.layers(row, d, &time, 0..d.layers.len(), None, out);
                    } else {
                        // several layers: laid together as one, unnamed
                        out.push(Entry::plain(String::new(), Part::Pixels(w.drawing_picture(row, d, &time))));
                    }
                    for e in out.iter_mut().skip(at) {
                        e.timing = span(d.start.saturating_sub(1), d.length);
                    }
                }
                out.push(Entry { timing: all, ..Entry::end() });
            }
            i = end.max(i + 1);
        }
    }
}

/// A vector shape as a PSD keeps it, where `m` puts it on the canvas: its path's points and
/// controls, its fill's colour and its stroke (its width scaled with `m`).
fn psd_shape(shape: &crate::vector::VectorShape, m: Affine) -> PsdShape {
    let at = |p: crate::geom::Vec2| {
        let q = m.apply(p);
        [q.x, q.y]
    };
    let subpaths = shape
        .subpaths
        .iter()
        .map(|sp| {
            let points = sp
                .points
                .iter()
                .map(|p| [at(p.inward.unwrap_or(p.at)), at(p.at), at(p.outward.unwrap_or(p.at))])
                .collect();
            (sp.closed, points)
        })
        .collect();
    let rgb = |c: crate::colour::Rgba| [c.r, c.g, c.b].map(|v| v.clamp(0.0, 1.0) * 255.0);
    let fill = (!shape.fill.is_none()).then(|| shape.fill.colour()).flatten().map(rgb);
    let scale = (m.a * m.d - m.b * m.c).abs().sqrt();
    let stroke =
        (!shape.stroke.is_none() && shape.stroke_width > 0.0).then(|| shape.stroke.colour()).flatten().map(|c| {
            PsdStroke {
                colour: rgb(c),
                opacity: c.a.clamp(0.0, 1.0),
                width: shape.stroke_width * if scale.is_finite() { scale } else { 1.0 },
                cap: shape.cap,
                join: shape.join,
                align: shape.align,
            }
        });
    PsdShape { subpaths, fill, stroke }
}

#[cfg(test)]
mod tests;
