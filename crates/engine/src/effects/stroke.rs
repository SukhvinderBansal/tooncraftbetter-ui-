//! The stroke effect: an outline by distance from the layer's edge.
//!
//! Each pixel's distance to the nearest covered pixel (any alpha) and to the nearest pixel not
//! fully covered is found between pixel centres; an outside stroke counts from the first, an
//! inside one from the second, a centred one from both. Narrow strokes look along rows and then
//! columns within a window as wide as the stroke (so their corners reach a little further than
//! their sides); from 45 pixels on the distances are exact.

use super::StrokeAlign;
use super::render::Img;
use crate::colour::Rgba;

/// From this width (working pixels) on, distances are found without a window.
const WIDE: f32 = 45.0;
/// What a distance reads as where nothing is found.
const FAR: f32 = 2048.0;

/// Draws a stroke `w` pixels wide round `img`'s covered part, in place (the picture is grown
/// for it already).
pub(super) fn stroke(img: &mut Img, w: f32, align: StrokeAlign, colour: Rgba, anti_alias: bool) {
    if !super::positive(w) || img.w == 0 || img.h == 0 {
        return;
    }
    // covered and fully covered as an 8-bit picture holds them
    let level = |p: &[f32; 4]| (p[3] * 255.0).round();
    let covered: Vec<bool> = img.px.iter().map(|p| level(p) > 0.0).collect();
    let open: Vec<bool> = img.px.iter().map(|p| level(p) < 255.0).collect();
    let (to_covered, to_open) = if w >= WIDE {
        (exact(&covered, img.w, img.h), exact(&open, img.w, img.h))
    } else {
        let n = (w.floor() as usize).max(1) + usize::from(anti_alias);
        (windowed(&covered, img.w, img.h, n), windowed(&open, img.w, img.h, n))
    };
    let half = if align == StrokeAlign::Center { w / 2.0 } else { w };
    let c = colour.clamped();
    let paint = [c.r * c.a, c.g * c.a, c.b * c.a, c.a];
    for (i, p) in img.px.iter_mut().enumerate() {
        let (dc, dopen) = (to_covered.get(i).copied().unwrap_or(FAR), to_open.get(i).copied().unwrap_or(FAR));
        let d = match align {
            StrokeAlign::Outside => dc,
            StrokeAlign::Inside => dopen,
            StrokeAlign::Center => dc.max(dopen),
        };
        if d > half + 1.0 {
            continue;
        }
        let mut cov = if anti_alias {
            let t = ((d - half) / 0.9).clamp(0.0, 1.0);
            1.0 - t * t * (3.0 - 2.0 * t)
        } else {
            1.0
        };
        if anti_alias && align == StrokeAlign::Center {
            cov *= 1.0 - (2.0 - w).max(0.0) * 0.6 * (p[3] - 0.5).abs();
        }
        let s = paint.map(|v| v * cov);
        *p = match align {
            // the layer over its stroke
            StrokeAlign::Outside => over(*p, s),
            StrokeAlign::Center => over(s, *p),
            // the stroke over the layer's colour made opaque, kept within the layer
            StrokeAlign::Inside => {
                let a = p[3];
                if a <= 0.0 {
                    [0.0; 4]
                } else {
                    let opaque = [p[0] / a, p[1] / a, p[2] / a, 1.0];
                    over(s, opaque).map(|v| v * a)
                }
            }
        };
    }
}

/// `top` over `under`, both premultiplied.
fn over(top: [f32; 4], under: [f32; 4]) -> [f32; 4] {
    let keep = 1.0 - top[3];
    [top[0] + under[0] * keep, top[1] + under[1] * keep, top[2] + under[2] * keep, top[3] + under[3] * keep]
}

/// Each pixel's distance to the nearest `seed` pixel, looking `n` pixels along its row and then
/// `n` along its column; [`FAR`] where none is in reach.
fn windowed(seed: &[bool], w: usize, h: usize, n: usize) -> Vec<f32> {
    let n = n as isize;
    let is = |x: isize, y: isize| {
        x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && seed.get(y as usize * w + x as usize) == Some(&true)
    };
    // along the rows
    let mut row = vec![FAR; w * h];
    for y in 0..h as isize {
        for x in 0..w as isize {
            let found = (0..=n).find(|i| is(x - i, y) || is(x + i, y));
            if let (Some(i), Some(d)) = (found, row.get_mut(y as usize * w + x as usize)) {
                *d = i as f32;
            }
        }
    }
    // then down the columns
    let mut out = vec![FAR; w * h];
    for y in 0..h as isize {
        for x in 0..w as isize {
            let mut best = FAR;
            for j in -n..=n {
                let yy = y + j;
                if yy < 0 || yy as usize >= h {
                    continue;
                }
                let d = row.get(yy as usize * w + x as usize).copied().unwrap_or(FAR);
                if d < FAR {
                    best = best.min(d.hypot(j as f32));
                }
            }
            if let Some(o) = out.get_mut(y as usize * w + x as usize) {
                *o = best;
            }
        }
    }
    out
}

