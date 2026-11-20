//! The Properties panel in egui: which layer it shows (the drawing layer or its animation layer),
//! the Effects card with the selected effect's settings (see `effects`), the Blending card (opacity, blend mode) and, for the animation
//! layer, the Playback card. Values are the core's.

use crate::ui::theme;
use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, Ui, pos2, vec2};
use tooncraft_core::chrome;
use tooncraft_core::{RowAction, Session};

use crate::ui::{UiState, c, semibold};

/// A card: the panel's lighter fill, round corners, its title at the top.
fn card(p: &egui::Painter, r: Rect, title: &str) {
    p.rect_filled(r, 10, c(theme().card));
    p.text(r.min + vec2(15.0, 13.0), Align2::LEFT_TOP, title, semibold(16.3), c(theme().card_title));
}

/// The opacity row: its label and percentage, and a slider under them. Returns a new value.
fn opacity_row(ui: &mut Ui, r: Rect, value: f32, id: &str) -> Option<f32> {
    let p = ui.painter().clone();
    p.text(
        pos2(r.left() + 15.0, r.top() + 14.0),
        Align2::LEFT_CENTER,
        "Opacity",
        FontId::proportional(14.0),
        c(theme().label),
    );
    p.text(
        pos2(r.right() - 15.0, r.top() + 14.0),
        Align2::RIGHT_CENTER,
        format!("{}%", (value * 100.0).round()),
        FontId::proportional(15.0),
        c(theme().foreground),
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
    p.rect_filled(track, 2, c(theme().card_track));
    p.rect_filled(Rect::from_min_max(track.min, pos2(x, track.bottom())), 2, c(theme().slider_fill));
    p.circle_filled(pos2(x, track.center().y), 6.0, c(theme().slider_fill));
    out
}

/// A row with a label and a value with a chevron (a list it would open).
fn choice_row(p: &egui::Painter, r: Rect, label: &str, value: &str) {
    p.text(
        pos2(r.left() + 15.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.0),
        c(theme().label),
    );
    p.text(
        pos2(r.right() - 30.0, r.center().y),
        Align2::RIGHT_CENTER,
        value,
        FontId::proportional(17.0),
        c(theme().foreground),
    );
    let m = pos2(r.right() - 18.0, r.center().y);
    p.line_segment([m + vec2(-3.0, -5.0), m], Stroke::new(1.5, c(theme().icon)));
    p.line_segment([m + vec2(-3.0, 5.0), m], Stroke::new(1.5, c(theme().icon)));
}

/// The app's switch: 51 by 31, off grey, on the accent, a white knob. Returns whether it was
/// tapped.
fn toggle(ui: &mut Ui, r: Rect, on: bool, id: &str) -> bool {
    let p = ui.painter().clone();
    p.rect_filled(r, 15.5, c(if on { theme().accent1 } else { theme().toggle_off }));
    let x = if on { r.right() - 15.5 } else { r.left() + 15.5 };
    p.circle_filled(pos2(x, r.center().y), 13.5, Color32::WHITE);
    ui.interact(r, ui.scope_id().with(id), Sense::click()).clicked()
}

/// A row with its label on the left and the app's switch on the right. Returns whether the switch
/// was tapped.
fn toggle_row(ui: &mut Ui, r: Rect, label: &str, on: bool, id: &str) -> bool {
    ui.painter().text(
        pos2(r.left() + 15.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(15.0),
        c(theme().foreground),
    );
    let switch = Rect::from_min_size(pos2(r.right() - 15.0 - 51.0, r.center().y - 15.5), vec2(51.0, 31.0));
    toggle(ui, switch, on, id)
}

/// A slider of whole numbers from `min` to `max` with its label and value above it, as the
/// opacity row. Returns a new value.
fn number_row(ui: &mut Ui, r: Rect, label: &str, (value, min, max): (u32, u32, u32), id: &str) -> Option<u32> {
    let p = ui.painter().clone();
    p.text(
        pos2(r.left() + 15.0, r.top() + 14.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.0),
        c(theme().label),
    );
    p.text(
        pos2(r.right() - 15.0, r.top() + 14.0),
        Align2::RIGHT_CENTER,
        value.to_string(),
        FontId::proportional(15.0),
        c(theme().foreground),
    );
    let track = Rect::from_min_max(pos2(r.left() + 15.0, r.top() + 38.0), pos2(r.right() - 15.0, r.top() + 42.0));
    let response = ui.interact(track.expand2(vec2(6.0, 12.0)), ui.scope_id().with(id), Sense::click_and_drag());
    let span = max.saturating_sub(min).max(1) as f32;
    let mut out = None;
    if (response.dragged() || response.clicked())
        && let Some(at) = response.interact_pointer_pos()
    {
        let t = ((at.x - track.left()) / track.width()).clamp(0.0, 1.0);
        out = Some(min + (t * span).round() as u32);
    }
    let v = out.unwrap_or(value).clamp(min, max);
    let x = track.left() + track.width() * (v - min) as f32 / span;
    p.rect_filled(track, 2, c(theme().card_track));
    p.rect_filled(Rect::from_min_max(track.min, pos2(x, track.bottom())), 2, c(theme().slider_fill));
    p.circle_filled(pos2(x, track.center().y), 6.0, c(theme().slider_fill));
    out.filter(|n| *n != value)
}

/// The Symbol card's Loop Mode list pushed over the panel (see `picker_page`).
fn symbol_loop_page(ui: &mut Ui, session: &Session, state: &mut UiState, panel: Rect) {
    let Some(picker) = session.symbol_loop_picker() else {
        state.symbol_loop_page = false;
        return;
    };
    if let Some(index) = picker_page(ui, state, panel, &picker, ("symbol loop", false)) {
        session.choose_symbol_loop(index);
    }
}

/// The Symbol card's Clip list pushed over the panel: the clips the symbol can show.
fn clip_page(ui: &mut Ui, session: &Session, state: &mut UiState, panel: Rect) {
    let Some(picker) = session.symbol_clip_picker() else {
        state.clip_page = false;
        return;
    };
    if let Some(index) = picker_page(ui, state, panel, &picker, ("symbol clip", false)) {
        session.choose_symbol_clip(index);
    }
}

/// The Blend Mode picker pushed over the panel (see `picker_page`).
fn blend_page(ui: &mut Ui, session: &Session, state: &mut UiState, panel: Rect, row: bool) {
    let Some(picker) = session.blend_picker(row) else {
        state.blend_page = false;
        return;
    };
    if let Some(index) = picker_page(ui, state, panel, &picker, ("blend", row)) {
        session.choose_blend(row, index);
    }
}

/// The Group card's Loop Mode list pushed over the panel (see `picker_page`).
fn loop_page(ui: &mut Ui, session: &Session, state: &mut UiState, panel: Rect) {
    let Some(picker) = session.loop_picker() else {
        state.loop_page = false;
        return;
    };
    if let Some(index) = picker_page(ui, state, panel, &picker, ("loop", true)) {
        session.choose_loop(index);
    }
}

/// A list pushed over the panel: back to Properties, then the items in their groups (headings in
/// capitals), the current one lit; a pick (its place, counted through the groups) takes at once
/// and the page stays. Back closes every pushed page.
fn picker_page(
    ui: &mut Ui,
    state: &mut UiState,
    panel: Rect,
    picker: &tooncraft_core::BlendPicker,
    key: (&str, bool),
) -> Option<u32> {
    let s = tooncraft_core::brush_sizes();
    let p = ui.painter().clone();
    p.rect_filled(panel, 0, c(theme().background2));
    ui.interact(panel, ui.scope_id().with("blend page"), Sense::click());
    let head = Rect::from_min_size(panel.min, vec2(panel.width(), s.editor_header));
    p.rect_filled(head, 0, c(theme().background3));
    crate::icons::draw_on(
        &p,
        Rect::from_center_size(pos2(panel.left() + 21.0, head.center().y), vec2(40.0, 40.0)),
        crate::icons::Icon::Back,
        c(theme().secondary_label),
        c(theme().background3),
    );
    p.text(
        pos2(panel.left() + 36.0, head.center().y),
        Align2::LEFT_CENTER,
        "Properties",
        FontId::proportional(s.picker_back_size),
        c(theme().secondary_label),
    );
    let back = Rect::from_min_size(head.min, vec2(150.0, head.height()));
    if ui.interact(back, ui.scope_id().with("blend back"), Sense::click()).clicked() {
        state.blend_page = false;
        state.loop_page = false;
        state.symbol_loop_page = false;
        state.clip_page = false;
        state.blend_scroll = None;
        return None;
    }
    // the list's height, and where the current mode's row ends in it
    let heading = 40.5;
    let step = s.picker_row + 1.0;
    let (mut length, mut chosen_end) = (0.0f32, 0.0f32);
    let mut n = 0u32;
    for group in &picker.groups {
        length += if group.title.is_some() { heading } else { 0.0 };
        for _ in &group.items {
            length += step;
            if picker.chosen == Some(n) {
                chosen_end = length;
            }
            n += 1;
        }
    }
    let room = (panel.bottom() - head.bottom()).max(0.0);
    let most = (length - room).max(0.0);
    let scroll = state.blend_scroll.unwrap_or((chosen_end - room).clamp(0.0, most));
    let wheel = if ui.rect_contains_pointer(panel) { ui.input(|i| i.smooth_scroll_delta.y) } else { 0.0 };
    let scroll = (scroll - wheel).clamp(0.0, most);
    state.blend_scroll = Some(scroll);
    let list = Rect::from_min_max(pos2(panel.left(), head.bottom()), panel.max);
    let p = p.with_clip_rect(list);
    let sep = c(theme().background4);
    let (x0, x1) = (panel.left(), panel.right());
    let mut y = head.bottom() - scroll;
    let mut index = 0u32;
    let mut picked = None;
    for group in &picker.groups {
        if let Some(title) = &group.title {
            p.text(
                pos2(x0 + 17.0, y + 23.0),
                Align2::LEFT_CENTER,
                title,
                FontId::proportional(13.5),
                c(theme().sheet_label),
            );
            y += 39.5;
            p.line_segment([pos2(x0, y + 0.5), pos2(x1, y + 0.5)], Stroke::new(1.0, sep));
            y += 1.0;
        }
        for item in &group.items {
            let line = Rect::from_min_max(pos2(x0, y), pos2(x1, y + s.picker_row));
            if line.top() < panel.bottom() && line.bottom() > list.top() {
                let on = picker.chosen == Some(index);
                p.rect_filled(line, 0, c(if on { theme().accent3 } else { theme().background3 }));
                p.text(
                    pos2(x0 + 16.0, line.center().y),
                    Align2::LEFT_CENTER,
                    item,
                    FontId::proportional(s.picker_label_size),
                    c(theme().text),
                );
                p.line_segment([pos2(x0, line.bottom() + 0.5), pos2(x1, line.bottom() + 0.5)], Stroke::new(1.0, sep));
                if ui.interact(line, ui.scope_id().with(("pick", key, index)), Sense::click()).clicked() {
                    picked = Some(index);
                }
            }
            y += s.picker_row + 1.0;
            index += 1;
        }
    }
    picked
}

pub fn show(ui: &mut Ui, session: &Session, state: &mut UiState, panel: Rect) {
    let p = ui.painter().clone();
    p.rect_filled(panel, 0, c(theme().background1));
    ui.interact(panel, ui.scope_id().with("properties panel"), Sense::click());
    p.text(
        pos2(panel.left() + 15.5, panel.top() + 25.0),
        Align2::LEFT_CENTER,
        "Properties",
        semibold(20.6),
        c(theme().panel_title),
    );
    let tabs =
        Rect::from_min_size(pos2(panel.left() + 7.0, panel.top() + 50.0), vec2(chrome::PANEL_WIDTH - 14.0, 32.0));
    // the drawing layer's tab is named by its kind; a group of rows shows alone, with no tabs
    let labels = session.property_tabs();
    let alone = labels.is_empty();
    if !alone {
        let names: Vec<&str> = labels.iter().map(String::as_str).collect();
        if let Some(i) = crate::popovers::segmented(ui, tabs, &names, state.properties_tab, "properties tab") {
            state.properties_tab = i;
        }
    }
    let w = chrome::PANEL_WIDTH - 14.0;
    let animation = alone || state.properties_tab == 1;
    if state.effects_page {
        crate::effects::add_page(ui, session, state, panel, animation);
        return;
    }
    if state.blend_page {
        blend_page(ui, session, state, panel, animation);
        return;
    }
    if state.loop_page {
        loop_page(ui, session, state, panel);
        return;
    }
    if state.symbol_loop_page {
        symbol_loop_page(ui, session, state, panel);
        return;
    }
    if state.clip_page {
        clip_page(ui, session, state, panel);
        return;
    }
    let top = if alone { tabs.top() } else { tabs.bottom() + 12.0 };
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
    if let Some(picker) = session.blend_picker(animation) {
        choice_row(&p, mode, "Blend Mode", &picker.label);
        if ui.interact(mode, ui.scope_id().with(("blend mode", animation)), Sense::click()).clicked() {
            state.blend_page = true;
            state.blend_scroll = None;
        }
    }
    if !animation || alone {
        let bottom = crate::transform::card(ui, session, state, panel.left() + 7.0, blending.bottom() + 12.0, w);
        // a group of rows: the Group card, its Loop Mode
        if let Some(picker) = session.loop_picker().filter(|_| alone) {
            let group = Rect::from_min_size(pos2(panel.left() + 7.0, bottom + 12.0), vec2(w, 40.0 + 47.0));
            if group.top() < panel.bottom() {
                card(&p, group, "Group");
                let mode = Rect::from_min_size(pos2(group.left(), group.top() + 40.0), vec2(w, 47.0));
                choice_row(&p, mode, "Loop Mode", &picker.label);
                if ui.interact(mode, ui.scope_id().with("loop mode"), Sense::click()).clicked() {
                    state.loop_page = true;
                    state.blend_scroll = None;
                }
            }
        }
        // a path layer: its Corner Radius, Path Style and Trim cards; a text layer: its Font,
        // Style, Layout and Trim cards
        if !alone {
            let mut y = bottom;
            for settings in session.path_cards().into_iter().chain(session.text_cards()) {
                if y + 12.0 >= panel.bottom() {
                    break;
                }
                y = crate::effects::settings_card(
                    ui,
                    session,
                    state,
                    (panel.left() + 7.0, y + 12.0, w),
                    false,
                    &settings,
                );
            }
        }
        // a symbol layer: the Symbol card (its clip, loop and rate) and the Time card
        if let Some(symbol) = session.symbol_card().filter(|_| !alone) {
            let card_rect = Rect::from_min_size(pos2(panel.left() + 7.0, bottom + 12.0), vec2(w, 40.0 + 47.0 * 4.0));
            if card_rect.top() < panel.bottom() {
                card(&p, card_rect, "Symbol");
                let row = |k: usize| {
                    Rect::from_min_size(pos2(card_rect.left(), card_rect.top() + 40.0 + k as f32 * 47.0), vec2(w, 47.0))
                };
                choice_row(&p, row(0), "Clip", &symbol.clip_name);
                if ui.interact(row(0), ui.scope_id().with("symbol clip"), Sense::click()).clicked() {
                    state.clip_page = true;
                    state.blend_scroll = None;
                }
                choice_row(&p, row(1), "Loop Mode", &symbol.loop_label);
                if ui.interact(row(1), ui.scope_id().with("symbol loop"), Sense::click()).clicked() {
                    state.symbol_loop_page = true;
                    state.blend_scroll = None;
                }
                if toggle_row(ui, row(2), "Use own Frame Rate", symbol.own_rate, "symbol own rate") {
                    session.set_symbol_own_rate(!symbol.own_rate);
                }
                if toggle_row(ui, row(3), "Muted", symbol.muted, "symbol muted") {
                    session.set_symbol_muted(!symbol.muted);
                }
            }
            let time = Rect::from_min_size(pos2(panel.left() + 7.0, card_rect.bottom() + 12.0), vec2(w, 40.0 + 63.0));
            if time.top() < panel.bottom() {
                card(&p, time, "Time");
                let slider = Rect::from_min_size(pos2(time.left(), time.top() + 40.0), vec2(w, 63.0));
                let range = (symbol.time, symbol.time_min, symbol.time_max);
                if let Some(v) = number_row(ui, slider, "Time", range, "symbol time") {
                    session.set_symbol_time(v);
                }
            }
        }
    }
    if animation && !alone {
        let playback =
            Rect::from_min_size(pos2(panel.left() + 7.0, blending.bottom() + 12.0), vec2(w, 40.0 + 47.0 * 2.0));
        if playback.bottom() > panel.bottom() {
            return;
        }
        card(&p, playback, "Playback");
        let tl = session.timeline();
        let sel = tl.rows.iter().find(|r| r.selected).map_or(0, |r| r.index);
        let onion = tl.rows.iter().any(|r| r.selected && r.onion_skin);
        for (k, (label, on)) in [("Onion Skin Enabled", onion), ("Muted", false)].into_iter().enumerate() {
            let row =
                Rect::from_min_size(pos2(playback.left(), playback.top() + 40.0 + k as f32 * 47.0), vec2(w, 47.0));
            p.text(
                pos2(row.left() + 15.0, row.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(15.0),
                c(theme().foreground),
            );
            let switch = Rect::from_min_size(pos2(row.right() - 15.0 - 51.0, row.center().y - 15.5), vec2(51.0, 31.0));
            if toggle(ui, switch, on, label) && k == 0 {
                let action = if onion { RowAction::DisableOnionSkin } else { RowAction::EnableOnionSkin };
                session.row_action(sel, action);
            }
        }
    }
}
