//! The Properties panel's effects in egui: the Effects card (a row per effect with its badge,
//! name and eye; tap to select, drag to reorder, "+" for the Add Effect page), the selected
//! effect's settings card, and the Add Effect page. What each control does is the core's.

use crate::ui::theme;
use egui::{Align2, FontId, Rect, Sense, Stroke, Ui, pos2, vec2};
use tooncraft_core::Session;
use tooncraft_core::editor::{EffectControl, EffectRowKind};

use crate::icons::Icon;
use crate::ui::{UiState, bold, c, semibold};

/// The card list's row height, and what the list adds under the header.
const ROW: f32 = 40.0;
/// An effect's row: inset from the card's sides, its corners rounded.
const ROW_INSET: f32 = 2.0;
const ROW_RADIUS: u8 = 8;
const HEADER: f32 = 47.0;

fn card_back(p: &egui::Painter, r: Rect, title: &str) {
    p.rect_filled(r, 10, c(theme().card));
    p.text(r.min + vec2(15.0, 13.0), Align2::LEFT_TOP, title, semibold(16.3), c(theme().card_title));
}

/// The effect's badge: a round disc with a mark of its kind's group (our own marks).
fn badge(p: &egui::Painter, at: egui::Pos2, kind: i64) {
    p.circle_filled(at, 11.0, c(theme().effect_disc));
    let mark = c(theme().accent1);
    match kind {
        // layer styles: a square in its outline
        101 | 128 => {
            let r = Rect::from_center_size(at, vec2(8.0, 8.0));
            p.rect_filled(r, 1.5, mark);
            p.rect_stroke(r.expand(2.5), 2.0, Stroke::new(1.0, mark.gamma_multiply(0.6)), egui::StrokeKind::Middle);
        }
        // filters: a soft dot
        100..=106 => {
            p.circle_filled(at, 4.5, mark);
            p.circle_stroke(at, 7.0, Stroke::new(1.0, mark.gamma_multiply(0.5)));
        }
        // rigging and modifiers: a stroke
        _ => {
            p.line_segment([at + vec2(-5.0, 4.0), at + vec2(5.0, -4.0)], Stroke::new(1.5, mark));
        }
    }
}

/// The Effects card and, under it, the selected effect's settings card, from `top`; returns
/// the bottom of what it drew.
pub fn cards(ui: &mut Ui, session: &Session, state: &mut UiState, left: f32, top: f32, width: f32, row: bool) -> f32 {
    let p = ui.painter().clone();
    let list = session.effects(row);
    let height = HEADER + if list.is_empty() { 0.0 } else { ROW * list.len() as f32 + 4.0 };
    let card = Rect::from_min_size(pos2(left, top), vec2(width, height));
    card_back(&p, card, "Effects");
    let plus = Rect::from_center_size(pos2(card.right() - 25.0, card.top() + HEADER / 2.0), vec2(40.0, 40.0));
    crate::icons::draw_on(&p, plus, Icon::Add, c(theme().foreground), c(theme().card));
    if ui.interact(plus, ui.scope_id().with(("effects add", row)), Sense::click()).clicked() {
        state.effects_page = true;
        state.effect_search.clear();
    }
    let mut drop: Option<(usize, usize)> = None;
    for (i, e) in list.iter().enumerate() {
        let r = Rect::from_min_size(pos2(left, top + HEADER + ROW * i as f32), vec2(width, ROW));
        // each row a rounded strip inset from the card's sides, the selected one in the accent
        let ground = if e.selected { theme().row_selected } else { theme().effect_row };
        p.rect_filled(r.shrink2(vec2(ROW_INSET, 0.0)), ROW_RADIUS, c(ground));
        badge(&p, pos2(r.left() + 26.0, r.center().y), e.kind);
        let ink = crate::ui::ink_on(ground);
        let name_colour = if e.visible { c(ink) } else { c(ink).gamma_multiply(0.5) };
        p.text(
            pos2(r.left() + 48.0, r.center().y),
            Align2::LEFT_CENTER,
            &e.name,
            FontId::proportional(15.0),
            name_colour,
        );
        let eye = Rect::from_center_size(pos2(r.right() - 25.0, r.center().y), vec2(38.0, 38.0));
        let icon = if e.visible { Icon::Eye } else { Icon::EyeClosed };
        let body = Rect::from_min_max(r.min, pos2(eye.left(), r.bottom()));
        let response = ui.interact(body, ui.scope_id().with(("effect row", row, e.id)), Sense::click_and_drag());
        if crate::ui::row_icon_button(ui, eye, icon, ink, ground, &format!("effect eye {}", e.id)).clicked() {
            session.set_effect_visible(row, e.id, !e.visible);
        } else if response.clicked() {
            session.select_effect(if e.selected { None } else { Some(e.id) });
        }
        if response.drag_stopped()
            && let Some(at) = response.interact_pointer_pos()
        {
            let to = ((at.y - top - HEADER) / ROW).floor().clamp(0.0, (list.len() - 1) as f32) as usize;
            drop = Some((i, to));
        }
        if response.dragged()
            && let Some(at) = ui.ctx().pointer_latest_pos()
        {
            let y = at.y.clamp(top + HEADER, top + height - 4.0);
            p.line_segment([pos2(left + 10.0, y), pos2(left + width - 10.0, y)], Stroke::new(2.0, c(theme().accent1)));
        }
    }
    if let Some((from, to)) = drop
        && from != to
    {
        session.move_effect(row, from as u32, to as u32);
    }
    let mut bottom = card.bottom();
    for settings in session.effect_cards(row) {
        bottom = settings_card(ui, session, state, (left, bottom + 12.0, width), row, &settings);
    }
    bottom
}

