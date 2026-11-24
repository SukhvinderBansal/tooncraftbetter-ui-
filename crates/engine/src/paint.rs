//! Painting a stroke onto a pixel layer.
//!
//! A stroke gathers its stamps' coverage in a mask of its own and the layer is worked out again
//! from its picture before the stroke wherever the mask changed. Each stamp's coverage is its
//! shape (the exact round, or a shape picture turned, flipped and inverted as the brush says, with
//! its fall-off) times a grain on each stamp; it adds its flow toward the stamp's opacity ceiling,
//! so the mask never passes the most opacity asked for there, however often the stroke crosses
//! itself. A second brush's stamps gather in a second mask, combined with the first by the dual
//! brush's blend mode; a grain over the whole stroke is laid on the combined mask. The stroke's
//! colour then goes over the picture at the mask times the stroke's strength, by the brush's blend
//! mode (or behind it, or erasing it). Stamps of their own colour (colour dynamics, wet mix) leave
//! their colour in a colour buffer kept beside the mask.

use crate::brush::blend;
use crate::brush::textures::{self, BrushTexture, TextureKind};
use crate::brush::{BlendMode, BrushSettings, Dab, GrainMode, dab_coverage};
use crate::colour::Rgba;
use crate::geom::{IRect, Vec2};
use crate::raster::{Raster, TILE};

/// What a stroke does to the layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintMode {
    Paint,
    Erase,
}

const MASK_LEN: usize = (TILE * TILE) as usize;

/// How one brush's stamps look: its shape and its grain.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Look {
    /// None for the exact round.
    shape: Option<&'static BrushTexture>,
    inverted: bool,
    flip_x: bool,
    flip_y: bool,
    anti_aliasing: bool,
    /// None for no grain (the plain one).
    grain: Option<&'static BrushTexture>,
    grain_per_stroke: bool,
    /// The grain picture's side on the canvas, pixels: its own size times the scale.
    grain_tile: f32,
    grain_inverted: bool,
    brightness: f32,
    contrast: f32,
    grain_blend: BlendMode,
    /// A grain over the whole stroke bites this deep.
    depth: f32,
}

impl Look {
    pub(crate) fn of(b: &BrushSettings) -> Look {
        let shape = textures::find_or_default(&b.shape, TextureKind::Shape);
        let grain = textures::find_or_default(&b.grain, TextureKind::Grain);
        Look {
            shape: (shape.id != crate::brush::ROUND_SHAPE).then_some(shape),
            inverted: b.shape_inverted,
            flip_x: b.shape_flip_x,
            flip_y: b.shape_flip_y,
            anti_aliasing: b.anti_aliasing,
            grain: (grain.side() > 1).then_some(grain),
            grain_per_stroke: b.grain_mode == GrainMode::PerStroke,
            grain_tile: grain.side().max(1) as f32 * b.grain_scale.clamp(0.1, 10.0),
            grain_inverted: b.grain_inverted,
            brightness: b.grain_brightness.clamp(-1.0, 1.0),
            contrast: b.grain_contrast.clamp(-1.0, 1.0),
            grain_blend: b.grain_blend_mode,
            depth: b.grain_depth.clamp(0.0, 1.0),
        }
    }

    /// The grain's value at (`x`, `y`) (pixels of the grain's own size from its origin): inverted
    /// when asked, its brightness added, then its contrast's curve.
    pub(crate) fn grain_at(&self, grain: &BrushTexture, x: f32, y: f32) -> f32 {
        let mut g = grain.sample(x / self.grain_tile, y / self.grain_tile);
        if self.grain_inverted {
            g = 1.0 - g;
        }
        let g = (g + self.brightness).clamp(0.0, 1.0);
        const K: f32 = 259.0 / 255.0;
        let c = self.contrast.clamp(-1.0, 1.0);
        ((g - 0.5) * K * (1.0 + c) / (K - c) + 0.5).clamp(0.0, 1.0)
    }

    /// Where a stamp's grain is read at canvas point (`px`, `py`) in it (for [`Look::grain_at`]):
    /// as far as the stamp's movement fixed to the canvas, the rest fixed to the stamp (one grain
    /// picture across the stamp at a scale of 1).
    pub(crate) fn stamp_grain_point(
        &self,
        grain: &BrushTexture,
        dab: &Dab,
        (cos, sin): (f32, f32),
        px: f32,
        py: f32,
    ) -> (f32, f32) {
        let r = dab.radius.max(1e-4);
        let (dx, dy) = (px - dab.x, py - dab.y);
        let u = ((dx * cos + dy * sin) / r + 1.0) / 2.0;
        let v = ((-dx * sin + dy * cos) / r + 1.0) / 2.0;
        let side = grain.side().max(1) as f32;
        let m = dab.grain_movement.clamp(0.0, 1.0);
        ((1.0 - m) * u * side + m * px, (1.0 - m) * v * side + m * py)
    }

