//! The effect chain: a layer's painted part taken into a working picture, each effect run on it
//! in turn (growing it where an effect spreads past the layer), and the result put back where
//! the layer is, for the layer's own opacity and blending to draw.
//!
//! The working picture is kept within the render quality's size: a layer larger than that is
//! worked on smaller (the effects' sizes scaled with it) and stretched back at the end.

use std::f32::consts::SQRT_2;

use super::{EffectKind, StrokeAlign};
use crate::geom::{Affine, IRect, Vec2};
use crate::raster::Raster;
use crate::vector::VectorArt;

/// The longest side of the picture effects work on, by render quality (low, medium, high, ultra).
pub const QUALITY_CAPS: [u32; 4] = [512, 1024, 2048, 4096];
/// The render quality a new install starts at (high).
pub const DEFAULT_QUALITY: usize = 2;

/// The longest working side for render quality `quality` (0 low … 3 ultra).
pub fn cap(quality: usize) -> u32 {
    QUALITY_CAPS.get(quality).copied().unwrap_or(2048)
}

/// The Gaussian blur's spread for a radius: σ = 0.27 × radius, for each of its two passes
/// ([`effect_blur`]).
pub const SIGMA_PER_RADIUS: f32 = 0.27;

/// A picture effects work on: premultiplied RGBA (0..1 each), row by row.
#[derive(Clone, Debug, PartialEq)]
pub struct Img {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[f32; 4]>,
}

const CLEAR: [f32; 4] = [0.0; 4];

impl Img {
    pub fn new(w: usize, h: usize) -> Img {
        Img { w, h, px: vec![CLEAR; w * h] }
    }

    /// The pixel at `x`, `y`, clear outside.
    pub fn at(&self, x: isize, y: isize) -> [f32; 4] {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
            return CLEAR;
        }
        self.px.get(y as usize * self.w + x as usize).copied().unwrap_or(CLEAR)
    }

    /// The pixel at `x`, `y`, the nearest edge pixel outside.
    pub fn clamped(&self, x: isize, y: isize) -> [f32; 4] {
        if self.w == 0 || self.h == 0 {
            return CLEAR;
        }
        let x = x.clamp(0, self.w as isize - 1) as usize;
        let y = y.clamp(0, self.h as isize - 1) as usize;
        self.px.get(y * self.w + x).copied().unwrap_or(CLEAR)
    }

    /// The picture at position `x`, `y` (pixel centres at halves), mixed from the four pixels
    /// round it; clear (or, with `clamp`, the edge) outside.
    pub fn bilinear(&self, x: f32, y: f32, clamp: bool) -> [f32; 4] {
        let (fx, fy) = (x - 0.5, y - 0.5);
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let (x0, y0) = (x0 as isize, y0 as isize);
        let get = |x: isize, y: isize| if clamp { self.clamped(x, y) } else { self.at(x, y) };
        let (a, b, c, d) = (get(x0, y0), get(x0 + 1, y0), get(x0, y0 + 1), get(x0 + 1, y0 + 1));
        let mut out = CLEAR;
        for (i, o) in out.iter_mut().enumerate() {
            let p = |v: [f32; 4]| v.get(i).copied().unwrap_or(0.0);
            let top = p(a) + (p(b) - p(a)) * tx;
            let bottom = p(c) + (p(d) - p(c)) * tx;
            *o = top + (bottom - top) * ty;
        }
        out
    }

    /// This in a picture `pad` pixels larger on every side, the margin clear.
    fn padded(&self, (left, top, right, bottom): (usize, usize, usize, usize)) -> Img {
        let mut out = Img::new(self.w + left + right, self.h + top + bottom);
        for (y, row) in self.px.chunks(self.w.max(1)).enumerate() {
            let at = (y + top) * out.w + left;
            if let Some(dst) = out.px.get_mut(at..at + row.len()) {
                dst.copy_from_slice(row);
            }
        }
        out
    }

    /// Resized to `w` × `h`: each new pixel the average of what it covers when shrinking, mixed
    /// from its neighbours when growing.
    pub fn resized(&self, w: usize, h: usize) -> Img {
        let (w, h) = (w.max(1), h.max(1));
        if (w, h) == (self.w, self.h) {
            return self.clone();
        }
        let across = resize_axis(self, w, true);
        resize_axis(&across, h, false)
    }
}