/// A card of settings rows at `left`, `top`, `width` (an effect's, or a path layer's): its title
/// and rows. Returns its bottom.
pub fn settings_card(
    ui: &mut Ui,
    session: &Session,
    state: &mut UiState,
    (left, top, width): (f32, f32, f32),
    row: bool,
    settings: &tooncraft_core::editor::EffectCard,
) -> f32 {
    let p = ui.painter().clone();
    let rows_height: f32 = settings.rows.iter().map(|r| r.height).sum();
    // an untitled card (a path layer's Corner Radius) has no head
    let head = if settings.title.is_empty() { 8.0 } else { 40.0 };
    let r = Rect::from_min_size(pos2(left, top), vec2(width, head + rows_height + 4.0));
    card_back(&p, r, &settings.title);
    let mut y = r.top() + head;
    for spec in &settings.rows {
        let line = Rect::from_min_size(pos2(left, y), vec2(width, spec.height));
        setting_row(ui, session, state, line, row, settings.id, spec);
        y += spec.height;
    }
    r.bottom()
}

/// One row of a settings card.
pub(crate) fn setting_row(
    ui: &mut Ui,
    session: &Session,
    state: &mut UiState,
    r: Rect,
    row: bool,
    id: u64,
    spec: &tooncraft_core::editor::EffectRow,
) {
    let p = ui.painter().clone();
    let label_at = |y: f32| pos2(r.left() + 15.0, y);
    let key = ui.scope_id().with(("effect setting", id, format!("{:?}", spec.control)));
    match &spec.kind {
        EffectRowKind::Slider { value, min, max, text, bipolar } => {
            p.text(
                label_at(r.top() + 14.0),
                Align2::LEFT_CENTER,
                &spec.label,
                FontId::proportional(14.0),
                c(theme().label),
            );
            p.text(
                pos2(r.right() - 15.0, r.top() + 14.0),
                Align2::RIGHT_CENTER,
                text,
                FontId::proportional(15.0),
                c(theme().foreground),
            );
            let track =
                Rect::from_min_max(pos2(r.left() + 15.0, r.top() + 38.0), pos2(r.right() - 15.0, r.top() + 42.0));
            let response = ui.interact(track.expand2(vec2(6.0, 12.0)), key, Sense::click_and_drag());
            let span = (max - min).max(1e-6);
            if (response.dragged() || response.clicked())
                && let Some(at) = response.interact_pointer_pos()
            {
                let t = ((at.x - track.left()) / track.width()).clamp(0.0, 1.0);
                session.set_effect_number(row, id, spec.control, min + t * span);
            }
            let t = ((value - min) / span).clamp(0.0, 1.0);
            let x = track.left() + track.width() * t;
            let from = if *bipolar {
                track.left() + track.width() * ((0.0 - min) / span).clamp(0.0, 1.0)
            } else {
                track.left()
            };
            p.rect_filled(track, 2, c(theme().card_track));
            p.rect_filled(
                Rect::from_min_max(pos2(from.min(x), track.top()), pos2(from.max(x), track.bottom())),
                2,
                c(theme().slider_fill),
            );
            p.circle_filled(pos2(x, track.center().y), 6.0, c(theme().slider_fill));
        }
        EffectRowKind::Toggle { on } => {
            p.text(
                label_at(r.center().y),
                Align2::LEFT_CENTER,
                &spec.label,
                FontId::proportional(15.0),
                c(theme().foreground),
            );
            let switch = Rect::from_min_size(pos2(r.right() - 15.0 - 51.0, r.center().y - 15.5), vec2(51.0, 31.0));
            p.rect_filled(switch, 15.5, c(if *on { theme().accent1 } else { theme().toggle_off }));
            let kx = if *on { switch.right() - 15.5 } else { switch.left() + 15.5 };
            p.circle_filled(pos2(kx, switch.center().y), 13.5, egui::Color32::WHITE);
            if ui.interact(switch, key, Sense::click()).clicked() {
                session.set_effect_flag(row, id, spec.control, !on);
            }
        }
        EffectRowKind::Colour { r: red, g, b, a, .. } => {
            let well_at = pos2(r.right() - 15.0 - 15.0, r.center().y);
            p.text(
                label_at(r.center().y),
                Align2::LEFT_CENTER,
                &spec.label,
                FontId::proportional(15.0),
                c(theme().foreground),
            );
            // a round well: a checker's two halves under the colour, so its alpha shows
            p.circle_filled(well_at, 15.0, egui::Color32::WHITE);
            p.add(egui::Shape::convex_polygon(
                (0..=16)
                    .map(|k| {
                        let t = std::f32::consts::PI * (0.25 + k as f32 / 16.0);
                        well_at + vec2(t.cos(), t.sin()) * 15.0
                    })
                    .collect(),
                c(0xC8C8C8),
                Stroke::NONE,
            ));
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            let fill = egui::Color32::from_rgba_unmultiplied(byte(*red), byte(*g), byte(*b), byte(*a));
            p.circle_filled(well_at, 15.0, fill);
            p.circle_stroke(well_at, 15.0, Stroke::new(1.0, c(theme().field_border)));
            let well = Rect::from_center_size(well_at, vec2(36.0, 36.0));
            if ui.interact(well, key, Sense::click()).clicked() && session.edit_card_colour(row, id, spec.control) {
                state.popover = Some(crate::ui::Popover::Colour);
                state.popover_anchor = pos2(well_at.x, well_at.y - 15.0);
            }
        }
        EffectRowKind::Choice { options, chosen } => {
            p.text(
                label_at(r.center().y),
                Align2::LEFT_CENTER,
                &spec.label,
                FontId::proportional(14.0),
                c(theme().label),
            );
            let value = options.get(*chosen as usize).cloned().unwrap_or_default();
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
            let response = ui.interact(r, key, Sense::click());
            // the Typeface row pushes its own page (its list long, each name in its own font)
            if response.clicked() && spec.control == EffectControl::TextTypeface {
                state.typeface_page = true;
                state.blend_scroll = None;
                state.effect_choice = None;
            } else if response.clicked() {
                state.effect_choice = if state.effect_choice == Some(spec.control) { None } else { Some(spec.control) };
            }
            if state.effect_choice == Some(spec.control) {
                choice_list(ui, session, state, r, row, id, spec.control, options, *chosen);
            }
        }
        EffectRowKind::Number { value, text } => {
            p.text(
                label_at(r.center().y),
                Align2::LEFT_CENTER,
                &spec.label,
                FontId::proportional(14.0),
                c(theme().label),
            );
            let field = Rect::from_min_size(pos2(r.right() - 15.0 - 110.0, r.center().y - 16.0), vec2(110.0, 32.0));
            p.rect_filled(field, 8, c(theme().field));
            p.rect_stroke(field, 8, Stroke::new(1.0, c(theme().field_border)), egui::StrokeKind::Inside);
            let editing = state.effect_number.as_ref().is_some_and(|(k, _)| *k == spec.control);
            if editing {
                let mut done = false;
                if let Some((_, typed)) = state.effect_number.as_mut() {
                    let edit = ui.put(
                        field.shrink2(vec2(8.0, 4.0)),
                        egui::TextEdit::singleline(typed).font(FontId::proportional(15.0)).frame(egui::Frame::NONE),
                    );
                    edit.request_focus();
                    done = edit.lost_focus();
                }
                if done
                    && let Some((control, typed)) = state.effect_number.take()
                    && let Ok(v) = typed.trim().replace(',', ".").parse::<f32>()
                {
                    session.set_effect_number(row, id, control, v);
                }
            } else {
                p.text(
                    pos2(field.right() - 10.0, field.center().y),
                    Align2::RIGHT_CENTER,
                    text,
                    FontId::proportional(15.0),
                    c(theme().foreground),
                );
                if ui.interact(field, key, Sense::click()).clicked() {
                    state.effect_number = Some((spec.control, format!("{value}")));
                }
            }
        }
        EffectRowKind::Text { text, editable } => {
            p.text(
                label_at(r.center().y),
                Align2::LEFT_CENTER,
                &spec.label,
                FontId::proportional(14.0),
                c(theme().label),
            );
            let value = Rect::from_min_max(pos2(r.center().x, r.top() + 8.0), pos2(r.right() - 15.0, r.bottom() - 8.0));
            let editing = state.effect_text.as_ref().is_some_and(|(k, _)| *k == spec.control);
            if editing {
                let mut done = false;
                if let Some((_, typed)) = state.effect_text.as_mut() {
                    let edit = ui.put(
                        value,
                        egui::TextEdit::singleline(typed)
                            .font(FontId::proportional(15.0))
                            .align(Align2::RIGHT_CENTER)
                            .frame(egui::Frame::NONE),
                    );
                    edit.request_focus();
                    done = edit.lost_focus();
                }
                if done && let Some((control, typed)) = state.effect_text.take() {
                    session.set_effect_text(row, id, control, typed);
                }
            } else {
                p.text(
                    pos2(value.right(), r.center().y),
                    Align2::RIGHT_CENTER,
                    text,
                    FontId::proportional(15.0),
                    c(theme().foreground),
                );
                if *editable && ui.interact(value, key, Sense::click()).clicked() {
                    state.effect_text = Some((spec.control, text.clone()));
                }
            }
        }
        EffectRowKind::Link => {
            p.text(
                label_at(r.center().y),
                Align2::LEFT_CENTER,
                &spec.label,
                FontId::proportional(14.0),
                c(theme().label),
            );
            let m = pos2(r.right() - 18.0, r.center().y);
            p.line_segment([m + vec2(-3.0, -5.0), m], Stroke::new(1.5, c(theme().icon)));
            p.line_segment([m + vec2(-3.0, 5.0), m], Stroke::new(1.5, c(theme().icon)));
            // the pages links push: the rig's hierarchy and its bindings
            if ui.interact(r, key, Sense::click()).clicked() {
                match spec.control {
                    EffectControl::BoneHierarchy => state.bone_hierarchy_page = true,
                    EffectControl::BoneBindings => {
                        state.bone_bindings_page = true;
                        session.open_bone_bindings();
                    }
                    _ => {}
                }
                state.effect_choice = None;
            }
        }
        EffectRowKind::Button { fill, ink } => {
            let b = Rect::from_min_max(pos2(r.left() + 18.0, r.top() + 3.0), pos2(r.right() - 18.0, r.bottom() - 3.0));
            let response = ui.interact(b, key, Sense::click());
            let colour = if response.is_pointer_button_down_on() { c(*fill).gamma_multiply(0.8) } else { c(*fill) };
            p.rect_filled(b, 8, colour);
            p.text(b.center(), Align2::CENTER_CENTER, &spec.label, semibold(16.0), c(*ink));
            if response.clicked() {
                session.press_effect_button(row, id, spec.control);
            }
        }
        EffectRowKind::Fields { fields } => {
            // side by side as the Transform card's, each labelled inside on its left
            let n = fields.len().max(1) as f32;
            let w = (r.width() - 23.0 - 11.0 * (n - 1.0)) / n;
            for (k, f) in fields.iter().enumerate() {
                let field =
                    Rect::from_min_size(pos2(r.left() + 11.5 + k as f32 * (w + 11.0), r.top() + 1.5), vec2(w, 30.0));
                p.rect_filled(field, 8, c(theme().field));
                p.rect_stroke(field, 8, Stroke::new(1.0, c(theme().field_border)), egui::StrokeKind::Inside);
                p.text(
                    pos2(field.left() + 10.0, field.center().y),
                    Align2::LEFT_CENTER,
                    &f.label,
                    FontId::proportional(14.0),
                    c(theme().label),
                );
                let editing = state.effect_number.as_ref().is_some_and(|(e, _)| *e == f.control);
                if editing {
                    let mut done = false;
                    if let Some((_, typed)) = state.effect_number.as_mut() {
                        let edit = ui.put(
                            field.shrink2(vec2(10.0, 4.0)),
                            egui::TextEdit::singleline(typed)
                                .font(FontId::proportional(15.0))
                                .align(Align2::RIGHT_CENTER)
                                .frame(egui::Frame::NONE),
                        );
                        edit.request_focus();
                        done = edit.lost_focus();
                    }
                    if done
                        && let Some((control, typed)) = state.effect_number.take()
                        && let Ok(v) = typed.trim().replace(',', ".").parse::<f32>()
                    {
                        session.set_effect_number(row, id, control, v);
                    }
                } else {
                    p.text(
                        pos2(field.right() - 10.0, field.center().y),
                        Align2::RIGHT_CENTER,
                        &f.text,
                        FontId::proportional(15.0),
                        c(theme().foreground),
                    );
                    if ui.interact(field, ui.scope_id().with(("effect field", id, k)), Sense::click()).clicked() {
                        state.effect_number = Some((f.control, f.text.clone()));
                    }
                }
            }
        }
    }
}