    /// The grain bitten into each stamp, if the brush has one per stamp.
    pub(crate) fn stamp_grain(&self) -> Option<&'static BrushTexture> {
        self.grain.filter(|_| !self.grain_per_stroke)
    }

    /// How far a stamp of `radius` can reach from its centre.
    pub(crate) fn reach(&self, radius: f32) -> f32 {
        if self.shape.is_some() || self.inverted { radius * std::f32::consts::SQRT_2 } else { radius }
    }

    /// The stamp's coverage at offset (`dx`, `dy`) from its centre, before any grain.
    pub(crate) fn coverage(&self, dab: &Dab, cos: f32, sin: f32, dx: f32, dy: f32) -> f32 {
        let r = dab.radius.max(1e-4);
        let mut u = (dx * cos + dy * sin) / r;
        let mut v = (-dx * sin + dy * cos) / r;
        if self.flip_x {
            u = -u;
        }
        if self.flip_y {
            v = -v;
        }
        let inside = u.abs() <= 1.0 && v.abs() <= 1.0;
        let c = match self.shape {
            None => dab_coverage(dx.hypot(dy), dab.radius, 0.0),
            Some(shape) => {
                let small = if dab.radius < 0.5 { (dab.radius * 2.0).powi(2) } else { 1.0 };
                shape.sample((u + 1.0) / 2.0, (v + 1.0) / 2.0) * small
            }
        };
        let c = if self.inverted { if inside { 1.0 - c } else { 0.0 } } else { c };
        if self.anti_aliasing {
            c
        } else if c >= 0.5 {
            1.0
        } else {
            0.0
        }
    }
}

type Mask = Vec<Option<Box<[f32]>>>;
type ColourTiles = Vec<Option<Box<[[f32; 3]]>>>;

/// A stroke being painted on one pixel layer.
#[derive(Clone, Debug)]
pub struct StrokePaint {
    before: Raster,
    /// Coverage 0..1 per pixel, by tile (row by row), for the tiles a stamp touched.
    mask: Mask,
    /// The second brush's mask, when there is one, its look, and how it combines with the first.
    second: Option<(Mask, Look, BlendMode)>,
    /// Each pixel's colour (straight sRGB), where stamps carry colours of their own.
    colours: Option<ColourTiles>,
    look: Look,
    colour: Rgba,
    strength: f32,
    mode: PaintMode,
    blend: BlendMode,
    behind: bool,
    gamma: bool,
    touched: IRect,
    /// A selection's mask the stroke stays inside (the layer's size, coverage in its alpha): no
    /// pixel takes more of the stroke than the mask covers it.
    clip: Option<Raster>,
    /// The layer's transparency is locked: the stroke changes only the colour of what is there.
    keep_alpha: bool,
}

impl StrokePaint {
    /// A stroke of `brush` on a layer whose picture is `before`, laid at the brush's least opacity
    /// and as far toward its greatest as `strength` says.
    pub fn new(before: &Raster, colour: Rgba, strength: f32, brush: &BrushSettings, mode: PaintMode) -> StrokePaint {
        let (cols, rows) = before.grid();
        let tiles = (cols * rows) as usize;
        let varies = brush.colour_jitter > 0.0
            || brush.colour_pressure != 0.0
            || brush.hue_jitter > 0.0
            || brush.saturation_jitter > 0.0
            || brush.brightness_jitter > 0.0
            || brush.wetness > 0.0;
        StrokePaint {
            before: before.clone(),
            mask: vec![None; tiles],
            second: brush.dual.as_ref().map(|d| (vec![None; tiles], Look::of(d), brush.dual_blend_mode)),
            colours: varies.then(|| vec![None; tiles]),
            look: Look::of(brush),
            colour: colour.clamped(),
            strength: {
                let s = if strength.is_finite() { strength.clamp(0.0, 1.0) } else { 1.0 };
                let (lo, hi) = (brush.min_opacity.clamp(0.0, 1.0), brush.max_opacity.clamp(0.0, 1.0));
                lo.min(hi) + (hi - lo.min(hi)) * s
            },
            mode: if brush.blend_mode == BlendMode::Erase { PaintMode::Erase } else { mode },
            blend: brush.blend_mode,
            behind: brush.draw_behind,
            gamma: brush.gamma_correct,
            touched: IRect::EMPTY,
            clip: None,
            keep_alpha: false,
        }
    }