/// `img` resized along one axis to `n` pixels.
fn resize_axis(img: &Img, n: usize, across: bool) -> Img {
    let (len, other) = if across { (img.w, img.h) } else { (img.h, img.w) };
    let (w, h) = if across { (n, img.h) } else { (img.w, n) };
    let mut out = Img::new(w, h);
    if len == 0 || other == 0 {
        return out;
    }
    let k = len as f32 / n as f32;
    let get = |i: usize, j: usize| {
        if across { img.clamped(i as isize, j as isize) } else { img.clamped(j as isize, i as isize) }
    };
    fill_rows(&mut out.px, w, &|x, y| {
        // `i` along the axis resized, `j` across it
        let (i, j) = if across { (x, y) } else { (y, x) };
        let mut sum = CLEAR;
        if k > 1.0 {
            // the input span this pixel covers, the end pixels in part
            let (a, b) = (i as f32 * k, (i + 1) as f32 * k);
            let mut at = a.floor();
            while at < b {
                let wgt = (b.min(at + 1.0) - a.max(at)).max(0.0);
                let p = get(at as usize, j);
                for (s, v) in sum.iter_mut().zip(p) {
                    *s += v * wgt;
                }
                at += 1.0;
            }
            for s in &mut sum {
                *s /= k;
            }
        } else {
            let c = (i as f32 + 0.5) * k - 0.5;
            let c0 = c.floor();
            let t = c - c0;
            let (p, q) = (get(c0.max(0.0) as usize, j), get((c0 + 1.0).max(0.0) as usize, j));
            for ((s, a), b) in sum.iter_mut().zip(p).zip(q) {
                *s = a + (b - a) * t;
            }
        }
        sum
    });
    out
}

/// How many threads a large picture is shared among.
fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get()).min(8)
}

/// Runs `f` on bands of `out`'s rows (rows of `w` pixels; `f` is given the band's first row and
/// its pixels), the bands shared among threads when the picture is large. There are more bands
/// than threads, taken in turn, so that threads whose bands hold little take more.
pub(super) fn in_bands(out: &mut [[f32; 4]], w: usize, f: &(dyn Fn(usize, &mut [[f32; 4]]) + Sync)) {
    let w = w.max(1);
    let rows = out.len() / w;
    let threads = threads();
    if out.len() < 1 << 15 || threads < 2 || rows < 2 {
        f(0, out);
        return;
    }
    let per = rows.div_ceil(threads * 4).max(1);
    let bands = std::sync::Mutex::new(out.chunks_mut(per * w).enumerate().collect::<Vec<_>>());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let next = bands.lock().ok().and_then(|mut b| b.pop());
                    let Some((n, band)) = next else { break };
                    f(n * per, band);
                }
            });
        }
    });
}

/// Fills `out` (rows of `w` pixels) by `f(x, y)`, the rows shared among threads when large.
fn fill_rows(out: &mut [[f32; 4]], w: usize, f: &(dyn Fn(usize, usize) -> [f32; 4] + Sync)) {
    let w = w.max(1);
    in_bands(out, w, &|y0, band| {
        for (dy, row) in band.chunks_mut(w).enumerate() {
            for (x, p) in row.iter_mut().enumerate() {
                *p = f(x, y0 + dy);
            }
        }
    });
}

/// Each pixel of `img` made from itself by `f`.
fn map_pixels(img: &mut Img, f: &(dyn Fn([f32; 4]) -> [f32; 4] + Sync)) {
    let w = img.w;
    in_bands(&mut img.px, w, &|_, band| {
        for p in band {
            *p = f(*p);
        }
    });
}

/// Unpremultiplied colour of `p` (alpha floored at 2⁻²³) and its alpha.
fn straight(p: [f32; 4]) -> ([f32; 3], f32) {
    let [r, g, b, a] = p;
    let d = a.max(1.0 / 8_388_608.0);
    ([r / d, g / d, b / d], a)
}

/// A Gaussian blur of spread `sigma` (pixels), in place, the edge pixels repeated outside.
pub fn gaussian_blur(img: &mut Img, sigma: f32) {
    if !super::positive(sigma) || img.w == 0 || img.h == 0 {
        return;
    }
    let reach = (sigma * 4.0).ceil().clamp(1.0, 4096.0) as isize;
    let mut weights: Vec<f32> = (-reach..=reach).map(|i| (-((i * i) as f32) / (2.0 * sigma * sigma)).exp()).collect();
    let total: f32 = weights.iter().sum();
    for wgt in &mut weights {
        *wgt /= total;
    }
    let pass = |src: &Img, across: bool| {
        let mut out = Img::new(src.w, src.h);
        fill_rows(&mut out.px, src.w, &|x, y| {
            let mut sum = CLEAR;
            for (k, wgt) in weights.iter().enumerate() {
                let d = k as isize - reach;
                let p = if across {
                    src.clamped(x as isize + d, y as isize)
                } else {
                    src.clamped(x as isize, y as isize + d)
                };
                for (s, v) in sum.iter_mut().zip(p) {
                    *s += v * wgt;
                }
            }
            sum
        });
        out
    };
    let across = pass(img, true);
    *img = pass(&across, false);
}

/// The blur of the Gaussian Blur and the drop shadow at radius `r`: the Gaussian of σ = 0.27 r
/// run twice over the picture, each time with its edge pixels repeated, so it spreads as one
/// Gaussian of σ = 0.27 √2 r ≈ 0.38 r.
pub fn effect_blur(img: &mut Img, r: f32) {
    gaussian_blur(img, SIGMA_PER_RADIUS * r);
    gaussian_blur(img, SIGMA_PER_RADIUS * r);
}

