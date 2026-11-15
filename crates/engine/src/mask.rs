//! Layer masks: a layer can be masked by the layer under it, showing only where that one is painted.
//!
//! Each layer and row keeps three switches. One that is *clipped* is masked by the nearest layer
//! under it in its list that isn't (its *base*): a run of clipped layers shares one base, and a
//! clipped layer with no base under it shows unmasked. The base and its run are laid together (the
//! base first, unless it *hides* itself, then the run over it, each as it shows), and what they make
//! is kept where the base covers (its alpha, after its own opacity, effects and transform), or where
//! it doesn't when the base is *inverted*; then that lies over what is under the base. Visibility
//! doesn't change who masks whom: a hidden base masks everything away (or nothing, inverted).
//!
//! The same holds for a drawing's layers and for a scene's rows.

use serde_json::{Value, json};

use crate::effects::EffectCache;
use crate::geom::Affine;
use crate::project::Clip;
use crate::projfile::json::bool_at;
use crate::raster::Raster;
use crate::transform::{back_map, pixel_under};

/// A layer's or row's masking switches, as project files keep them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Masking {
    /// Masked by the layer under it (the nearest one under it that isn't).
    pub clipped: bool,
    /// Used as a mask, it doesn't show itself.
    pub hidden: bool,
    /// Used as a mask, it keeps what is over it where it isn't painted.
    pub inverted: bool,
}

impl Masking {
    /// The switches from a layer record's masking record (each off when missing).
    pub fn read(v: Option<&Value>) -> Masking {
        let on = |key: &str| v.and_then(|m| bool_at(m, key)).unwrap_or(false);
        Masking { clipped: on("cl"), hidden: on("hM"), inverted: on("iv") }
    }

    /// The masking record a layer record keeps (files keep one only when a switch is on).
    pub fn json(self) -> Value {
        json!({"v": 1, "cl": self.clipped, "hM": self.hidden, "iv": self.inverted})
    }

    /// Whether any switch is on.
    pub fn any(self) -> bool {
        self.clipped || self.hidden || self.inverted
    }
}

/// What a stack shows with its masks laid out: pictures, and masked groups.
#[derive(Clone, Debug, PartialEq)]
pub enum Layered<T> {
    One(T),
    /// A base and its run: `members` laid over the base (or over nothing when it hides itself),
    /// kept where `base` covers (or where it doesn't, `inverted`).
    Masked {
        base: Vec<Layered<T>>,
        show_base: bool,
        inverted: bool,
        members: Vec<Layered<T>>,
    },
}

impl<T> Layered<T> {
    /// Every picture in it, back to front (a shown base's once).
    pub fn leaves(&self) -> Vec<&T> {
        let mut out = Vec::new();
        self.collect(&mut out);
        out
    }

    fn collect<'a>(&'a self, out: &mut Vec<&'a T>) {
        match self {
            Layered::One(t) => out.push(t),
            Layered::Masked { base, members, .. } => {
                for item in base.iter().chain(members) {
                    item.collect(out);
                }
            }
        }
    }

    /// How deep its groups go (a picture: 0).
    pub fn depth(&self) -> usize {
        match self {
            Layered::One(_) => 0,
            Layered::Masked { base, members, .. } => {
                1 + base.iter().chain(members).map(Layered::depth).max().unwrap_or(0)
            }
        }
    }
}

/// A stack's entries, bottom first (each its switches and what it shows, perhaps nothing), laid out
/// with their masks.
pub fn arrange<T>(stack: Vec<(Masking, Vec<Layered<T>>)>) -> Vec<Layered<T>> {
    let clipped: Vec<bool> = stack.iter().map(|(m, _)| m.clipped).collect();
    let mut out = Vec::new();
    // the group a base opened, its run gathering
    let mut open: Option<Layered<T>> = None;
    for (i, (m, items)) in stack.into_iter().enumerate() {
        let next = clipped.get(i + 1).copied().unwrap_or(false);
        match open.as_mut() {
            Some(Layered::Masked { members, .. }) if m.clipped => {
                members.extend(items);
                if !next {
                    out.extend(open.take());
                }
            }
            _ if !m.clipped && next => {
                open = Some(Layered::Masked {
                    base: items,
                    show_base: !m.hidden,
                    inverted: m.inverted,
                    members: Vec::new(),
                });
            }
            _ => out.extend(items),
        }
    }
    out
}

