//! A drawing's small picture for its timeline cell: its visible layers composited over clear (each
//! where its transform puts it on the drawing's first frame, masks laid as they show), filling the cell (the canvas scaled to
//! cover it, centred, its overflow cut off), each pixel the average of a few samples of the canvas
//! under it. Premultiplied RGBA.

use std::hash::{Hash, Hasher};

use crate::geom::Affine;
use crate::groups;
use crate::layered::{Layered, colour_over, drawing_items};
use crate::project::{Clip, Drawing, DrawingLayer};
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

/// Changes whenever the layer's picture, visibility, opacity, masking or blend mode changes.
pub fn layer_version(layer: &DrawingLayer) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (layer.id, layer.visible, layer.opacity.to_bits(), layer.depth, layer.is_group()).hash(&mut h);
    let m = layer.masking;
    (m.clipped, m.hidden, m.inverted, layer.blend.raw()).hash(&mut h);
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

/// The drawing's picture, `width` × `height` pixels (at least one each way), its masks and blend
/// modes laid as they show.
pub fn render(drawing: &Drawing, width: u32, height: u32) -> Vec<u8> {
    let items = drawing_items(drawing, 0, |l| {
        if l.opacity > 0.0 { vec![Layered::One((l, back_map(first_frame_map(l))))] } else { Vec::new() }
    });
    let canvas = drawing.layers.first().map(|l| (l.pixels.width(), l.pixels.height()));
    render_items(&items, canvas, width, height)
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
    let canvas = canvas.filter(|_| !items.is_empty());
    covering(canvas, width, height, |cx, cy| {
        colour_over([0.0; 4], items, &|&(l, back): &(&DrawingLayer, Option<Affine>)| {
            (pixel_under(&l.pixels, back, cx, cy).map(|v| f32::from(v) / 255.0 * l.opacity), l.blend.mode())
        })
    })
}