/// The working picture and where it lies: `origin` is its top-left corner in the layer's
/// pixels, `scale` its pixels per layer pixel.
struct Work {
    img: Img,
    origin: Vec2,
    scale: f32,
}

impl Work {
    /// Shrinks the picture by `f` (below 1).
    fn shrink(&mut self, f: f32) {
        let w = ((self.img.w as f32 * f).round() as usize).max(1);
        let h = ((self.img.h as f32 * f).round() as usize).max(1);
        let actual = w as f32 / self.img.w.max(1) as f32;
        self.img = self.img.resized(w, h);
        self.scale *= actual;
    }
}

/// How far an effect grows the picture on each side (left, top, right, bottom), in working
/// pixels, at `scale` (the picture lying at `origin` in the layer's pixels).
fn growth(
    kind: &EffectKind,
    (scale, origin): (f32, Vec2),
    linear: [f32; 4],
    (w, h): (usize, usize),
) -> (usize, usize, usize, usize) {
    let past = |r: [f32; 4]| {
        let side = |v: f32| v.clamp(0.0, 1.0e6) as usize;
        (side(-r[0]), side(-r[1]), side(r[2] - w as f32), side(r[3] - h as f32))
    };
    match kind {
        EffectKind::Warp(warp) => past(warp_rect(warp, (w, h))),
        EffectKind::Perspective(p) => past(perspective_rect(p, (w, h))),
        EffectKind::Mesh(m) => mesh_rect(m, scale, origin).map_or((0, 0, 0, 0), past),
        EffectKind::GaussianBlur { radius, clip_to_bounds: false } => {
            let g = (radius * scale).floor().max(0.0) as usize;
            (g, g, g, g)
        }
        EffectKind::DropShadow { radius, offset, global, .. } => {
            let (r, o) = shadow_reach(*radius, *offset, *global, scale, linear);
            let (w, h) = (w as f32, h as f32);
            let left = (o.x - r).floor().min(0.0);
            let top = (o.y - r).floor().min(0.0);
            let right = (w + o.x + r).ceil().max(w) - w;
            let bottom = (h + o.y + r).ceil().max(h) - h;
            let side = |v: f32| v.abs().min(1.0e6) as usize;
            (side(left), side(top), side(right), side(bottom))
        }
        EffectKind::Stroke { width, align, anti_alias, .. } => {
            let p = stroke_pad(*width * scale, *align, *anti_alias, scale);
            (p, p, p, p)
        }
        _ => (0, 0, 0, 0),
    }
}

/// A shadow's blur radius and offset in working pixels: in global space taken back through the
/// layer's own turn and scale (`linear`, its 2 × 2 map a, b, c, d onto the canvas).
pub(super) fn shadow_reach(radius: f32, offset: Vec2, global: bool, scale: f32, linear: [f32; 4]) -> (f32, Vec2) {
    let (mut r, mut o) = (radius * scale, offset * scale);
    if global {
        let [a, b, c, d] = linear;
        let det = a * d - b * c;
        if det != 0.0 && det.is_finite() {
            let inv = |v: Vec2| Vec2::new((d * v.x - c * v.y) / det, (-b * v.x + a * v.y) / det);
            o = inv(o);
            r = inv(Vec2::new(r / SQRT_2, r / SQRT_2)).length();
        }
    }
    (r, o)
}

/// The margin a stroke adds round the picture.
fn stroke_pad(w: f32, align: StrokeAlign, anti_alias: bool, scale: f32) -> usize {
    let extra = if anti_alias { scale } else { 0.0 };
    let p = match align {
        StrokeAlign::Inside => scale,
        StrokeAlign::Center => w / 2.0 + extra,
        StrokeAlign::Outside => w + extra,
    };
    p.floor().clamp(0.0, 1.0e6) as usize
}

/// Whether `effects` need a layer drawn from shapes worked on at the quality's full size rather
/// than at its pixels' (pixelate, halftone, perspective, mesh and warp).
pub fn needs_full_size(effects: &[EffectKind]) -> bool {
    effects.iter().any(|k| {
        matches!(
            k,
            EffectKind::Pixelate { .. }
                | EffectKind::Halftone { .. }
                | EffectKind::Perspective(_)
                | EffectKind::Mesh(_)
                | EffectKind::Warp(_)
        )
    })
}

/// The working pixels per layer pixel for shapes whose box is `bounds`: the box fitted into a
/// square `cap` a side (its longer side made `cap` long); none for an empty box.
pub fn full_size_scale(bounds: IRect, cap: u32) -> Option<f32> {
    let longest = bounds.width().max(bounds.height());
    (longest > 0 && !bounds.is_empty()).then(|| cap.max(4) as f32 / longest as f32)
}

/// Shapes (or what a group or row holds) drawn at the quality's full size: the picture their
/// effects start from, kept while only the effects change (a warp being dragged).
#[derive(Clone, Debug, PartialEq)]
pub struct FullPicture {
    w: usize,
    h: usize,
    /// Premultiplied RGBA, row by row.
    bytes: Vec<u8>,
    /// Its top left corner in the layer's pixels, and its pixels per layer pixel.
    origin: Vec2,
    scale: f32,
}

