//! The Layers panel in egui: the current drawing's layers, docked beside the right bar, with its
//! add menu, each layer's menu, and renaming in place. What each does is the core's.

use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, Ui, pos2, vec2};
use tooncraft_core::chrome::{self, DARK};
use tooncraft_core::{DrawingLayerInfo, LayerAction, LayerList, Session, layer_action_label};

use crate::icons::Icon;
use crate::reorder::ListArea;
use crate::ui::{UiState, c, icon_button, label, popover_card};

/// The panel's place on a screen with the timeline `timeline_h` tall, below the top bar (and its
/// labels' tab when that is open, `tab` deep).
pub fn panel_rect(screen: Rect, timeline_h: f32, tab: f32) -> Rect {
    Rect::from_min_max(
        pos2(screen.right() - chrome::SIDE_BAR - chrome::PANEL_WIDTH, screen.top() + chrome::TOP_BAR + tab),
        pos2(screen.right() - chrome::SIDE_BAR, screen.bottom() - timeline_h),
    )
}

pub fn show(ui: &mut Ui, session: &Session, state: &mut UiState, panel: Rect) {
    let p = ui.painter().clone();
    p.rect_filled(panel, 0, c(DARK.background1));
    // swallow clicks on the panel's empty parts
    ui.interact(panel, ui.scope_id().with("layers panel"), Sense::click());
    p.text(
        pos2(panel.left() + 15.5, panel.top() + chrome::PANEL_HEADER / 2.0),
        Align2::LEFT_CENTER,
        "Drawing Layers",
        crate::ui::semibold(20.5),
        c(DARK.panel_title),
    );
    let add = Rect::from_min_size(
        pos2(panel.left() + chrome::PANEL_ADD_X, panel.top()),
        vec2(chrome::BUTTON, chrome::BUTTON),
    );
    if icon_button(ui, add, Icon::Add, false, true, "add drawing layer").clicked() {
        state.add_menu = Some(add.center().y);
        state.layer_menu = None;
    }
    let layers = session.drawing_layers();
    // the rows, where a drag puts them; a press held on one lifts it to drag it elsewhere
    let list_top = panel.top() + chrome::PANEL_HEADER;
    let area = ListArea {
        list: LayerList::DrawingLayers,
        origin: pos2(panel.left(), list_top),
        width: chrome::PANEL_WIDTH,
        visible: panel.bottom() - list_top,
    };
    let view = area.view(ui, session);
    let row_at = |i: usize| {
        let top = area.top(view.as_ref(), i, i as f32 * chrome::PANEL_ROW);
        Rect::from_min_size(pos2(panel.left(), top), vec2(chrome::PANEL_WIDTH, chrome::PANEL_ROW))
    };
    let fits = |r: &Rect| r.bottom() <= panel.bottom() + 0.5;
    let rows: Vec<Option<Rect>> = (0..layers.len()).map(|i| Some(row_at(i)).filter(fits)).collect();
    // the eyes are buttons of their own, and a row being renamed is a text field
    let mut blocked: Vec<Rect> = rows.iter().flatten().map(|r| eye_rect(*r)).collect();
    if let Some((r, _)) = &state.renaming
        && let Some(Some(rect)) = rows.get(*r)
    {
        blocked.push(*rect);
    }
    if let Some(i) = area.input(ui, session, state, &rows, &blocked)
        && let Some(layer) = layers.get(i)
    {
        // a tap: the selected layer's menu, or another layer selected
        if layer.selected {
            state.layer_menu = Some((i, row_at(i).center().y));
            state.add_menu = None;
        } else {
            session.select_drawing_layer(i as u32);
        }
    }
    for (i, layer) in layers.iter().enumerate() {
        let Some(row) = rows.get(i).copied().flatten() else { continue };
        match view.as_ref().filter(|v| v.index as usize == i) {
            // its place stays empty while its picture is dragged
            Some(v) if !v.in_place => {}
            Some(v) if v.scale != 1.0 => {
                layer_row(ui, &area.lifted(ui, row, v.scale), session, state, i, layer, row, false)
            }
            _ => layer_row(ui, &p, session, state, i, layer, row, true),
        }
    }
    if let Some(v) = &view
        && let Some((rect, painter)) = area.preview(ui, v)
        && let Some(layer) = layers.get(v.index as usize)
    {
        layer_row(ui, &painter, session, state, v.index as usize, layer, rect, false);
    }
    if let Some(y) = state.add_menu {
        add_menu(ui, session, state, panel, y);
    }
    if let Some((index, y)) = state.layer_menu {
        match layers.get(index) {
            Some(_) => layer_menu(ui, session, state, panel, index, y),
            None => state.layer_menu = None,
        }
    }
}

