//! Onion skin: the drawings before and after the current one, shown faintly, by drawing or by
//! frame, tinted or in their own colours, behind or in front.

use crate::colour::Rgba;
use crate::project::AnimationLayer;

/// The most drawings (or frames) shown on each side.
pub const MAX_COUNT: u32 = 5;

/// Count the neighbours by drawing or by frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnionMode {
    Drawings,
    Frames,
}

/// Where the neighbours show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnionOrder {
    Behind,
    InFront,
}

/// The onion skin's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnionSkin {
    pub mode: OnionMode,
    pub order: OnionOrder,
    /// Tinted with the side's colour, or in the drawings' own colours.
    pub tinted: bool,
    /// How many neighbours show before and after (0..=5).
    pub before: u32,
    pub after: u32,
    /// Counting runs on round the clip's ends.
    pub looped: bool,
    pub before_colour: Rgba,
    pub after_colour: Rgba,
    /// Opacity by distance 1..=5, each side.
    pub before_opacity: [f32; 5],
    pub after_opacity: [f32; 5],
    /// The opacity sliders move together.
    pub linked: bool,
}

/// The default opacities: 0.7 of the way down a ramp in sixths, nearest first.
pub const DEFAULT_OPACITY: [f32; 5] = [0.7 * 5.0 / 6.0, 0.7 * 4.0 / 6.0, 0.7 * 3.0 / 6.0, 0.7 * 2.0 / 6.0, 0.7 / 6.0];

impl Default for OnionSkin {
    fn default() -> OnionSkin {
        OnionSkin {
            mode: OnionMode::Drawings,
            order: OnionOrder::Behind,
            tinted: true,
            before: MAX_COUNT,
            after: MAX_COUNT,
            looped: false,
            before_colour: Rgba::new(0.897, 0.263, 0.168, 1.0),
            after_colour: Rgba::new(0.353, 0.769, 0.192, 1.0),
            before_opacity: DEFAULT_OPACITY,
            after_opacity: DEFAULT_OPACITY,
            linked: true,
        }
    }
}

/// A neighbour to show: which drawing, how far (negative before), how strongly, and its tint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ghost {
    pub drawing: usize,
    pub distance: i32,
    pub opacity: f32,
    pub tint: Option<Rgba>,
}

impl OnionSkin {
    /// Sets the opacity at `distance` (negative before, positive after); linked, the same distance
    /// on the other side follows.
    pub fn set_opacity(&mut self, distance: i32, opacity: f32) {
        let v = if opacity.is_finite() { opacity.clamp(0.0, 1.0) } else { return };
        let i = (distance.unsigned_abs() as usize).wrapping_sub(1);
        let (own, other) = if distance < 0 {
            (&mut self.before_opacity, &mut self.after_opacity)
        } else {
            (&mut self.after_opacity, &mut self.before_opacity)
        };
        if let Some(o) = own.get_mut(i) {
            *o = v;
            if self.linked
                && let Some(o) = other.get_mut(i)
            {
                *o = v;
            }
        }
    }

    fn ghost(&self, drawing: usize, distance: i32) -> Ghost {
        let i = (distance.unsigned_abs() as usize).saturating_sub(1);
        let (opacities, colour) = if distance < 0 {
            (&self.before_opacity, self.before_colour)
        } else {
            (&self.after_opacity, self.after_colour)
        };
        Ghost {
            drawing,
            distance,
            opacity: opacities.get(i).copied().unwrap_or(0.0),
            tint: self.tinted.then_some(colour),
        }
    }