/// The list a choice row opens, under it.
fn choice_list(
    ui: &mut Ui,
    session: &Session,
    state: &mut UiState,
    r: Rect,
    row: bool,
    id: u64,
    control: EffectControl,
    options: &[String],
    chosen: u32,
) {
    let width = 180.0;
    let list =
        Rect::from_min_size(pos2(r.right() - width - 8.0, r.bottom()), vec2(width, 16.0 + 38.0 * options.len() as f32));
    egui::Area::new(ui.scope_id().with(("effect choice", id))).order(egui::Order::Foreground).fixed_pos(list.min).show(
        ui.ctx(),
        |ui| {
            let p = ui.painter().clone();
            crate::ui::popover_card(&p, list);
            for (k, option) in options.iter().enumerate() {
                let line =
                    Rect::from_min_size(pos2(list.left(), list.top() + 8.0 + 38.0 * k as f32), vec2(width, 38.0));
                if k as u32 == chosen {
                    let m = pos2(line.left() + 22.0, line.center().y);
                    p.line_segment([m + vec2(-6.0, 0.0), m + vec2(-2.0, 4.0)], Stroke::new(2.0, c(theme().accent1)));
                    p.line_segment([m + vec2(-2.0, 4.0), m + vec2(6.0, -5.0)], Stroke::new(2.0, c(theme().accent1)));
                }
                p.text(
                    pos2(line.left() + 40.0, line.center().y),
                    Align2::LEFT_CENTER,
                    option,
                    FontId::proportional(16.5),
                    c(theme().menu_label),
                );
                if ui.interact(line, ui.scope_id().with(("effect option", k)), Sense::click()).clicked() {
                    session.choose_effect_option(row, id, control, k as u32);
                    state.effect_choice = None;
                }
            }
        },
    );
}

