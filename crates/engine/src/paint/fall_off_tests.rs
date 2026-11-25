//! Fall-Off as the screen shows it: a long zigzag of a 50 px round brush at 10 % spacing (a stamp
//! every 5 px) and Fall-Off 100 %, white over a clear layer, read row by row along its middle.

use super::*;
use crate::brush::stroke::Colours;
use crate::brush::{Sample, StrokeBuilder};

/// Eleven rows 1005 px long along their middles, 100 px apart, joined at alternate ends.
const ROWS: usize = 11;
const ROW: f32 = 1005.0;
const DROP: f32 = 100.0;
const LEFT: f32 = 40.0;
const TOP: f32 = 40.0;

/// The zigzag's corners, in order.
fn zigzag() -> Vec<(f32, f32)> {
    let mut corners = vec![(LEFT, TOP)];
    for r in 0..ROWS {
        let y = TOP + r as f32 * DROP;
        let to = if r % 2 == 0 { LEFT + ROW } else { LEFT };
        corners.push((to, y));
        if r + 1 < ROWS {
            corners.push((to, y + DROP));
        }
    }
    corners
}

/// The points along the zigzag, a pixel apart.
fn path() -> Vec<(f32, f32)> {
    let corners = zigzag();
    let mut out = Vec::new();
    for w in corners.windows(2) {
        let (a, z) = (w[0], w[1]);
        let n = ((z.0 - a.0).abs() + (z.1 - a.1).abs()).round() as usize;
        out.extend((0..n).map(|i| {
            let k = i as f32 / n as f32;
            (a.0 + (z.0 - a.0) * k, a.1 + (z.1 - a.1) * k)
        }));
    }
    out.push(corners[corners.len() - 1]);
    out
}

/// The zigzag painted with `fall_off`: the layer after the stroke.
fn painted(fall_off: f32) -> Raster {
    let mut b = BrushSettings::new_brush();
    b.fall_off = fall_off;
    b.spacing = 0.1;
    b.smoothing = 0.0;
    let colours = Colours { primary: Rgba::WHITE, secondary: Rgba::BLACK };
    let mut s = StrokeBuilder::new(&b, 50.0, colours, 3);
    let mut dabs = Vec::new();
    // a pen sample a pixel, 2 ms apart
    for (i, (x, y)) in path().into_iter().enumerate() {
        let mut smp = Sample::new(x, y, 1.0);
        smp.time = Some(i as f64 * 0.002);
        dabs.extend(s.add(smp));
    }
    dabs.extend(s.finish());
    let mut layer = Raster::new(1100, 1120);
    let mut paint = StrokePaint::new(&layer, Rgba::WHITE, 1.0, &b, PaintMode::Paint);
    let r = paint.add_dabs(&dabs);
    paint.apply(&mut layer, r);
    layer
}

/// Row `r`'s mean coverage (0..1) along its middle, 60 px left out at either end.
fn row_cover(layer: &Raster, r: usize) -> f32 {
    let y = (TOP + r as f32 * DROP) as u32;
    let xs = (LEFT as u32 + 60)..(LEFT as u32 + ROW as u32 - 60);
    let n = xs.len() as f32;
    xs.map(|x| f32::from(layer.pixel(x, y)[3]) / 255.0).sum::<f32>() / n
}

#[test]
fn fall_off_keeps_the_stroke_whole_for_about_360_stamps_then_fades_as_one_over_the_stamps() {
    let layer = painted(1.0);
    let rows: Vec<f32> = (0..ROWS).map(|r| row_cover(&layer, r)).collect();
    // the reference's scratch pad, read the same way (white over #1A1A1A, coverage = (v − 26) / 229)
    let measured = [1.0, 0.987, 0.837, 0.664, 0.537, 0.449, 0.383, 0.334, 0.296, 0.264, 0.241];
    println!("fall-off rows: ours {rows:.3?}, measured {measured:?}");
    for (r, (ours, theirs)) in rows.iter().zip(measured).enumerate() {
        assert!((ours - theirs).abs() < 0.015, "row {r}: {ours:.3} against {theirs}");
    }
    // late on, about one over the stamps: coverage × stamps at the rows' middles near 550
    for (r, cover) in rows.iter().enumerate().skip(4) {
        let stamps = (r as f32 * (ROW + DROP) + ROW / 2.0) / 5.0;
        let n_cov = cover * stamps;
        assert!((520.0..=580.0).contains(&n_cov), "row {r}: {n_cov}");
    }
    // whole until the line along the middle first drops under 250 of 255: the reference at 365
    // stamps (1827 px), never fading to nothing
    let first_dim = path().iter().position(|&(x, y)| layer.pixel(x as u32, y as u32)[3] < 250);
    let stamps = first_dim.map_or(f32::MAX, |d| d as f32 / 5.0);
    println!("first under 250 after {stamps} stamps (measured 365)");
    assert!((350.0..=380.0).contains(&stamps), "{stamps}");
    assert!(rows[ROWS - 1] > 0.2);
    // without a fall-off the whole zigzag is laid whole
    let plain = painted(0.0);
    assert!((0..ROWS).all(|r| row_cover(&plain, r) > 0.999));
}
