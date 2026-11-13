//! Painting a stroke onto a pixel layer.
//!
//! A stroke gathers its stamps' coverage in a mask of its own (each stamp adds over what is there,
//! so the mask never passes full), and the layer is worked out again from its picture before the
//! stroke wherever the mask changed: the stroke's colour over it at the mask times the stroke's
//! strength, or for the eraser the picture faded by that much. A stroke is never stronger than its
//! strength, however often it crosses itself.

use crate::brush::{Dab, dab_coverage};
use crate::colour::Rgba;
use crate::geom::IRect;
use crate::raster::{Raster, TILE};

/// What a stroke does to the layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintMode {
    Paint,
    Erase,
}

const MASK_LEN: usize = (TILE * TILE) as usize;

/// A stroke being painted on one pixel layer.
#[derive(Clone, Debug)]
pub struct StrokePaint {
    before: Raster,
    /// Coverage 0..1 per pixel, by tile (row by row), for the tiles a stamp touched.
    mask: Vec<Option<Box<[f32]>>>,
    colour: Rgba,
    strength: f32,
    fall_off: f32,
    mode: PaintMode,
    touched: IRect,
}

impl StrokePaint {
    /// A stroke on a layer whose picture is `before`.
    pub fn new(before: &Raster, colour: Rgba, strength: f32, fall_off: f32, mode: PaintMode) -> StrokePaint {
        let (cols, rows) = before.grid();
        StrokePaint {
            before: before.clone(),
            mask: vec![None; (cols * rows) as usize],
            colour: colour.clamped(),
            strength: if strength.is_finite() { strength.clamp(0.0, 1.0) } else { 1.0 },
            fall_off,
            mode,
            touched: IRect::EMPTY,
        }
    }

    /// The layer's picture before the stroke.
    pub fn before(&self) -> &Raster {
        &self.before
    }

    /// Everything the stroke has touched so far.
    pub fn touched(&self) -> IRect {
        self.touched
    }

    /// Adds `dabs` to the mask and returns the pixels whose coverage changed.
    pub fn add_dabs(&mut self, dabs: &[Dab]) -> IRect {
        let bounds = self.before.bounds();
        let (cols, _) = self.before.grid();
        let mut changed = IRect::EMPTY;
        for dab in dabs {
            if !(dab.x.is_finite() && dab.y.is_finite() && dab.radius.is_finite() && dab.flow > 0.0) {
                continue;
            }
            let area = IRect::around(crate::geom::Vec2::new(dab.x, dab.y), dab.radius.max(0.5)).intersect(bounds);
            if area.is_empty() {
                continue;
            }
            changed = changed.union(area);
            for (tx, ty) in self.before.tiles_in(area) {
                let Some(slot) = self.mask.get_mut((ty * cols + tx) as usize) else { continue };
                let mask = slot.get_or_insert_with(|| vec![0.0; MASK_LEN].into_boxed_slice());
                let (ox, oy) = ((tx * TILE) as i32, (ty * TILE) as i32);
                let part = area.intersect(IRect::new(ox, oy, ox + TILE as i32, oy + TILE as i32));
                for y in part.y0..part.y1 {
                    let dy = y as f32 + 0.5 - dab.y;
                    let row = ((y - oy) as u32 * TILE) as usize;
                    for x in part.x0..part.x1 {
                        let dx = x as f32 + 0.5 - dab.x;
                        let c = dab_coverage(dx.hypot(dy), dab.radius, self.fall_off) * dab.flow.min(1.0);
                        if c > 0.0
                            && let Some(m) = mask.get_mut(row + (x - ox) as usize)
                        {
                            *m += c * (1.0 - *m);
                        }
                    }
                }
            }
        }
        self.touched = self.touched.union(changed);
        changed
    }

