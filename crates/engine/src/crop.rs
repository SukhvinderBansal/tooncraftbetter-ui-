//! Cropping a clip: its canvas becomes a window of the old one (a rectangle in whole pixels, which
//! may reach past the old canvas), everything in it showing where it showed in that window.
//!
//! Each picture becomes the new canvas's size, its pixels moved with the window (what falls
//! outside is lost); what is drawn from content of its own (vector shapes, paths, text) is drawn
//! again at the new size. Things at the top of the clip (rows that are groups, cameras or
//! transform layers, and the layers of other rows that sit in no group) move by the window's
//! offset, their position keys with them; a picture's transform takes the move its pixels made
//! (its pivot moving with them) so it shows where it did.

use crate::geom::Vec2;
use crate::keyframes::{self, KeyValue, Keyframes};
use crate::project::{Clip, DrawingLayer};
use crate::raster::Raster;
use crate::transform::Transform;

/// The largest side a crop gives a canvas.
pub const MOST_SIDE: u32 = 4096;

/// A crop's window on a canvas: its top left (whole pixels, anywhere) and its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Window {
    /// The whole canvas `size`.
    pub fn whole((width, height): (u32, u32)) -> Window {
        Window { x: 0, y: 0, width, height }
    }

    /// Kept to sizes a crop allows: 1 to [`MOST_SIDE`] a side.
    pub fn clamped(self) -> Window {
        Window { width: self.width.clamp(1, MOST_SIDE), height: self.height.clamp(1, MOST_SIDE), ..self }
    }

    fn offset(self) -> Vec2 {
        Vec2::new(self.x as f32, self.y as f32)
    }
}

/// Moves the position (and its keys) of a transform by `by`.
fn move_position(t: &mut Transform, keys: &mut Keyframes, by: Vec2) {
    t.position = t.position + by;
    for c in &mut keys.channels {
        for k in &mut c.keys {
            match (&mut k.value, c.id.as_str()) {
                (KeyValue::Point { at, .. }, keyframes::POSITION) => *at = *at + by,
                (KeyValue::Float(v), keyframes::POSITION_X) => *v += by.x,
                (KeyValue::Float(v), keyframes::POSITION_Y) => *v += by.y,
                _ => {}
            }
        }
    }
}

/// Whether a transform only ever moves its content (no turn or scale, nor keys of them).
fn only_moves(t: &Transform, keys: &Keyframes) -> bool {
    let near = |a: f32, b: f32| (a - b).abs() <= 1e-6;
    near(t.rotation, 0.0)
        && near(t.scale.x, 1.0)
        && near(t.scale.y, 1.0)
        && [keyframes::ROTATION, keyframes::SCALE_X, keyframes::SCALE_Y]
            .iter()
            .all(|id| keys.channel(id).is_none_or(|c| c.keys.is_empty()))
}

/// Whether a drawing layer's picture is painted (not drawn from content of its own).
fn painted(l: &DrawingLayer) -> bool {
    l.vector.is_none()
        && l.path.is_none()
        && l.text.is_none()
        && l.symbol.is_none()
        && l.group.is_none()
        && l.audio.is_none()
}

/// Crops one drawing layer to window `w`; `top`: it sits at the top of the clip (in no group).
fn crop_layer(l: &mut DrawingLayer, w: Window, top: bool) {
    let d = w.offset();
    if l.audio.is_some() {
        return;
    }
    if painted(l) {
        // the pixels move with the window; the transform takes the move so the picture shows
        // where it did (at the top, a transform that only moves already does)
        let mut px = Raster::new(w.width, w.height);
        if let Some((r, bytes)) = l.pixels.cropped() {
            px.paste(r.x0 - w.x, r.y0 - w.y, r.width(), r.height(), &bytes);
        }
        l.pixels = px;
        if !(top && only_moves(&l.transform, &l.keyframes)) {
            l.transform.pivot = Some(l.transform.pivot.unwrap_or(Vec2::ZERO) - d);
            if top {
                move_position(&mut l.transform, &mut l.keyframes, Vec2::ZERO - d);
            }
        }
        return;
    }
    if top {
        move_position(&mut l.transform, &mut l.keyframes, Vec2::ZERO - d);
    }
    // what is drawn from content of its own is drawn again at the new size
    l.pixels = Raster::new(w.width, w.height);
    l.redraw();
}

