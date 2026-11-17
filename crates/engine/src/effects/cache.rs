//! The pictures effects make for a frame, kept until what they were made from changes.
//!
//! A drawing layer with effects shows the picture its effects make of it, in its own coordinates
//! (its transform places it after). A row with effects shows its drawing's layers laid together
//! where they show on the canvas (each with its own effects, transform and opacity, masks laid as
//! they show) with the row's effects run over them, as one picture, at the row's opacity.

use std::collections::{HashMap, HashSet};

use super::{EffectKind, drawn_at, render};
use crate::brush::BlendMode;
use crate::geom::Affine;
use crate::group_loop::RowTime;
use crate::layered::{Layered, composite, drawing_items, lay};
use crate::mask::Masking;
use crate::project::{AnimationLayer, Clip, Drawing, Id};
use crate::raster::Raster;
use crate::transform::{is_identity, place};

/// A layer as it shows in its row: its picture, opacity, where it lies on the canvas and its mode.
type Shown<'a> = (&'a Raster, f32, Affine, BlendMode);

/// A row's turn and scale onto the canvas: none (rows aren't moved; their layers are).
const IDENTITY: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

/// One entry under a picture of effects: its picture's tiles' versions (none for a group or a
/// hidden layer), its opacity's bits, where it lies (the map's bits), and its masking, mode's
/// number, depth, whether it is a group and whether it shows.
type Source = (Vec<u64>, u32, [u32; 6], (Masking, i64, usize, bool, bool));

/// What a picture of effects was made from: the pictures under them (by their tiles' versions,
/// their opacities and where they show), the effects' settings and the working size.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    sources: Vec<Source>,
    effects: Vec<EffectKind>,
    cap: u32,
}

fn bits(m: Affine) -> [u32; 6] {
    [m.a, m.b, m.c, m.d, m.e, m.f].map(f32::to_bits)
}

/// A picture's size and its tiles' versions: the same for the same pixels (copies share tiles).
fn fingerprint(r: &Raster) -> Vec<u64> {
    let (cols, rows) = r.grid();
    let mut out = Vec::with_capacity((cols * rows) as usize + 2);
    out.push(u64::from(r.width()));
    out.push(u64::from(r.height()));
    out.extend((0..rows).flat_map(|ty| (0..cols).map(move |tx| (tx, ty))).map(|(tx, ty)| r.tile_version(tx, ty)));
    out
}

/// The pictures effects made, by the drawing layer's or row's id.
#[derive(Clone, Debug, Default)]
pub struct EffectCache {
    entries: HashMap<Id, (Key, Option<Raster>)>,
}

impl EffectCache {
    /// The picture the effects of drawing layer or row `id` made for the frame last updated
    /// (none: show it as it is).
    pub fn get(&self, id: Id) -> Option<&Raster> {
        self.entries.get(&id).and_then(|(_, r)| r.as_ref())
    }

    /// Brings the pictures up to date for frame `frame` of `clip`, effects working within `cap`
    /// pixels a side: every visible drawing layer and row with effects drawing there (at the frame
    /// it shows, its looping groups' applied) gets its picture (made again only when what it comes
    /// from changed); the others are let go.
    pub fn update(&mut self, clip: &Clip, frame: u32, cap: u32) {
        let mut live = HashSet::new();
        for (row, time) in clip.layers.iter().zip(clip.row_times(frame)) {
            let Some(time) = time.filter(|_| row.visible) else { continue };
            let Some(d) = row.drawings.iter().find(|d| d.covers(time.frame)) else { continue };
            self.update_row(row, d, (&time, clip.fps), cap, &mut live);
        }
        self.entries.retain(|id, _| live.contains(id));
    }

