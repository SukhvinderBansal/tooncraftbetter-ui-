//! The canvas's gestures in egui beyond the pointers themselves: the clock a pointer held on the
//! canvas waits on, the pipette's loupe while the pipette is in hand, and the page flip's number
//! wheel. What they show and do is the core's.

use std::time::Duration;

use egui::{Align2, Color32, CornerRadius, FontId, Rect, Stroke, Ui, pos2, vec2};
use tooncraft_core::{Session, pipette_looks};

fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// A colour given as 0xAARRGGBB.
fn argb(v: u32) -> Color32 {
    Color32::from_rgba_unmultiplied((v >> 16) as u8, (v >> 8) as u8, v as u8, (v >> 24) as u8)
}

/// A pointer held still on the canvas takes the pipette up once its time comes: a frame is asked
/// for then.
pub fn hold(ui: &Ui, session: &Session) {
    if session.touch_due().is_some_and(|due| due <= 0.0) {
        session.touch_tick();
    }
    if let Some(due) = session.touch_due() {
        ui.ctx().request_repaint_after(Duration::from_secs_f64(due.max(0.005)));
    }
}

/// A ring round `c`, its line's middle `radius` out, `width` across (an egui circle's stroke lies
/// outside its radius, so the ring is a closed line of its own).
fn ring(p: &egui::Painter, c: egui::Pos2, radius: f32, width: f32, colour: Color32) {
    let points = (0..120)
        .map(|i| {
            let a = i as f32 / 120.0 * std::f32::consts::TAU;
            pos2(c.x + radius * a.cos(), c.y + radius * a.sin())
        })
        .collect();
    p.add(egui::Shape::closed_line(points, Stroke::new(width, colour)));
}

/// The loupe while the pipette is in hand (`canvas`: the part of the screen the canvas shows in):
/// the light halo, the dark edge, the colour ring (the colour before below, the colour under it
/// above) and the cross in the middle.
pub fn loupe(ui: &Ui, session: &Session, canvas: Rect) {
    let Some(l) = session.pipette_loupe() else { return };
    let k = pipette_looks();
    let p = ui.painter().with_clip_rect(canvas);
    let c = pos2(l.x, l.y);
    let r = k.size / 2.0;
    ring(&p, c, r + k.halo / 2.0, k.halo, rgb(k.light));
    ring(&p, c, r - k.border / 2.0, k.border, rgb(k.dark));
    let middle = r - k.border - k.ring / 2.0;
    ring(&p, c, middle, k.ring, rgb(l.previous));
    let upper = Rect::from_min_max(pos2(c.x - r, c.y - r), pos2(c.x + r, c.y + k.split));
    ring(&p.with_clip_rect(upper), c, middle, k.ring, rgb(l.current));
    let (gap, len, w) = (k.tick_gap, k.tick_length, k.tick_width);
    for tick in [
        Rect::from_min_size(pos2(c.x - gap - len, c.y - w / 2.0), vec2(len, w)),
        Rect::from_min_size(pos2(c.x + gap, c.y - w / 2.0), vec2(len, w)),
        Rect::from_min_size(pos2(c.x - w / 2.0, c.y - gap - len), vec2(w, len)),
        Rect::from_min_size(pos2(c.x - w / 2.0, c.y + gap), vec2(w, len)),
    ] {
        p.rect_filled(tick, 0.0, rgb(k.light));
    }
}

/// The page flip's number wheel while three fingers flip (`canvas`: the part of the screen the
/// canvas shows in): the band behind the middle row, then the numbers, each as large and as
/// strong as its place round the wheel says.
pub fn flip_wheel(ui: &Ui, session: &Session, canvas: Rect) {
    let Some(w) = session.page_flip_wheel() else { return };
    let rect = Rect::from_min_size(pos2(w.x, w.y), vec2(w.width, w.height));
    let p = ui.painter().with_clip_rect(rect.intersect(canvas));
    let band = Rect::from_min_size(pos2(w.x, w.band_y), vec2(w.width, w.band_height));
    p.rect_filled(band, CornerRadius::same(w.band_radius.round() as u8), argb(w.band_colour));
    let colour = rgb(w.text_colour);
    for row in &w.rows {
        let c = colour.gamma_multiply(row.alpha.clamp(0.0, 1.0));
        p.text(
            pos2(rect.center().x, row.y),
            Align2::CENTER_CENTER,
            &row.text,
            FontId::proportional(row.size.max(1.0)),
            c,
        );
    }
}
