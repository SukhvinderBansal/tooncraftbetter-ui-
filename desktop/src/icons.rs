//! Paints the core's icons (shapes in a 50-unit box) with egui's painter, scaled to a button.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, vec2};
pub use tooncraft_core::icons::Icon;
use tooncraft_core::icons::{IconShape, icon_shapes};

/// Draws `icon` centred in `rect` in `colour`, its cut-out parts in `under` (what it sits on).
pub fn draw_on(p: &Painter, rect: Rect, icon: Icon, colour: Color32, under: Color32) {
    let s = rect.width().min(rect.height()) / 50.0;
    let o = rect.center() - vec2(25.0, 25.0) * s;
    let pts = |v: &[f32]| -> Vec<Pos2> { v.as_chunks::<2>().0.iter().map(|&[x, y]| o + vec2(x, y) * s).collect() };
    for shape in icon_shapes(icon) {
        match shape {
            IconShape::Fill { points, alpha } => {
                p.add(Shape::convex_polygon(pts(&points), colour.gamma_multiply(alpha), Stroke::NONE));
            }
            IconShape::Line { points, width, cut } => {
                let c = if cut { under } else { colour };
                p.add(Shape::line(pts(&points), Stroke::new(width * s, c)));
            }
            IconShape::Disc { x, y, radius, cut } => {
                p.circle_filled(o + vec2(x, y) * s, radius * s, if cut { under } else { colour });
            }
        }
    }
}

/// Draws `icon` on the bars' colour.
pub fn draw(p: &Painter, rect: Rect, icon: Icon, colour: Color32) {
    draw_on(p, rect, icon, colour, crate::ui::c(tooncraft_core::chrome::DARK.background2));
}

/// A disc of `colour` with a thin grey ring: the colour button.
pub fn colour_disc(p: &Painter, centre: Pos2, colour: Color32) {
    p.circle_filled(centre, 15.0, colour);
    p.circle_stroke(centre, 15.0, Stroke::new(1.0, Color32::from_rgb(0x70, 0x70, 0x70)));
}