impl FullPicture {
    /// What lies in `bounds` (the layer's pixels) drawn by `draw` at the quality's full size (see
    /// [`full_size_scale`]); `draw` is given the map from the layer's pixels onto the picture and
    /// the picture's size. None for an empty box.
    pub fn draw(bounds: IRect, cap: u32, draw: impl FnOnce(Affine, u32, u32) -> Raster) -> Option<FullPicture> {
        let s = full_size_scale(bounds, cap)?;
        let side = |v: u32| (v as f32 * s).ceil().clamp(1.0, cap.max(4) as f32) as u32;
        let (w, h) = (side(bounds.width()), side(bounds.height()));
        let origin = Vec2::new(bounds.x0 as f32, bounds.y0 as f32);
        let m = Affine { a: s, b: 0.0, c: 0.0, d: s, e: -origin.x * s, f: -origin.y * s };
        let bytes = draw(m, w, h).read_rect(IRect::new(0, 0, w as i32, h as i32));
        Some(FullPicture { w: w as usize, h: h as usize, bytes, origin, scale: s })
    }

    /// Its size in pixels.
    pub fn size(&self) -> (usize, usize) {
        (self.w, self.h)
    }

    /// Its pixels per layer pixel.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// The working picture it starts.
    fn work(&self) -> Work {
        let mut img = Img::new(self.w, self.h);
        let (w, bytes) = (self.w, &self.bytes);
        in_bands(&mut img.px, w, &|y0, band| {
            let from = bytes.get(y0 * w * 4..).unwrap_or_default();
            for (p, b) in band.iter_mut().zip(from.as_chunks::<4>().0) {
                *p = b.map(|v| f32::from(v) / 255.0);
            }
        });
        Work { img, origin: self.origin, scale: self.scale }
    }

    /// Runs `effects` on it, the result brought back to the pixels of a layer `width` × `height`.
    pub fn apply(&self, (width, height): (u32, u32), effects: &[EffectKind], cap: u32, linear: [f32; 4]) -> Raster {
        run_all(self.work(), effects, cap, linear, (width, height))
    }
}

/// Runs `effects` on the shapes `art` (in a layer `width` × `height`), drawn at the quality's full
/// size (see [`full_size_scale`]) rather than at the layer's pixels, the result brought back to them.
/// None when there is nothing to draw differently.
pub fn apply_art(
    art: &VectorArt,
    size: (u32, u32),
    effects: &[EffectKind],
    cap: u32,
    linear: [f32; 4],
) -> Option<Raster> {
    if effects.is_empty() {
        return None;
    }
    let full = FullPicture::draw(art.bounds(), cap, |m, w, h| art.mapped(m).render(w, h))?;
    Some(full.apply(size, effects, cap, linear))
}

/// Runs `effects` (in order; see [`super::drawn_at`]) on `layer`'s painted part. `linear` is the
/// layer's 2 × 2 map onto the canvas (for shadows in global space), `cap` the longest working
/// side. None when there is nothing to draw differently: no effects, or nothing painted.
pub fn apply(layer: &Raster, effects: &[EffectKind], cap: u32, linear: [f32; 4]) -> Option<Raster> {
    if effects.is_empty() {
        return None;
    }
    let rect = layer.painted_bounds();
    if rect.is_empty() {
        return None;
    }
    let bytes = layer.read_rect(rect);
    let px = bytes.as_chunks::<4>().0.iter().map(|p| p.map(|v| f32::from(v) / 255.0)).collect();
    let img = Img { w: rect.width() as usize, h: rect.height() as usize, px };
    let work = Work { img, origin: Vec2::new(rect.x0 as f32, rect.y0 as f32), scale: 1.0 };
    Some(run_all(work, effects, cap, linear, (layer.width(), layer.height())))
}

/// Runs `effects` on the working picture within `cap` pixels a side, then puts it back on a picture
/// `size` big.
fn run_all(mut work: Work, effects: &[EffectKind], cap: u32, linear: [f32; 4], (width, height): (u32, u32)) -> Raster {
    let cap = cap.max(4) as usize;
    let longest = work.img.w.max(work.img.h);
    if longest > cap {
        work.shrink(cap as f32 / longest as f32);
    }
    for kind in effects {
        let (l, t, r, b) = growth(kind, (work.scale, work.origin), linear, (work.img.w, work.img.h));
        let grown = (work.img.w + l + r).max(work.img.h + t + b);
        let fit = if grown > cap - 2 { (cap - 2) as f32 / grown as f32 } else { 1.0 };
        // a warp, a perspective or a mesh draws its picture that much smaller itself (one pass);
        // the others work on the picture made smaller first
        let shift = match run_in_place(kind, &mut work, linear, fit) {
            Some((l, t)) => Vec2::new(l as f32, t as f32),
            None => bend_pass(kind, &mut work, fit),
        };
        work.origin = work.origin - shift * (1.0 / work.scale);
    }
    place(work, width, height)
}

