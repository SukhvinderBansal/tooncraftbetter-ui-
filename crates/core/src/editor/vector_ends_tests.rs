//! A short vector stroke keeps both its round ends: a vector eye drawn as a short downward stroke
//! on a phone came out with its bottom cut flat (Yummerz, discord).

use tooncraft_engine::brush::BrushMode;
use tooncraft_engine::colour::Rgba;
use tooncraft_engine::geom::{Affine, Vec2};
use tooncraft_engine::project::Project;

use crate::editor::{Editor, Tool, Viewport};

/// A 1080 × 1920 canvas with a vector layer, shown 1:1, the brush in `mode` at `px` pixels with
/// `smoothing` vector smoothing.
fn editor(mode: BrushMode, px: f32, smoothing: f32) -> Editor {
    let mut p = Project::new("t", 1080, 1920, 24);
    let v = p.new_vector_layer("Vector");
    p.scenes[0].layers[0].drawings[0].layers = vec![v];
    let mut e = Editor::new(p);
    e.set_viewport(Viewport { width: 1080.0, height: 1920.0, density: 1.0, insets: [0.0; 4] });
    e.view = tooncraft_engine::view::View::from_affine(Affine::IDENTITY);
    e.tap_tool(Tool::Brush);
    let id = e.tool_brush().brush.clone();
    if let Some(b) = e.library.find(&id).and_then(|(c, b)| e.library.get_mut(c, b)) {
        b.mode = mode;
        b.vector_smoothing = smoothing;
    }
    let size = e.brush().slider_for_px(px);
    e.set_brush_size(size);
    e.set_colour(Rgba::from_rgb_hex(0x000000));
    e
}

/// Whether the layer's pixel at (`x`, `y`) is the line's (dark and mostly opaque).
fn dark(e: &Editor, x: u32, y: u32) -> bool {
    e.current_drawing().and_then(|d| d.layers.first()).is_some_and(|l| {
        let p = l.pixels.pixel(x, y);
        p[3] > 127 && p[0] < 100
    })
}

/// The dark rows at column `x` (first and last), and how wide the line is on its first row, its
/// last and its widest (the dark pixels in a row within `reach` of `x`).
fn ends(e: &Editor, x: u32, reach: u32) -> Option<(u32, u32, u32, u32, u32)> {
    let h = e.current_drawing()?.layers.first()?.pixels.height();
    let rows: Vec<u32> = (0..h).filter(|&y| dark(e, x, y)).collect();
    let (top, bottom) = (*rows.first()?, *rows.last()?);
    let width = |y: u32| (x.saturating_sub(reach)..=x + reach).filter(|&c| dark(e, c, y)).count() as u32;
    let widest = (top..=bottom).map(width).max()?;
    Some((top, bottom, width(top), width(bottom), widest))
}

/// A downward stroke from `(x, y0)` to `(x, y1)`, samples 3 pixels apart at 120 a second, the
/// pressure falling to 0.15 over its last samples when `lifting` (a pen let up).
fn stroke_down(e: &mut Editor, x: f32, y0: f32, y1: f32, lifting: bool) {
    let n = ((y1 - y0) / 3.0).ceil() as usize;
    e.set_pen_time(0.0);
    assert!(e.stroke_begin(Vec2::new(x, y0), 1.0));
    for k in 1..=n {
        let left = n - k;
        let pressure = if lifting && left < 4 { 0.15 + 0.85 * left as f32 / 4.0 } else { 1.0 };
        e.set_pen_time(k as f64 / 120.0);
        e.stroke_to(Vec2::new(x, y0 + (y1 - y0) * k as f32 / n as f32), pressure);
    }
    e.stroke_end();
}

/// A wide skin-coloured stroke across `(x, y)` first, as a face under an eye.
fn face(e: &mut Editor, x: f32, y: f32) {
    let keep = e.brush_size();
    e.set_brush_size(e.brush().slider_for_px(160.0));
    e.set_colour(Rgba::from_rgb_hex(0xF0C090));
    e.set_pen_time(0.0);
    assert!(e.stroke_begin(Vec2::new(x - 120.0, y), 1.0));
    for k in 1..=40 {
        e.set_pen_time(k as f64 / 120.0);
        e.stroke_to(Vec2::new(x - 120.0 + 6.0 * k as f32, y), 1.0);
    }
    e.stroke_end();
    e.set_brush_size(keep);
    e.set_colour(Rgba::from_rgb_hex(0x000000));
}

/// Short downward strokes with each vector brush, their ends at each place about a tile's edge,
/// steady or with the pen let up, smoothed little or most, alone or over a face: both ends are
/// round, never cut flat (a flat end is as wide on its last row as the line is).
#[test]
fn a_short_vector_stroke_keeps_its_round_end() {
    let mut cut = Vec::new();
    for mode in [BrushMode::VectorShape, BrushMode::VectorStroke] {
        for (k, px) in [(0u32, 24.0f32), (1, 24.0), (2, 24.0), (3, 24.0), (4, 40.0), (5, 12.0)] {
            for (lifting, smoothing, over_face) in
                [(false, 0.0, false), (true, 0.0, false), (true, 1.0, false), (true, 0.5, true), (false, 1.0, true)]
            {
                let mut e = editor(mode, px, smoothing);
                let (x, y0) = (300.0 + 100.0 * k as f32, 400.0 + 11.0 * k as f32);
                let y1 = y0 + 30.0 + 9.0 * k as f32;
                if over_face {
                    face(&mut e, x, (y0 + y1) / 2.0);
                }
                stroke_down(&mut e, x, y0, y1, lifting);
                let what = format!(
                    "{mode:?} {px} px from {y0} to {y1}{}{}, smoothing {smoothing}",
                    if lifting { ", let up" } else { "" },
                    if over_face { ", over a face" } else { "" }
                );
                let Some((top, bottom, first, last, widest)) = ends(&e, x as u32, px as u32 + 4) else {
                    cut.push(format!("{what}: nothing painted"));
                    continue;
                };
                let (before, past) = (y0 - top as f32, bottom as f32 - y1);
                println!(
                    "{what}: {before:.0} px before its start, {past:.0} past its end; {first} px wide on its                      first row, {last} on its last, {widest} at most"
                );
                let flat = |w: u32| w * 10 > widest * 6 && widest >= 6;
                if flat(first) || flat(last) || (!lifting && (past < before - 3.0 || past < px * 0.3)) {
                    cut.push(format!("{what}: {before:.0} px before, {past:.0} px past, rows {first}/{last}/{widest}"));
                }
            }
        }
    }
    assert!(cut.is_empty(), "ends cut: {cut:#?}");
}