    /// Works `target` (the layer being painted) out again inside `rect` from the picture before
    /// the stroke and the mask.
    pub fn apply(&self, target: &mut Raster, rect: IRect) {
        let (cols, _) = self.before.grid();
        let [cr, cg, cb, ca] = [self.colour.r, self.colour.g, self.colour.b, self.colour.a];
        for (tx, ty) in self.before.tiles_in(rect) {
            let Some(mask) = self.mask.get((ty * cols + tx) as usize).and_then(Option::as_ref) else {
                target.set_tile(tx, ty, self.before.tile(tx, ty).cloned());
                continue;
            };
            let before = self.before.tile(tx, ty).cloned();
            let Some(tile) = target.tile_mut(tx, ty) else { continue };
            let px = tile.px.as_chunks_mut::<4>().0.iter_mut();
            let was = before.as_ref().map(|t| t.px.as_chunks::<4>().0.iter());
            let mut was = was.into_iter().flatten();
            for (out, m) in px.zip(mask.iter()) {
                let b = was.next().map_or([0.0; 4], p_f32);
                let s = m * self.strength;
                let v = match self.mode {
                    PaintMode::Paint => {
                        let sa = ca * s;
                        [
                            cr * sa + b[0] * (1.0 - sa),
                            cg * sa + b[1] * (1.0 - sa),
                            cb * sa + b[2] * (1.0 - sa),
                            sa + b[3] * (1.0 - sa),
                        ]
                    }
                    PaintMode::Erase => b.map(|v| v * (1.0 - s)),
                };
                for (o, v) in out.iter_mut().zip(v) {
                    *o = (v * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}

fn p_f32(p: &[u8; 4]) -> [f32; 4] {
    p.map(|v| f32::from(v) / 255.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dab(x: f32, y: f32, radius: f32) -> Dab {
        Dab { x, y, radius, flow: 1.0 }
    }

    #[test]
    fn a_stroke_paints_its_colour_at_its_strength() {
        let mut layer = Raster::new(200, 200);
        let mut s = StrokePaint::new(&layer, Rgba::from_rgb_hex(0xFF0000), 0.5, 0.0, PaintMode::Paint);
        let r = s.add_dabs(&[dab(100.0, 100.0, 10.0), dab(102.0, 100.0, 10.0), dab(104.0, 100.0, 10.0)]);
        s.apply(&mut layer, r);
        // crossing itself, the stroke stays at half strength
        assert_eq!(layer.pixel(102, 100), [128, 0, 0, 128]);
        assert_eq!(layer.pixel(150, 150), [0, 0, 0, 0]);
        assert_eq!(s.touched(), r);
    }

    #[test]
    fn the_eraser_fades_what_was_there_and_leaves_the_rest() {
        let mut layer = Raster::new(100, 100);
        let mut paint = StrokePaint::new(&layer, Rgba::BLACK, 1.0, 0.0, PaintMode::Paint);
        let r = paint.add_dabs(&[dab(50.0, 50.0, 30.0)]);
        paint.apply(&mut layer, r);
        assert_eq!(layer.pixel(50, 50), [0, 0, 0, 255]);
        let mut erase = StrokePaint::new(&layer, Rgba::BLACK, 1.0, 0.0, PaintMode::Erase);
        let r = erase.add_dabs(&[dab(40.0, 50.0, 5.0)]);
        erase.apply(&mut layer, r);
        assert_eq!(layer.pixel(40, 50), [0, 0, 0, 0]);
        assert_eq!(layer.pixel(60, 50), [0, 0, 0, 255]);
        // the picture before the stroke is kept whole, for undo
        assert_eq!(erase.before().pixel(40, 50), [0, 0, 0, 255]);
    }

    #[test]
    fn stamps_off_the_canvas_or_not_numbers_paint_nothing() {
        let layer = Raster::new(50, 50);
        let mut s = StrokePaint::new(&layer, Rgba::BLACK, 1.0, 0.0, PaintMode::Paint);
        assert!(s.add_dabs(&[dab(-100.0, -100.0, 10.0), dab(f32::NAN, 1.0, 3.0)]).is_empty());
        assert!(s.add_dabs(&[Dab { flow: 0.0, ..dab(10.0, 10.0, 3.0) }]).is_empty());
    }
}