/// `img` (its top left at `origin` in the layer's pixels, `s` of its pixels to one of the layer's,
/// `s` above 1) brought to the layer's pixels from (`x0`, `y0`), `w` × `h` of them: each the average
/// of the part of `img` it covers (clear past its edges), across and then down.
fn averaged(img: &Img, origin: Vec2, s: f32, (x0, y0): (i32, i32), (w, h): (usize, usize)) -> Img {
    // the sum of `get` over the span `a..b` (the end pixels in part), shared by `s`
    let gather = |a: f32, b: f32, len: usize, get: &dyn Fn(usize) -> [f32; 4]| {
        let mut sum = CLEAR;
        let end = b.min(len as f32);
        let mut at = a.floor().max(0.0);
        while at < end {
            let wgt = (b.min(at + 1.0) - a.max(at)).max(0.0);
            for (t, v) in sum.iter_mut().zip(get(at as usize)) {
                *t += v * wgt;
            }
            at += 1.0;
        }
        sum.map(|v| v / s)
    };
    let span = |p: usize, start: i32, o: f32| {
        let p = p as f32 + start as f32 - o;
        (p * s, (p + 1.0) * s)
    };
    let mut across = Img::new(w, img.h);
    fill_rows(&mut across.px, w, &|x, y| {
        let (a, b) = span(x, x0, origin.x);
        gather(a, b, img.w, &|i| img.at(i as isize, y as isize))
    });
    let mut out = Img::new(w, h);
    fill_rows(&mut out.px, w, &|x, y| {
        let (a, b) = span(y, y0, origin.y);
        gather(a, b, across.h, &|j| across.at(x as isize, j as isize))
    });
    out
}

/// The working picture put back on a picture of the layer's size: each of the layer's pixels the
/// average of what it covers when it was worked on larger, else mixed from the pixels round it.
fn place(work: Work, width: u32, height: u32) -> Raster {
    let mut out = Raster::new(width, height);
    let s = work.scale;
    let (ox, oy) = (work.origin.x, work.origin.y);
    let x0 = ox.floor().max(0.0) as i32;
    let y0 = oy.floor().max(0.0) as i32;
    let x1 = (ox + work.img.w as f32 / s).ceil().min(width as f32) as i32;
    let y1 = (oy + work.img.h as f32 / s).ceil().min(height as f32) as i32;
    if x1 <= x0 || y1 <= y0 || s.is_nan() || s <= 0.0 {
        return out;
    }
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let placed = if s > 1.0 {
        averaged(&work.img, work.origin, s, (x0, y0), (w, h))
    } else {
        let exact = s == 1.0 && ox.fract() == 0.0 && oy.fract() == 0.0;
        let mut placed = Img::new(w, h);
        fill_rows(&mut placed.px, w, &|x, y| {
            let (x, y) = (x as i32 + x0, y as i32 + y0);
            if exact {
                work.img.at((x as f32 - ox) as isize, (y as f32 - oy) as isize)
            } else {
                work.img.bilinear((x as f32 + 0.5 - ox) * s, (y as f32 + 0.5 - oy) * s, false)
            }
        });
        placed
    };
    let mut bytes = vec![0u8; w * h * 4];
    for (p, &v) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(&placed.px) {
        let a = v[3].clamp(0.0, 1.0);
        for (k, (o, c)) in p.iter_mut().zip(v).enumerate() {
            // premultiplied: no colour above its alpha
            let c = if k < 3 { c.clamp(0.0, a) } else { a };
            *o = (c * 255.0).round() as u8;
        }
    }
    out.paste(x0, y0, w as u32, h as u32, &bytes);
    out
}

/// The rectangle (working pixels, whole) a warp's picture covers over a working picture of `w` ×
/// `h`: round its points.
fn warp_rect(warp: &crate::distort::Warp, (w, h): (usize, usize)) -> [f32; 4] {
    let r = super::warp::reach(warp, [0.0, 0.0, w as f32, h as f32]);
    [r[0].floor(), r[1].floor(), r[2].ceil(), r[3].ceil()]
}

/// The rectangle (working pixels, whole) a perspective's picture covers over a working picture of
/// `w` x `h`: round its corners.
fn perspective_rect(p: &crate::distort::Perspective, (w, h): (usize, usize)) -> [f32; 4] {
    let r = super::perspective::reach(p, [0.0, 0.0, w as f32, h as f32]);
    [r[0].floor(), r[1].floor(), r[2].ceil(), r[3].ceil()]
}