/// `s` over `d` (premultiplied, 0..1).
fn over(d: [f32; 4], s: [f32; 4]) -> [f32; 4] {
    let keep = 1.0 - s[3];
    [s[0] + d[0] * keep, s[1] + d[1] * keep, s[2] + d[2] * keep, s[3] + d[3] * keep]
}

/// The colour `items` lay over `under` at one point, each picture's colour there (premultiplied,
/// 0..1) given by `leaf`.
pub fn colour_over<T>(under: [f32; 4], items: &[Layered<T>], leaf: &impl Fn(&T) -> [f32; 4]) -> [f32; 4] {
    items.iter().fold(under, |c, item| match item {
        Layered::One(t) => over(c, leaf(t)),
        Layered::Masked { base, show_base, inverted, members } => {
            let b = colour_over([0.0; 4], base, leaf);
            let g = colour_over(if *show_base { b } else { [0.0; 4] }, members, leaf);
            let k = if *inverted { 1.0 - b[3] } else { b[3] }.clamp(0.0, 1.0);
            over(c, g.map(|v| v * k))
        }
    })
}

/// `items` laid over `dst` (pictures of one size), each picture laid on by `leaf` (over what it is
/// given).
pub fn composite<T>(items: &[Layered<T>], dst: &mut Raster, leaf: &impl Fn(&T, &mut Raster)) {
    for item in items {
        match item {
            Layered::One(t) => leaf(t, dst),
            Layered::Masked { base, show_base, inverted, members } => {
                let mut b = Raster::new(dst.width(), dst.height());
                composite(base, &mut b, leaf);
                let mut g = if *show_base { b.clone() } else { Raster::new(dst.width(), dst.height()) };
                composite(members, &mut g, leaf);
                keep_where(&mut g, &b, *inverted);
                dst.composite_over(&g, 1.0);
            }
        }
    }
}

/// A picture laid on the canvas, to look up points in: its pixels, its strength (opacity) and the
/// map back from the canvas into it (none: unmoved).
pub type Placed<'a> = (&'a Raster, f32, Option<Affine>);

/// What frame `frame` of `clip` shows, bottom first, masks laid out, to look up points in: each
/// showing layer's picture (or, with `fx`, what its effects or its row's make) at its strength, where
/// its transform (with its Noise and Spin, `modifiers`) puts it.
pub fn frame_stack<'a>(
    clip: &'a Clip,
    frame: u32,
    fx: Option<&'a EffectCache>,
    modifiers: bool,
) -> Vec<Layered<Placed<'a>>> {
    let rows = clip
        .layers
        .iter()
        .rev()
        .map(|row| {
            let mut items = Vec::new();
            let drawing = row.drawings.iter().find(|d| d.covers(frame)).filter(|_| row.visible && row.opacity > 0.0);
            if let Some(d) = drawing {
                match fx.and_then(|fx| fx.get(row.id)) {
                    Some(shown) => items.push(Layered::One((shown, row.opacity, None))),
                    None => {
                        let local = i64::from(frame) - i64::from(d.start);
                        let stack = d
                            .layers
                            .iter()
                            .rev()
                            .map(|l| {
                                let own = (l.visible && l.opacity > 0.0).then(|| {
                                    let back = back_map(row.world_of(l, frame, local, clip.fps, modifiers));
                                    let pixels = fx.and_then(|fx| fx.get(l.id)).unwrap_or(&l.pixels);
                                    Layered::One((pixels, l.opacity_at(local) * row.opacity, back))
                                });
                                (l.masking, own.into_iter().collect())
                            })
                            .collect();
                        items.extend(arrange(stack));
                    }
                }
            }
            (row.masking, items)
        })
        .collect();
    arrange(rows)
}

