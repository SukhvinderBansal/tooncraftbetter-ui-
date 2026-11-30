//! Shape pictures drawn at the size a stamp lays them.
//!
//! A stamp a few pixels across reading its shape straight from the picture (hundreds of pixels
//! across) would pick a handful of the picture's pixels, a different handful each time the stamp
//! moves by part of a pixel: small textured stamps would speckle and flicker along a stroke. Each
//! shape is instead read as drawn at the whole-pixel size the stamp is laid at (a stamp under one
//! and a half pixels: one pixel):
//!
//! - anti-aliased, from the shape drawn once for that size, each of its pixels the picture's
//!   average over the area it stands for, with a clear pixel all round that the stamp's edge fades
//!   into as it is read between pixels (a stamp as large as its picture or larger reads the
//!   picture itself: nothing to average); the drawn sizes are kept, the least recently used let go
//!   past [`BUDGET`] bytes;
//! - not anti-aliased, a whole pixel of that size at a time, each the picture's value at its
//!   middle, with nothing past the stamp's square: a pixel brush's stamp lands on whole pixels.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use super::textures::BrushTexture;

/// How many bytes of drawn sizes are kept at most.
pub const BUDGET: usize = 32 << 20;

/// One shape drawn at one whole-pixel size: `n` × `n` pixels inside a clear one all round.
#[derive(Debug, PartialEq)]
pub struct ShapeCell {
    n: usize,
    /// The bordered square's values, row by row (white = paint).
    px: Vec<u8>,
}

impl ShapeCell {
    /// Its size in whole pixels (without the border).
    pub fn size(&self) -> usize {
        self.n
    }

    fn side(&self) -> usize {
        self.n + 2
    }

    fn at(&self, i: i64, j: i64) -> f32 {
        let side = self.side() as i64;
        if i < 0 || j < 0 || i >= side || j >= side {
            return 0.0;
        }
        self.px.get((j * side + i) as usize).map_or(0.0, |p| f32::from(*p) / 255.0)
    }

    /// The value at (`u`, `v`) (0..1 across the stamp's square), between its pixels (the border
    /// fading the edge).
    pub fn sample(&self, u: f32, v: f32) -> f32 {
        if !(u.is_finite() && v.is_finite()) {
            return 0.0;
        }
        let n = self.n as f32;
        // (pixel i's middle is at i + 0.5 across the square, i + 1 into the bordered one)
        let (x, y) = (u * n + 0.5, v * n + 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (i, j) = (x0 as i64, y0 as i64);
        let top = self.at(i, j) + (self.at(i + 1, j) - self.at(i, j)) * fx;
        let bottom = self.at(i, j + 1) + (self.at(i + 1, j + 1) - self.at(i, j + 1)) * fx;
        top + (bottom - top) * fy
    }
}

/// The whole-pixel size a stamp `diameter` pixels across is drawn at (under 1.5: one pixel).
pub fn whole_size(diameter: f32) -> usize {
    if diameter.is_finite() && diameter >= 1.5 { diameter.round() as usize } else { 1 }
}

/// `shape` drawn for an anti-aliased stamp `diameter` pixels across (see the module's notes);
/// none when the stamp is as large as the picture or larger, or the picture has no pixels.
pub fn cell(shape: &'static BrushTexture, diameter: f32) -> Option<Arc<ShapeCell>> {
    let side = shape.side();
    let n = whole_size(diameter);
    if n >= side || side < 2 {
        return None;
    }
    let key = (std::ptr::from_ref(shape) as usize, n);
    let cells = cells();
    if let Ok(mut c) = cells.lock()
        && let Some(found) = c.take(key)
    {
        return Some(found);
    }
    let made = Arc::new(draw(shape.pixels(), side, n));
    if let Ok(mut c) = cells.lock() {
        c.keep(key, Arc::clone(&made));
    }
    Some(made)
}

/// `shape`'s value at (`u`, `v`) (0..1 across the stamp's square) for a stamp `diameter` pixels
/// across without anti-aliasing: the whole pixel of its size it falls in, read at that pixel's
/// middle; nothing past the square.
pub fn hard_sample(shape: &BrushTexture, diameter: f32, u: f32, v: f32) -> f32 {
    if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
        return 0.0;
    }
    let (n, side) = (whole_size(diameter), shape.side().max(1));
    let at = |t: f32| {
        let pixel = ((t * n as f32) as usize).min(n - 1);
        (((pixel as f64 + 0.5) * side as f64 / n as f64) as usize).min(side - 1)
    };
    shape.pixels().get(at(v) * side + at(u)).map_or(0.0, |p| f32::from(*p) / 255.0)
}