/// Each pixel's exact distance to the nearest `seed` pixel ([`FAR`] when there is none): the
/// squared distances along rows, then the lower envelope of parabolas down each column.
fn exact(seed: &[bool], w: usize, h: usize) -> Vec<f32> {
    let inf = 1.0e20f64;
    let mut f = vec![inf; w * h];
    for y in 0..h {
        // nearest along the row, both ways
        let mut last: Option<usize> = None;
        for x in 0..w {
            if seed.get(y * w + x) == Some(&true) {
                last = Some(x);
            }
            if let (Some(l), Some(v)) = (last, f.get_mut(y * w + x)) {
                *v = ((x - l) as f64).powi(2);
            }
        }
        last = None;
        for x in (0..w).rev() {
            if seed.get(y * w + x) == Some(&true) {
                last = Some(x);
            }
            if let (Some(l), Some(v)) = (last, f.get_mut(y * w + x)) {
                *v = v.min(((l - x) as f64).powi(2));
            }
        }
    }
    let mut out = vec![FAR; w * h];
    let mut column = vec![0.0f64; h];
    let mut d = vec![0.0f64; h];
    for x in 0..w {
        for (y, c) in column.iter_mut().enumerate() {
            *c = f.get(y * w + x).copied().unwrap_or(inf);
        }
        envelope(&column, &mut d);
        for (y, v) in d.iter().enumerate() {
            if let Some(o) = out.get_mut(y * w + x) {
                *o = if *v >= inf / 2.0 { FAR } else { (v.sqrt() as f32).min(FAR) };
            }
        }
    }
    out
}

/// The squared distance transform of one line: `d[q]` = min over p of (q − p)² + f[p] (the lower
/// envelope of the parabolas rooted at each finite `f[p]`).
fn envelope(f: &[f64], d: &mut [f64]) {
    let inf = 1.0e20f64;
    let fq = |q: usize| f.get(q).copied().unwrap_or(inf);
    let finite: Vec<usize> = (0..f.len()).filter(|&q| fq(q) < inf).collect();
    let Some((&first, rest)) = finite.split_first() else {
        d.iter_mut().for_each(|x| *x = inf);
        return;
    };
    // the parabolas kept, and where each starts to be the lowest
    let mut v = vec![first];
    let mut z = vec![f64::NEG_INFINITY];
    for &q in rest {
        while let (Some(&p), Some(&from)) = (v.last(), z.last()) {
            let s = ((fq(q) + (q * q) as f64) - (fq(p) + (p * p) as f64)) / (2.0 * (q as f64 - p as f64));
            if s <= from && v.len() > 1 {
                v.pop();
                z.pop();
                continue;
            }
            v.push(q);
            z.push(s);
            break;
        }
    }
    let mut j = 0usize;
    for (q, out) in d.iter_mut().enumerate() {
        while z.get(j + 1).is_some_and(|s| *s < q as f64) {
            j += 1;
        }
        let p = v.get(j).copied().unwrap_or(first);
        *out = (q as f64 - p as f64).powi(2) + fq(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_and_windowed_distances_agree_within_the_window() {
        let (w, h) = (40, 30);
        let mut seed = vec![false; w * h];
        for (x, y) in [(5, 5), (30, 20), (20, 10)] {
            seed[y * w + x] = true;
        }
        let e = exact(&seed, w, h);
        let n = windowed(&seed, w, h, 6);
        for y in 0..h {
            for x in 0..w {
                let truth = [(5, 5), (30, 20), (20, 10)]
                    .iter()
                    .map(|&(sx, sy)| ((x as f32 - sx as f32).powi(2) + (y as f32 - sy as f32).powi(2)).sqrt())
                    .fold(f32::MAX, f32::min);
                assert!((e[y * w + x] - truth).abs() < 1e-3, "{x},{y}: {} vs {truth}", e[y * w + x]);
                if truth <= 6.0 {
                    assert!((n[y * w + x] - truth).abs() < 1e-3);
                }
            }
        }
        assert!(exact(&[false; 4], 2, 2).iter().all(|d| *d == FAR));
    }
}