/// A picture `width` × `height` pixels (at least one, at most 1024 each way) of a canvas of
/// `canvas` pixels scaled to cover it, centred, its overflow cut off: each pixel the average of a
/// few samples of `colour` (premultiplied, 0..1) at canvas points under it. Clear with no canvas.
fn covering(canvas: Option<(u32, u32)>, width: u32, height: u32, colour: impl Fn(f32, f32) -> [f32; 4]) -> Vec<u8> {
    let (w, h) = (width.clamp(1, 1024), height.clamp(1, 1024));
    let mut out = vec![0u8; (w * h * 4) as usize];
    let Some((cw, ch)) = canvas else { return out };
    let (cw, ch) = (cw.max(1) as f32, ch.max(1) as f32);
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
                for (a, c) in sum.iter_mut().zip(colour(cx, cy)) {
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

/// The largest picture of a group of rows' content: its box fitted into this many pixels.
pub const GROUP_PICTURE: (u32, u32) = (180, 100);

/// The box round what the rows inside group of rows `g` of `clip` show at scene frame `frame`, on
/// the canvas (`[x0, y0, x1, y1]`, the groups' transforms applied): every visible layer of every
/// showing row's drawing there; none when nothing is drawn.
pub fn group_bounds(clip: &Clip, g: usize, frame: u32) -> Option<[f32; 4]> {
    let end = groups::block_end(&clip.layers, g);
    clip.layers.get(g).filter(|r| r.is_group())?;
    // a hidden group (or one inside a hidden group) shows nothing
    let mut at = Some(g);
    while let Some(k) = at {
        if !clip.layers.get(k).is_some_and(|r| r.visible) {
            return None;
        }
        at = groups::parent(&clip.layers, k);
    }
    let times = clip.row_times(frame);
    let mut b = None;
    for k in g + 1..end {
        let (Some(row), Some(Some(time))) = (clip.layers.get(k), times.get(k)) else { continue };
        if row.is_group() || !row.visible || !row.shows_on(time.frame) {
            continue;
        }
        let Some(d) = row.drawing_at(time.frame).and_then(|j| row.drawings.get(j)) else { continue };
        let local = i64::from(time.frame) - i64::from(d.start);
        for l in d.layers.iter().filter(|l| l.visible && !l.is_group()) {
            let painted = match &l.vector {
                Some(art) => art.bounds(),
                None => l.pixels.painted_bounds(),
            };
            crate::project::take_in(&mut b, row.world_at(l, time, local, clip.fps, false), painted);
        }
    }
    b.filter(|[x0, y0, x1, y1]| x1 > x0 && y1 > y0)
}

/// What group of rows `g` of `clip` shows at scene frame `frame` (the rows inside it as they show
/// there, its loop played, laid as the groups round them lay them), cropped to the box round it and
/// scaled up or down to fit [`GROUP_PICTURE`]: its width, height and premultiplied RGBA. None when
/// nothing of it shows there (or `g` isn't a group of rows).
pub fn group_picture(clip: &Clip, g: usize, frame: u32) -> Option<(u32, u32, Vec<u8>)> {
    let [x0, y0, x1, y1] = group_bounds(clip, g, frame)?;
    let (bw, bh) = (x1 - x0, y1 - y0);
    let (mw, mh) = (GROUP_PICTURE.0 as f32, GROUP_PICTURE.1 as f32);
    let scale = (mw / bw).min(mh / bh);
    if !scale.is_finite() {
        return None;
    }
    let (w, h) = ((bw * scale) as u32, (bh * scale) as u32);
    if w == 0 || h == 0 {
        return None;
    }
    let end = groups::block_end(&clip.layers, g);
    let inside: std::collections::HashSet<u64> =
        clip.layers.get(g + 1..end).unwrap_or_default().iter().map(|r| r.id).collect();
    let stack = crate::layered::frame_stack_of(clip, frame, None, false, |r| inside.contains(&r.id));
    // samples across each output pixel: enough to see thin lines, at most four by four
    let n = (1.0 / scale).ceil().clamp(1.0, 4.0) as u32;
    let step = 1.0 / (scale * n as f32);
    let mut out = vec![0u8; (w * h * 4) as usize];
    for (i, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i as u32 % w) as f32, (i as u32 / w) as f32);
        let mut sum = [0.0f32; 4];
        for sy in 0..n {
            for sx in 0..n {
                let cx = x0 + x / scale + (sx as f32 + 0.5) * step;
                let cy = y0 + y / scale + (sy as f32 + 0.5) * step;
                for (a, c) in sum.iter_mut().zip(crate::layered::colour_at(&stack, [0.0; 4], cx, cy)) {
                    *a += c;
                }
            }
        }
        let count = (n * n) as f32;
        for (p, v) in px.iter_mut().zip(sum) {
            *p = (v / count * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    Some((w, h, out))
}

/// Changes whenever what group of rows `g` of `clip` shows at any frame changes: what is in it,
/// each row's switches, transform, keys and mode, and each drawing's frames and picture.
pub fn group_version(clip: &Clip, g: usize) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let end = groups::block_end(&clip.layers, g);
    for r in clip.layers.get(g..end).unwrap_or_default() {
        (r.id, r.visible, r.opacity.to_bits(), r.depth, r.blend.raw()).hash(&mut h);
        format!("{:?}{:?}{:?}{:?}", r.group, r.transform, r.keyframes, r.masking).hash(&mut h);
        for d in &r.drawings {
            (d.id, d.start, d.length, version(d)).hash(&mut h);
        }
    }
    h.finish()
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

    #[test]
    fn a_groups_picture_is_its_content_at_the_frame_looped_cropped_and_fitted() {
        use crate::groups::Group;
        use crate::playback::LoopMode;
        let mut p = Project::new("t", 200, 100, 24);
        let mut scene = p.scenes[0].clone();
        // a group (frames 1 to 6, round and round) holding a row of two drawings: a black block
        // 20 x 10 at (10, 10) on frame 1, a red one 10 x 10 at (100, 50) on frame 2
        let mut g = p.new_row_group("G");
        g.group = Some(Group { end: Some(6), looping: Some(LoopMode::Normal), ..Group::default() });
        let mut row = p.new_animation_layer("R");
        row.depth = 1;
        row.drawings[0].layers[0].pixels.paste(10, 10, 20, 10, &[0, 0, 0, 255].repeat(200));
        let mut red = p.new_drawing(2, 1);
        red.layers[0].pixels.paste(100, 50, 10, 10, &[255, 0, 0, 255].repeat(100));
        row.drawings.push(red);
        // a row outside the group, painted blue all over, isn't in its picture
        let mut other = p.new_animation_layer("O");
        other.drawings[0].layers[0].pixels.paste(0, 0, 200, 100, &[0, 0, 255, 255].repeat(200 * 100));
        scene.layers = vec![g, row, other];
        scene.settle_groups();
        // frame 1: the black block alone, 2:1 fitted into 180 x 100: 180 x 90, all black
        let (w, h, px) = group_picture(&scene, 0, 1).unwrap();
        assert_eq!((w, h), (180, 90));
        assert!(px.as_chunks::<4>().0.iter().all(|p| *p == [0, 0, 0, 255]));
        // frame 2: the red square, 100 x 100
        let (w, h, px) = group_picture(&scene, 0, 2).unwrap();
        assert_eq!((w, h, px[..4].to_vec()), (100, 100, vec![255, 0, 0, 255]));
        // past its content (two frames) it starts over; past its last frame nothing
        assert_eq!(group_picture(&scene, 0, 3).map(|(w, h, _)| (w, h)), Some((180, 90)));
        assert!(group_picture(&scene, 0, 7).is_none());
        // the group moved: the same picture (cropped to where it lies)
        scene.layers[0].transform.position = crate::geom::Vec2::new(30.0, 5.0);
        scene.settle_groups();
        assert_eq!(group_picture(&scene, 0, 1).map(|(w, h, _)| (w, h)), Some((180, 90)));
        // hidden, or not a group: nothing
        assert!(group_picture(&scene, 1, 1).is_none());
        scene.layers[0].visible = false;
        assert!(group_picture(&scene, 0, 1).is_none());
        // the version follows what is in it, not what is beside it
        let before = group_version(&scene, 0);
        scene.layers[1].drawings[1].layers[0].pixels.paste(0, 0, 10, 10, &[0, 255, 0, 255].repeat(100));
        assert_ne!(group_version(&scene, 0), before);
        let before = group_version(&scene, 0);
        scene.layers[2].visible = false;
        assert_eq!(group_version(&scene, 0), before);
    }
}
