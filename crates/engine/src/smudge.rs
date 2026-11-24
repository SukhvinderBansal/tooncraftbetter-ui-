//! Smudging: a stroke that drags the picture under it along.
//!
//! The brush carries a patch of the picture the size of its stamp, taken up where the stroke
//! starts. At each stamp the patch mixes with the picture now under it, keeping as much of itself
//! as the stamp is wet (0.8 of the strength, with the brush's wetness controls), in linear light;
//! then the stamp mixes the patch into the layer as far as its shape, its opacity and the strength
//! say. All in premultiplied values, so transparency is dragged as well as colour (a smudge can
//! thin paint out as well as spread it) and never makes colour out of nothing. On a layer whose
//! transparency is locked the alpha stays: each pixel's colour goes toward the carried colour as
//! far as the stamp mixes and the carried paint covers, in linear light.

use crate::brush::{BrushSettings, Dab};
use crate::geom::IRect;
use crate::paint::Look;
use crate::raster::{Raster, TILE};

/// A patch of picture the brush carries: premultiplied RGBA in linear light (0..1) on a square
/// grid centred on the stamp.
#[derive(Clone, Debug)]
struct Patch {
    /// Half its side, whole pixels.
    half: i32,
    px: Vec<[f32; 4]>,
}

impl Patch {
    fn side(&self) -> i32 {
        2 * self.half + 1
    }

    /// The carried pixel at offset (`dx`, `dy`) from the middle (clear past the edge).
    fn at(&self, dx: i32, dy: i32) -> [f32; 4] {
        if dx.abs() > self.half || dy.abs() > self.half {
            return [0.0; 4];
        }
        let i = ((dy + self.half) * self.side() + dx + self.half) as usize;
        self.px.get(i).copied().unwrap_or([0.0; 4])
    }
}

/// sRGB to linear light and back (the parts as stored, premultiplied).
fn linear(v: f32) -> f32 {
    ((v + 0.055) / 1.055).max(0.0).powf(2.4)
}

fn srgb(v: f32) -> f32 {
    (1.055 * v.clamp(0.0, 1.0).powf(1.0 / 2.4) - 0.055).max(0.0)
}

fn to_linear(p: [u8; 4]) -> [f32; 4] {
    let [r, g, b, a] = p.map(|v| f32::from(v) / 255.0);
    [linear(r), linear(g), linear(b), a]
}

/// A smudge stroke on one pixel layer.
#[derive(Clone, Debug)]
pub struct Smudge {
    look: Look,
    strength: f32,
    carried: Option<Patch>,
    touched: IRect,
    /// The layer's transparency is locked.
    keep_alpha: bool,
}

impl Smudge {
    /// A smudge stroke with `brush`'s stamps at `strength` (0..1). Its stamps come from a stroke
    /// builder made [`smudging`](crate::brush::StrokeBuilder::smudging) at the same strength.
    pub fn new(brush: &BrushSettings, strength: f32) -> Smudge {
        Smudge {
            look: Look::of(brush),
            strength: if strength.is_finite() { strength.clamp(0.0, 1.0) } else { 1.0 },
            carried: None,
            touched: IRect::EMPTY,
            keep_alpha: false,
        }
    }

    /// The smudge on a layer whose transparency is locked: colours move, alpha stays.
    pub fn keeping_alpha(mut self) -> Smudge {
        self.keep_alpha = true;
        self
    }

    /// Everything the stroke has changed so far.
    pub fn touched(&self) -> IRect {
        self.touched
    }

    /// Lays `dabs` on `target` in turn; returns the pixels changed.
    pub fn add_dabs(&mut self, target: &mut Raster, dabs: &[Dab]) -> IRect {
        let mut changed = IRect::EMPTY;
        for dab in dabs {
            if !(dab.x.is_finite() && dab.y.is_finite() && dab.radius.is_finite()) || dab.second {
                continue;
            }
            let half = self.look.reach(dab.radius).max(0.5).ceil().min(1024.0) as i32;
            let (cx, cy) = (dab.x.floor() as i32, dab.y.floor() as i32);
            // the picture under the stamp, mixed with what the brush carries (the first stamp
            // takes it up as it is)
            let wet = match &self.carried {
                Some(_) => dab.wet.clamp(0.0, 1.0),
                None => 0.0,
            };
            let mut patch = pick_up(target, cx, cy, half);
            if let Some(carried) = &self.carried {
                for (i, p) in patch.px.iter_mut().enumerate() {
                    let (dx, dy) = ((i as i32 % patch_side(half)) - half, (i as i32 / patch_side(half)) - half);
                    let c = carried.at(dx, dy);
                    for (v, c) in p.iter_mut().zip(c) {
                        *v += (c - *v) * wet;
                    }
                }
            }
            let r = self.lay(target, &patch, dab, cx, cy);
            changed = changed.union(r);
            self.carried = Some(patch);
        }
        self.touched = self.touched.union(changed);
        changed
    }

