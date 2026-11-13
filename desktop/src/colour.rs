//! The colour popover in egui: the two swatches, the Classic picker (the saturation and brightness
//! square, the hue bar), the recent colours, the palette slots and the tab bar. The colour and its
//! history are the core's.

use egui::{Align2, Color32, FontId, Mesh, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use tooncraft_core::chrome::DARK;
use tooncraft_core::{Session, hsv_rgb};

use crate::ui::{c, popover_card};

/// The popover's size and its tabs' labels.
pub const SIZE: egui::Vec2 = egui::vec2(400.0, 718.0);
const TABS: [&str; 5] = ["Classic", "Wheel", "Values", "Pick", "Palettes"];

/// The colour popover left of the right bar, its arrow pointing at the colour button whose
/// middle is `anchor`. Returns the card.
pub fn show(ui: &mut Ui, session: &Session, anchor: Pos2) -> Option<Rect> {
    let picked = std::cell::Cell::new(false);
    let screen = ui.ctx().content_rect();
    let top = (anchor.y - 15.5).clamp(screen.top() + 10.0, (screen.bottom() - SIZE.y - 10.0).max(screen.top()));
    let card = Rect::from_min_size(pos2(anchor.x - 25.0 - 24.0 - SIZE.x, top), SIZE);
    egui::Area::new(ui.scope_id().with("colour popover")).order(egui::Order::Foreground).fixed_pos(card.min).show(
        ui.ctx(),
        |ui| {
            ui.allocate_rect(card, Sense::click());
            let p = ui.painter().clone();
            popover_card(&p, card);
            // the arrow, pointing right at the button
            p.add(Shape::convex_polygon(
                vec![
                    pos2(card.right() - 1.0, anchor.y - 13.0),
                    pos2(card.right() + 12.0, anchor.y),
                    pos2(card.right() - 1.0, anchor.y + 13.0),
                ],
                c(DARK.background3),
                Stroke::NONE,
            ));
            let at = |x: f32, y: f32| card.min + vec2(x, y);
            // the grabber
            p.rect_filled(Rect::from_center_size(at(200.0, 9.5), vec2(40.0, 6.0)), 3, c(0x4C4C4C));
            let state = session.colour_state();
            // the swatches: the secondary behind, the primary in front with a white ring
            let secondary = at(36.0 + 20.0, 10.5 + 20.0);
            p.circle_filled(secondary, 20.0, c(state.secondary));
            p.circle_stroke(secondary, 20.0, Stroke::new(1.0, c(0x555555)));
            let primary = at(10.0 + 20.0, 10.5 + 20.0);
            p.circle_filled(primary, 20.0, c(state.primary));
            p.circle_stroke(primary, 20.0, Stroke::new(2.0, Color32::WHITE));
            if ui
                .interact(
                    Rect::from_center_size(secondary + vec2(10.0, 0.0), vec2(20.0, 40.0)),
                    ui.scope_id().with("swap"),
                    Sense::click(),
                )
                .clicked()
            {
                session.swap_colours();
            }
            // Classic: the square
            let square = Rect::from_min_size(at(10.0, 64.5), vec2(380.0, 316.0));
            let hue = hsv_rgb(state.hue, 1.0, 1.0);
            let mut mesh = Mesh::default();
            for (pos, colour) in [
                (square.left_top(), Color32::WHITE),
                (square.right_top(), c(hue)),
                (square.right_bottom(), Color32::BLACK),
                (square.left_bottom(), Color32::BLACK),
            ] {
                mesh.colored_vertex(pos, colour);
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            p.add(Shape::mesh(mesh));
            let response = ui.interact(square, ui.scope_id().with("sv square"), Sense::click_and_drag());
            if (response.dragged() || response.clicked())
                && let Some(at) = response.interact_pointer_pos()
            {
                let s = ((at.x - square.left()) / square.width()).clamp(0.0, 1.0);
                let v = 1.0 - ((at.y - square.top()) / square.height()).clamp(0.0, 1.0);
                session.set_colour_hsv(state.hue, s, v);
            }
            let knob = pos2(
                square.left() + square.width() * state.saturation,
                square.top() + square.height() * (1.0 - state.brightness),
            );
            p.circle_stroke(knob, 6.5, Stroke::new(2.5, Color32::from_black_alpha(90)));
            p.circle_stroke(knob, 6.5, Stroke::new(1.5, Color32::WHITE));
            // the hue bar
            let bar = Rect::from_min_size(at(10.0, 395.5), vec2(380.0, 20.0));
            hue_bar(&p, bar);
            let response =
                ui.interact(bar.expand2(vec2(0.0, 6.0)), ui.scope_id().with("hue bar"), Sense::click_and_drag());
            if (response.dragged() || response.clicked())
                && let Some(at) = response.interact_pointer_pos()
            {
                let h = ((at.x - bar.left() - 10.0) / (bar.width() - 20.0)).clamp(0.0, 1.0) * 360.0;
                session.set_colour_hsv(h, state.saturation, state.brightness);
            }
            let hx = bar.left() + 10.0 + (bar.width() - 20.0) * (state.hue / 360.0);
            p.circle_filled(pos2(hx, bar.center().y), 11.0, c(hue));
            p.circle_stroke(pos2(hx, bar.center().y), 11.0, Stroke::new(2.0, Color32::WHITE));
            // the recent colours
            let grey = c(0x9D9D9D);
            p.text(at(10.0, 437.5), Align2::LEFT_CENTER, "Recent", FontId::proportional(15.0), grey);
            let strip = Rect::from_min_size(at(10.0, 464.5), vec2(380.0, 36.0));
            p.rect_filled(strip, 3, c(0x373737));
            for (i, colour) in state.recent.iter().enumerate().take(10) {
                let cell = Rect::from_min_size(pos2(strip.left() + i as f32 * 38.0, strip.top()), vec2(38.0, 36.0));
                p.rect_filled(cell, 0, c(*colour));
                if ui.interact(cell, ui.scope_id().with(("recent", i)), Sense::click()).clicked() {
                    session.set_colour(*colour);
                }
            }
            // the palette's slots (none filled yet)
            p.text(at(10.0, 520.5), Align2::LEFT_CENTER, "Palette", FontId::proportional(15.0), grey);
            for row in 0..3 {
                for col in 0..10 {
                    let cell =
                        Rect::from_min_size(at(10.0 + col as f32 * 38.0, 540.0 + row as f32 * 38.0), vec2(38.0, 38.0));
                    p.rect_filled(cell.shrink(0.5), 0, c(0x333333));
                }
            }
            // the tab bar
            for (i, label) in TABS.iter().enumerate() {
                let tab = Rect::from_min_size(at(i as f32 * 80.0, SIZE.y - 50.0), vec2(80.0, 50.0));
                let colour = if i == 0 { c(0xDADADA) } else { c(0x8A8A8A) };
                // Pick takes up the pipette
                if i == 3 && ui.interact(tab, ui.scope_id().with("pick tab"), Sense::click()).clicked() {
                    session.tap_tool(tooncraft_core::Tool::Pipette);
                    picked.set(true);
                }
                p.rect_filled(Rect::from_center_size(tab.center() - vec2(0.0, 7.0), vec2(16.0, 16.0)), 3, colour);
                p.text(
                    tab.center() + vec2(0.0, 13.0),
                    Align2::CENTER_CENTER,
                    *label,
                    FontId::proportional(11.4),
                    colour,
                );
            }
        },
    );
    // picking closes the popover, so the canvas can be tapped
    (!picked.get()).then_some(card)
}

/// The hue bar: the hues round the circle along its length, its ends rounded.
fn hue_bar(p: &egui::Painter, r: Rect) {
    let radius = r.height() / 2.0;
    p.circle_filled(pos2(r.left() + radius, r.center().y), radius, c(hsv_rgb(0.0, 1.0, 1.0)));
    p.circle_filled(pos2(r.right() - radius, r.center().y), radius, c(hsv_rgb(360.0, 1.0, 1.0)));
    let inner = r.shrink2(vec2(radius, 0.0));
    let mut mesh = Mesh::default();
    let steps = 36;
    for k in 0..=steps {
        let t = k as f32 / steps as f32;
        let x = inner.left() + inner.width() * t;
        let colour = c(hsv_rgb(t * 360.0, 1.0, 1.0));
        mesh.colored_vertex(pos2(x, inner.top()), colour);
        mesh.colored_vertex(pos2(x, inner.bottom()), colour);
        if k > 0 {
            let i = (k * 2) as u32;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i + 1, i);
        }
    }
    p.add(Shape::mesh(mesh));
}
