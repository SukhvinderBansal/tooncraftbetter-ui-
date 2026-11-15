//! The Properties panel in egui: which layer it shows (the drawing layer or its animation layer),
//! the Effects card with the selected effect's settings (see `effects`), the Blending card (opacity, blend mode) and, for the animation
//! layer, the Playback card. Values are the core's.

use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, Ui, pos2, vec2};
use tooncraft_core::chrome::{self, DARK};
use tooncraft_core::{RowAction, Session};

use crate::ui::{UiState, c, semibold};

/// A card: the panel's lighter fill, round corners, its title at the top.
fn card(p: &egui::Painter, r: Rect, title: &str) {
    p.rect_filled(r, 10, c(0x242424));
    p.text(r.min + vec2(15.0, 13.0), Align2::LEFT_TOP, title, semibold(16.3), c(0xB2B2B2));
}

/// The opacity row: its label and percentage, and a slider under them. Returns a new value.
fn opacity_row(ui: &mut Ui, r: Rect, value: f32, id: &str) -> Option<f32> {
    let p = ui.painter().clone();
    p.text(
        pos2(r.left() + 15.0, r.top() + 14.0),
        Align2::LEFT_CENTER,
        "Opacity",
        FontId::proportional(14.0),
        c(0xB5B5B5),
    );
    p.text(
        pos2(r.right() - 15.0, r.top() + 14.0),
        Align2::RIGHT_CENTER,
        format!("{}%", (value * 100.0).round()),
        FontId::proportional(15.0),
        c(DARK.foreground),
    );
    let track = Rect::from_min_max(pos2(r.left() + 15.0, r.top() + 38.0), pos2(r.right() - 15.0, r.top() + 42.0));
    let response = ui.interact(track.expand2(vec2(6.0, 12.0)), ui.scope_id().with(id), Sense::click_and_drag());
    let mut out = None;
    if (response.dragged() || response.clicked())
        && let Some(at) = response.interact_pointer_pos()
    {
        out = Some(((at.x - track.left()) / track.width()).clamp(0.0, 1.0));
    }
    let v = out.unwrap_or(value).clamp(0.0, 1.0);
    let x = track.left() + track.width() * v;
    p.rect_filled(track, 2, c(0x606060));
    p.rect_filled(Rect::from_min_max(track.min, pos2(x, track.bottom())), 2, c(DARK.slider_fill));
    p.circle_filled(pos2(x, track.center().y), 6.0, c(DARK.foreground));
    out
}

/// A row with a label and a value with a chevron (a list it would open).
fn choice_row(p: &egui::Painter, r: Rect, label: &str, value: &str) {
    p.text(pos2(r.left() + 15.0, r.center().y), Align2::LEFT_CENTER, label, FontId::proportional(14.0), c(0xB5B5B5));
    p.text(
        pos2(r.right() - 30.0, r.center().y),
        Align2::RIGHT_CENTER,
        value,
        FontId::proportional(17.0),
        c(DARK.foreground),
    );
    let m = pos2(r.right() - 18.0, r.center().y);
    p.line_segment([m + vec2(-3.0, -5.0), m], Stroke::new(1.5, c(DARK.icon)));
    p.line_segment([m + vec2(-3.0, 5.0), m], Stroke::new(1.5, c(DARK.icon)));
}

/// The app's switch: 51 by 31, off grey, on the accent, a white knob. Returns whether it was
/// tapped.
fn toggle(ui: &mut Ui, r: Rect, on: bool, id: &str) -> bool {
    let p = ui.painter().clone();
    p.rect_filled(r, 15.5, c(if on { DARK.accent1 } else { 0x454545 }));
    let x = if on { r.right() - 15.5 } else { r.left() + 15.5 };
    p.circle_filled(pos2(x, r.center().y), 13.5, Color32::WHITE);
    ui.interact(r, ui.scope_id().with(id), Sense::click()).clicked()
}