    /// The stroke on a layer whose transparency is locked: each pixel keeps its alpha and takes
    /// the stroke's colour over its own as far as the stroke covers it (none where it is clear).
    /// Erasing erases as it would unlocked (the opaque picture erased, then its alpha laid back
    /// on, comes to the same).
    pub fn keeping_alpha(mut self) -> StrokePaint {
        self.keep_alpha = self.mode != PaintMode::Erase;
        self
    }

    /// The stroke kept inside a selection's `mask` (a picture of the layer's size whose alpha is
    /// the coverage; another size is left out).
    pub fn held_in(mut self, mask: Raster) -> StrokePaint {
        if (mask.width(), mask.height()) == (self.before.width(), self.before.height()) {
            self.clip = Some(mask);
        }
        self
    }

    /// A stroke of plain round stamps.
    pub fn round(before: &Raster, colour: Rgba, strength: f32, mode: PaintMode) -> StrokePaint {
        StrokePaint::new(before, colour, strength, &BrushSettings::new_brush(), mode)
    }

    /// The layer's picture before the stroke.
    pub fn before(&self) -> &Raster {
        &self.before
    }

    /// Everything the stroke has touched so far.
    pub fn touched(&self) -> IRect {
        self.touched
    }

    /// The straight colour of the picture before the stroke at (`x`, `y`), and its alpha.
    fn colour_under(&self, x: f32, y: f32) -> ([f32; 3], f32) {
        if !(x.is_finite() && y.is_finite()) || x < 0.0 || y < 0.0 {
            return ([0.0; 3], 0.0);
        }
        let (x, y) = (x as u32, y as u32);
        if x >= self.before.width() || y >= self.before.height() {
            return ([0.0; 3], 0.0);
        }
        let [r, g, b, a] = self.before.pixel(x, y).map(|v| f32::from(v) / 255.0);
        if a <= 0.0 { ([0.0; 3], 0.0) } else { ([r / a, g / a, b / a].map(|v| v.min(1.0)), a) }
    }

    /// Adds `dabs` to the mask and returns the pixels whose coverage changed.
    pub fn add_dabs(&mut self, dabs: &[Dab]) -> IRect {
        let bounds = self.before.bounds();
        let (cols, _) = self.before.grid();
        let base = [self.colour.r, self.colour.g, self.colour.b];
        let mut changed = IRect::EMPTY;
        for dab in dabs {
            if !(dab.x.is_finite()
                && dab.y.is_finite()
                && dab.radius.is_finite()
                && dab.flow > 0.0
                && dab.opacity > 0.0)
            {
                continue;
            }
            let look = match (&self.second, dab.second) {
                (Some((_, look, _)), true) => *look,
                (None, true) => continue,
                _ => self.look,
            };
            let area = IRect::around(Vec2::new(dab.x, dab.y), look.reach(dab.radius).max(0.5)).intersect(bounds);
            if area.is_empty() {
                continue;
            }
            // the stamp's own colour, mixed with what is under it when it is wet
            let mut colour = dab.colour.map_or(base, |c| [c.r, c.g, c.b]);
            if dab.wet > 0.0 {
                let (under, a) = self.colour_under(dab.x, dab.y);
                let k = dab.wet * a;
                for (c, u) in colour.iter_mut().zip(under) {
                    *c += (u - *c) * k;
                }
            }
            changed = changed.union(area);
            let (sin, cos) = dab.angle.sin_cos();
            let grain = look.grain.filter(|_| !look.grain_per_stroke && dab.grain_depth > 0.0);
            let cap = dab.opacity.clamp(0.0, 1.0);
            let flow = dab.flow.max(0.0);
            for (tx, ty) in self.before.tiles_in(area) {
                let index = (ty * cols + tx) as usize;
                let mask = match (&mut self.second, dab.second) {
                    (Some((m, _, _)), true) => m.get_mut(index),
                    _ => self.mask.get_mut(index),
                };
                let Some(slot) = mask else { continue };
                let mask = slot.get_or_insert_with(|| vec![0.0; MASK_LEN].into_boxed_slice());
                let mut colours = match (&mut self.colours, dab.second) {
                    (Some(c), false) => {
                        c.get_mut(index).map(|s| s.get_or_insert_with(|| vec![base; MASK_LEN].into_boxed_slice()))
                    }
                    _ => None,
                };
                let (ox, oy) = ((tx * TILE) as i32, (ty * TILE) as i32);
                let part = area.intersect(IRect::new(ox, oy, ox + TILE as i32, oy + TILE as i32));
                for y in part.y0..part.y1 {
                    let py = y as f32 + 0.5;
                    let dy = py - dab.y;
                    let row = ((y - oy) as u32 * TILE) as usize;
                    for x in part.x0..part.x1 {
                        let px = x as f32 + 0.5;
                        let mut c = look.coverage(dab, cos, sin, px - dab.x, dy);
                        if c <= 0.0 {
                            continue;
                        }
                        if let Some(g) = grain {
                            let (gx, gy) = look.stamp_grain_point(g, dab, (cos, sin), px, py);
                            let gv = look.grain_at(g, gx, gy);
                            c = blend::grain(look.grain_blend, c, gv, dab.grain_depth);
                        }
                        // laid over what the stroke has, held to the stamp's cap unless already past it
                        let add = (c * flow).min(1.0);
                        let i = row + (x - ox) as usize;
                        let Some(m) = mask.get_mut(i) else { continue };
                        let was = *m;
                        let now = (add + was * (1.0 - add)).min(was.max(cap));
                        if add <= 0.0 || now <= was {
                            continue;
                        }
                        *m = now;
                        if let Some(cs) = colours.as_mut().and_then(|t| t.get_mut(i)) {
                            let k = (*m - was) / m.max(1e-6);
                            for (o, n) in cs.iter_mut().zip(colour) {
                                *o += (n - *o) * k;
                            }
                        }
                    }
                }
            }
        }
        self.touched = self.touched.union(changed);
        changed
    }