    fn update_row(
        &mut self,
        row: &AnimationLayer,
        d: &Drawing,
        (time, fps): (&RowTime, u32),
        cap: u32,
        live: &mut HashSet<Id>,
    ) {
        let frame = time.frame;
        let local = i64::from(frame) - i64::from(d.start);
        let world = |l: &crate::project::DrawingLayer| row.world_at(l, time, local, fps, true);
        for l in d.layers.iter().filter(|l| l.visible && !l.is_group()) {
            let effects = drawn_at(&l.effects, local);
            if effects.is_empty() {
                continue;
            }
            live.insert(l.id);
            // the effects work in the layer's own space; a shadow in global space reads its turn
            // and scale
            let m = world(l);
            // only a shadow in global space reads the turn and scale: the others are made once
            let global = effects.iter().any(|k| matches!(k, EffectKind::DropShadow { global: true, .. }));
            let linear = if global { Affine { e: 0.0, f: 0.0, ..m } } else { Affine::IDENTITY };
            let place = (Masking::default(), 0, 0, false, true);
            let key = Key { sources: vec![(fingerprint(&l.pixels), 0, bits(linear), place)], effects, cap };
            if self.entries.get(&l.id).is_none_or(|(k, _)| *k != key) {
                let made = render::apply(&l.pixels, &key.effects, cap, [m.a, m.b, m.c, m.d]);
                self.entries.insert(l.id, (key, made));
            }
        }
        let effects = drawn_at(&row.effects, i64::from(frame) - 1);
        if effects.is_empty() {
            return;
        }
        live.insert(row.id);
        // the drawing's layers and groups as they show (a hidden one shows nothing but takes part
        // in its masks)
        let sources = d
            .layers
            .iter()
            .map(|l| {
                let place = (l.masking, l.blend.mode().raw(), l.depth, l.is_group(), l.visible);
                let opacity = l.opacity_at(local).to_bits();
                if l.visible && !l.is_group() {
                    (fingerprint(self.get(l.id).unwrap_or(&l.pixels)), opacity, bits(world(l)), place)
                } else {
                    (Vec::new(), opacity, [0; 6], place)
                }
            })
            .collect();
        let key = Key { sources, effects, cap };
        if self.entries.get(&row.id).is_some_and(|(k, _)| *k == key) {
            return;
        }
        let (w, h) = d.layers.first().map_or((1, 1), |l| (l.pixels.width(), l.pixels.height()));
        let mut together = Raster::new(w, h);
        let laid = drawing_items(d, local, |l| {
            let shown: Shown<'_> = (self.get(l.id).unwrap_or(&l.pixels), l.opacity_at(local), world(l), l.blend.mode());
            vec![Layered::One(shown)]
        });
        composite(&laid, &mut together, &|&(r, opacity, m, mode): &Shown<'_>, dst: &mut Raster| {
            if is_identity(m) {
                lay(dst, r, opacity, mode);
            } else {
                lay(dst, &place(r, m, w, h, false), opacity, mode);
            }
        });
        let made = render::apply(&together, &key.effects, cap, IDENTITY).or(Some(together));
        self.entries.insert(row.id, (key, made));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::{self, Effect};
    use crate::project::Project;

    #[test]
    fn pictures_are_made_once_and_again_only_when_their_sources_change() {
        let mut p = Project::new("t", 64, 64, 24);
        let blur = Effect::new(p.new_id(), effects::GAUSSIAN_BLUR);
        let clip = &mut p.scenes[0];
        let l = &mut clip.layers[0].drawings[0].layers[0];
        l.pixels.paste(20, 20, 4, 4, &[255; 64]);
        l.effects.push(blur);
        let id = l.id;
        let mut cache = EffectCache::default();
        cache.update(clip, 1, 2048);
        let first = cache.get(id).unwrap().clone();
        assert!(first.pixel(15, 21)[3] > 0);
        // the same sources: the same picture (its tiles not made again)
        cache.update(clip, 1, 2048);
        assert_eq!(fingerprint(cache.get(id).unwrap()), fingerprint(&first));
        // painted again: made again
        clip.layers[0].drawings[0].layers[0].pixels.paste(40, 40, 2, 2, &[255; 16]);
        cache.update(clip, 1, 2048);
        assert_ne!(fingerprint(cache.get(id).unwrap()), fingerprint(&first));
        // a frame with no drawing there: let go
        cache.update(clip, 5, 2048);
        assert!(cache.get(id).is_none());
    }

    #[test]
    fn a_rows_effects_run_over_its_layers_laid_together() {
        let mut p = Project::new("t", 64, 64, 24);
        let mut stroke = Effect::new(p.new_id(), effects::STROKE);
        stroke.kind = EffectKind::Stroke {
            width: 2.0,
            align: effects::StrokeAlign::Outside,
            colour: crate::colour::Rgba::new(1.0, 0.0, 0.0, 1.0),
            anti_alias: false,
        };
        let top = p.new_drawing_layer("Top");
        let clip = &mut p.scenes[0];
        clip.layers[0].drawings[0].layers.insert(0, top);
        clip.layers[0].drawings[0].layers[0].pixels.paste(10, 10, 4, 4, &[255; 64]);
        clip.layers[0].drawings[0].layers[1].pixels.paste(30, 30, 4, 4, &[255; 64]);
        clip.layers[0].effects.push(stroke);
        let row = clip.layers[0].id;
        let mut cache = EffectCache::default();
        cache.update(clip, 1, 2048);
        let shown = cache.get(row).unwrap();
        // both layers in it, each outlined
        assert_eq!(shown.pixel(11, 11), [255, 255, 255, 255]);
        assert_eq!(shown.pixel(31, 31), [255, 255, 255, 255]);
        assert_eq!(shown.pixel(8, 11), [255, 0, 0, 255]);
        assert_eq!(shown.pixel(28, 31), [255, 0, 0, 255]);
        // hidden effects: nothing kept
        clip.layers[0].effects[0].visible = false;
        cache.update(clip, 1, 2048);
        assert!(cache.get(row).is_none());
    }
}