/// The Add Effect page, over the panel: back to Properties, the title, a search field and the
/// groups of effects.
pub fn add_page(ui: &mut Ui, session: &Session, state: &mut UiState, panel: Rect, row: bool) {
    let p = ui.painter().clone();
    p.rect_filled(panel, 0, c(theme().background1));
    ui.interact(panel, ui.scope_id().with("effects page"), Sense::click());
    let back = Rect::from_min_size(pos2(panel.left() + 8.0, panel.top() + 8.0), vec2(120.0, 34.0));
    p.text(
        pos2(back.left() + 4.0, back.center().y),
        Align2::LEFT_CENTER,
        "‹ Properties",
        FontId::proportional(17.0),
        c(theme().secondary_label),
    );
    if ui.interact(back, ui.scope_id().with("effects back"), Sense::click()).clicked() {
        state.effects_page = false;
        return;
    }
    p.text(
        pos2(panel.left() + 15.0, panel.top() + 70.0),
        Align2::LEFT_CENTER,
        "Effects",
        bold(34.0),
        c(theme().foreground),
    );
    let search = Rect::from_min_size(pos2(panel.left() + 30.0, panel.top() + 98.0), vec2(panel.width() - 60.0, 36.0));
    p.rect_filled(search, 10, c(theme().search));
    crate::icons::draw_on(
        &p,
        Rect::from_center_size(pos2(search.left() + 18.0, search.center().y), vec2(24.0, 24.0)),
        Icon::Search,
        c(theme().secondary_label),
        c(theme().search),
    );
    ui.put(
        search.shrink2(vec2(34.0, 6.0)).translate(vec2(14.0, 0.0)),
        egui::TextEdit::singleline(&mut state.effect_search).font(FontId::proportional(16.0)).frame(egui::Frame::NONE),
    );
    let wanted = state.effect_search.trim().to_lowercase();
    let mut y = search.bottom() + 14.0;
    for group in session.effect_groups(row) {
        let items: Vec<_> =
            group.items.iter().filter(|i| wanted.is_empty() || i.name.to_lowercase().contains(&wanted)).collect();
        if items.is_empty() {
            continue;
        }
        let header = Rect::from_min_size(pos2(panel.left(), y), vec2(panel.width(), 30.0));
        p.rect_filled(header, 0, c(theme().row));
        crate::icons::draw_on(
            &p,
            Rect::from_center_size(pos2(header.left() + 22.0, header.center().y), vec2(20.0, 20.0)),
            Icon::FolderFront,
            c(theme().accent1),
            c(theme().row),
        );
        p.text(
            pos2(header.left() + 40.0, header.center().y),
            Align2::LEFT_CENTER,
            &group.title,
            semibold(15.0),
            c(theme().foreground),
        );
        y = header.bottom();
        for item in items {
            let line = Rect::from_min_size(pos2(panel.left(), y), vec2(panel.width(), 40.0));
            badge(&p, pos2(line.left() + 26.0, line.center().y), item.kind);
            let colour =
                if item.available { c(theme().foreground) } else { c(theme().foreground).gamma_multiply(0.35) };
            p.text(
                pos2(line.left() + 48.0, line.center().y),
                Align2::LEFT_CENTER,
                &item.name,
                FontId::proportional(17.5),
                colour,
            );
            if item.available
                && ui.interact(line, ui.scope_id().with(("add effect", item.kind)), Sense::click()).clicked()
                && session.add_effect(row, item.kind)
            {
                state.effects_page = false;
            }
            y += 40.0;
            if y > panel.bottom() {
                return;
            }
        }
    }
}
