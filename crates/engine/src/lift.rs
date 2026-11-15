//! Pixels lifted out of a pixel layer by a selection, to be moved, turned, scaled and flipped,
//! then dropped back: while lifted, the layer shows what was left and the lifted pixels where
//! their transform puts them; dropping draws them there for good, resampled by the resizing
//! filter.

use crate::geom::{Affine, IRect, Vec2};
use crate::project::Id;
use crate::raster::{Raster, TILE};
use crate::transform::{Transform, place};

/// How lifted pixels are resampled when they are dropped moved, turned or scaled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResizingFilter {
    /// Each pixel takes the one under it.
    Nearest,
    /// Each pixel blends the four nearest.
    #[default]
    Bilinear,
}

impl ResizingFilter {
    pub fn nearest(self) -> bool {
        self == ResizingFilter::Nearest
    }
}

/// Pixels lifted out of a layer.
#[derive(Clone, Debug, PartialEq)]
pub struct Lift {
    /// The layer they came from.
    pub layer: Id,
    /// What the layer keeps meanwhile: its pixels with the lifted part taken out.
    pub rest: Raster,
    /// What was lifted, where it was (the layer's own coordinates).
    pub pixels: Raster,
    /// The box round what was lifted (the layer's own coordinates, `[x0, y0, x1, y1]`).
    pub bounds: [f32; 4],
    /// Where the lifted pixels go: moved, turned, scaled and flipped about the box's middle.
    pub transform: Transform,
}

impl Lift {
    /// Lifts the part of `pixels` (layer `layer`'s) that `mask` covers: each pixel by the mask's
    /// coverage there (its alpha; no mask: all of it). None when nothing painted is covered.
    pub fn take(layer: Id, pixels: &Raster, mask: Option<&Raster>) -> Option<Lift> {
        let mut lifted = pixels.clone();
        let mut rest = Raster::new(pixels.width(), pixels.height());
        if let Some(mask) = mask {
            rest = pixels.clone();
            let (cols, rows) = pixels.grid();
            for ty in 0..rows {
                for tx in 0..cols {
                    if pixels.tile(tx, ty).is_none() {
                        continue;
                    }
                    let cover: Vec<u8> = match mask.tile(tx, ty) {
                        Some(t) => t.px.as_chunks::<4>().0.iter().map(|p| p[3]).collect(),
                        None => vec![0; (TILE * TILE) as usize],
                    };
                    if let Some(t) = lifted.tile_mut(tx, ty) {
                        for (p, c) in t.px.as_chunks_mut::<4>().0.iter_mut().zip(&cover) {
                            *p = p.map(|v| scale(v, *c));
                        }
                    }
                    if let Some(t) = rest.tile_mut(tx, ty) {
                        for (p, c) in t.px.as_chunks_mut::<4>().0.iter_mut().zip(&cover) {
                            *p = p.map(|v| scale(v, 255 - *c));
                        }
                    }
                }
            }
            lifted.drop_clear_tiles();
            rest.drop_clear_tiles();
        }
        let b = lifted.painted_bounds();
        if b.is_empty() {
            return None;
        }
        let bounds = [b.x0 as f32, b.y0 as f32, b.x1 as f32, b.y1 as f32];
        let middle = Vec2::new((bounds[0] + bounds[2]) / 2.0, (bounds[1] + bounds[3]) / 2.0);
        Some(Lift { layer, rest, pixels: lifted, bounds, transform: Transform::still_at(middle) })
    }

    /// The lifted box's middle (the layer's own coordinates).
    pub fn middle(&self) -> Vec2 {
        let [x0, y0, x1, y1] = self.bounds;
        Vec2::new((x0 + x1) / 2.0, (y0 + y1) / 2.0)
    }

    /// The map from where the lifted pixels were to where they go.
    pub fn matrix(&self) -> Affine {
        self.transform.matrix()
    }

    /// Whether they have been moved, turned, scaled or flipped.
    pub fn moved(&self) -> bool {
        !self.transform.is_identity()
    }

    /// The lifted pixels where they go, on a clear picture of the layer's size.
    pub fn placed(&self, filter: ResizingFilter) -> Raster {
        let (w, h) = (self.rest.width(), self.rest.height());
        if !self.moved() {
            return self.pixels.clone();
        }
        place(&self.pixels, self.matrix(), w, h, filter.nearest())
    }

    /// The layer's pixels with the lifted ones dropped where they go (left where they were, the
    /// two parts of a pixel the mask split add up again).
    pub fn dropped(&self, filter: ResizingFilter) -> Raster {
        let mut out = self.rest.clone();
        if self.moved() {
            out.composite_over(&self.placed(filter), 1.0);
        } else {
            let (cols, rows) = out.grid();
            for ty in 0..rows {
                for tx in 0..cols {
                    let Some(top) = self.pixels.tile(tx, ty).cloned() else { continue };
                    let Some(tile) = out.tile_mut(tx, ty) else { continue };
                    for (d, s) in tile.px.iter_mut().zip(top.px.iter()) {
                        *d = d.saturating_add(*s);
                    }
                }
            }
        }
        out.drop_clear_tiles();
        out
    }

    /// Where the lifted box shows (the layer's own coordinates): its corners in turn.
    pub fn corners(&self) -> [Vec2; 4] {
        let [x0, y0, x1, y1] = self.bounds;
        let m = self.matrix();
        [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| m.apply(Vec2::new(x, y)))
    }

