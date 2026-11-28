//! A scene's frame drawn as an export draws it, at the export's size.
//!
//! Each visible row's drawing at the frame, its visible layers from the bottom up at their
//! opacities (the row's opacity over them), over the paper when the scene shows it. Every layer is
//! brought to the export's size on its own and then laid over the ones below, eight bits a channel
//! after each, as the canvas is composited. Pictures are premultiplied RGBA, row by row, top first.
//!
//! Layers and rows with effects show the pictures their effects make (see `effects`), worked on
//! within `cap` pixels a side. Masks, blend modes and rows' groups are laid as `layered` lays them. A layer moved, turned or scaled by its transform (at the frame, with
//! its Noise and Spin) is first placed on the canvas, blended between pixels.
//!
//! Bringing a layer to size: **Standard** averages the pixels each output pixel covers when it
//! shrinks and blends the nearest four when it grows; **Nearest** takes the pixel under each output
//! pixel's middle. Vector layers are drawn again at the export's size (sharp at any size) except
//! with Nearest, which takes them as they show on the canvas.

use crate::blending::blend_pixel;
use crate::brush::BlendMode;
use crate::effects::EffectCache;
use crate::geom::Affine;
use crate::group_loop::RowTime;
use crate::layered::{Layered, clip_part, drawing_part, group_picture, grouped, lay, row_items};
use crate::project::{AnimationLayer, Clip, DrawingLayer};
use crate::projfile::FileIds;
use crate::raster::{Raster, TILE};
use crate::symbol::FILL_EVERYWHERE;
use crate::transform::{is_identity, place};
use crate::vector::VectorArt;

/// How layers are brought to the export's size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Resampling {
    #[default]
    Standard,
    Nearest,
    NearestWithSharpVectors,
}

/// One picture of a frame, its opacity and mode, the shapes it was drawn from when it shows a
/// vector layer as it is, and where it shows on the canvas.
struct Part<'a> {
    pixels: &'a Raster,
    vector: Option<&'a VectorArt>,
    opacity: f32,
    blend: BlendMode,
    matrix: Affine,
}

/// The pictures frame `frame` of `clip` shows, bottom first, with their masks and groups laid out
/// (`fx` holding its effects' pictures: a layer's, a row's or a group's), each carried from the
/// canvas by `view` (the camera's, else none).
fn parts<'a>(clip: &'a Clip, frame: u32, fx: &'a EffectCache, view: Affine) -> Vec<Layered<Part<'a>>> {
    // a row or a group with effects: their picture, on the canvas as it is
    let effected = |id, opacity: f32, blend| {
        fx.get(id).map(|pixels| {
            let opacity = opacity.clamp(0.0, 1.0);
            vec![Layered::One(Part { pixels, vector: None, opacity, blend, matrix: view })]
        })
    };
    let rows = |row: &'a AnimationLayer, time: &RowTime| {
        let Some(d) = row.drawings.iter().find(|d| d.covers(time.frame)) else { return Vec::new() };
        if let Some(shown) = effected(row.id, row.opacity, row.blend.mode()) {
            return shown;
        }
        let local = i64::from(time.frame) - i64::from(d.start);
        let layer = |layer: &'a DrawingLayer| {
            let opacity = layer.opacity_at(local);
            let matrix = fx.world(row, layer, time, local, clip.fps, true).then(view);
            let blend = layer.blend.mode();
            // a symbol whose clip's paper fills everything: that paper under it (its own effects'
            // picture holds it already)
            let fills = layer
                .symbol
                .as_ref()
                .and_then(|u| u.fills.as_ref())
                .filter(|_| opacity > 0.0 && fx.get(layer.id).is_none());
            let part = match fx.get(layer.id) {
                _ if opacity <= 0.0 => None,
                Some(pixels) => Some(Part { pixels, vector: None, opacity, blend, matrix }),
                None if layer.is_clear() && fills.is_none() => None,
                None => Some(Part { pixels: &layer.pixels, vector: layer.shapes(), opacity, blend, matrix }),
            };
            match (fills, part) {
                (Some(paper), Some(part)) => {
                    let under = Part {
                        pixels: paper,
                        vector: None,
                        opacity: 1.0,
                        blend: BlendMode::Normal,
                        matrix: FILL_EVERYWHERE,
                    };
                    let part = Part { opacity: 1.0, blend: BlendMode::Normal, ..part };
                    grouped(layer.blend, opacity, vec![Layered::One(under), Layered::One(part)])
                }
                (_, part) => part.map(Layered::One).into_iter().collect(),
            }
        };
        let content = drawing_part(d, local, 0..d.layers.len(), layer, |g, op| effected(g.id, op, g.blend.mode()));
        row_items(row, content)
    };
    clip_part(clip, frame, 0..clip.layers.len(), rows, |g, op| effected(g.id, op, g.blend.mode()))
}