/// The rectangle (working pixels, whole) a mesh's picture covers, its points shown in the layer's
/// pixels and the working picture lying at `origin` at `scale`: round where its points show; none
/// when it draws nothing.
fn mesh_rect(m: &super::mesh::Mesh, scale: f32, origin: Vec2) -> Option<[f32; 4]> {
    if !m.draws() {
        return None;
    }
    let mut r = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
    for p in m.shown_points().iter().map(|p| (*p - origin) * scale).filter(|p| p.is_finite()) {
        r = [r[0].min(p.x), r[1].min(p.y), r[2].max(p.x), r[3].max(p.y)];
    }
    let r = r.map(|v| v.clamp(-1.0e6, 1.0e6));
    (r[2] > r[0] && r[3] > r[1]).then(|| [r[0].floor(), r[1].floor(), r[2].ceil(), r[3].ceil()])
}

/// The working picture drawn through `tris` onto a new one covering `rect` (working pixels; past
/// its edges its edge pixels with `clamp`, else clear); how far its corner moved up and left.
fn redrawn(work: &mut Work, tris: &[super::bend::Tri], rect: [f32; 4], clamp: bool) -> Vec2 {
    let [x0, y0, x1, y1] = rect;
    let (w, h) = (((x1 - x0) as usize).max(1), ((y1 - y0) as usize).max(1));
    work.img = super::bend::draw(&work.img, tris, (w, h), Vec2::new(x0, y0), clamp);
    Vec2::new(-x0, -y0)
}

/// A warp, a perspective or a mesh carrying the working picture (the warp's and the perspective's
/// box: the whole of it; the mesh's points in the layer's pixels), drawn `fit` times as large (below
/// 1 when it would pass the quality's size); how far its corner moved.
fn bend_pass(kind: &EffectKind, work: &mut Work, fit: f32) -> Vec2 {
    let (w, h) = (work.img.w as f32, work.img.h as f32);
    let (scale, origin) = (work.scale, work.origin);
    let mut tris = match kind {
        EffectKind::Warp(warp) => super::bend::warp_tris(warp, [0.0, 0.0, w, h]),
        EffectKind::Perspective(p) => super::bend::perspective_tris(p, [0.0, 0.0, w, h]),
        EffectKind::Mesh(m) => {
            if !m.draws() {
                return Vec2::ZERO;
            }
            let to_work = |p: Vec2| (p - origin) * scale;
            let shown = m.shown_points();
            m.triangles()
                .filter_map(|t| {
                    let rest = t.map(|i| m.points.get(i).copied().map(to_work));
                    let now = t.map(|i| shown.get(i).copied().map(to_work));
                    Some(super::bend::Tri {
                        ids: t.map(|i| i as u32),
                        from: [rest[0]?, rest[1]?, rest[2]?],
                        to: [now[0]?, now[1]?, now[2]?],
                        depth: 0.0,
                    })
                })
                .collect()
        }
        _ => return Vec2::ZERO,
    };
    let fit = if fit.is_finite() && fit > 0.0 { fit.min(1.0) } else { 1.0 };
    for t in &mut tris {
        t.to = t.to.map(|p| p * fit);
    }
    let rect = match kind {
        EffectKind::Mesh(m) => mesh_rect(m, scale * fit, origin),
        EffectKind::Warp(warp) => Some(warp_rect(warp, (work.img.w, work.img.h)).map(|v| v * fit)),
        EffectKind::Perspective(p) => Some(perspective_rect(p, (work.img.w, work.img.h)).map(|v| v * fit)),
        _ => None,
    };
    let Some(rect) = rect else { return Vec2::ZERO };
    let rect = [rect[0].floor(), rect[1].floor(), rect[2].ceil(), rect[3].ceil()];
    // the warp and the perspective repeat their edge pixels past their box; the mesh doesn't
    let clamp = !matches!(kind, EffectKind::Mesh(_));
    let shift = redrawn(work, &tris, rect, clamp);
    work.scale *= fit;
    shift
}

/// Runs one effect that works on the picture where it is (made `fit` times as large first); how far
/// it grew on the left and top (none for a warp, a perspective or a mesh, which move it).
fn run_in_place(kind: &EffectKind, work: &mut Work, linear: [f32; 4], fit: f32) -> Option<(usize, usize)> {
    if matches!(kind, EffectKind::Warp(_) | EffectKind::Mesh(_) | EffectKind::Perspective(_)) {
        return None;
    }
    if fit < 1.0 {
        work.shrink(fit);
    }
    let s = work.scale;
    let size = (work.img.w, work.img.h);
    Some(match kind {
        EffectKind::GaussianBlur { radius, clip_to_bounds } => {
            let r = radius * s;
            if !*clip_to_bounds {
                let g = r.floor().max(0.0) as usize;
                work.img = work.img.padded((g, g, g, g));
                effect_blur(&mut work.img, r);
                return Some((g, g));
            }
            effect_blur(&mut work.img, r);
            (0, 0)
        }
        EffectKind::DropShadow { radius, colour, opacity, offset, global } => {
            let grow = growth(kind, (s, work.origin), linear, size);
            let (r, o) = shadow_reach(*radius, *offset, *global, s, linear);
            work.img = drop_shadow(&work.img, grow, r, o, [colour.r, colour.g, colour.b], *opacity);
            (grow.0, grow.1)
        }
        EffectKind::Pixelate { cell_size, pivot } => {
            pixelate(&mut work.img, *cell_size as f32 * s, *pivot);
            (0, 0)
        }
        EffectKind::ChromaKey { colour, threshold, feathering } => {
            chroma_key(&mut work.img, [colour.r, colour.g, colour.b], *threshold, *feathering);
            (0, 0)
        }
        EffectKind::Adjustments { hue, saturation, brightness, contrast } => {
            adjust(&mut work.img, *hue, *saturation, *brightness, *contrast);
            (0, 0)
        }
        EffectKind::Sharpness { amount } => {
            sharpen(&mut work.img, *amount);
            (0, 0)
        }
        EffectKind::Halftone { size: cell, rotation, bleed } => {
            halftone(&mut work.img, cell * s, *rotation, *bleed);
            (0, 0)
        }
        EffectKind::Stroke { width, align, colour, anti_alias } => {
            let p = stroke_pad(width * s, *align, *anti_alias, s);
            work.img = work.img.padded((p, p, p, p));
            super::stroke::stroke(&mut work.img, width * s, *align, *colour, *anti_alias);
            (p, p)
        }
        _ => (0, 0),
    })
}