pub fn show(ui: &mut Ui, session: &Session, state: &mut UiState, panel: Rect) {
    let p = ui.painter().clone();
    p.rect_filled(panel, 0, c(DARK.background1));
    ui.interact(panel, ui.scope_id().with("properties panel"), Sense::click());
    p.text(
        pos2(panel.left() + 15.5, panel.top() + 25.0),
        Align2::LEFT_CENTER,
        "Properties",
        semibold(20.6),
        c(DARK.panel_title),
    );
    let tabs =
        Rect::from_min_size(pos2(panel.left() + 7.0, panel.top() + 50.0), vec2(chrome::PANEL_WIDTH - 14.0, 32.0));
    // the drawing layer's tab is named by its kind
    let kind = session
        .drawing_layers()
        .into_iter()
        .find(|l| l.selected)
        .map_or_else(|| "Pixel Layer".to_owned(), |l| l.kind_label);
    if let Some(i) = crate::popovers::segmented(
        ui,
        tabs,
        &[kind.as_str(), "Animation Layer"],
        state.properties_tab,
        "properties tab",
    ) {
        state.properties_tab = i;
    }
    let w = chrome::PANEL_WIDTH - 14.0;
    let animation = state.properties_tab == 1;
    if state.effects_page {
        crate::effects::add_page(ui, session, state, panel, animation);
        return;
    }
    let top = tabs.bottom() + 12.0;
    let y = crate::effects::cards(ui, session, state, panel.left() + 7.0, top, w, animation) + 12.0;
    let blending = Rect::from_min_size(pos2(panel.left() + 7.0, y), vec2(w, 40.0 + 63.0 + 47.0));
    if blending.top() > panel.bottom() {
        return;
    }
    card(&p, blending, "Blending");
    let slider = Rect::from_min_size(pos2(blending.left(), blending.top() + 40.0), vec2(w, 63.0));
    if animation {
        if let Some(v) = opacity_row(ui, slider, session.layer_opacity(), "row opacity") {
            session.set_layer_opacity(v);
        }
    } else if let Some(o) = session.drawing_layer_opacity()
        && let Some(v) = opacity_row(ui, slider, o, "layer opacity")
    {
        session.set_drawing_layer_opacity(v);
    }
    let mode = Rect::from_min_size(pos2(blending.left(), slider.bottom()), vec2(w, 47.0));
    choice_row(&p, mode, "Blend Mode", if animation { "Pass Through" } else { "Normal" });
    if !animation {
        crate::transform::card(ui, session, state, panel.left() + 7.0, blending.bottom() + 12.0, w);
    }
    if animation {
        let playback =
            Rect::from_min_size(pos2(panel.left() + 7.0, blending.bottom() + 12.0), vec2(w, 40.0 + 47.0 * 2.0));
        if playback.bottom() > panel.bottom() {
            return;
        }
        card(&p, playback, "Playback");
        let tl = session.timeline();
        let sel = tl.rows.iter().position(|r| r.selected).unwrap_or(0);
        let onion = tl.rows.get(sel).is_some_and(|r| r.onion_skin);
        for (k, (label, on)) in [("Onion Skin Enabled", onion), ("Muted", false)].into_iter().enumerate() {
            let row =
                Rect::from_min_size(pos2(playback.left(), playback.top() + 40.0 + k as f32 * 47.0), vec2(w, 47.0));
            p.text(
                pos2(row.left() + 15.0, row.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(15.0),
                c(DARK.foreground),
            );
            let switch = Rect::from_min_size(pos2(row.right() - 15.0 - 51.0, row.center().y - 15.5), vec2(51.0, 31.0));
            if toggle(ui, switch, on, label) && k == 0 {
                let action = if onion { RowAction::DisableOnionSkin } else { RowAction::EnableOnionSkin };
                session.row_action(sel as u32, action);
            }
        }
    }
}