/// Frame `frame` of `clip` (a canvas of `canvas` pixels) drawn `width` × `height`, effects
/// worked on within `cap` pixels a side. A masked or isolated group is laid together on the canvas
/// first and then brought to size as one picture. A scene with a camera is drawn through it: what
/// the camera frames, at its resolution, brought to the size asked for. Bones bound to layers are
/// matched by the UUIDs `ids` gives them.
#[allow(clippy::too_many_arguments)]
pub fn frame(
    clip: &Clip,
    ids: &FileIds,
    frame: u32,
    canvas: (u32, u32),
    width: u32,
    height: u32,
    resampling: Resampling,
    cap: u32,
) -> Vec<u8> {
    let (w, h) = (width.max(1), height.max(1));
    let mut out = vec![0u8; w as usize * h as usize * 4];
    let page = canvas;
    // through the camera: its picture in place of the canvas
    let (canvas, view, camera) =
        match clip.camera_at(frame).and_then(|(c, m)| Some(((c.width, c.height), m.inverse()?))) {
            Some((size, view)) => (size, view, true),
            None => (canvas, Affine::IDENTITY, false),
        };
    let paper = clip.paper_colour_at(frame).premultiplied_bytes();
    let paper_page = clip.background_visible && camera && !clip.background_infinite;
    if clip.background_visible && !paper_page {
        for px in out.as_chunks_mut::<4>().0 {
            *px = paper;
        }
    }
    let same = canvas == (w, h);
    let (sx, sy) = (w as f32 / canvas.0.max(1) as f32, h as f32 / canvas.1.max(1) as f32);
    let mut scratch = Vec::new();
    let mut fx = EffectCache::default();
    fx.update(clip, frame, cap, ids);
    let nearest = resampling != Resampling::Standard;
    let (cw, ch) = (canvas.0.max(1), canvas.1.max(1));
    let mut put = |part: &Part<'_>, out: &mut Vec<u8>| {
        let moved = !is_identity(part.matrix);
        let sharp = resampling != Resampling::Nearest && (!same || moved);
        let placed;
        let pixels = if moved && !(sharp && part.vector.is_some()) {
            placed = place(part.pixels, part.matrix, cw, ch, nearest);
            &placed
        } else {
            part.pixels
        };
        let mode = part.blend;
        match (part.vector, sharp) {
            (Some(art), true) => {
                let drawn = art.mapped(part.matrix.then(Affine { a: sx, d: sy, ..Affine::IDENTITY })).render(w, h);
                over_raster(out, w, &drawn, part.opacity, mode);
            }
            _ if same => over_raster(out, w, pixels, part.opacity, mode),
            _ => {
                resample(pixels, w, h, nearest, &mut scratch);
                over(out, &scratch, part.opacity, mode);
            }
        }
    };
    let leaf = |part: &Part<'_>, dst: &mut Raster| {
        if is_identity(part.matrix) {
            lay(dst, part.pixels, part.opacity, part.blend);
        } else {
            lay(dst, &place(part.pixels, part.matrix, cw, ch, nearest), part.opacity, part.blend);
        }
    };
    let like = Raster::new(cw, ch);
    // a page through a camera: the canvas's rectangle where the camera sees it
    if paper_page {
        let mut sheet = Raster::new(page.0.max(1), page.1.max(1));
        sheet.paste(0, 0, page.0.max(1), page.1.max(1), &paper.repeat(page.0.max(1) as usize * page.1.max(1) as usize));
        put(&Part { pixels: &sheet, vector: None, opacity: 1.0, blend: BlendMode::Normal, matrix: view }, &mut out);
    }
    for item in parts(clip, frame, &fx, view) {
        match group_picture(&item, &like, &leaf) {
            Some((together, blend)) => {
                let group = Part { pixels: &together, vector: None, opacity: 1.0, blend, matrix: Affine::IDENTITY };
                put(&group, &mut out);
            }
            None => {
                if let Layered::One(part) = &item {
                    put(part, &mut out);
                }
            }
        }
    }
    out
}