    /// Works `target` (the layer being painted) out again inside `rect` from the picture before
    /// the stroke and the masks.
    pub fn apply(&self, target: &mut Raster, rect: IRect) {
        let (cols, _) = self.before.grid();
        let stroke = [self.colour.r, self.colour.g, self.colour.b];
        let alpha = self.colour.a;
        let grain = self.look.grain.filter(|_| self.look.grain_per_stroke && self.look.depth > 0.0);
        for (tx, ty) in self.before.tiles_in(rect) {
            let index = (ty * cols + tx) as usize;
            let Some(mask) = self.mask.get(index).and_then(Option::as_ref) else {
                target.set_tile(tx, ty, self.before.tile(tx, ty).cloned());
                continue;
            };
            // the selection's coverage here (none: the stroke leaves this tile as it was)
            let clip = match &self.clip {
                Some(c) => match c.tile(tx, ty) {
                    Some(t) => Some(t.clone()),
                    None => {
                        target.set_tile(tx, ty, self.before.tile(tx, ty).cloned());
                        continue;
                    }
                },
                None => None,
            };
            let second = self.second.as_ref().map(|(m, _, mode)| (m.get(index).and_then(Option::as_ref), *mode));
            let colours = self.colours.as_ref().and_then(|c| c.get(index)).and_then(Option::as_ref);
            let before = self.before.tile(tx, ty).cloned();
            // a locked transparency keeps a clear tile clear
            if self.keep_alpha && before.is_none() {
                target.set_tile(tx, ty, None);
                continue;
            }
            let Some(tile) = target.tile_mut(tx, ty) else { continue };
            let px = tile.px.as_chunks_mut::<4>().0.iter_mut();
            let was = before.as_ref().map(|t| t.px.as_chunks::<4>().0.iter());
            let mut was = was.into_iter().flatten();
            let (ox, oy) = ((tx * TILE) as f32, (ty * TILE) as f32);
            for (i, (out, m)) in px.zip(mask.iter()).enumerate() {
                let b = was.next().map_or([0.0; 4], p_f32);
                let mut cov = *m;
                if let Some((m2, mode)) = second {
                    let m2 = m2.and_then(|t| t.get(i)).copied().unwrap_or(0.0);
                    cov = blend::dual(mode, cov, m2);
                }
                if let Some(g) = grain
                    && cov > 0.0
                {
                    let (x, y) = (ox + (i as u32 % TILE) as f32 + 0.5, oy + (i as u32 / TILE) as f32 + 0.5);
                    let gv = self.look.grain_at(g, x, y);
                    cov = blend::grain(self.look.grain_blend, cov, gv, self.look.depth);
                }
                if let Some(c) = &clip {
                    let m = c.px.get(i * 4 + 3).map_or(0.0, |v| f32::from(*v) / 255.0);
                    cov = cov.min(m);
                }
                let colour = colours.and_then(|c| c.get(i)).copied().unwrap_or(stroke);
                let v = self.composite(b, colour, alpha * cov * self.strength);
                for (o, v) in out.iter_mut().zip(v) {
                    *o = (v * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }

    /// The stroke's `colour` at alpha `sa` over (or behind, or erasing) the premultiplied `b`.
    fn composite(&self, b: [f32; 4], colour: [f32; 3], sa: f32) -> [f32; 4] {
        if sa <= 0.0 {
            return b;
        }
        if self.keep_alpha {
            return self.atop(b, colour, sa);
        }
        if self.mode == PaintMode::Erase {
            return b.map(|v| v * (1.0 - sa));
        }
        let [br, bg, bb, ba] = b;
        if self.behind {
            let k = sa * (1.0 - ba);
            return [br + colour[0] * k, bg + colour[1] * k, bb + colour[2] * k, ba + k];
        }
        // the colour the mode gives over what is there (where there is something)
        let under = if ba > 0.0 { [br / ba, bg / ba, bb / ba].map(|v| v.min(1.0)) } else { [0.0; 3] };
        let mut src = colour;
        if self.blend != BlendMode::Normal && ba > 0.0 {
            let mixed = blend::colour(self.blend, under, colour);
            for (s, m) in src.iter_mut().zip(mixed) {
                *s = (1.0 - ba) * *s + ba * m;
            }
        }
        let a = sa + ba * (1.0 - sa);
        if self.gamma && a > 0.0 {
            // mixed in linear light
            let mut rgb = [0.0; 3];
            for ((o, s), u) in rgb.iter_mut().zip(src).zip(under) {
                *o = gamma((linear(s) * sa + linear(u) * ba * (1.0 - sa)) / a) * a;
            }
            return [rgb[0], rgb[1], rgb[2], a];
        }
        [src[0] * sa + br * (1.0 - sa), src[1] * sa + bg * (1.0 - sa), src[2] * sa + bb * (1.0 - sa), a]
    }

    /// The stroke's `colour` at alpha `sa` on the premultiplied `b` whose transparency is locked:
    /// the picture is worked as if opaque and its alpha laid back on, so its alpha stays and its
    /// colour goes toward the stroke's (by the brush's blend mode, in linear light when the brush
    /// mixes so) as far as `sa`; behind an opaque picture nothing shows, so drawing behind leaves
    /// it as it was.
    fn atop(&self, b: [f32; 4], colour: [f32; 3], sa: f32) -> [f32; 4] {
        let [br, bg, bb, ba] = b;
        if ba <= 0.0 || self.behind {
            return b;
        }
        let under = [br / ba, bg / ba, bb / ba].map(|v| v.min(1.0));
        let src = if self.blend != BlendMode::Normal { blend::colour(self.blend, under, colour) } else { colour };
        let mut out = [0.0; 3];
        for ((o, s), u) in out.iter_mut().zip(src).zip(under) {
            let v = if self.gamma { gamma(linear(s) * sa + linear(u) * (1.0 - sa)) } else { u + (s - u) * sa };
            *o = v.clamp(0.0, 1.0) * ba;
        }
        [out[0], out[1], out[2], ba]
    }
}

fn linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn gamma(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

fn p_f32(p: &[u8; 4]) -> [f32; 4] {
    p.map(|v| f32::from(v) / 255.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dab(x: f32, y: f32, radius: f32) -> Dab {
        Dab::round(x, y, radius)
    }

    #[test]
    fn a_stroke_paints_its_colour_at_its_strength() {
        let mut layer = Raster::new(200, 200);
        let mut s = StrokePaint::round(&layer, Rgba::from_rgb_hex(0xFF0000), 0.5, PaintMode::Paint);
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
        let mut paint = StrokePaint::round(&layer, Rgba::BLACK, 1.0, PaintMode::Paint);
        let r = paint.add_dabs(&[dab(50.0, 50.0, 30.0)]);
        paint.apply(&mut layer, r);
        assert_eq!(layer.pixel(50, 50), [0, 0, 0, 255]);
        let mut erase = StrokePaint::round(&layer, Rgba::BLACK, 1.0, PaintMode::Erase);
        let r = erase.add_dabs(&[dab(40.0, 50.0, 5.0)]);
        erase.apply(&mut layer, r);
        assert_eq!(layer.pixel(40, 50), [0, 0, 0, 0]);
        assert_eq!(layer.pixel(60, 50), [0, 0, 0, 255]);
        // the picture before the stroke is kept whole, for undo
        assert_eq!(erase.before().pixel(40, 50), [0, 0, 0, 255]);
    }

    #[test]
    fn a_locked_transparency_takes_the_colour_and_keeps_every_alpha() {
        // opaque on the left, half see-through in the middle, clear on the right
        let mut layer = Raster::new(90, 20);
        let mut px = Vec::new();
        for _ in 0..20 {
            for x in 0..90 {
                px.extend_from_slice(match x {
                    0..30 => &[255, 0, 0, 255],
                    30..60 => &[0, 0, 128, 128],
                    _ => &[0, 0, 0, 0],
                });
            }
        }
        layer.paste(0, 0, 90, 20, &px);
        let before = layer.clone();
        let dabs: Vec<Dab> = (0..=18).map(|i| dab(i as f32 * 5.0, 10.0, 6.0)).collect();
        // green at half strength over each, the alpha kept: (1 − a)·colour + a·green, times alpha
        let mut s = StrokePaint::round(&layer, Rgba::from_rgb_hex(0x00FF00), 0.5, PaintMode::Paint).keeping_alpha();
        let r = s.add_dabs(&dabs);
        s.apply(&mut layer, r);
        assert_eq!(layer.pixel(15, 10), [128, 128, 0, 255]);
        assert_eq!(layer.pixel(45, 10), [0, 64, 64, 128]);
        assert_eq!(layer.pixel(75, 10), [0; 4]);
        // drawing behind an opaque picture shows nothing: the layer is as it was
        let mut behind = before.clone();
        let mut b = BrushSettings::new_brush();
        b.draw_behind = true;
        let mut s = StrokePaint::new(&behind, Rgba::from_rgb_hex(0x00FF00), 1.0, &b, PaintMode::Paint).keeping_alpha();
        let r = s.add_dabs(&dabs);
        s.apply(&mut behind, r);
        assert_eq!(behind, before);
        // the eraser erases as it would unlocked
        let (mut locked, mut free) = (before.clone(), before.clone());
        for (target, lock) in [(&mut locked, true), (&mut free, false)] {
            let mut e = StrokePaint::round(target, Rgba::BLACK, 0.5, PaintMode::Erase);
            if lock {
                e = e.keeping_alpha();
            }
            let r = e.add_dabs(&dabs);
            e.apply(target, r);
        }
        assert_eq!(locked, free);
        assert_eq!(locked.pixel(15, 10), [128, 0, 0, 128]);
    }

    #[test]
    fn stamps_off_the_canvas_or_not_numbers_paint_nothing() {
        let layer = Raster::new(50, 50);
        let mut s = StrokePaint::round(&layer, Rgba::BLACK, 1.0, PaintMode::Paint);
        assert!(s.add_dabs(&[dab(-100.0, -100.0, 10.0), dab(f32::NAN, 1.0, 3.0)]).is_empty());
        assert!(s.add_dabs(&[Dab { flow: 0.0, ..dab(10.0, 10.0, 3.0) }]).is_empty());
    }

    #[test]
    fn the_opacity_ceiling_holds_however_often_stamps_land() {
        let mut layer = Raster::new(50, 50);
        let mut s = StrokePaint::round(&layer, Rgba::BLACK, 1.0, PaintMode::Paint);
        let dabs: Vec<_> = (0..20).map(|_| Dab { opacity: 0.4, flow: 0.5, ..dab(25.0, 25.0, 8.0) }).collect();
        let r = s.add_dabs(&dabs);
        s.apply(&mut layer, r);
        assert_eq!(layer.pixel(25, 25)[3], 102);
    }

    #[test]
    fn a_shape_picture_turns_and_flips_with_the_stamp() {
        let mut b = BrushSettings::new_brush();
        b.shape = "tooncraft.texture.shape.flat_tip".into();
        let layer = Raster::new(100, 100);
        let paint = |b: &BrushSettings, angle: f32| {
            let mut s = StrokePaint::new(&layer, Rgba::BLACK, 1.0, b, PaintMode::Paint);
            let mut out = layer.clone();
            let r = s.add_dabs(&[Dab { angle, ..dab(50.0, 50.0, 30.0) }]);
            s.apply(&mut out, r);
            out
        };
        // the flat tip is wide across and thin up and down; turned a quarter it stands up
        let flat = paint(&b, 0.0);
        assert!(flat.pixel(70, 50)[3] > 128 && flat.pixel(50, 70)[3] < 10);
        let turned = paint(&b, std::f32::consts::FRAC_PI_2);
        assert!(turned.pixel(50, 70)[3] > 128 && turned.pixel(70, 50)[3] < 10);
        // it is the same both ways across, so flipping it changes little
        let flipped = paint(&BrushSettings { shape_flip_x: true, ..b.clone() }, 0.0);
        assert!(flipped.pixel(70, 50)[3].abs_diff(flat.pixel(30, 50)[3]) <= 2);
        // inverted, the middle is clear and the corners painted
        let inv = paint(&BrushSettings { shape_inverted: true, ..b.clone() }, 0.0);
        assert!(inv.pixel(50, 50)[3] < 10 && inv.pixel(25, 25)[3] > 200);
    }

    #[test]
    fn a_stamps_grain_is_fixed_to_the_canvas_as_far_as_its_movement() {
        let mut b = BrushSettings::new_brush();
        b.grain = "tooncraft.texture.grain.noise".into();
        let layer = Raster::new(96, 48);
        // one stamp at a place, read along a row through it, shifted back by where it was laid
        let row = |movement: f32, at: f32| {
            let mut s = StrokePaint::new(&layer, Rgba::BLACK, 1.0, &b, PaintMode::Paint);
            let mut out = layer.clone();
            let r = s.add_dabs(&[Dab { grain_depth: 1.0, grain_movement: movement, ..dab(at, 24.0, 16.0) }]);
            s.apply(&mut out, r);
            (0..96).map(|x| out.pixel(x, 24)[3]).collect::<Vec<_>>()
        };
        // fixed to the canvas: two stamps overlapping read the same grain where they overlap
        let (a, c) = (row(1.0, 40.0), row(1.0, 50.0));
        assert!((40..50).all(|x| a[x] == c[x]), "{a:?} {c:?}");
        // fixed to the stamp: each the same picture where it lies, shifted with it
        let (a, c) = (row(0.0, 40.0), row(0.0, 50.0));
        assert!((30..50).all(|x| a[x] == c[x + 10]));
        assert!((40..50).any(|x| a[x] != c[x]));
        // the grain's tile is its picture's size times the scale
        let tile = |scale: f32| Look::of(&BrushSettings { grain_scale: scale, ..b.clone() }).grain_tile;
        assert_eq!((tile(1.0), tile(0.5)), (256.0, 128.0));
    }

    #[test]
    fn a_stroke_lies_at_the_least_opacity_and_toward_the_greatest_by_its_strength() {
        let b = BrushSettings { min_opacity: 0.2, max_opacity: 0.6, ..BrushSettings::new_brush() };
        let layer = Raster::new(20, 20);
        let at = |strength: f32| {
            let mut s = StrokePaint::new(&layer, Rgba::BLACK, strength, &b, PaintMode::Paint);
            let mut out = layer.clone();
            let r = s.add_dabs(&[dab(10.0, 10.0, 5.0)]);
            s.apply(&mut out, r);
            out.pixel(10, 10)[3]
        };
        // 0.2, 0.4 and 0.6 of 255
        assert_eq!((at(0.0), at(0.5), at(1.0)), (51, 102, 153));
    }

    #[test]
    fn grain_bites_into_stamps_and_whole_strokes() {
        let mut b = BrushSettings::new_brush();
        b.grain = "tooncraft.texture.grain.noise".into();
        let layer = Raster::new(64, 64);
        let painted = |b: &BrushSettings| {
            let mut s = StrokePaint::new(&layer, Rgba::BLACK, 1.0, b, PaintMode::Paint);
            let mut out = layer.clone();
            let r = s.add_dabs(&[Dab { grain_depth: b.grain_depth, ..dab(32.0, 32.0, 20.0) }]);
            s.apply(&mut out, r);
            (0..64).map(|x| out.pixel(x, 32)[3]).collect::<Vec<_>>()
        };
        let stamp = painted(&b);
        assert!(stamp.iter().filter(|a| **a > 0).any(|a| *a < 200));
        b.grain_mode = GrainMode::PerStroke;
        let stroke = painted(&b);
        assert!(stroke.iter().filter(|a| **a > 0).any(|a| *a < 200));
        b.grain_depth = 0.0;
        assert!(painted(&b).iter().skip(20).take(24).all(|a| *a == 255));
    }

    #[test]
    fn blend_modes_and_drawing_behind_treat_the_picture_under_it() {
        let mut layer = Raster::new(20, 20);
        let mut red = StrokePaint::round(&layer, Rgba::from_rgb_hex(0xFF0000), 1.0, PaintMode::Paint);
        let r = red.add_dabs(&[dab(5.0, 10.0, 4.0)]);
        red.apply(&mut layer, r);
        let b = BrushSettings { draw_behind: true, ..BrushSettings::new_brush() };
        let mut behind = StrokePaint::new(&layer, Rgba::from_rgb_hex(0x0000FF), 1.0, &b, PaintMode::Paint);
        let r = behind.add_dabs(&[dab(8.0, 10.0, 6.0)]);
        behind.apply(&mut layer, r);
        assert_eq!(layer.pixel(5, 10), [255, 0, 0, 255]);
        assert_eq!(layer.pixel(12, 10), [0, 0, 255, 255]);
        let m = BrushSettings { blend_mode: BlendMode::Multiply, ..BrushSettings::new_brush() };
        let mut multiply = StrokePaint::new(&layer, Rgba::from_rgb_hex(0x808080), 1.0, &m, PaintMode::Paint);
        let r = multiply.add_dabs(&[dab(5.0, 10.0, 2.0)]);
        multiply.apply(&mut layer, r);
        assert_eq!(layer.pixel(5, 10), [128, 0, 0, 255]);
    }

    #[test]
    fn the_second_brush_carves_the_first() {
        let mut b = BrushSettings::new_brush();
        let mut kept = None;
        b.set_dual(true, &mut kept);
        let mut layer = Raster::new(60, 20);
        let mut s = StrokePaint::new(&layer, Rgba::BLACK, 1.0, &b, PaintMode::Paint);
        let r = s.add_dabs(&[dab(15.0, 10.0, 8.0), dab(45.0, 10.0, 8.0), Dab { second: true, ..dab(15.0, 10.0, 8.0) }]);
        s.apply(&mut layer, r);
        // multiplied: only where both brushes went
        assert_eq!(layer.pixel(15, 10)[3], 255);
        assert_eq!(layer.pixel(45, 10)[3], 0);
    }

    #[test]
    fn a_stroke_held_in_a_selection_takes_no_more_than_it_covers() {
        // selected: the left part fully, a strip at half, nothing beyond (no tile on the right)
        let mut sel = Raster::new(130, 20);
        sel.paste(0, 0, 30, 20, &[255; 4].repeat(600));
        sel.paste(30, 0, 10, 20, &[128; 4].repeat(200));
        let mut layer = Raster::new(130, 20);
        let mut s = StrokePaint::round(&layer, Rgba::BLACK, 1.0, PaintMode::Paint).held_in(sel);
        let dabs: Vec<Dab> = (0..13).map(|i| dab(5.0 + 10.0 * i as f32, 10.0, 8.0)).collect();
        let r = s.add_dabs(&dabs);
        s.apply(&mut layer, r);
        assert_eq!(layer.pixel(15, 10)[3], 255);
        assert_eq!(layer.pixel(35, 10)[3], 128);
        assert_eq!(layer.pixel(50, 10)[3], 0);
        assert_eq!(layer.pixel(100, 10)[3], 0);
        // a mask of another size is left out
        let free = StrokePaint::round(&layer, Rgba::BLACK, 1.0, PaintMode::Paint).held_in(Raster::new(5, 5));
        assert!(free.clip.is_none());
    }

    #[test]
    fn stamps_of_their_own_colour_leave_it() {
        let b = BrushSettings { hue_jitter: 1.0, ..BrushSettings::new_brush() };
        let mut layer = Raster::new(40, 20);
        let mut s = StrokePaint::new(&layer, Rgba::BLACK, 1.0, &b, PaintMode::Paint);
        let green = Some(Rgba::from_rgb_hex(0x00FF00));
        let r = s.add_dabs(&[dab(10.0, 10.0, 5.0), Dab { colour: green, ..dab(30.0, 10.0, 5.0) }]);
        s.apply(&mut layer, r);
        assert_eq!(layer.pixel(10, 10), [0, 0, 0, 255]);
        assert_eq!(layer.pixel(30, 10), [0, 255, 0, 255]);
    }
}
