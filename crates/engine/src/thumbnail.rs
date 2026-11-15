//! A drawing's small picture for its timeline cell: its visible layers composited over clear (each
//! where its transform puts it on the drawing's first frame, masks laid as they show), filling the cell (the canvas scaled to
//! cover it, centred, its overflow cut off), each pixel the average of a few samples of the canvas
//! under it. Premultiplied RGBA.

use std::hash::{Hash, Hasher};

use crate::geom::Affine;
use crate::mask::{Layered, arrange, colour_over};
use crate::project::{Drawing, DrawingLayer};
use crate::transform::{back_map, pixel_under};

/// Where a layer shows on its drawing's first frame.
fn first_frame_map(layer: &DrawingLayer) -> crate::geom::Affine {
    layer.matrix_at(0, 1, false)
}

/// Changes whenever what the drawing's thumbnail shows changes: its layers, their visibility and
/// opacity, and every tile's version.
pub fn version(drawing: &Drawing) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for layer in &drawing.layers {
        layer_version(layer).hash(&mut h);
    }
    h.finish()
}

/// Changes whenever the layer's picture, visibility, opacity or masking changes.
pub fn layer_version(layer: &DrawingLayer) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (layer.id, layer.visible, layer.opacity.to_bits()).hash(&mut h);
    let m = layer.masking;
    (m.clipped, m.hidden, m.inverted).hash(&mut h);
    let m = first_frame_map(layer);
    [m.a, m.b, m.c, m.d, m.e, m.f].map(f32::to_bits).hash(&mut h);
    let (cols, rows) = layer.pixels.grid();
    for ty in 0..rows {
        for tx in 0..cols {
            layer.pixels.tile_version(tx, ty).hash(&mut h);
        }
    }
    h.finish()
}

/// The drawing's picture, `width` × `height` pixels (at least one each way), its masks laid as
/// they show.
pub fn render(drawing: &Drawing, width: u32, height: u32) -> Vec<u8> {
    let stack = drawing
        .layers
        .iter()
        .rev()
        .map(|l| {
            let shows = l.visible && l.opacity > 0.0;
            (l.masking, if shows { vec![Layered::One((l, back_map(first_frame_map(l))))] } else { Vec::new() })
        })
        .collect();
    let canvas = drawing.layers.first().map(|l| (l.pixels.width(), l.pixels.height()));
    render_items(&arrange(stack), canvas, width, height)
}

/// One layer's picture, whether it shows or not, unmasked (the Layers panel's thumbnail).
pub fn render_layer(layer: &DrawingLayer, width: u32, height: u32) -> Vec<u8> {
    let whole = DrawingLayer { opacity: 1.0, ..layer.clone() };
    let items = [Layered::One((&whole, back_map(first_frame_map(&whole))))];
    render_items(&items, Some((whole.pixels.width(), whole.pixels.height())), width, height)
}

/// `items` (layers and where they show, bottom first) composited on a canvas of `canvas` pixels,
/// `width` × `height` pixels.
fn render_items(
    items: &[Layered<(&DrawingLayer, Option<Affine>)>],
    canvas: Option<(u32, u32)>,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let (w, h) = (width.clamp(1, 1024), height.clamp(1, 1024));
    let mut out = vec![0u8; (w * h * 4) as usize];
    let Some((cw, ch)) = canvas.filter(|_| !items.is_empty()) else { return out };
    let (cw, ch) = (cw as f32, ch as f32);
    let scale = (w as f32 / cw).max(h as f32 / ch);
    let (ox, oy) = ((cw - w as f32 / scale) / 2.0, (ch - h as f32 / scale) / 2.0);
    // samples across each output pixel: enough to see thin lines, at most four by four
    let n = (1.0 / scale).ceil().clamp(1.0, 4.0) as u32;
    let step = 1.0 / (scale * n as f32);
    for (i, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i as u32 % w) as f32, (i as u32 / w) as f32);
        let mut sum = [0.0f32; 4];
        for sy in 0..n {
            for sx in 0..n {
                let cx = ox + x / scale + (sx as f32 + 0.5) * step;
                let cy = oy + y / scale + (sy as f32 + 0.5) * step;
                if cx < 0.0 || cy < 0.0 {
                    continue;
                }
                let c = colour_over([0.0; 4], items, &|&(l, back): &(&DrawingLayer, Option<Affine>)| {
                    pixel_under(&l.pixels, back, cx, cy).map(|v| f32::from(v) / 255.0 * l.opacity)
                });
                for (a, c) in sum.iter_mut().zip(c) {
                    *a += c;
                }
            }
        }
        let count = (n * n) as f32;
        for (p, v) in px.iter_mut().zip(sum) {
            *p = (v / count * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Project;
    use crate::raster::TILE;

    #[test]
    fn the_thumbnail_covers_the_cell_and_follows_changes() {
        let mut p = Project::new("t", 200, 100, 24);
        let mut d = p.new_drawing(1, 1);
        let blank = version(&d);
        assert!(render(&d, 40, 25).iter().all(|v| *v == 0));
        // paint the left half black
        for ty in 0..2 {
            let tile = d.layers[0].pixels.tile_mut(0, ty).unwrap();
            for px in tile.px.as_chunks_mut::<4>().0 {
                px.copy_from_slice(&[0, 0, 0, 255]);
            }
            let tile = d.layers[0].pixels.tile_mut(1, ty).unwrap();
            for (i, px) in tile.px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                if (i as u32 % TILE) < 36 {
                    px.copy_from_slice(&[0, 0, 0, 255]);
                }
            }
        }
        assert_ne!(version(&d), blank);
        // 200 x 100 covering 40 x 25: scaled by 0.25, 160 x 100 of the canvas shown, from x 20
        let t = render(&d, 40, 25);
        assert_eq!(t.len(), 40 * 25 * 4);
        let at = |x: usize, y: usize| t[(y * 40 + x) * 4 + 3];
        assert_eq!(at(0, 12), 255);
        assert_eq!(at(39, 12), 0);
        // canvas x 100 is thumbnail x 20
        assert!(at(19, 0) == 255 && at(20, 0) == 0);
        d.layers[0].visible = false;
        assert!(render(&d, 40, 25).iter().all(|v| *v == 0));
    }

    #[test]
    fn a_drawing_s_thumbnail_shows_its_masks_and_a_layer_s_its_own_pixels() {
        let mut p = Project::new("t", 100, 100, 24);
        let mut d = p.new_drawing(1, 1);
        let top = p.new_drawing_layer("top");
        d.layers.insert(0, top);
        // the base: the left half; the top layer: everything, masked by it
        d.layers[1].pixels.paste(0, 0, 50, 100, &[0, 0, 0, 255].repeat(50 * 100));
        d.layers[0].pixels.paste(0, 0, 100, 100, &[255, 0, 0, 255].repeat(100 * 100));
        let before = version(&d);
        d.layers[0].masking.clipped = true;
        assert_ne!(version(&d), before);
        let t = render(&d, 10, 10);
        let at = |t: &[u8], x: usize| t[(5 * 10 + x) * 4..(5 * 10 + x) * 4 + 4].to_vec();
        assert_eq!(at(&t, 2), vec![255, 0, 0, 255]);
        assert_eq!(at(&t, 7), vec![0, 0, 0, 0]);
        // the layer's own thumbnail: all of it
        assert_eq!(at(&render_layer(&d.layers[0], 10, 10), 7), vec![255, 0, 0, 255]);
    }
}