/// The colour `stack` shows at canvas point `(x, y)` over `under` (premultiplied, 0..1).
pub fn colour_at(stack: &[Layered<Placed<'_>>], under: [f32; 4], x: f32, y: f32) -> [f32; 4] {
    colour_over(under, stack, &|&(pixels, strength, back): &Placed<'_>| {
        pixel_under(pixels, back, x, y).map(|v| f32::from(v) / 255.0 * strength)
    })
}

/// Each pixel of `picture` times the alpha of `mask` there (a picture of the same size), or what is
/// left of it (`inverted`).
pub fn keep_where(picture: &mut Raster, mask: &Raster, inverted: bool) {
    let (cols, rows) = picture.grid();
    if mask.grid() != (cols, rows) {
        return;
    }
    for ty in 0..rows {
        for tx in 0..cols {
            if picture.tile(tx, ty).is_none() {
                continue;
            }
            let cover = mask.tile(tx, ty).cloned();
            if cover.is_none() && inverted {
                continue;
            }
            let Some(tile) = picture.tile_mut(tx, ty) else { continue };
            match &cover {
                None => tile.px.fill(0),
                Some(c) => {
                    for (p, m) in tile.px.as_chunks_mut::<4>().0.iter_mut().zip(c.px.as_chunks::<4>().0) {
                        let a = f32::from(m[3]) / 255.0;
                        let k = if inverted { 1.0 - a } else { a };
                        for v in p.iter_mut() {
                            *v = (f32::from(*v) * k).round().clamp(0.0, 255.0) as u8;
                        }
                    }
                }
            }
        }
    }
    picture.drop_clear_tiles();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raster::TILE;

    fn clip() -> Masking {
        Masking { clipped: true, ..Masking::default() }
    }

    fn one(n: u32) -> Vec<Layered<u32>> {
        vec![Layered::One(n)]
    }

    #[test]
    fn the_switches_are_read_and_written_as_files_keep_them() {
        let m = Masking::read(Some(&json!({"v": 1, "cl": true, "hM": false, "iv": true})));
        assert_eq!(m, Masking { clipped: true, hidden: false, inverted: true });
        assert_eq!(m.json(), json!({"v": 1, "cl": true, "hM": false, "iv": true}));
        assert!(m.any() && !Masking::default().any());
        assert_eq!(Masking::read(None), Masking::default());
        assert_eq!(Masking::read(Some(&json!({"v": 1}))), Masking::default());
    }

    #[test]
    fn a_run_of_clipped_layers_shares_the_nearest_unclipped_layer_under_it() {
        let hide = Masking { hidden: true, inverted: true, ..Masking::default() };
        // 0 plain, 1 a hidden inverted base, 2 and 3 clipped to it, 4 plain, 5 clipped to 4
        let laid = arrange(vec![
            (Masking::default(), one(0)),
            (hide, one(1)),
            (clip(), one(2)),
            (clip(), one(3)),
            (Masking::default(), one(4)),
            (clip(), one(5)),
        ]);
        assert_eq!(
            laid,
            vec![
                Layered::One(0),
                Layered::Masked {
                    base: one(1),
                    show_base: false,
                    inverted: true,
                    members: vec![Layered::One(2), Layered::One(3)]
                },
                Layered::Masked { base: one(4), show_base: true, inverted: false, members: one(5) },
            ]
        );
        // clipped with nothing under it: unmasked; a base's switches mean nothing without a run
        let laid = arrange(vec![(clip(), one(0)), (clip(), one(1)), (hide, one(2))]);
        assert_eq!(laid, vec![Layered::One(0), Layered::One(1), Layered::One(2)]);
        // an entry showing nothing still takes part: a hidden base masks its run
        let laid = arrange(vec![(Masking::default(), Vec::new()), (clip(), one(1))]);
        assert_eq!(laid, vec![Layered::Masked { base: Vec::new(), show_base: true, inverted: false, members: one(1) }]);
        assert_eq!(laid[0].depth(), 1);
        assert_eq!(laid[0].leaves(), vec![&1]);
    }

    #[test]
    fn a_group_is_laid_together_then_kept_where_its_base_covers() {
        // the base: opaque red at x 0, half covered at x 1, nothing at x 2; the member: blue all over
        let colours = |n: &(u32, u32)| -> [f32; 4] {
            match *n {
                (0, 0) => [1.0, 0.0, 0.0, 1.0],
                (0, 1) => [0.5, 0.0, 0.0, 0.5],
                (0, _) => [0.0; 4],
                (_, _) => [0.0, 0.0, 1.0, 1.0],
            }
        };
        let at = |x: u32, show_base: bool, inverted: bool| {
            let items = vec![Layered::Masked {
                base: vec![Layered::One((0, x))],
                show_base,
                inverted,
                members: vec![Layered::One((1, x))],
            }];
            colour_over([1.0; 4], &items, &|t| colours(t))
        };
        assert_eq!(at(0, true, false), [0.0, 0.0, 1.0, 1.0]);
        // off the base: the white under it
        assert_eq!(at(2, true, false), [1.0; 4]);
        // half covered: half the blue (laid over the base, then halved) over white
        assert_eq!(at(1, false, false), [0.5, 0.5, 1.0, 1.0]);
        assert_eq!(at(1, true, false), [0.5, 0.5, 1.0, 1.0]);
        // inverted: where the base isn't
        assert_eq!(at(2, false, true), [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(at(0, false, true), [1.0; 4]);
        // a shown base with an empty run is kept by its own alpha: its soft edge thins
        let items = vec![Layered::Masked {
            base: vec![Layered::One((0, 1))],
            show_base: true,
            inverted: false,
            members: Vec::new(),
        }];
        assert_eq!(colour_over([0.0; 4], &items, &|t| colours(t)), [0.25, 0.0, 0.0, 0.25]);
    }

    #[test]
    fn pictures_are_kept_where_the_mask_covers() {
        let mut picture = Raster::new(TILE * 2, 4);
        picture.paste(0, 0, TILE * 2, 4, &vec![200; (TILE * 2 * 4 * 4) as usize]);
        let mut mask = Raster::new(TILE * 2, 4);
        mask.paste(0, 0, 2, 1, &[0, 0, 0, 255, 0, 0, 0, 128]);
        let mut kept = picture.clone();
        keep_where(&mut kept, &mask, false);
        assert_eq!(kept.pixel(0, 0), [200; 4]);
        assert_eq!(kept.pixel(1, 0), [100; 4]);
        assert_eq!(kept.pixel(0, 1), [0; 4]);
        // the second tile has no mask at all: gone
        assert_eq!(kept.pixel(TILE + 1, 0), [0; 4]);
        let mut kept = picture.clone();
        keep_where(&mut kept, &mask, true);
        assert_eq!(kept.pixel(0, 0), [0; 4]);
        assert_eq!(kept.pixel(0, 1), [200; 4]);
        assert_eq!(kept.pixel(TILE + 1, 0), [200; 4]);
    }

    #[test]
    fn rasters_composite_groups_as_points_do() {
        let (w, h) = (4, 1);
        let mut base = Raster::new(w, h);
        base.paste(0, 0, 2, 1, &[0, 0, 0, 255, 0, 0, 0, 128]);
        let mut member = Raster::new(w, h);
        member.paste(0, 0, 4, 1, &[0, 0, 255, 255].repeat(4));
        let pictures = [base, member];
        let items = vec![Layered::Masked {
            base: vec![Layered::One(0usize)],
            show_base: false,
            inverted: false,
            members: vec![Layered::One(1usize)],
        }];
        let mut dst = Raster::new(w, h);
        composite(&items, &mut dst, &|i: &usize, d: &mut Raster| d.composite_over(&pictures[*i], 1.0));
        assert_eq!(dst.pixel(0, 0), [0, 0, 255, 255]);
        assert_eq!(dst.pixel(1, 0), [0, 0, 128, 128]);
        assert_eq!(dst.pixel(2, 0), [0, 0, 0, 0]);
    }
}