/// The eye button's place on a layer's row.
fn eye_rect(row: Rect) -> Rect {
    Rect::from_center_size(pos2(row.left() + chrome::LAYER_EYE_X + 19.0, row.center().y), vec2(38.0, 38.0))
}

/// Layer `i`'s row in `row`, drawn with `p`; `live`, its eye and name field work (else it is the
/// lifted row or its picture).
#[allow(clippy::too_many_arguments)]
fn layer_row(
    ui: &mut Ui,
    p: &egui::Painter,
    session: &Session,
    state: &mut UiState,
    i: usize,
    layer: &DrawingLayerInfo,
    row: Rect,
    live: bool,
) {
    p.rect_filled(row, 0, c(if layer.selected { DARK.row_selected } else { DARK.row }));
    // a masked layer: the mask's arrow first, the rest moved along
    let shift = if layer.clipped {
        clip_arrow(p, row);
        chrome::CLIP_SHIFT
    } else {
        0.0
    };
    // the thumbnail over the checker
    let thumb = Rect::from_min_size(
        pos2(row.left() + chrome::LAYER_THUMB_X + shift, row.top() + chrome::LAYER_THUMB_Y),
        vec2(chrome::LAYER_THUMB, chrome::LAYER_THUMB),
    );
    crate::timeline::checker(p, thumb);
    let ppp = ui.ctx().pixels_per_point();
    let side = (chrome::LAYER_THUMB * ppp).round() as u32;
    if let Some(t) = layer_thumbnail(ui, session, state, i, layer, side) {
        p.image(t.id(), thumb, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    // the type badge: a pixel layer's dot grid, a vector layer's curve
    let badge = pos2(row.left() + chrome::LAYER_BADGE_X + shift + chrome::LAYER_BADGE / 2.0, row.center().y);
    p.circle_filled(badge, chrome::LAYER_BADGE / 2.0, c(DARK.badge));
    if layer.vector {
        let r = Rect::from_center_size(badge, vec2(chrome::LAYER_BADGE, chrome::LAYER_BADGE));
        crate::icons::draw_on(p, r, Icon::BadgeVector, c(DARK.foreground), c(DARK.badge));
    } else {
        for dy in [-3.0, 0.0, 3.0] {
            for dx in [-3.0, 0.0, 3.0] {
                p.circle_filled(badge + vec2(dx, dy), 0.9, c(DARK.foreground));
            }
        }
    }
    // the name, or a field while it is renamed
    let name_at = pos2(row.left() + chrome::LAYER_NAME_X + shift, row.center().y);
    let renaming = live && state.renaming.as_ref().is_some_and(|(r, _)| *r == i);
    if renaming {
        let field = Rect::from_min_size(name_at - vec2(0.0, 12.0), vec2(146.0 - shift, 24.0));
        let mut done = false;
        if let Some((_, text)) = state.renaming.as_mut() {
            let edit = ui.put(field, egui::TextEdit::singleline(text).font(FontId::proportional(15.0)));
            edit.request_focus();
            done = edit.lost_focus();
        }
        if done && let Some((index, text)) = state.renaming.take() {
            session.rename_drawing_layer(index as u32, text);
        }
    } else {
        label(p, name_at, Align2::LEFT_CENTER, &layer.name, 15.0, c(DARK.foreground));
    }
    let under = if layer.selected { DARK.row_selected } else { DARK.row };
    markers_on(p, row, layer.locked, layer.fill_reference, chrome::LAYER_EYE_X, layer.visible, under);
    let eye = eye_rect(row);
    let icon = if layer.visible { Icon::Eye } else { Icon::EyeClosed };
    if !live {
        crate::icons::draw_on(p, eye, icon, c(DARK.icon), c(under));
    } else if icon_button(ui, eye, icon, false, true, &format!("drawing layer eye {i}")).clicked() {
        session.set_drawing_layer_visible(i as u32, !layer.visible);
    }
}

/// The arrow a row masked by the one under it shows at its left, in the foreground's colour faded.
pub fn clip_arrow(p: &egui::Painter, row: Rect) {
    let column = Rect::from_min_size(
        pos2(row.left() + chrome::CLIP_ARROW_X, row.center().y - chrome::CLIP_ARROW_HEIGHT / 2.0),
        vec2(chrome::CLIP_ARROW_WIDTH, chrome::CLIP_ARROW_HEIGHT),
    );
    let icon = Rect::from_center_size(column.center(), vec2(chrome::CLIP_ARROW_HEIGHT, chrome::CLIP_ARROW_HEIGHT));
    let colour = c(DARK.foreground).gamma_multiply(chrome::CLIP_ARROW_ALPHA);
    crate::icons::draw_on(&p.with_clip_rect(column), icon, Icon::ClippingMask, colour, colour);
}

/// A layer's thumbnail as a texture, made again only when the layer changed.
fn layer_thumbnail(
    ui: &Ui,
    session: &Session,
    state: &mut UiState,
    index: usize,
    layer: &DrawingLayerInfo,
    side: u32,
) -> Option<egui::TextureHandle> {
    if let Some((version, texture)) = state.layer_thumbs.get(&layer.id)
        && *version == layer.version
    {
        return Some(texture.clone());
    }
    let t = session.drawing_layer_thumbnail(index as u32, side, side)?;
    let image = egui::ColorImage::from_rgba_premultiplied([t.width as usize, t.height as usize], &t.pixels);
    let texture = ui.ctx().load_texture(format!("layer {}", layer.id), image, egui::TextureOptions::LINEAR);
    state.layer_thumbs.insert(layer.id, (layer.version, texture.clone()));
    Some(texture)
}

/// A menu card to the left of the panel, its middle at `y` (kept on the screen), with an arrow
/// pointing right at the panel. Returns the card.
fn menu_card(ui: &Ui, panel: Rect, width: f32, height: f32, y: f32) -> (egui::Painter, Rect) {
    let screen = ui.ctx().content_rect();
    let top = (y - height / 2.0).clamp(screen.top() + 10.0, (screen.bottom() - height - 10.0).max(screen.top() + 10.0));
    let card = Rect::from_min_size(pos2(panel.left() - 14.0 - width, top), vec2(width, height));
    let layer = egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("layer menu"));
    let p = ui.ctx().layer_painter(layer);
    popover_card(&p, card);
    // the arrow
    let tip = pos2(card.right() + 13.0, y.clamp(card.top() + 20.0, card.bottom() - 20.0));
    p.add(egui::Shape::convex_polygon(
        vec![pos2(card.right() - 1.0, tip.y - 13.0), tip, pos2(card.right() - 1.0, tip.y + 13.0)],
        c(DARK.background3),
        Stroke::NONE,
    ));
    (p, card)
}

/// The menu's rows from `groups`, each a label; returns the row clicked.
fn menu_rows<T: Copy>(ui: &mut Ui, p: &egui::Painter, card: Rect, groups: &[Vec<(T, String)>], id: &str) -> Option<T> {
    let mut y = card.top() + chrome::MENU_PAD;
    let mut picked = None;
    for (g, group) in groups.iter().enumerate() {
        if g > 0 {
            y += chrome::MENU_GAP;
            p.line_segment([pos2(card.left(), y), pos2(card.right(), y)], Stroke::new(1.0, c(DARK.separator)));
            y += chrome::MENU_GAP + 1.0;
        }
        for (k, (item, text)) in group.iter().enumerate() {
            let row = Rect::from_min_size(pos2(card.left(), y), vec2(card.width(), chrome::MENU_ROW));
            let area =
                egui::Area::new(ui.scope_id().with((id, g, k))).order(egui::Order::Foreground).fixed_pos(row.min);
            let clicked = area
                .show(ui.ctx(), |ui| {
                    ui.allocate_rect(Rect::from_min_size(row.min, row.size()), Sense::click()).clicked()
                })
                .inner;
            p.text(
                pos2(row.left() + chrome::MENU_LABEL_X, row.center().y),
                Align2::LEFT_CENTER,
                text,
                FontId::proportional(16.5),
                c(DARK.menu_label),
            );
            if clicked {
                picked = Some(*item);
            }
            y += chrome::MENU_ROW;
        }
    }
    picked
}

fn menu_height(groups: usize, rows: usize) -> f32 {
    2.0 * chrome::MENU_PAD
        + rows as f32 * chrome::MENU_ROW
        + groups.saturating_sub(1) as f32 * (2.0 * chrome::MENU_GAP + 1.0)
}

fn layer_menu(ui: &mut Ui, session: &Session, state: &mut UiState, panel: Rect, index: usize, y: f32) {
    let groups: Vec<Vec<(LayerAction, String)>> = session
        .layer_menu(index as u32)
        .into_iter()
        .map(|g| g.into_iter().map(|a| (a, layer_action_label(a))).collect())
        .collect();
    let rows = groups.iter().map(Vec::len).sum();
    let (p, card) = menu_card(ui, panel, chrome::MENU_WIDTH, menu_height(groups.len(), rows), y);
    if let Some(action) = menu_rows(ui, &p, card, &groups, "layer action") {
        state.layer_menu = None;
        if action == LayerAction::Rename {
            let name = session.drawing_layers().get(index).map(|l| l.name.clone()).unwrap_or_default();
            state.renaming = Some((index, name));
        } else {
            session.layer_action(index as u32, action);
        }
    } else if clicked_outside(ui, card) {
        state.layer_menu = None;
    }
}

fn add_menu(ui: &mut Ui, session: &Session, state: &mut UiState, panel: Rect, y: f32) {
    let groups = vec![vec![(0u8, "Layer".to_owned()), (1u8, "Group".to_owned())]];
    let (p, card) = menu_card(ui, panel, 160.0, menu_height(1, 2), y);
    match menu_rows(ui, &p, card, &groups, "add layer") {
        Some(0) => {
            session.add_drawing_layer();
            state.add_menu = None;
        }
        Some(_) => state.add_menu = None,
        None if clicked_outside(ui, card) => state.add_menu = None,
        None => {}
    }
}

fn clicked_outside(ui: &Ui, card: Rect) -> bool {
    ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|at| !card.contains(at)))
}

/// A timeline row's markers (a locked row's padlock, a fill reference's bucket) before its eye.
pub fn markers(
    p: &egui::Painter,
    row: Rect,
    locked: bool,
    fill_reference: bool,
    eye_x: f32,
    visible: bool,
    selected: bool,
) {
    let under = if selected { DARK.row_selected } else { DARK.row };
    markers_on(p, row, locked, fill_reference, eye_x, visible, under);
}

/// The markers of a row whose eye is at `eye_x`, drawn on `under`; faded while it is hidden.
fn markers_on(p: &egui::Painter, row: Rect, locked: bool, fill_reference: bool, eye_x: f32, visible: bool, under: u32) {
    let colour = if visible { c(DARK.foreground) } else { c(DARK.foreground).gamma_multiply(0.4) };
    for m in tooncraft_core::chrome::row_markers(locked, fill_reference, eye_x) {
        let at = Rect::from_min_size(
            pos2(row.left() + m.x, row.center().y - tooncraft_core::chrome::MARKER / 2.0),
            vec2(tooncraft_core::chrome::MARKER, tooncraft_core::chrome::MARKER),
        );
        crate::icons::draw_on(p, at, m.icon, colour, c(under));
    }
}