/// Draws the picture (`side` × `side`) at `n` pixels, each the picture's average over its area,
/// a clear pixel all round.
fn draw(picture: &[u8], side: usize, n: usize) -> ShapeCell {
    let out = n + 2;
    let mut px = vec![0u8; out * out];
    let scale = side as f64 / n as f64;
    // across the rows first, then down
    let spans: Vec<Vec<(usize, f64)>> = (0..n).map(|o| span(o, scale, side)).collect();
    let mut across = vec![0f64; n * side];
    for y in 0..side {
        let Some(row) = picture.get(y * side..(y + 1) * side) else { continue };
        for (o, s) in spans.iter().enumerate() {
            let sum: f64 = s.iter().map(|&(i, w)| f64::from(row.get(i).copied().unwrap_or(0)) * w).sum();
            if let Some(a) = across.get_mut(y * n + o) {
                *a = sum / scale;
            }
        }
    }
    for (oy, s) in spans.iter().enumerate() {
        for ox in 0..n {
            let sum: f64 = s.iter().map(|&(i, w)| across.get(i * n + ox).copied().unwrap_or(0.0) * w).sum();
            if let Some(p) = px.get_mut((oy + 1) * out + ox + 1) {
                *p = (sum / scale).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    ShapeCell { n, px }
}

/// The picture's pixels output pixel `o` covers (`scale` picture pixels each) and how much of each.
fn span(o: usize, scale: f64, side: usize) -> Vec<(usize, f64)> {
    let (a, b) = (o as f64 * scale, (o as f64 + 1.0) * scale);
    let first = a.floor() as usize;
    let last = (b.ceil() as usize).min(side);
    (first..last)
        .filter_map(|i| {
            let w = (b.min(i as f64 + 1.0) - a.max(i as f64)).max(0.0);
            (w > 0.0).then_some((i, w))
        })
        .collect()
}

/// The drawn sizes kept, by picture and size, with when each was last used.
#[derive(Default)]
struct Cells {
    kept: HashMap<(usize, usize), (Arc<ShapeCell>, u64)>,
    bytes: usize,
    clock: u64,
}

impl Cells {
    fn take(&mut self, key: (usize, usize)) -> Option<Arc<ShapeCell>> {
        self.clock += 1;
        let now = self.clock;
        self.kept.get_mut(&key).map(|(c, used)| {
            *used = now;
            Arc::clone(c)
        })
    }

    fn keep(&mut self, key: (usize, usize), cell: Arc<ShapeCell>) {
        let size = cell.px.len();
        if size > BUDGET {
            return;
        }
        self.clock += 1;
        if let Some((old, _)) = self.kept.insert(key, (cell, self.clock)) {
            self.bytes -= old.px.len();
        }
        self.bytes += size;
        while self.bytes > BUDGET {
            let Some(oldest) = self.kept.iter().min_by_key(|(_, (_, used))| *used).map(|(k, _)| *k) else { break };
            if let Some((c, _)) = self.kept.remove(&oldest) {
                self.bytes -= c.px.len();
            }
        }
    }
}

fn cells() -> &'static Mutex<Cells> {
    static CELLS: OnceLock<Mutex<Cells>> = OnceLock::new();
    CELLS.get_or_init(Mutex::default)
}

/// How many bytes the drawn sizes kept hold now.
pub fn kept_bytes() -> usize {
    cells().lock().map_or(0, |c| c.bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brush::textures;

    #[test]
    fn a_stamp_is_drawn_at_its_whole_pixel_size() {
        assert_eq!(whole_size(0.3), 1);
        assert_eq!(whole_size(1.49), 1);
        assert_eq!(whole_size(1.5), 2);
        assert_eq!(whole_size(13.6), 14);
        assert_eq!(whole_size(f32::NAN), 1);
        let chalk = textures::find(textures::CHALK_SCRUB).unwrap();
        let c = cell(chalk, 13.8).unwrap();
        assert_eq!((c.size(), c.side()), (14, 16), "a clear pixel all round");
        // the same size again: the one kept
        assert!(Arc::ptr_eq(&c, &cell(chalk, 14.2).unwrap()));
        assert!(kept_bytes() >= 16 * 16);
        // as large as the picture: read from the picture itself
        assert!(cell(chalk, chalk.side() as f32).is_none());
        assert!(cell(textures::find(textures::PIXEL).unwrap(), 4.0).is_none());
    }

    #[test]
    fn an_anti_aliased_cell_averages_the_area_each_pixel_stands_for() {
        // a 6 × 6 picture of a 2 × 2 white block at its top left, drawn at 4 (1.5 picture pixels
        // a pixel): the block covers pixel (0, 0) whole, a third of (1, 0) and (0, 1), a ninth of
        // (1, 1)
        let mut pic = vec![0u8; 36];
        for y in 0..2 {
            for x in 0..2 {
                pic[y * 6 + x] = 255;
            }
        }
        let c = draw(&pic, 6, 4);
        let v = |x: usize, y: usize| c.px[(y + 1) * 6 + x + 1];
        assert_eq!((v(0, 0), v(1, 0), v(0, 1), v(1, 1), v(2, 2)), (255, 85, 85, 28, 0));
        // the border is clear and the total is kept (4/36 of the picture)
        assert!(c.px[..6].iter().all(|p| *p == 0));
        let total: f32 = c.px.iter().map(|p| f32::from(*p) / 255.0).sum();
        assert!((total - 16.0 * 4.0 / 36.0).abs() < 0.01, "{total}");
        // read between pixels: a pixel's middle gives its value, the square's edge half its own
        assert!((c.sample(0.5 / 4.0, 0.5 / 4.0) - 1.0).abs() < 1e-4);
        assert!((c.sample(0.0, 0.5 / 4.0) - 0.5).abs() < 1e-4);
        // mirrored places read alike (here across the middle of a symmetric row)
        let sym = draw(&[0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0], 4, 3);
        for u in [0.1, 0.27, 0.4] {
            assert!((sym.sample(u, 0.5) - sym.sample(1.0 - u, 0.5)).abs() < 1e-4, "{u}");
        }
    }

    #[test]
    fn a_hard_stamp_reads_whole_pixels_and_nothing_past_them() {
        let disc = textures::find(textures::PIXEL_DISC).unwrap();
        let at = |x: f32, y: f32| hard_sample(disc, 14.0, x / 14.0, y / 14.0);
        // the 14 px disc: all or nothing, symmetric, its rows as a circle in 14 px gives them
        let rows: Vec<usize> =
            (0..14).map(|y| (0..14).filter(|x| at(*x as f32 + 0.5, y as f32 + 0.5) > 0.5).count()).collect();
        assert!((0..14).all(|y| (0..14).all(|x| [0.0, 1.0].contains(&at(x as f32 + 0.5, y as f32 + 0.5)))));
        assert_eq!(rows, rows.iter().rev().copied().collect::<Vec<_>>());
        assert_eq!(rows[7], 14);
        assert!(rows[0] > 0 && rows[0] < 14, "{rows:?}");
        // anywhere inside one pixel reads the same; past the square, nothing
        assert_eq!(at(7.1, 7.2), at(7.9, 7.9));
        assert_eq!(hard_sample(disc, 14.0, -0.01, 0.5), 0.0);
        assert_eq!(hard_sample(disc, 14.0, 1.0, 0.5), 0.0);
        // a one-pixel shape: its square, whatever the stamp's size
        let pixel = textures::find(textures::PIXEL).unwrap();
        assert_eq!((hard_sample(pixel, 3.0, 0.5, 0.5), hard_sample(pixel, 3.0, 1.2, 0.5)), (1.0, 0.0));
    }

    #[test]
    fn drawn_sizes_are_kept_within_their_budget() {
        let mut c = Cells::default();
        let big = |n: usize| Arc::new(ShapeCell { n, px: vec![0; n * n] });
        let side = 2048; // 4 MB each
        for k in 0..12 {
            c.keep((1, k), big(side));
            assert!(c.bytes <= BUDGET);
        }
        assert_eq!(c.kept.len(), BUDGET / (side * side));
        // the ones used last stay
        assert!(c.take((1, 11)).is_some());
        assert!(c.take((1, 0)).is_none());
    }
}