/// Crops `clip` to window `w` (kept to the sizes a crop allows): see the module's notes.
pub fn crop_clip(clip: &mut Clip, w: Window) {
    let w = w.clamped();
    let d = w.offset();
    for row in &mut clip.layers {
        let top_row = row.depth == 0 && row.followed.is_none();
        if top_row && (row.group.is_some() || row.camera.is_some() || row.transform_layer.is_some()) {
            move_position(&mut row.transform, &mut row.keyframes, Vec2::ZERO - d);
        }
        for drawing in &mut row.drawings {
            for l in &mut drawing.layers {
                let top = top_row && l.depth == 0;
                crop_layer(l, w, top);
            }
        }
    }
    clip.settle_groups();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colour::Rgba;
    use crate::project::Project;
    use crate::projfile::write_render as render_frame;

    /// The pixel at `x`, `y` of a straight RGBA picture `w` wide.
    fn at(px: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    }

    /// The part of picture `px` (`w` wide) in window `win`, clear where it reaches past it.
    fn window(px: &[u8], (w, h): (u32, u32), win: Window) -> Vec<u8> {
        let mut out = Vec::new();
        for y in 0..win.height as i32 {
            for x in 0..win.width as i32 {
                let (sx, sy) = (x + win.x, y + win.y);
                if sx >= 0 && sy >= 0 && (sx as u32) < w && (sy as u32) < h {
                    out.extend(at(px, w, sx as u32, sy as u32));
                } else {
                    out.extend([0, 0, 0, 0]);
                }
            }
        }
        out
    }

    /// A project 120 × 90 (no paper) with a painted square.
    fn sample() -> Project {
        let mut p = Project::new("Crop", 120, 90, 24);
        let clip = &mut p.scenes[0];
        clip.background = Rgba::TRANSPARENT;
        let row = &mut clip.layers[0];
        row.drawings[0].layers[0].pixels.paste(40, 30, 10, 10, &[255; 400]);
        p
    }

    fn frame(p: &Project) -> Vec<u8> {
        render_frame(p, &p.scenes[0], 1, p.width, p.height)
    }

    #[test]
    fn a_painted_square_lands_where_the_window_shows_it() {
        let mut p = sample();
        let before = frame(&p);
        let win = Window { x: 30, y: 20, width: 50, height: 40 };
        crop_clip(&mut p.scenes[0], win);
        (p.width, p.height) = (win.width, win.height);
        let layer = &p.scenes[0].layers[0].drawings[0].layers[0];
        assert_eq!((layer.pixels.width(), layer.pixels.height()), (50, 40));
        assert_eq!(layer.pixels.painted_bounds(), crate::geom::IRect::new(10, 10, 20, 20));
        assert_eq!(layer.transform, Transform::default(), "a layer that only moves keeps its transform");
        assert_eq!(frame(&p), window(&before, (120, 90), win));
    }

    #[test]
    fn turned_moved_grouped_and_drawn_layers_show_as_they_did_in_the_window() {
        let mut p = sample();
        // a second row: a layer moved and turned about a pivot (its pixels inside the window in its
        // own space: a picture keeps what the window holds of it there)
        let mut row = p.new_animation_layer("Turned");
        {
            let l = &mut row.drawings[0].layers[0];
            l.pixels.paste(30, 25, 30, 12, &[200; 30 * 12 * 4]);
            l.transform = Transform {
                position: Vec2::new(70.0, 50.0),
                rotation: 0.4,
                scale: Vec2::new(1.2, 0.8),
                pivot: Some(Vec2::new(25.0, 16.0)),
                auto_pivot: false,
            };
        }
        p.scenes[0].layers.insert(0, row);
        // a text layer at the top, moved
        let mut text_row = p.new_animation_layer("Words");
        {
            let l = &mut text_row.drawings[0].layers[0];
            l.text = Some(crate::text::TextArt { text: "Ab".into(), size: 30.0, ..Default::default() });
            l.transform.position = Vec2::new(5.0, 40.0);
            l.redraw();
        }
        p.scenes[0].layers.insert(0, text_row);
        p.scenes[0].settle_groups();
        let before = frame(&p);
        for win in [
            Window { x: 20, y: 15, width: 80, height: 60 },
            Window { x: -10, y: -5, width: 140, height: 100 },
            Window { x: 0, y: 0, width: 120, height: 90 },
        ] {
            let mut cropped = p.clone();
            crop_clip(&mut cropped.scenes[0], win);
            (cropped.width, cropped.height) = (win.width, win.height);
            let after = frame(&cropped);
            let want = window(&before, (120, 90), win);
            // the same pixels where the old canvas was (past it, what was off the page now shows),
            // but for a level of the turned picture's samples
            let mut off = 0;
            for (i, (a, b)) in after.chunks(4).zip(want.chunks(4)).enumerate() {
                let (x, y) = ((i as u32 % win.width) as i32 + win.x, (i as u32 / win.width) as i32 + win.y);
                if (0..120).contains(&x) && (0..90).contains(&y) {
                    off += a.iter().zip(b).filter(|(a, b)| a.abs_diff(**b) > 2).count();
                }
            }
            assert!(off == 0, "{off} channels off in {win:?}");
            assert!(after.chunks(4).filter(|p| p[3] > 0).count() > 400, "the content shows");
        }
    }

    #[test]
    fn windows_are_kept_to_a_crop_s_sizes() {
        let w = Window { x: -5, y: 9, width: 0, height: 9000 }.clamped();
        assert_eq!((w.x, w.y, w.width, w.height), (-5, 9, 1, MOST_SIDE));
        assert_eq!(Window::whole((3, 4)), Window { x: 0, y: 0, width: 3, height: 4 });
    }
}