/// The layer's silhouette in `rgb` at `opacity`, moved by `o` and blurred by `r`, with the layer
/// over it; on a picture grown by `grow`.
fn drop_shadow(img: &Img, grow: (usize, usize, usize, usize), r: f32, o: Vec2, rgb: [f32; 3], opacity: f32) -> Img {
    let (l, t, rr, b) = grow;
    let mut out = Img::new(img.w + l + rr, img.h + t + b);
    let (lf, tf) = (l as f32, t as f32);
    fill_rows(&mut out.px, img.w + l + rr, &|x, y| {
        let a = img.bilinear(x as f32 + 0.5 - lf - o.x, y as f32 + 0.5 - tf - o.y, false)[3] * opacity;
        [rgb[0] * a, rgb[1] * a, rgb[2] * a, a]
    });
    effect_blur(&mut out, r);
    // the layer itself over its shadow
    for (y, row) in img.px.chunks(img.w.max(1)).enumerate() {
        for (x, p) in row.iter().enumerate() {
            if let Some(d) = out.px.get_mut((y + t) * out.w + x + l) {
                let keep = 1.0 - p[3];
                for (d, s) in d.iter_mut().zip(p) {
                    *d = s + *d * keep;
                }
            }
        }
    }
    out
}

/// Cells of `cell` pixels, each showing one pixel of the picture, the grid anchored by `pivot`.
pub(super) fn pixelate(img: &mut Img, cell: f32, pivot: Vec2) {
    if !super::positive(cell) {
        return;
    }
    let (w, h) = (img.w as f32, img.h as f32);
    let gx = (cell - w % cell) * pivot.x;
    let gy = (cell - h % cell) * pivot.y;
    let src = img.clone();
    fill_rows(&mut img.px, src.w, &|x, y| {
        let cx = ((x as f32 + 0.5 + gx) / cell).floor() * cell;
        let cy = ((y as f32 + 0.5 + gy) / cell).floor() * cell;
        src.clamped(cx.floor() as isize, cy.floor() as isize)
    });
}

/// The blue- and red-difference parts (Cb, Cr, without their offset) of a colour.
fn chroma([r, g, b]: [f32; 3]) -> (f32, f32) {
    (-0.168_736 * r - 0.331_264 * g + 0.5 * b, 0.5 * r - 0.418_688 * g - 0.081_312 * b)
}

/// Takes out what lies near `key` in Cb/Cr, its alpha and the key colour itself.
pub(super) fn chroma_key(img: &mut Img, key: [f32; 3], threshold: f32, feathering: f32) {
    let upper = threshold.max(0.0);
    let lower = (upper * (1.0 - feathering)).clamp(0.0, upper);
    let (kb, kr) = chroma(key);
    let top = upper.max(lower).min(1.0);
    map_pixels(img, &|p| {
        let (cb, cr) = chroma([p[0], p[1], p[2]]);
        let d = ((kb - cb).powi(2) + (kr - cr).powi(2)).sqrt();
        let m = if d <= lower {
            0.0
        } else if d < top && top > lower {
            (d - lower) / (top - lower)
        } else {
            1.0
        };
        let k = 1.0 - m;
        [(p[0] - k * key[0]).max(0.0), (p[1] - k * key[1]).max(0.0), (p[2] - k * key[2]).max(0.0), (p[3] - k).max(0.0)]
    });
}