    /// The box round what was lifted, as pixels.
    pub fn pixel_bounds(&self) -> IRect {
        let [x0, y0, x1, y1] = self.bounds;
        IRect::new(x0 as i32, y0 as i32, x1 as i32, y1 as i32)
    }
}

/// `v` scaled by coverage `c` (both 0..255), rounded.
fn scale(v: u8, c: u8) -> u8 {
    ((u16::from(v) * u16::from(c) + 127) / 255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paint(r: &mut Raster, x0: u32, y0: u32, x1: u32, y1: u32, px: [u8; 4]) {
        for y in y0..y1 {
            for x in x0..x1 {
                if let Some(t) = r.tile_mut(x / TILE, y / TILE) {
                    let k = (((y % TILE) * TILE + x % TILE) * 4) as usize;
                    t.px[k..k + 4].copy_from_slice(&px);
                }
            }
        }
    }

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    #[test]
    fn lifting_takes_what_the_mask_covers_and_leaves_the_rest() {
        let mut layer = Raster::new(200, 100);
        paint(&mut layer, 10, 10, 30, 30, RED);
        paint(&mut layer, 100, 50, 120, 70, BLUE);
        // a mask over the red square only, half covering its first column
        let mut mask = Raster::new(200, 100);
        paint(&mut mask, 11, 0, 60, 60, [0, 0, 0, 255]);
        paint(&mut mask, 10, 0, 11, 60, [0, 0, 0, 128]);
        let lift = Lift::take(7, &layer, Some(&mask)).unwrap();
        assert_eq!(lift.bounds, [10.0, 10.0, 30.0, 30.0]);
        assert_eq!(lift.pixels.pixel(20, 20), RED);
        assert_eq!(lift.pixels.pixel(10, 20), [128, 0, 0, 128]);
        assert_eq!(lift.pixels.pixel(110, 60), [0; 4]);
        assert_eq!(lift.rest.pixel(20, 20), [0; 4]);
        assert_eq!(lift.rest.pixel(10, 20), [127, 0, 0, 127]);
        assert_eq!(lift.rest.pixel(110, 60), BLUE);
        // not moved: dropping puts everything back as it was (the half pixel's two halves meet)
        assert!(!lift.moved());
        let back = lift.dropped(ResizingFilter::Bilinear);
        assert_eq!(back.pixel(20, 20), RED);
        assert_eq!(back.pixel(110, 60), BLUE);
        assert_eq!(back.pixel(10, 20)[3], 255);
        // nothing painted under the mask: nothing to lift
        let mut empty = Raster::new(200, 100);
        paint(&mut empty, 150, 0, 160, 10, [0, 0, 0, 255]);
        assert!(Lift::take(7, &layer, Some(&empty)).is_none());
    }

    #[test]
    fn dropping_draws_the_lifted_pixels_where_their_transform_puts_them() {
        let mut layer = Raster::new(200, 100);
        paint(&mut layer, 10, 10, 30, 30, RED);
        paint(&mut layer, 100, 50, 120, 70, BLUE);
        let mut lift = Lift::take(7, &layer, None).unwrap();
        assert_eq!(lift.bounds, [10.0, 10.0, 120.0, 70.0]);
        assert_eq!(lift.rest.tile_bounds(), IRect::EMPTY);
        // moved 50 right
        lift.transform.position = lift.transform.position + Vec2::new(50.0, 0.0);
        let out = lift.dropped(ResizingFilter::Nearest);
        assert_eq!(out.pixel(20, 20), [0; 4]);
        assert_eq!(out.pixel(70, 20), RED);
        assert_eq!(out.pixel(160, 60), BLUE);
        // twice the size about the box's middle (65, 40): the red square from -100.. to -60..
        let mut lift = Lift::take(7, &layer, None).unwrap();
        lift.transform.scale = Vec2::new(2.0, 2.0);
        let out = lift.dropped(ResizingFilter::Nearest);
        // (10, 10) goes to (65 - 110, 40 - 60): off the picture; (120, 70) to (175, 100)
        assert_eq!(out.pixel(140, 65), BLUE);
        assert_eq!(out.pixel(174, 99), BLUE);
        assert_eq!(out.pixel(110, 60), [0; 4]);
        // flipped across about the middle: x ↦ 130 - x
        let mut lift = Lift::take(7, &layer, None).unwrap();
        lift.transform.scale = Vec2::new(-1.0, 1.0);
        let out = lift.dropped(ResizingFilter::Bilinear);
        assert_eq!(out.pixel(105, 20), RED);
        assert_eq!(out.pixel(20, 60), BLUE);
        assert_eq!(lift.corners()[0], Vec2::new(120.0, 10.0));
    }

    #[test]
    fn the_filter_takes_the_nearest_pixel_or_blends() {
        let mut layer = Raster::new(64, 64);
        paint(&mut layer, 10, 10, 11, 11, [200, 0, 0, 255]);
        let mut lift = Lift::take(1, &layer, None).unwrap();
        // half a pixel to the right
        lift.transform.position = lift.transform.position + Vec2::new(0.5, 0.0);
        let near = lift.dropped(ResizingFilter::Nearest);
        let blend = lift.dropped(ResizingFilter::Bilinear);
        assert_eq!(near.pixel(10, 10)[3] + near.pixel(11, 10)[3], 255);
        assert_eq!(blend.pixel(10, 10), [100, 0, 0, 128]);
        assert_eq!(blend.pixel(11, 10), [100, 0, 0, 128]);
    }
}