    /// The neighbours of `frame` on `layer`, in a clip `clip_length` frames long, farthest first
    /// (the order to draw them in). The drawing on `frame` itself is never one of them.
    pub fn ghosts(&self, layer: &AnimationLayer, frame: u32, clip_length: u32) -> Vec<Ghost> {
        let mut out: Vec<Ghost> = Vec::new();
        let current = layer.drawing_at(frame);
        let n = layer.drawings.len();
        let (before, after) = (self.before.min(MAX_COUNT), self.after.min(MAX_COUNT));
        let push = |out: &mut Vec<Ghost>, drawing: usize, distance: i32| {
            if Some(drawing) != current && !out.iter().any(|g| g.drawing == drawing) {
                out.push(self.ghost(drawing, distance));
            }
        };
        match self.mode {
            OnionMode::Drawings => {
                if n == 0 {
                    return out;
                }
                // the drawings before: from the current one, or from the gap the frame is in
                let first_before = current.map_or_else(|| layer.drawing_before(frame), |c| c.checked_sub(1));
                let first_after = current.map_or_else(|| layer.drawing_after(frame), |c| (c + 1 < n).then_some(c + 1));
                for d in 1..=before {
                    let k = d as usize - 1;
                    let i = match first_before {
                        Some(f) if k <= f => Some(f - k),
                        _ if self.looped => {
                            let from = first_before.map_or(n as isize - 1, |f| f as isize) - k as isize;
                            Some(from.rem_euclid(n as isize) as usize)
                        }
                        _ => None,
                    };
                    if let Some(i) = i {
                        push(&mut out, i, -(d as i32));
                    }
                }
                for d in 1..=after {
                    let k = d as usize - 1;
                    let i = match first_after {
                        Some(f) if f + k < n => Some(f + k),
                        _ if self.looped => Some(first_after.map_or(k, |f| f + k) % n),
                        _ => None,
                    };
                    if let Some(i) = i {
                        push(&mut out, i, d as i32);
                    }
                }
            }
            OnionMode::Frames => {
                let len = clip_length.max(1) as i64;
                let at = |f: i64| -> Option<u32> {
                    if (1..=len).contains(&f) {
                        Some(f as u32)
                    } else if self.looped {
                        Some(((f - 1).rem_euclid(len) + 1) as u32)
                    } else {
                        None
                    }
                };
                for d in 1..=before {
                    if let Some(i) = at(i64::from(frame) - i64::from(d)).and_then(|f| layer.drawing_at(f)) {
                        push(&mut out, i, -(d as i32));
                    }
                }
                for d in 1..=after {
                    if let Some(i) = at(i64::from(frame) + i64::from(d)).and_then(|f| layer.drawing_at(f)) {
                        push(&mut out, i, d as i32);
                    }
                }
            }
        }
        out.sort_by_key(|g| std::cmp::Reverse(g.distance.unsigned_abs()));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Project;

    fn layer(spans: &[(u32, u32)]) -> AnimationLayer {
        let mut p = Project::new("t", 4, 4, 24);
        let mut l = p.new_animation_layer("L");
        l.drawings = spans.iter().map(|&(s, n)| p.new_drawing(s, n)).collect();
        l
    }

    fn picked(gs: &[Ghost]) -> Vec<(usize, i32)> {
        let mut v: Vec<_> = gs.iter().map(|g| (g.drawing, g.distance)).collect();
        v.sort_by_key(|&(_, d)| d);
        v
    }

    #[test]
    fn defaults_are_five_each_side_tinted_behind() {
        let o = OnionSkin::default();
        assert_eq!(
            (o.before, o.after, o.mode, o.order, o.tinted, o.looped),
            (5, 5, OnionMode::Drawings, OnionOrder::Behind, true, false)
        );
        assert_eq!(o.before_colour.rgb_hex(), 0xE5432B);
        assert_eq!(o.after_colour.rgb_hex(), 0x5AC431);
        assert!((o.before_opacity[0] - 0.5833).abs() < 1e-3 && (o.after_opacity[4] - 0.1167).abs() < 1e-3);
    }

    #[test]
    fn by_drawing_counts_drawings_not_frames() {
        let l = layer(&[(1, 1), (2, 3), (5, 1), (6, 1), (9, 2)]);
        let o = OnionSkin { before: 2, after: 2, ..OnionSkin::default() };
        // frame 5 is drawing 2: drawings 1, 0 before; 3, 4 after
        let g = o.ghosts(&l, 5, 10);
        assert_eq!(picked(&g), vec![(0, -2), (1, -1), (3, 1), (4, 2)]);
        // farthest first, tinted by side, fading with distance
        assert_eq!(g[0].distance.abs(), 2);
        assert_eq!(g.iter().find(|g| g.distance == -1).unwrap().tint, Some(o.before_colour));
        assert!(
            g.iter().find(|g| g.distance == 1).unwrap().opacity > g.iter().find(|g| g.distance == 2).unwrap().opacity
        );
        // in the gap at frame 7: the drawings either side of it
        assert_eq!(picked(&o.ghosts(&l, 7, 10)), vec![(2, -2), (3, -1), (4, 1)]);
    }

    #[test]
    fn by_frame_counts_frames_and_shows_each_drawing_once() {
        let l = layer(&[(1, 1), (2, 3), (5, 1)]);
        let o = OnionSkin { mode: OnionMode::Frames, before: 3, after: 2, tinted: false, ..OnionSkin::default() };
        // frame 4 is drawing 1 (2..4): before are frames 3, 2 (drawing 1 itself) and 1
        let g = o.ghosts(&l, 4, 5);
        assert_eq!(picked(&g), vec![(0, -3), (2, 1)]);
        assert!(g.iter().all(|g| g.tint.is_none()));
    }

    #[test]
    fn looping_runs_on_round_the_ends() {
        let l = layer(&[(1, 1), (2, 1), (3, 1), (4, 1)]);
        let o = OnionSkin { before: 2, after: 2, looped: true, ..OnionSkin::default() };
        assert_eq!(picked(&o.ghosts(&l, 1, 4)), vec![(2, -2), (3, -1), (1, 1)]);
        let f = OnionSkin { mode: OnionMode::Frames, ..o };
        assert_eq!(picked(&f.ghosts(&l, 4, 4)), vec![(1, -2), (2, -1), (0, 1)]);
        let off = OnionSkin { looped: false, ..o };
        assert_eq!(picked(&off.ghosts(&l, 1, 4)), vec![(1, 1), (2, 2)]);
    }

    #[test]
    fn linked_opacities_move_together() {
        let mut o = OnionSkin::default();
        o.set_opacity(-2, 0.9);
        assert_eq!((o.before_opacity[1], o.after_opacity[1]), (0.9, 0.9));
        o.linked = false;
        o.set_opacity(3, 0.1);
        assert_eq!((o.before_opacity[2], o.after_opacity[2]), (DEFAULT_OPACITY[2], 0.1));
        o.set_opacity(0, 1.0);
        o.set_opacity(9, 1.0);
    }
}