/// Hue turned, then saturation, brightness and contrast changed, on the unpremultiplied colour.
pub(super) fn adjust(img: &mut Img, hue: f32, saturation: f32, brightness: f32, contrast: f32) {
    map_pixels(img, &|p| {
        let (mut c, a) = straight(p);
        if hue != 0.0 {
            let [h, s, v] = to_hsb(c);
            let h = (h + hue).rem_euclid(1.0);
            c = from_hsb([h, s, v]);
        }
        let l = 0.2125 * c[0] + 0.7154 * c[1] + 0.0721 * c[2];
        for v in &mut c {
            *v = l + (*v - l) * (1.0 + saturation);
            *v = (*v + brightness).clamp(0.0, 1.0);
            if contrast != 0.0 {
                *v = (*v - 0.5) * (1.0 + contrast) + 0.5;
            }
        }
        [c[0] * a, c[1] * a, c[2] * a, a]
    });
}

/// Hue (0..1), saturation and brightness of a colour, by the usual branch-free conversion.
pub(super) fn to_hsb([r, g, b]: [f32; 3]) -> [f32; 3] {
    let e = 1.0e-10;
    let p = if g < b { [b, g, -1.0, 2.0 / 3.0] } else { [g, b, 0.0, -1.0 / 3.0] };
    let q = if r < p[0] { [p[0], p[1], p[3], r] } else { [r, p[1], p[2], p[0]] };
    let d = q[0] - q[3].min(q[1]);
    [(q[2] + (q[3] - q[1]) / (6.0 * d + e)).abs(), d / (q[0] + e), q[0]]
}

pub(super) fn from_hsb([h, s, v]: [f32; 3]) -> [f32; 3] {
    let part = |k: f32| {
        let x = ((6.0 * h + k).rem_euclid(6.0) - 3.0).abs() - 1.0;
        v * (1.0 + (x.clamp(0.0, 1.0) - 1.0) * s)
    };
    [part(0.0), part(4.0), part(2.0)]
}

/// Each pixel pushed away from the average of its four neighbours, alpha too.
pub(super) fn sharpen(img: &mut Img, amount: f32) {
    let src = img.clone();
    let k = 5.0 * amount;
    fill_rows(&mut img.px, src.w, &|x, y| {
        let (x, y) = (x as isize, y as isize);
        let mut avg = CLEAR;
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            for (s, v) in avg.iter_mut().zip(src.clamped(x + dx, y + dy)) {
                *s += v / 4.0;
            }
        }
        let (ac, aa) = straight(avg);
        let (cc, ca) = straight(src.clamped(x, y));
        let a = (ca + k * (ca - aa)).clamp(0.0, 1.0);
        let c = |i: usize| {
            let (c, n) = (cc.get(i).copied().unwrap_or(0.0), ac.get(i).copied().unwrap_or(0.0));
            (c + k * (c - n)).clamp(0.0, 1.0) * a
        };
        [c(0), c(1), c(2), a]
    });
}

/// Black dots in a turned grid of `cell` pixels, as large as each cell's colour is dark and
/// opaque; the picture's own colours are dropped.
pub(super) fn halftone(img: &mut Img, cell: f32, rotation: f32, bleed: f32) {
    if !super::positive(cell) {
        return;
    }
    let src = img.clone();
    let (sin, cos) = rotation.sin_cos();
    // into the grid's space and back
    let turn = |p: Vec2| Vec2::new(cos * p.x - sin * p.y, sin * p.x + cos * p.y);
    let back = |p: Vec2| Vec2::new(cos * p.x + sin * p.y, -sin * p.x + cos * p.y);
    let grow = 1.0 + bleed * (SQRT_2 - 1.0);
    let dot = |corner: Vec2, q: Vec2| {
        let m = corner + Vec2::new(cell / 2.0, cell / 2.0);
        let at = back(m);
        let (c, a) = straight(src.clamped(at.x.floor() as isize, at.y.floor() as isize));
        let l = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
        let r = a * 0.5 * (1.0 - l) * cell * grow;
        let d = q.distance(m);
        if d <= r + 1.0 {
            let t = (d + 0.5 - r).clamp(0.0, 1.0);
            1.0 - t * t * (3.0 - 2.0 * t)
        } else {
            0.0
        }
    };
    fill_rows(&mut img.px, src.w, &|x, y| {
        let q = turn(Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
        let corner = Vec2::new((q.x / cell).floor() * cell, (q.y / cell).floor() * cell);
        let d = q - (corner + Vec2::new(cell / 2.0, cell / 2.0));
        let next = if d.x.abs() > d.y.abs() {
            corner + Vec2::new(cell.copysign(d.x), 0.0)
        } else {
            corner + Vec2::new(0.0, cell.copysign(d.y))
        };
        let cov = dot(corner, q).max(dot(next, q));
        [0.0, 0.0, 0.0, cov]
    });
}

#[cfg(test)]
pub(super) fn img_of(w: usize, h: usize, f: impl Fn(usize, usize) -> [f32; 4]) -> Img {
    let mut img = Img::new(w, h);
    for y in 0..h {
        for x in 0..w {
            img.px[y * w + x] = f(x, y);
        }
    }
    img
}

#[cfg(test)]
pub(super) mod passes {
    //! The single passes, for the tests.
    pub(in crate::effects) use super::{
        adjust, chroma_key, from_hsb, halftone, pixelate, shadow_reach, sharpen, to_hsb,
    };
}