/// One channel of `s` over `d` at `opacity`, `keep` being what is left of `d`.
fn blend(d: u8, s: u8, opacity: f32, keep: f32) -> u8 {
    (f32::from(s) * opacity + f32::from(d) * keep).round().clamp(0.0, 255.0) as u8
}

fn over_pixel(d: &mut [u8; 4], s: &[u8; 4], opacity: f32, mode: BlendMode) {
    if s[3] == 0 {
        return;
    }
    if mode != BlendMode::Normal {
        let under = d.map(|v| f32::from(v) / 255.0);
        let top = s.map(|v| f32::from(v) / 255.0 * opacity);
        *d = blend_pixel(under, top, mode).map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8);
        return;
    }
    let keep = 1.0 - f32::from(s[3]) / 255.0 * opacity;
    for (d, s) in d.iter_mut().zip(s) {
        *d = blend(*d, *s, opacity, keep);
    }
}

/// `src` (the same size as `dst`) over `dst` with `mode`.
fn over(dst: &mut [u8], src: &[u8], opacity: f32, mode: BlendMode) {
    for (d, s) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<4>().0) {
        over_pixel(d, s, opacity, mode);
    }
}

/// `src`'s tiles over `dst` (`width` across, the picture's size), pixel for pixel, with `mode`.
fn over_raster(dst: &mut [u8], width: u32, src: &Raster, opacity: f32, mode: BlendMode) {
    let (cols, rows) = src.grid();
    for ty in 0..rows {
        for tx in 0..cols {
            let Some(tile) = src.tile(tx, ty) else { continue };
            for (row, line) in tile.px.as_chunks::<{ (TILE * 4) as usize }>().0.iter().enumerate() {
                let y = ty * TILE + row as u32;
                if y >= src.height() {
                    break;
                }
                let x0 = tx * TILE;
                // a picture larger than the output is cut at its edges
                let n = TILE.min(src.width().saturating_sub(x0)).min(width.saturating_sub(x0)) as usize;
                if n == 0 {
                    continue;
                }
                let at = (y as usize * width as usize + x0 as usize) * 4;
                let Some(d) = dst.get_mut(at..at + n * 4) else { continue };
                let Some(s) = line.get(..n * 4) else { continue };
                over(d, s, opacity, mode);
            }
        }
    }
}

/// The source pixels (and their weights, adding up to 1) each of `out` output pixels takes along
/// an axis `size` source pixels long.
fn taps(size: u32, out: u32, nearest: bool) -> Vec<Vec<(u32, f32)>> {
    let (size, out) = (size.max(1), out.max(1));
    let scale = out as f32 / size as f32;
    let last = size - 1;
    (0..out)
        .map(|i| {
            let middle = (i as f32 + 0.5) / scale;
            if nearest {
                vec![((middle as u32).min(last), 1.0)]
            } else if scale < 1.0 {
                // the stretch of source pixels the output pixel covers, each by how much of it
                let (a, b) = (i as f32 / scale, (i + 1) as f32 / scale);
                let mut list = Vec::new();
                let mut x = a.floor();
                while x < b {
                    let w = (b.min(x + 1.0) - a.max(x)).max(0.0);
                    if w > 0.0 {
                        list.push(((x as u32).min(last), w * scale));
                    }
                    x += 1.0;
                }
                list
            } else {
                // between the two source pixels whose middles it lies between
                let u = (middle - 0.5).clamp(0.0, last as f32);
                let x0 = u.floor();
                let t = u - x0;
                let x0 = x0 as u32;
                if t <= 0.0 || x0 >= last { vec![(x0, 1.0)] } else { vec![(x0, 1.0 - t), (x0 + 1, t)] }
            }
        })
        .collect()
}

