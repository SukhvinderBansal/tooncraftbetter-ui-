//! A frame of a scene as a layered PSD.
//!
//! The rows, top first, as the timeline lists them: a group of rows is a folder named after it
//! (open unless folded); a row is a folder of its own only when it must be (a mode of its own
//! besides Normal and Pass Through, below full opacity, hidden) or when every row is asked to be;
//! otherwise its drawing's layers go straight into what holds it, and a drawing of one layer (or
//! one group) names everything from it after the row. A drawing's groups are folders too. Every
//! layer is its pixels where its transform puts them on the canvas, at its opacity there, with its
//! mode, clipping and lock; hidden ones are kept, hidden. The paper is an opaque layer at the
//! bottom. With effects rasterized, anything with effects is the picture they make of it: a row's
//! or a group's as one layer; without, effects are left out.

use super::psd::{PsdKind, PsdLayer, psd};
use crate::effects::EffectCache;
use crate::group_loop::RowTime;
use crate::groups::block_end;
use crate::project::{AnimationLayer, Clip, Drawing};
use crate::raster::Raster;
use crate::transform::{is_identity, place};

/// How a frame goes into a PSD.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PsdSettings {
    /// Anything with effects as the picture its effects make (else the effects are left out).
    pub rasterize_effects: bool,
    /// Every row as a folder of its own, its layers keeping their own names.
    pub rows_as_folders: bool,
}

/// One record before it is written: its pixels owned.
enum Part {
    Pixels(Raster),
    Solid([u8; 3]),
    Start { open: bool },
    End,
}

struct Entry {
    name: String,
    part: Part,
    opacity: f32,
    visible: bool,
    blend: Option<crate::brush::BlendMode>,
    clipped: bool,
    alpha_locked: bool,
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
        }
    }
}

/// Frame `frame` of `clip` (its symbols shown) on a canvas `canvas` as a PSD's bytes, its flattened
/// picture `composite` (premultiplied RGBA, the canvas's size), `app` naming the program; effects
/// worked on within `cap` pixels a side.
pub fn frame_psd(
    clip: &Clip,
    frame: u32,
    canvas: (u32, u32),
    settings: PsdSettings,
    composite: &[u8],
    app: &str,
    cap: u32,
) -> Vec<u8> {
    let entries = frame_entries(clip, frame, canvas, settings, cap);
    let layers: Vec<PsdLayer<'_>> = entries
        .iter()
        .map(|e| PsdLayer {
            name: &e.name,
            kind: match &e.part {
                Part::Pixels(r) => PsdKind::Pixels(r),
                Part::Solid(c) => PsdKind::Solid(*c),
                Part::Start { open } => PsdKind::GroupStart { open: *open },
                Part::End => PsdKind::GroupEnd,
            },
            opacity: e.opacity,
            visible: e.visible,
            blend: e.blend,
            clipped: e.clipped,
            alpha_locked: e.alpha_locked,
        })
        .collect();
    psd(canvas.0, canvas.1, app, &layers, composite)
}

/// The records of frame `frame` of `clip`, top first.
fn frame_entries(clip: &Clip, frame: u32, canvas: (u32, u32), settings: PsdSettings, cap: u32) -> Vec<Entry> {
    let mut fx = EffectCache::default();
    if settings.rasterize_effects {
        fx.update(clip, frame, cap);
    }
    let times = clip.row_times(frame);
    let mut out = Vec::new();
    let w = Walk { clip, times: &times, fx: &fx, canvas, settings };
    w.rows(0..clip.layers.len(), &mut out);
    // the paper, at the bottom
    let paper = clip.background.with_alpha(1.0).premultiplied_bytes();
    out.push(Entry {
        name: "Background".to_owned(),
        part: Part::Solid([paper[0], paper[1], paper[2]]),
        opacity: 1.0,
        visible: clip.background_visible,
        blend: Some(crate::brush::BlendMode::Normal),
        clipped: false,
        alpha_locked: false,
    });
    out
}

struct Walk<'a> {
    clip: &'a Clip,
    times: &'a [Option<RowTime>],
    fx: &'a EffectCache,
    canvas: (u32, u32),
    settings: PsdSettings,
}

impl Walk<'_> {
    /// A picture on the canvas: `r` where `m` puts it.
    fn placed(&self, r: &Raster, m: crate::geom::Affine) -> Raster {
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
            let time = self.times.get(i).and_then(Option::as_ref);
            let frame = time.map_or(1, |t| t.frame);
            let opacity = row.opacity_at(frame);
            let effected = self.fx.get(row.id);
            if let Some(picture) = effected {
                out.push(Entry {
                    name: row.name.clone(),
                    part: Part::Pixels(picture.clone()),
                    opacity,
                    visible: row.visible,
                    blend: Some(row.blend.mode()),
                    clipped: row.masking.clipped,
                    alpha_locked: row.alpha_lock,
                });
            } else if row.is_group() {
                out.push(self.folder(row, opacity, !row.group.is_some_and(|g| g.collapsed)));
                self.rows(i + 1..end, out);
                out.push(Entry::end());
            } else {
                self.row(row, time, opacity, out);
            }
            i = end.max(i + 1);
        }
    }

    /// A folder's start for row `row` at `opacity`.
    fn folder(&self, row: &AnimationLayer, opacity: f32, open: bool) -> Entry {
        Entry {
            name: row.name.clone(),
            part: Part::Start { open },
            opacity,
            visible: row.visible,
            blend: if row.blend.is_pass_through() { None } else { Some(row.blend.mode()) },
            clipped: row.masking.clipped,
            alpha_locked: row.alpha_lock,
        }
    }

    /// A row of drawings: a folder when it must be one, its drawing's layers.
    fn row(&self, row: &AnimationLayer, time: Option<&RowTime>, opacity: f32, out: &mut Vec<Entry>) {
        let mode = row.blend.mode();
        let plain = row.blend.is_pass_through() || mode == crate::brush::BlendMode::Normal;
        let folder = self.settings.rows_as_folders || !plain || opacity < 1.0 || !row.visible;
        if folder {
            out.push(self.folder(row, opacity, true));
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
            };
            let effected = self.fx.get(l.id);
            if l.is_group() {
                match effected {
                    // a group with effects: their picture, on the canvas as it is
                    Some(picture) => out.push(entry(Part::Pixels(picture.clone()), Some(l.blend.mode()))),
                    None => {
                        let open = !l.group.is_some_and(|g| g.collapsed);
                        let blend = if l.blend.is_pass_through() { None } else { Some(l.blend.mode()) };
                        out.push(entry(Part::Start { open }, blend));
                        self.layers(row, d, time, i + 1..end, name, out);
                        out.push(Entry::end());
                    }
                }
            } else {
                let m = row.world_at(l, time, local, self.clip.fps, true);
                let pixels = self.placed(effected.unwrap_or(&l.pixels), m);
                out.push(entry(Part::Pixels(pixels), Some(l.blend.mode())));
            }
            i = end.max(i + 1);
        }
    }
}

#[cfg(test)]
mod tests;