    /// Mixes `patch` into `target` under `dab` (centred on pixel `cx`, `cy`).
    fn lay(&self, target: &mut Raster, patch: &Patch, dab: &Dab, cx: i32, cy: i32) -> IRect {
        let k0 = self.strength * dab.opacity.clamp(0.0, 1.0);
        if k0 <= 0.0 {
            return IRect::EMPTY;
        }
        let half = patch.half;
        let area = IRect::new(cx - half, cy - half, cx + half + 1, cy + half + 1).intersect(target.bounds());
        let (sin, cos) = dab.angle.sin_cos();
        let grain = self.look.stamp_grain().filter(|_| dab.grain_depth > 0.0);
        let depth = dab.grain_depth.clamp(0.0, 1.0);
        let mut changed = IRect::EMPTY;
        for (tx, ty) in target.tiles_in(area) {
            let (ox, oy) = ((tx * TILE) as i32, (ty * TILE) as i32);
            let part = area.intersect(IRect::new(ox, oy, ox + TILE as i32, oy + TILE as i32));
            // nothing to drag into an empty tile from a clear patch
            let carries = (part.y0..part.y1).any(|y| (part.x0..part.x1).any(|x| patch.at(x - cx, y - cy)[3] > 0.0));
            // a locked transparency keeps a clear tile clear
            if target.tile(tx, ty).is_none() && (!carries || self.keep_alpha) {
                continue;
            }
            let Some(tile) = target.tile_mut(tx, ty) else { continue };
            for y in part.y0..part.y1 {
                let py = y as f32 + 0.5;
                for x in part.x0..part.x1 {
                    let px = x as f32 + 0.5;
                    let mut c = self.look.coverage(dab, cos, sin, px - dab.x, py - dab.y);
                    if c <= 0.0 {
                        continue;
                    }
                    if let Some(g) = grain {
                        let (gx, gy) = self.look.stamp_grain_point(g, dab, (cos, sin), px, py);
                        c *= 1.0 - depth + depth * self.look.grain_at(g, gx, gy);
                    }
                    let k = (c * k0).min(1.0);
                    if k <= 0.0 {
                        continue;
                    }
                    let at = (((y - oy) as u32 * TILE + (x - ox) as u32) * 4) as usize;
                    let Some(out) = tile.px.get_mut(at..at + 4) else { continue };
                    let carried = patch.at(x - cx, y - cy);
                    let carried = [srgb(carried[0]), srgb(carried[1]), srgb(carried[2]), carried[3]];
                    if self.keep_alpha {
                        tint(out, carried, k);
                        continue;
                    }
                    for (o, p) in out.iter_mut().zip(carried) {
                        let was = f32::from(*o) / 255.0;
                        *o = ((was + (p - was) * k) * 255.0).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
            changed = changed.union(part);
        }
        changed
    }
}

fn patch_side(half: i32) -> i32 {
    2 * half + 1
}

/// The pixel `out` (premultiplied bytes) with its alpha kept and its colour taken toward the
/// carried paint `carried` (premultiplied, 0..1) by `k` times the paint's cover, in linear light.
fn tint(out: &mut [u8], carried: [f32; 4], k: f32) {
    let a = out.get(3).map_or(0.0, |v| f32::from(*v) / 255.0);
    let pa = carried[3];
    let w = (k * pa).clamp(0.0, 1.0);
    if a <= 0.0 || w <= 0.0 {
        return;
    }
    for (o, p) in out.iter_mut().take(3).zip(carried) {
        let was = linear((f32::from(*o) / 255.0 / a).min(1.0));
        let to = linear((p / pa).min(1.0));
        *o = ((srgb(was + (to - was) * w) * a) * 255.0).round().clamp(0.0, 255.0) as u8;
    }
}

/// The picture of `target` round pixel (`cx`, `cy`), `half` each way, as a patch.
fn pick_up(target: &Raster, cx: i32, cy: i32, half: i32) -> Patch {
    let side = patch_side(half);
    let mut px = Vec::with_capacity((side * side) as usize);
    let (w, h) = (target.width() as i32, target.height() as i32);
    for y in cy - half..=cy + half {
        for x in cx - half..=cx + half {
            let p = if x >= 0 && y >= 0 && x < w && y < h { target.pixel(x as u32, y as u32) } else { [0; 4] };
            px.push(to_linear(p));
        }
    }
    Patch { half, px }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brush::stroke::{Colours, Sample};
    use crate::brush::{Dab, StrokeBuilder};
    use crate::colour::Rgba;

    fn picture(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Raster {
        let mut r = Raster::new(w, h);
        let mut px = Vec::new();
        for y in 0..h {
            for x in 0..w {
                px.extend_from_slice(&f(x, y));
            }
        }
        r.paste(0, 0, w, h, &px);
        r
    }

    /// A smudge stroke along y = `y` from `from` to `to`, `size` across, at `strength`.
    fn smudge(layer: &mut Raster, from: f32, to: f32, y: f32, size: f32, strength: f32) -> IRect {
        let mut b = BrushSettings::new_brush();
        b.smoothing = 0.0;
        let colours = Colours { primary: Rgba::BLACK, secondary: Rgba::WHITE };
        let mut builder = StrokeBuilder::new(&b, size, colours, 3).smudging(strength);
        let mut s = Smudge::new(&b, strength);
        let mut dabs = builder.add(Sample::new(from, y, 1.0));
        dabs.extend(builder.add(Sample::new(to, y, 1.0)));
        dabs.extend(builder.finish());
        let r = s.add_dabs(layer, &dabs);
        assert_eq!(s.touched(), r);
        r
    }

    #[test]
    fn a_smudge_drags_colour_along_the_stroke() {
        // red on the left half, clear on the right
        let mut layer = picture(80, 20, |x, _| if x < 40 { [255, 0, 0, 255] } else { [0; 4] });
        let r = smudge(&mut layer, 30.0, 60.0, 10.0, 10.0, 1.0);
        assert!(!r.is_empty());
        // red is carried past where it was
        let past = layer.pixel(44, 10);
        assert!(past[3] > 40 && past[0] >= past[1], "{past:?}");
        // the other way, the clear is dragged in and thins the red
        let mut back = picture(80, 20, |x, _| if x < 40 { [255, 0, 0, 255] } else { [0; 4] });
        smudge(&mut back, 60.0, 30.0, 10.0, 10.0, 1.0);
        assert!(back.pixel(37, 10)[3] < 255, "{:?}", back.pixel(37, 10));
        // nothing happens away from the stroke
        assert_eq!(layer.pixel(70, 1), [0; 4]);
    }

    #[test]
    fn less_strength_carries_the_colour_less_far() {
        let base = picture(120, 20, |x, _| if x < 30 { [0, 0, 255, 255] } else { [255, 255, 255, 255] });
        let blue_at = |strength: f32| {
            let mut layer = base.clone();
            smudge(&mut layer, 25.0, 100.0, 10.0, 12.0, strength);
            // how much blue reaches a little way along
            let p = layer.pixel(38, 10);
            i32::from(p[2]) - i32::from(p[0])
        };
        let (strong, weak) = (blue_at(1.0), blue_at(0.4));
        assert!(strong > weak, "{strong} vs {weak}");
        // no strength leaves the picture alone
        let mut layer = base.clone();
        smudge(&mut layer, 25.0, 100.0, 10.0, 12.0, 0.0);
        assert_eq!(layer, base);
    }

    #[test]
    fn a_locked_transparency_smears_colours_and_keeps_every_alpha() {
        // red, then blue, then clear along the row
        let base = picture(120, 20, |x, _| match x {
            0..40 => [255, 0, 0, 255],
            40..80 => [0, 0, 255, 255],
            _ => [0; 4],
        });
        let mut layer = base.clone();
        let mut b = BrushSettings::new_brush();
        b.smoothing = 0.0;
        let colours = Colours { primary: Rgba::BLACK, secondary: Rgba::WHITE };
        let mut builder = StrokeBuilder::new(&b, 10.0, colours, 3).smudging(1.0);
        let mut s = Smudge::new(&b, 1.0).keeping_alpha();
        let mut dabs = builder.add(Sample::new(30.0, 10.0, 1.0));
        dabs.extend(builder.add(Sample::new(110.0, 10.0, 1.0)));
        dabs.extend(builder.finish());
        assert!(!s.add_dabs(&mut layer, &dabs).is_empty());
        // red is carried into the blue, which stays opaque; the clear stays clear
        let p = layer.pixel(45, 10);
        assert!(p[0] > 40 && p[3] == 255, "{p:?}");
        assert_eq!(layer.pixel(95, 10), [0; 4]);
        for x in 0..120 {
            assert_eq!(layer.pixel(x, 10)[3], base.pixel(x, 10)[3], "{x}");
        }
    }

    #[test]
    fn smudging_clear_over_clear_makes_no_tiles_and_odd_stamps_do_nothing() {
        let mut layer = Raster::new(200, 200);
        smudge(&mut layer, 10.0, 190.0, 100.0, 16.0, 1.0);
        assert!(layer.tile(1, 1).is_none());
        let mut s = Smudge::new(&BrushSettings::new_brush(), 1.0);
        assert!(s.add_dabs(&mut layer, &[Dab::round(f32::NAN, 5.0, 3.0)]).is_empty());
    }
}