/// `src` brought to `width` × `height` into `out`.
pub(crate) fn resample(src: &Raster, width: u32, height: u32, nearest: bool, out: &mut Vec<u8>) {
    out.clear();
    out.resize(width as usize * height as usize * 4, 0);
    let across = taps(src.width(), width, nearest);
    let down = taps(src.height(), height, nearest);
    let empty: Vec<bool> = {
        let (cols, rows) = src.grid();
        (0..rows).flat_map(|ty| (0..cols).map(move |tx| (tx, ty))).map(|(tx, ty)| src.tile(tx, ty).is_none()).collect()
    };
    let cols = src.grid().0;
    let blank = |x: u32, y: u32| empty.get(((y / TILE) * cols + x / TILE) as usize).copied().unwrap_or(true);
    for (px, (y, x)) in
        out.as_chunks_mut::<4>().0.iter_mut().zip((0..height).flat_map(|y| (0..width).map(move |x| (y, x))))
    {
        let (Some(ys), Some(xs)) = (down.get(y as usize), across.get(x as usize)) else { continue };
        let mut sum = [0.0f32; 4];
        for &(sy, wy) in ys {
            for &(sx, wx) in xs {
                if blank(sx, sy) {
                    continue;
                }
                let p = src.pixel(sx, sy);
                let w = wx * wy;
                for (a, v) in sum.iter_mut().zip(p) {
                    *a += f32::from(v) * w;
                }
            }
        }
        for (p, v) in px.iter_mut().zip(sum) {
            *p = v.round().clamp(0.0, 255.0) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colour::Rgba;
    use crate::project::Project;
    use crate::transform::Transform;
    use crate::vector::{VectorArt, VectorShape};

    fn paint(r: &mut Raster, x0: u32, y0: u32, x1: u32, y1: u32, px: [u8; 4]) {
        for y in y0..y1 {
            for x in x0..x1 {
                let tile = r.tile_mut(x / TILE, y / TILE).unwrap();
                let at = (((y % TILE) * TILE + x % TILE) * 4) as usize;
                tile.px[at..at + 4].copy_from_slice(&px);
            }
        }
    }

    fn at(p: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [p[i], p[i + 1], p[i + 2], p[i + 3]]
    }

    #[test]
    fn a_scene_with_a_camera_is_drawn_through_it() {
        let mut p = Project::new("t", 100, 80, 24);
        let mut cam = p.new_camera_row((100, 80));
        let clip = &mut p.scenes[0];
        clip.background = Rgba::from_rgb_hex(0x0000FF);
        // red on the canvas's left half, green on its right
        paint(&mut clip.layers[0].drawings[0].layers[0].pixels, 0, 0, 50, 80, [255, 0, 0, 255]);
        paint(&mut clip.layers[0].drawings[0].layers[0].pixels, 50, 0, 100, 80, [0, 255, 0, 255]);
        // framing the canvas: as without it
        clip.layers.insert(0, cam.clone());
        let plain = frame(clip, &FileIds::default(), 1, (100, 80), 100, 80, Resampling::Standard, 2048);
        assert_eq!((at(&plain, 100, 10, 40), at(&plain, 100, 90, 40)), ([255, 0, 0, 255], [0, 255, 0, 255]));
        // a camera half as wide over the right half: all green, at the export's size
        if let Some(c) = cam.camera.as_mut() {
            c.width = 50;
        }
        cam.transform = cam.camera.unwrap().placed_on((150, 80));
        clip.layers[0] = cam.clone();
        let f = frame(clip, &FileIds::default(), 1, (100, 80), 50, 80, Resampling::Standard, 2048);
        assert_eq!((at(&f, 50, 1, 40), at(&f, 50, 48, 40)), ([0, 255, 0, 255], [0, 255, 0, 255]));
        // turned a half turn: the halves swap; moved off the page: the paper shows only when it
        // fills everything (else only on its page)
        cam.transform = Transform { rotation: std::f32::consts::PI, ..cam.camera.unwrap().placed_on((100, 80)) };
        clip.layers[0] = cam.clone();
        let f = frame(clip, &FileIds::default(), 1, (100, 80), 50, 80, Resampling::Standard, 2048);
        assert_eq!(at(&f, 50, 10, 40), [0, 255, 0, 255]);
        cam.transform.position = crate::geom::Vec2::new(500.0, 500.0);
        clip.layers[0] = cam;
        let f = frame(clip, &FileIds::default(), 1, (100, 80), 50, 80, Resampling::Standard, 2048);
        assert_eq!(at(&f, 50, 25, 40), [0, 0, 0, 0]);
        clip.background_infinite = true;
        let f = frame(clip, &FileIds::default(), 1, (100, 80), 50, 80, Resampling::Standard, 2048);
        assert_eq!(at(&f, 50, 25, 40), [0, 0, 255, 255]);
    }

    #[test]
    fn the_papers_effects_draw_nothing_and_its_keyed_colour_shows_on_each_frame() {
        use crate::easing::{EaseKind, Easing};
        use crate::effects::{self, Effect, EffectKind};
        use crate::keyframes::{KeyValue, RGB};
        let mut p = Project::new("t", 100, 80, 24);
        let blur_id = p.new_id();
        let key_id = p.new_id();
        let stroke_id = p.new_id();
        let shadow_id = p.new_id();
        let clip = &mut p.scenes[0];
        clip.background = Rgba::from_rgb_hex(0x0000FF);
        paint(&mut clip.layers[0].drawings[0].layers[0].pixels, 40, 30, 60, 50, [255, 0, 0, 255]);
        clip.layers[0].drawings[0].length = 10;
        let ids = FileIds::default();
        let plain = frame(clip, &ids, 1, (100, 80), 100, 80, Resampling::Standard, 2048);
        // a blur, a chroma key keyed to the paper's blue, a stroke and a shadow on the paper
        let mut blur = Effect::new(blur_id, effects::GAUSSIAN_BLUR);
        blur.kind = EffectKind::GaussianBlur { radius: 30.0, clip_to_bounds: false };
        let mut key = Effect::new(key_id, effects::CHROMA_KEY);
        key.kind = EffectKind::ChromaKey { colour: Rgba::from_rgb_hex(0x0000FF), threshold: 0.5, feathering: 0.0 };
        let mut stroke = Effect::new(stroke_id, effects::STROKE);
        if let EffectKind::Stroke { width, .. } = &mut stroke.kind {
            *width = 20.0;
        }
        clip.paper.effects = vec![blur, key, stroke, Effect::new(shadow_id, effects::DROP_SHADOW)];
        let with = frame(clip, &ids, 1, (100, 80), 100, 80, Resampling::Standard, 2048);
        assert!(with == plain, "the paper's effects changed the picture");
        // its colour keyed from blue on frame 1 to green on frame 5: green from frame 5 on, the
        // drawing over it as before
        let linear = Easing::new(EaseKind::Linear);
        let c = clip.paper.keyframes.channel_mut(crate::project::PAPER_COLOUR, RGB).unwrap();
        c.set(0, KeyValue::Other(serde_json::json!({"r": 0.0, "g": 0.0, "b": 1.0})), &linear);
        c.set(4, KeyValue::Other(serde_json::json!({"r": 0.0, "g": 1.0, "b": 0.0})), &linear);
        let first = frame(clip, &ids, 1, (100, 80), 100, 80, Resampling::Standard, 2048);
        assert!(first == plain);
        let fifth = frame(clip, &ids, 5, (100, 80), 100, 80, Resampling::Standard, 2048);
        assert_eq!((at(&fifth, 100, 5, 5), at(&fifth, 100, 50, 40)), ([0, 255, 0, 255], [255, 0, 0, 255]));
        let third = frame(clip, &ids, 3, (100, 80), 100, 80, Resampling::Standard, 2048);
        let mid = at(&third, 100, 5, 5);
        assert!(mid[1] > 20 && mid[2] > 20 && mid[3] == 255, "{mid:?}");
    }

    #[test]
    fn a_camera_framing_past_the_page_shows_a_page_paper_on_the_page_alone() {
        let mut p = Project::new("t", 100, 80, 24);
        let mut cam = p.new_camera_row((100, 80));
        let clip = &mut p.scenes[0];
        clip.background = Rgba::from_rgb_hex(0x0000FF);
        // a camera as big as the canvas, moved 50 right: its left half on the page's right half
        cam.transform.position.x += 50.0;
        clip.layers.insert(0, cam);
        let f = frame(clip, &FileIds::default(), 1, (100, 80), 100, 80, Resampling::Standard, 2048);
        assert_eq!((at(&f, 100, 20, 40), at(&f, 100, 80, 40)), ([0, 0, 255, 255], [0, 0, 0, 0]));
        clip.background_infinite = true;
        let f = frame(clip, &FileIds::default(), 1, (100, 80), 100, 80, Resampling::Standard, 2048);
        assert_eq!((at(&f, 100, 20, 40), at(&f, 100, 80, 40)), ([0, 0, 255, 255], [0, 0, 255, 255]));
    }

    #[test]
    fn rows_and_layers_lie_over_the_paper_at_their_opacities() {
        let mut p = Project::new("t", 100, 80, 24);
        let clip = &mut p.scenes[0];
        clip.background = Rgba::from_rgb_hex(0x0000FF);
        paint(&mut clip.layers[0].drawings[0].layers[0].pixels, 10, 10, 30, 30, [255, 0, 0, 255]);
        let f = frame(clip, &FileIds::default(), 1, (100, 80), 100, 80, Resampling::Standard, 2048);
        assert_eq!(at(&f, 100, 15, 15), [255, 0, 0, 255]);
        assert_eq!(at(&f, 100, 50, 50), [0, 0, 255, 255]);
        // half the row's opacity: half red over blue (laid as one group, eight bits a channel)
        clip.layers[0].opacity = 0.5;
        let f = frame(clip, &FileIds::default(), 1, (100, 80), 100, 80, Resampling::Standard, 2048);
        assert_eq!(at(&f, 100, 15, 15), [128, 0, 127, 255]);
        // the paper hidden: clear where nothing is drawn
        clip.background_visible = false;
        let f = frame(clip, &FileIds::default(), 1, (100, 80), 100, 80, Resampling::Standard, 2048);
        assert_eq!(at(&f, 100, 50, 50), [0, 0, 0, 0]);
        assert_eq!(at(&f, 100, 15, 15), [128, 0, 0, 128]);
        // a hidden row and a frame without a drawing show nothing
        clip.layers[0].visible = false;
        assert!(
            frame(clip, &FileIds::default(), 1, (100, 80), 100, 80, Resampling::Standard, 2048).iter().all(|v| *v == 0)
        );
        clip.layers[0].visible = true;
        assert!(
            frame(clip, &FileIds::default(), 2, (100, 80), 100, 80, Resampling::Standard, 2048).iter().all(|v| *v == 0)
        );
    }

    #[test]
    fn masked_layers_and_rows_export_as_their_masks_lay_them() {
        use crate::mask::Masking;
        let mut p = Project::new("t", 100, 80, 24);
        let top = p.new_drawing_layer("top");
        let row = p.new_animation_layer("over");
        let clip = &mut p.scenes[0];
        clip.background_visible = false;
        let d = &mut clip.layers[0].drawings[0];
        d.layers.insert(0, top);
        // the base: a red square; over it, clipped: blue all over
        paint(&mut d.layers[1].pixels, 10, 10, 30, 30, [255, 0, 0, 255]);
        paint(&mut d.layers[0].pixels, 0, 0, 100, 80, [0, 0, 255, 255]);
        d.layers[0].masking.clipped = true;
        let f = frame(clip, &FileIds::default(), 1, (100, 80), 100, 80, Resampling::Standard, 2048);
        assert_eq!(at(&f, 100, 15, 15), [0, 0, 255, 255]);
        assert_eq!(at(&f, 100, 50, 50), [0; 4]);
        // the base hiding itself, inside out: blue round the square only
        clip.layers[0].drawings[0].layers[1].masking = Masking { hidden: true, inverted: true, ..Masking::default() };
        let f = frame(clip, &FileIds::default(), 1, (100, 80), 50, 40, Resampling::Standard, 2048);
        assert_eq!(at(&f, 50, 7, 7), [0; 4]);
        assert_eq!(at(&f, 50, 25, 25), [0, 0, 255, 255]);
        // a hidden base masks everything away (not inside out)
        let d = &mut clip.layers[0].drawings[0];
        d.layers[1].masking.inverted = false;
        d.layers[1].visible = false;
        assert!(
            frame(clip, &FileIds::default(), 1, (100, 80), 100, 80, Resampling::Standard, 2048).iter().all(|v| *v == 0)
        );
        // rows: green all over on a row above, clipped to the row under it (now the square)
        let d = &mut clip.layers[0].drawings[0];
        d.layers[1].visible = true;
        d.layers[1].masking = Masking::default();
        d.layers[0].visible = false;
        clip.layers.insert(0, row);
        paint(&mut clip.layers[0].drawings[0].layers[0].pixels, 0, 0, 100, 80, [0, 255, 0, 255]);
        clip.layers[0].masking.clipped = true;
        let f = frame(clip, &FileIds::default(), 1, (100, 80), 100, 80, Resampling::Standard, 2048);
        assert_eq!(at(&f, 100, 15, 15), [0, 255, 0, 255]);
        assert_eq!(at(&f, 100, 50, 50), [0; 4]);
    }

    #[test]
    fn layers_and_rows_with_modes_meet_what_is_under_them() {
        use crate::blending::Blend;
        use crate::brush::BlendMode;
        let mut p = Project::new("t", 100, 80, 24);
        let row = p.new_animation_layer("over");
        let clip = &mut p.scenes[0];
        clip.background = Rgba::from_rgb_hex(0x0000FF);
        // red on the left half of the bottom row; grey all over on a row above, multiplied
        paint(&mut clip.layers[0].drawings[0].layers[0].pixels, 0, 0, 50, 80, [255, 0, 0, 255]);
        clip.layers.insert(0, row);
        paint(&mut clip.layers[0].drawings[0].layers[0].pixels, 0, 0, 100, 80, [128, 128, 128, 255]);
        clip.layers[0].drawings[0].layers[0].blend = Blend::Mode(BlendMode::Multiply);
        let f = frame(clip, &FileIds::default(), 1, (100, 80), 100, 80, Resampling::Standard, 2048);
        assert_eq!(at(&f, 100, 20, 20), [128, 0, 0, 255]);
        assert_eq!(at(&f, 100, 80, 20), [0, 0, 128, 255]);
        // the row in Normal of its own: its layer multiplies nothing under it, the grey lies over all
        clip.layers[0].blend = Blend::Mode(BlendMode::Normal);
        let f = frame(clip, &FileIds::default(), 1, (100, 80), 100, 80, Resampling::Standard, 2048);
        assert_eq!(at(&f, 100, 20, 20), [128, 128, 128, 255]);
        // the row in Screen: the grey screened onto the red and the blue
        clip.layers[0].blend = Blend::Mode(BlendMode::Screen);
        let f = frame(clip, &FileIds::default(), 1, (100, 80), 100, 80, Resampling::Standard, 2048);
        assert_eq!(at(&f, 100, 20, 20), [255, 128, 128, 255]);
        assert_eq!(at(&f, 100, 80, 20), [128, 128, 255, 255]);
    }

    #[test]
    fn standard_averages_when_shrinking_and_blends_when_growing() {
        let mut p = Project::new("t", 4, 2, 24);
        let clip = &mut p.scenes[0];
        clip.background_visible = false;
        // white on the left half
        paint(&mut clip.layers[0].drawings[0].layers[0].pixels, 0, 0, 2, 2, [255, 255, 255, 255]);
        // halved: two pixels, each the average of two by two
        let f = frame(clip, &FileIds::default(), 1, (4, 2), 2, 1, Resampling::Standard, 2048);
        assert_eq!(at(&f, 2, 0, 0), [255; 4]);
        assert_eq!(at(&f, 2, 1, 0), [0; 4]);
        // to three across: the middle one half covered
        let f = frame(clip, &FileIds::default(), 1, (4, 2), 3, 2, Resampling::Standard, 2048);
        assert!((127..=128).contains(&at(&f, 3, 1, 0)[3]));
        // doubled: the edge blends, the far pixels stay as they were
        let f = frame(clip, &FileIds::default(), 1, (4, 2), 8, 4, Resampling::Standard, 2048);
        assert_eq!(at(&f, 8, 0, 0), [255; 4]);
        assert_eq!(at(&f, 8, 7, 0), [0; 4]);
        assert!((1..255).contains(&at(&f, 8, 4, 0)[3]));
        // nearest: no blend
        let f = frame(clip, &FileIds::default(), 1, (4, 2), 8, 4, Resampling::Nearest, 2048);
        assert_eq!((at(&f, 8, 3, 0)[3], at(&f, 8, 4, 0)[3]), (255, 0));
    }

    #[test]
    fn vector_layers_are_drawn_again_at_the_export_size_unless_nearest() {
        let mut p = Project::new("t", 20, 20, 24);
        let mut layer = p.new_vector_layer("v");
        let square = vec![vec![
            crate::geom::Vec2::new(5.0, 5.0),
            crate::geom::Vec2::new(15.0, 5.0),
            crate::geom::Vec2::new(15.0, 15.0),
            crate::geom::Vec2::new(5.0, 15.0),
        ]];
        layer.vector = Some(VectorArt { shapes: vec![VectorShape::filled(&square, Rgba::from_rgb_hex(0x000000))] });
        layer.redraw();
        let clip = &mut p.scenes[0];
        clip.background_visible = false;
        clip.layers[0].drawings[0].layers = vec![layer];
        // four times as big: the square's edge at 20 (drawn again, hard on the pixel grid)
        let sharp = frame(clip, &FileIds::default(), 1, (20, 20), 80, 80, Resampling::Standard, 2048);
        assert_eq!(at(&sharp, 80, 19, 40)[3], 0);
        assert_eq!(at(&sharp, 80, 20, 40)[3], 255);
        assert_eq!(
            sharp,
            frame(clip, &FileIds::default(), 1, (20, 20), 80, 80, Resampling::NearestWithSharpVectors, 2048)
        );
        // nearest takes the canvas's picture: the same, in blocks of four
        let blocky = frame(clip, &FileIds::default(), 1, (20, 20), 80, 80, Resampling::Nearest, 2048);
        assert_eq!(at(&blocky, 80, 20, 40), at(&blocky, 80, 23, 40));
    }

    #[test]
    fn layers_and_rows_with_effects_export_their_effects_pictures() {
        use crate::effects::{self, Effect};
        let mut p = Project::new("t", 40, 40, 24);
        let blur = Effect::new(p.new_id(), effects::GAUSSIAN_BLUR);
        let shadow = Effect::new(p.new_id(), effects::DROP_SHADOW);
        let clip = &mut p.scenes[0];
        clip.background_visible = false;
        paint(&mut clip.layers[0].drawings[0].layers[0].pixels, 10, 10, 20, 20, [255, 255, 255, 255]);
        let plain = frame(clip, &FileIds::default(), 1, (40, 40), 40, 40, Resampling::Standard, 2048);
        assert_eq!(at(&plain, 40, 8, 15)[3], 0);
        clip.layers[0].drawings[0].layers[0].effects.push(blur);
        let blurred = frame(clip, &FileIds::default(), 1, (40, 40), 40, 40, Resampling::Standard, 2048);
        assert!(at(&blurred, 40, 8, 15)[3] > 0);
        // a row's shadow, under its layers, at the row's opacity
        clip.layers[0].drawings[0].layers[0].effects.clear();
        clip.layers[0].effects.push(shadow);
        clip.layers[0].opacity = 0.5;
        let shadowed = frame(clip, &FileIds::default(), 1, (40, 40), 40, 40, Resampling::Standard, 2048);
        assert_eq!(at(&shadowed, 40, 15, 15), [128, 128, 128, 128]);
        assert!(at(&shadowed, 40, 32, 32)[3] > 0);
    }

    #[test]
    fn a_group_with_effects_exports_its_picture_at_its_opacity() {
        use crate::effects::{self, Effect};
        let mut p = Project::new("t", 40, 40, 24);
        let shadow = Effect::new(p.new_id(), effects::DROP_SHADOW);
        let mut g = p.new_row_group("G");
        g.effects.push(shadow);
        let clip = &mut p.scenes[0];
        clip.background_visible = false;
        clip.layers[0].depth = 1;
        clip.layers.insert(0, g);
        clip.settle_groups();
        paint(&mut clip.layers[1].drawings[0].layers[0].pixels, 10, 10, 20, 20, [255, 255, 255, 255]);
        // the group's shadow under what it holds, all of it at the group's opacity
        clip.layers[0].opacity = 0.5;
        let half = frame(clip, &FileIds::default(), 1, (40, 40), 40, 40, Resampling::Standard, 2048);
        assert_eq!(at(&half, 40, 15, 15), [128, 128, 128, 128]);
        assert!(at(&half, 40, 32, 32)[3] > 0);
        // its effects hidden: as it is, at its opacity
        clip.layers[0].effects[0].visible = false;
        let hidden = frame(clip, &FileIds::default(), 1, (40, 40), 40, 40, Resampling::Standard, 2048);
        assert_eq!(at(&hidden, 40, 32, 32)[3], 0);
        assert_eq!(at(&hidden, 40, 15, 15), [128, 128, 128, 128]);
    }
}
