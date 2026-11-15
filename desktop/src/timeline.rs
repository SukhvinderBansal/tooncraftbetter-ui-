//! The timeline in egui: the header with the transport, the frame ruler, the rows (the layer
//! column and the drawings' cells) and the bottom bar. What it shows and what each control does
//! come from the core.

use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use tooncraft_core::chrome::{self, DARK};
use tooncraft_core::{LayerList, Session, TimelineInfo};

use crate::icons::Icon;
use crate::reorder::ListArea;
use crate::ui::{Popover, UiState, c, icon_button, label};

pub fn show(ui: &mut Ui, session: &Session, state: &mut UiState, rect: Rect, tl: &TimelineInfo) {
    let p = ui.painter().clone();
    p.rect_filled(rect, 0, c(DARK.background2));
    let header = Rect::from_min_size(rect.min, vec2(rect.width(), chrome::TIMELINE_HEADER));
    header_bar(ui, session, state, header, tl);
    if !tl.expanded {
        return;
    }
    let ruler = Rect::from_min_size(pos2(rect.left(), header.bottom()), vec2(rect.width(), chrome::TIMELINE_RULER));
    let bottom = Rect::from_min_max(pos2(rect.left(), rect.bottom() - chrome::TIMELINE_BOTTOM), rect.max);
    let rows = Rect::from_min_max(pos2(rect.left(), ruler.bottom()), pos2(rect.right(), bottom.top()));
    let cells = Rect::from_min_max(pos2(rect.left() + chrome::LAYER_COLUMN, rows.top()), rows.max);
    p.rect_filled(cells, 0, c(DARK.background0));

    // the cells area scrolls sideways under the wheel
    let scroll_area = Rect::from_min_max(pos2(cells.left(), ruler.top()), cells.max);
    if ui.rect_contains_pointer(scroll_area) {
        let d = ui.input(|i| i.smooth_scroll_delta);
        state.timeline_scroll = (state.timeline_scroll - d.x - d.y).max(0.0);
    }
    let fw = chrome::FRAME_WIDTH;
    let scroll = state.timeline_scroll;
    let x_of = |frame: u32| cells.left() + chrome::frame_x(frame, fw, scroll);
    // keyframe mode: the selected row's property rows under it, pushing the rows below down
    let keys = if tl.keyframe_mode { session.key_rows() } else { Vec::new() };
    let sel_row = tl.rows.iter().position(|r| r.selected);
    let below = keys.len() as f32 * chrome::KEY_ROW;
    let y_of = |i: usize| {
        rows.top() + i as f32 * chrome::TIMELINE_ROW + if sel_row.is_some_and(|s| i > s) { below } else { 0.0 }
    };
    let clip = p.with_clip_rect(Rect::from_min_max(pos2(cells.left(), ruler.top()), cells.max));

    // the ruler: numbers centred in their cells, ticks at the boundaries, the current frame's tab
    let first = chrome::frame_at(0.0, fw, scroll);
    let last = chrome::frame_at(cells.width(), fw, scroll);
    for f in first..=last {
        let x = x_of(f);
        let strong = (f - 1) % 4 == 0;
        clip.rect_filled(
            Rect::from_min_max(pos2(x - 1.0, ruler.bottom() - 10.0), pos2(x + 1.0, ruler.bottom())),
            1,
            c(if strong { DARK.tick_strong } else { DARK.tick }),
        );
        let centre = pos2(x + fw / 2.0, ruler.top() + 15.0);
        if f == tl.frame {
            let tab = Rect::from_min_max(pos2(x, ruler.top()), pos2(x + fw + 2.0, ruler.bottom() + 2.0));
            clip.rect_filled(tab, egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, c(DARK.accent1));
            clip.text(centre, Align2::CENTER_CENTER, f.to_string(), crate::ui::semibold(14.0), c(DARK.background2));
        } else {
            label(&clip, centre, Align2::CENTER_CENTER, &f.to_string(), 14.0, c(DARK.icon));
        }
    }

    // the rows: the layers, then the paper's. Their headers go where a drag puts them; a press held
    // on one lifts it to drag it elsewhere
    let n = tl.rows.len();
    let area = ListArea {
        list: LayerList::Rows,
        origin: pos2(rect.left(), rows.top()),
        width: chrome::LAYER_COLUMN,
        visible: rows.height(),
    };
    let view = area.view(ui, session);
    let header_at = |i: usize| {
        let top = area.top(view.as_ref(), i, y_of(i) - rows.top());
        Rect::from_min_size(pos2(rect.left(), top), vec2(chrome::LAYER_COLUMN, chrome::TIMELINE_ROW))
    };
    // a row's cell: its header, and in keyframe mode the selected row's property labels under it
    let below = |i: usize| if sel_row == Some(i) { keys.len() as f32 * chrome::KEY_ROW } else { 0.0 };
    let headers: Vec<Option<Rect>> = (0..n).map(|i| Some(header_at(i)).filter(|r| r.top() < rows.bottom())).collect();
    let deepest = tl.rows.iter().map(|r| r.depth).max().unwrap_or(0);
    let indent = |i: usize| tl.rows.get(i).map_or(0.0, |r| chrome::list_indent(r.depth, deepest, chrome::LAYER_COLUMN));
    // the eyes and the groups' triangles are buttons of their own, and a row being renamed is a
    // text field
    let mut blocked: Vec<Rect> = headers.iter().flatten().map(|r| eye_rect(*r)).collect();
    for (i, (row, header)) in tl.rows.iter().zip(&headers).enumerate() {
        if let Some(h) = header.filter(|_| row.group) {
            blocked.push(crate::layers::disclosure_rect(h, indent(i)));
        }
    }
    if let Some((r, _)) = &state.renaming_row
        && let Some(Some(rect)) = tl.rows.iter().position(|row| row.index as usize == *r).and_then(|k| headers.get(k))
    {
        blocked.push(*rect);
    }
    if let Some(i) = area.input(ui, session, state, &headers, &blocked)
        && let Some(row) = tl.rows.get(i)
    {
        // a tap on the selected row opens its menu
        if row.selected {
            let at = header_at(i);
            state.popover = Some(Popover::RowMenu);
            state.menu_row = row.index as usize;
            state.popover_anchor = pos2(at.left() + 110.0, at.top());
        } else {
            session.select_layer(row.index);
        }
    }
    let riding = |i: usize| view.as_ref().is_some_and(|v| v.riding.contains(&(i as u32)));
    // the column keeps its rows inside it as they slide
    let column = p.with_clip_rect(Rect::from_min_max(
        pos2(rect.left(), rows.top()),
        pos2(rect.left() + chrome::LAYER_COLUMN, rows.bottom()),
    ));
    for i in 0..=n {
        let hr = header_at(i);
        if hr.top() >= rows.bottom() || riding(i) {
            continue;
        }
        let cell = Rect::from_min_size(hr.min, vec2(hr.width(), hr.height() + below(i)));
        match view.as_ref().filter(|v| v.index as usize == i) {
            // its place stays empty while its picture is dragged
            Some(v) if !v.in_place => {}
            Some(v) if v.scale != 1.0 => {
                let lifted = area.lifted(ui, cell, v.scale);
                row_cell(ui, &lifted, session, state, i, tl, &keys, cell, indent(i), false);
            }
            // swiped: the row moved right over the strip behind it
            Some(v) if v.swipe > 0.0 => {
                let header = Rect::from_min_size(hr.min, vec2(hr.width(), chrome::TIMELINE_ROW));
                crate::reorder::swipe_strip(&column, header.with_min_x(header.left() + indent(i)), v.swipe);
                let moved = cell.translate(vec2(v.swipe, 0.0));
                row_cell(ui, &column, session, state, i, tl, &keys, moved, indent(i), false);
            }
            _ => row_cell(ui, &column, session, state, i, tl, &keys, cell, indent(i), true),
        }
    }
    if let Some(v) = &view
        && let Some((cell, painter)) = area.preview(ui, v)
    {
        let i = v.index as usize;
        row_cell(ui, &painter, session, state, i, tl, &keys, cell, indent(i), false);
        crate::reorder::count_badge(
            &painter,
            Rect::from_min_size(cell.min, vec2(cell.width(), chrome::TIMELINE_ROW)),
            v.count,
        );
    }
    for i in 0..=n {
        let y = y_of(i);
        if y >= rows.bottom() {
            break;
        }
        let cells_row = Rect::from_min_max(pos2(cells.left(), y), pos2(cells.right(), y + chrome::TIMELINE_ROW));
        let row = tl.rows.get(i);
        // the cells
        match row {
            Some(r) if r.group => {
                // a group's one cell, over its frames (the scene's whole length unless bounded)
                let end = if r.span_end == 0 { tl.length } else { r.span_end };
                let span = Rect::from_min_max(
                    pos2(x_of(r.span_start), y),
                    pos2(x_of(end.max(r.span_start) + 1) - 1.0, y + chrome::TIMELINE_ROW - 1.0),
                );
                clip.rect_filled(
                    span,
                    chrome::CELL_RADIUS,
                    c(DARK.foreground).gamma_multiply(chrome::GROUP_CELL_ALPHA),
                );
            }
            Some(r) => {
                for cell in &r.cells {
                    let x = x_of(cell.start);
                    let cr = Rect::from_min_size(
                        pos2(x, y),
                        vec2(chrome::cell_width(cell.length, fw), chrome::TIMELINE_ROW),
                    );
                    if cr.right() < cells.left() || cr.left() > cells.right() {
                        continue;
                    }
                    // an empty drawing shows as an empty frame
                    if cell.clear {
                        continue;
                    }
                    let ppp = ui.ctx().pixels_per_point();
                    let size =
                        [((fw - 1.0) * ppp).round().max(1.0) as u32, (chrome::TIMELINE_ROW * ppp).round() as u32];
                    let texture = thumbnail(ui, session, state, r.index, cell, size);
                    for k in 0..cell.length {
                        let slot =
                            Rect::from_min_size(pos2(x + k as f32 * fw, y), vec2(fw - 1.0, chrome::TIMELINE_ROW));
                        if k == 0 {
                            checker(&clip, slot);
                        } else {
                            // the frames the drawing is held for
                            clip.rect_filled(slot, 0, c(DARK.cell_hold));
                        }
                        if let Some(t) = texture.as_ref() {
                            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                            clip.image(t.id(), slot, whole, Color32::WHITE);
                        }
                    }
                }
            }
            None => {
                // the paper runs to the clip's end
                if tl.background_visible {
                    let paper = Rect::from_min_max(
                        pos2(x_of(1), y),
                        pos2(x_of(tl.length + 1) - 1.0, y + chrome::TIMELINE_ROW - 1.0),
                    );
                    clip.rect_filled(paper, 0, Color32::WHITE);
                }
            }
        }
        // a tap on the cells picks the row and the frame
        let response = ui.interact(cells_row, ui.scope_id().with(("cells", i)), Sense::click());
        if response.clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            let frame = chrome::frame_at(at.x - cells.left(), fw, scroll);
            // a tap on the selected drawing opens its menu
            let on_drawing = row.is_some_and(|r| {
                r.selected && r.cells.iter().any(|c| c.selected && c.start <= frame && frame < c.start + c.length)
            });
            if on_drawing {
                state.popover = Some(Popover::DrawingMenu);
                state.popover_anchor = pos2(x_of(tl.frame) + (fw - 1.0) / 2.0, y);
            } else {
                if let Some(r) = row {
                    session.select_layer(r.index);
                }
                session.go_to_frame(frame);
            }
        }
    }

    // the current frame's column: tinted above and below the selected row, whose cell stays clear
    // inside an accent frame
    let x = x_of(tl.frame);
    let column = Rect::from_min_max(pos2(x, rows.top()), pos2(x + fw - 1.0, rows.bottom()));
    let selected = tl.rows.iter().position(|r| r.selected);
    if let Some(sel) = sel_row {
        key_rows(ui, session, &clip, cells, y_of(sel) + chrome::TIMELINE_ROW, &keys, tl, &x_of, scroll);
    }
    let framed = selected.map(|sel| {
        let y = y_of(sel);
        Rect::from_min_size(pos2(x, y), vec2(fw - 1.0, chrome::TIMELINE_ROW))
    });
    let tint = |r: Rect| {
        if r.height() > 0.0 {
            clip.rect_filled(r, 0, Color32::from_black_alpha(153));
            clip.rect_filled(r, 0, c(DARK.accent1).gamma_multiply(0.4));
        }
    };
    match framed {
        Some(b) => {
            tint(Rect::from_min_max(column.min, pos2(column.right(), b.top())));
            tint(Rect::from_min_max(pos2(column.left(), b.bottom()), column.max));
        }
        None => tint(column),
    }
    if let (Some(b), Some(sel)) = (framed, selected) {
        clip.rect_stroke(b, 4, Stroke::new(2.0, c(DARK.accent1)), StrokeKind::Inside);
        // a drawing chosen: a dark ring round it, and grips on its ends to retime it
        let chosen = tl.rows.get(sel).and_then(|r| r.cells.iter().find(|c| c.selected));
        if let Some(cell) = chosen {
            let d = Rect::from_min_size(
                pos2(x_of(cell.start), b.top()),
                vec2(chrome::cell_width(cell.length, fw), b.height()),
            );
            clip.rect_stroke(d.shrink(2.0), 3, Stroke::new(2.0, c(DARK.retime)), StrokeKind::Inside);
            for (end, gx) in [(false, d.left()), (true, d.right() - 12.0)] {
                let handle = Rect::from_min_size(pos2(gx, d.top()), vec2(12.0, d.height()));
                clip.rect_filled(Rect::from_min_size(handle.min + vec2(4.0, 18.5), vec2(4.0, 13.0)), 2, c(DARK.retime));
                let response = ui.interact(handle, ui.scope_id().with(("grip", end)), Sense::drag());
                if response.drag_started() && session.retime_begin(end) {
                    state.retime_from = response.interact_pointer_pos().map(|p| p.x);
                }
                if let (true, Some(from), Some(at)) =
                    (response.dragged(), state.retime_from, response.interact_pointer_pos())
                {
                    session.retime_to(((at.x - from) / fw).round() as i32);
                }
                if response.drag_stopped() {
                    session.retime_end();
                    state.retime_from = None;
                }
            }
        }
    }

    bottom_bar(ui, session, state, bottom, tl);
}

/// The header of row `i` (the paper's after the last) in `cell`, drawn with `p`, and in keyframe
/// mode under the selected row its property rows' labels (`keys`); `live`, its eye, name field and
/// labels work (else it is the lifted row or its picture).
#[allow(clippy::too_many_arguments)]
fn row_cell(
    ui: &mut Ui,
    p: &egui::Painter,
    session: &Session,
    state: &mut UiState,
    i: usize,
    tl: &TimelineInfo,
    keys: &[tooncraft_core::KeyRowInfo],
    cell: Rect,
    indent: f32,
    live: bool,
) {
    let full = Rect::from_min_size(cell.min, vec2(cell.width(), chrome::TIMELINE_ROW));
    let row = tl.rows.get(i);
    let selected = row.is_some_and(|r| r.selected);
    let under = match () {
        _ if selected => DARK.row_selected,
        _ if row.is_some_and(|r| r.secondary) => DARK.row_secondary,
        _ => DARK.row,
    };
    // the row's box starts past its groups' indent
    p.rect_filled(full.with_min_x(full.left() + indent), 0, c(under));
    let row_rect = full.translate(vec2(indent, 0.0));
    let name = row.map_or("Background", |r| r.name.as_str());
    let renaming =
        live && row.is_some_and(|r| state.renaming_row.as_ref().is_some_and(|(k, _)| *k == r.index as usize));
    // a row masked by the one under it: the mask's arrow first; a group: its triangle and folder;
    // its name moved along
    let mut shift = 0.0;
    if row.is_some_and(|r| r.clipped) {
        crate::layers::clip_arrow(p, row_rect);
        shift += chrome::CLIP_SHIFT;
    }
    if let Some(r) = row.filter(|r| r.group) {
        let rect = crate::layers::disclosure_rect(row_rect.translate(vec2(shift, 0.0)), 0.0);
        crate::layers::disclosure(p, rect, r.collapsed, under);
        if live && ui.interact(rect, ui.scope_id().with(("fold row", r.index)), Sense::click()).clicked() {
            session.set_group_collapsed(LayerList::Rows, r.index, !r.collapsed);
        }
        shift += chrome::GROUP_SHIFT;
        let folder = Rect::from_min_size(
            pos2(row_rect.left() + 14.0 + shift, row_rect.center().y - chrome::LAYER_THUMB / 2.0),
            vec2(chrome::LAYER_THUMB, chrome::LAYER_THUMB),
        );
        crate::icons::draw_on(p, folder, Icon::ActionGroup, c(DARK.foreground), c(under));
        shift += chrome::LAYER_THUMB + 6.0;
    }
    if renaming {
        let field = Rect::from_min_size(
            pos2(row_rect.left() + 14.0 + shift, row_rect.center().y - 12.0),
            vec2(150.0 - shift - indent, 24.0),
        );
        let mut done = false;
        if let Some((_, text)) = state.renaming_row.as_mut() {
            let edit = ui.put(field, egui::TextEdit::singleline(text).font(egui::FontId::proportional(15.0)));
            edit.request_focus();
            done = edit.lost_focus();
        }
        if done && let Some((index, text)) = state.renaming_row.take() {
            session.rename_layer(index as u32, text);
        }
    } else {
        let at = pos2(row_rect.left() + 14.0 + shift, row_rect.center().y);
        label(p, at, Align2::LEFT_CENTER, name, 15.0, c(DARK.foreground));
    }
    // the markers and the eye stay at the row's right
    let row_rect = full;
    let visible = row.map_or(tl.background_visible, |r| r.visible);
    if let Some(r) = row {
        crate::layers::markers(p, row_rect, r.locked, r.fill_reference, chrome::ROW_EYE_X, r.visible, selected);
    }
    let eye = eye_rect(row_rect);
    let icon = if visible { Icon::Eye } else { Icon::EyeClosed };
    if !live {
        crate::icons::draw_on(p, eye, icon, c(DARK.icon), c(DARK.background2));
    } else if icon_button(ui, eye, icon, false, true, &format!("eye {i}")).clicked() {
        match row {
            Some(r) => session.set_layer_visible(r.index, !visible),
            None => session.set_background_visible(!visible),
        }
    }
    if !selected {
        return;
    }
    // keyframe mode's property labels (a tap picks the row)
    for (k, key) in keys.iter().enumerate() {
        let y = row_rect.bottom() + k as f32 * chrome::KEY_ROW;
        p.rect_filled(
            Rect::from_min_size(pos2(cell.left(), y), vec2(chrome::KEY_INSET, chrome::KEY_ROW)),
            0,
            c(DARK.key_strip),
        );
        let label_cell = Rect::from_min_max(
            pos2(cell.left() + chrome::KEY_INSET, y),
            pos2(cell.left() + chrome::LAYER_COLUMN, y + chrome::KEY_ROW - 1.0),
        );
        p.rect_filled(label_cell, 4, c(if key.selected { DARK.row_selected } else { DARK.row }));
        label(
            p,
            pos2(cell.left() + chrome::KEY_LABEL_X, label_cell.center().y),
            Align2::LEFT_CENTER,
            &key.label,
            12.0,
            c(DARK.key_label),
        );
        let cross = Rect::from_min_size(
            pos2(cell.left() + chrome::KEY_CROSS_X, y),
            vec2(chrome::KEY_ROW, chrome::KEY_ROW - 1.0),
        );
        crate::icons::draw_on(p, cross, Icon::Cross, c(DARK.key_label), c(DARK.row));
        if live && ui.interact(label_cell, ui.scope_id().with(("key row", k)), Sense::click()).clicked() {
            session.pick_key_row(Some(k as u32));
        }
    }
}

/// The eye button's place on a row's header.
fn eye_rect(row: Rect) -> Rect {
    Rect::from_center_size(pos2(row.left() + chrome::ROW_EYE_X + 19.0, row.center().y), vec2(38.0, 38.0))
}

/// Keyframe mode's property rows from `top` down in the cells: the picked row's band over the
/// drawing and each key's diamond (a tap picks the key).
#[allow(clippy::too_many_arguments)]
fn key_rows(
    ui: &mut Ui,
    session: &Session,
    clip: &egui::Painter,
    cells: Rect,
    top: f32,
    keys: &[tooncraft_core::KeyRowInfo],
    tl: &TimelineInfo,
    x_of: &dyn Fn(u32) -> f32,
    scroll: f32,
) {
    let fw = chrome::FRAME_WIDTH;
    let drawing = tl.rows.iter().find(|r| r.selected).and_then(|r| r.cells.iter().find(|c| c.selected));
    for (k, row) in keys.iter().enumerate() {
        let y = top + k as f32 * chrome::KEY_ROW;
        // the picked row's band over the drawing's frames
        if row.selected
            && let Some(d) = drawing
        {
            let band = Rect::from_min_size(
                pos2(x_of(d.start), y),
                vec2(chrome::cell_width(d.length, fw), chrome::KEY_ROW - 1.0),
            );
            clip.rect_filled(band, 4, c(DARK.accent3));
        }
        let cells_row = Rect::from_min_max(pos2(cells.left(), y), pos2(cells.right(), y + chrome::KEY_ROW));
        let response = ui.interact(cells_row, ui.scope_id().with(("key cells", k)), Sense::click());
        for &f in &row.keys {
            let centre = pos2(x_of(f) + (fw - 1.0) / 2.0, y + chrome::KEY_ROW / 2.0);
            let r = chrome::KEY_DIAMOND / 2.0;
            let diamond =
                vec![centre + vec2(0.0, -r), centre + vec2(r, 0.0), centre + vec2(0.0, r), centre + vec2(-r, 0.0)];
            if row.picked == Some(f) {
                clip.add(egui::Shape::convex_polygon(diamond, c(DARK.key_picked), Stroke::new(1.5, c(DARK.key))));
            } else {
                clip.add(egui::Shape::convex_polygon(diamond, c(DARK.key), Stroke::new(1.0, c(DARK.background2))));
            }
        }
        if response.clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            let frame = chrome::frame_at(at.x - cells.left(), fw, scroll);
            if !(row.keys.contains(&frame) && session.pick_key(k as u32, frame)) {
                session.pick_key_row(Some(k as u32));
                session.go_to_frame(frame);
            }
        }
    }
}

/// A 5-unit checker of the thumbnails' light and dark squares over `rect`.
pub fn checker(p: &egui::Painter, rect: Rect) {
    p.rect_filled(rect, 0, c(DARK.checker_light));
    let size = 5.0;
    let (cols, rows) = ((rect.width() / size).ceil() as i32, (rect.height() / size).ceil() as i32);
    for j in 0..rows {
        for i in (j % 2..cols).step_by(2) {
            let at = pos2(rect.left() + i as f32 * size, rect.top() + j as f32 * size);
            p.rect_filled(Rect::from_min_size(at, vec2(size, size)).intersect(rect), 0, c(DARK.checker_dark));
        }
    }
}

/// A drawing's thumbnail as a texture, made again only when the drawing (or the size) changed.
fn thumbnail(
    ui: &Ui,
    session: &Session,
    state: &mut UiState,
    row: u32,
    cell: &tooncraft_core::CellInfo,
    size: [u32; 2],
) -> Option<egui::TextureHandle> {
    if let Some((version, kept, texture)) = state.thumbs.get(&cell.id)
        && *version == cell.version
        && *kept == size
    {
        return Some(texture.clone());
    }
    let t = session.thumbnail(row, cell.id, size[0], size[1])?;
    let image = egui::ColorImage::from_rgba_premultiplied([t.width as usize, t.height as usize], &t.pixels);
    let texture = ui.ctx().load_texture(format!("drawing {}", cell.id), image, egui::TextureOptions::LINEAR);
    state.thumbs.insert(cell.id, (cell.version, size, texture.clone()));
    Some(texture)
}

fn header_bar(ui: &mut Ui, session: &Session, state: &mut UiState, header: Rect, tl: &TimelineInfo) {
    let xs = chrome::header_layout_fx(header.width(), tl.has_effects);
    let at = |i: usize, w: f32| {
        Rect::from_min_size(
            pos2(header.left() + xs.get(i).copied().unwrap_or(0.0), header.top()),
            vec2(w, chrome::TIMELINE_HEADER),
        )
    };
    if icon_button(ui, at(0, 50.0), Icon::PreviousFrame, false, true, "previous").clicked() {
        session.previous_frame();
    }
    if icon_button(ui, at(1, 50.0), Icon::NextFrame, false, true, "next").clicked() {
        session.next_frame();
    }
    // a tap toggles onion skin and the loop; a long press (or the right button) opens their settings
    let onion = at(2, 51.0);
    let response = icon_button(ui, onion, Icon::Onion, tl.onion_skin, true, "onion");
    if response.secondary_clicked() || response.long_touched() {
        state.popover = Some(Popover::Onion);
        state.popover_anchor = pos2(onion.center().x, onion.top());
    } else if response.clicked() {
        session.set_onion_skin(!tl.onion_skin);
    }
    let lp = at(3, 51.0);
    let response = icon_button(ui, lp, Icon::Loop, tl.looping, true, "loop");
    if response.secondary_clicked() || response.long_touched() {
        state.popover = Some(Popover::Loop);
        state.popover_anchor = pos2(lp.center().x, lp.top());
    } else if response.clicked() {
        session.set_looping(!tl.looping);
    }
    if icon_button(ui, at(4, 50.0), Icon::FastReverse, false, true, "fast reverse").clicked() {
        session.fast_reverse();
    }
    if icon_button(ui, at(5, 50.0), if tl.playing { Icon::Pause } else { Icon::Play }, false, true, "play").clicked() {
        session.play_pause();
    }
    if icon_button(ui, at(6, 50.0), Icon::FastForward, false, true, "fast forward").clicked() {
        session.fast_forward();
    }
    let p = ui.painter().clone();
    let scene = at(7, 70.0);
    label(&p, scene.center(), Align2::CENTER_CENTER, &tl.scene_name, 17.0, c(DARK.icon));
    if ui.interact(scene, ui.scope_id().with("scenes"), Sense::click()).clicked() {
        state.popover = if state.popover == Some(Popover::Scenes) { None } else { Some(Popover::Scenes) };
        state.popover_anchor = pos2(scene.center().x, scene.top());
    }
    let fps = at(8, 55.0);
    label(&p, fps.center(), Align2::CENTER_CENTER, &format!("{} fps", tl.fps), 16.5, c(DARK.icon));
    if ui.interact(fps, ui.scope_id().with("fps"), Sense::click()).clicked() {
        state.popover = if state.popover == Some(Popover::Fps) { None } else { Some(Popover::Fps) };
    }
    let eject = at(9, 50.0);
    if icon_button(ui, eject, if tl.expanded { Icon::UnEject } else { Icon::Eject }, false, true, "eject").clicked() {
        session.set_timeline_expanded(!tl.expanded);
    }
    // FX: effects shown or not, once a layer has some
    if tl.has_effects {
        let fx = at(10, chrome::FX_WIDTH);
        let response = ui.interact(fx, ui.scope_id().with("fx"), Sense::click());
        if tl.effects_enabled {
            crate::ui::highlight(&p, fx);
        }
        let colour = c(if tl.effects_enabled { DARK.foreground } else { DARK.icon });
        p.text(fx.center(), Align2::CENTER_CENTER, "FX", crate::ui::semibold(20.0), colour);
        if response.clicked() {
            session.set_effects_enabled(!tl.effects_enabled);
        }
    }
}

fn bottom_bar(ui: &mut Ui, session: &Session, state: &mut UiState, bar: Rect, tl: &TimelineInfo) {
    let sq = |x: f32| Rect::from_min_size(pos2(bar.left() + x, bar.top()), vec2(44.0, 44.0));
    if icon_button(ui, sq(0.0), Icon::Add, false, true, "add layer").clicked() {
        state.popover = Some(Popover::AddRowMenu);
        state.popover_anchor = pos2(bar.left() + 22.0, bar.top());
    }
    if icon_button(ui, sq(220.0), Icon::Magnet, tl.magnetic, true, "magnetic").clicked() {
        session.set_magnetic(!tl.magnetic);
    }
    icon_button(ui, sq(264.0), Icon::Hierarchy, false, true, "hierarchy");
    if icon_button(ui, sq(308.0), Icon::Keyframe, tl.keyframe_mode, true, "keyframes").clicked() {
        session.set_keyframe_mode(!tl.keyframe_mode);
    }
    let p = ui.painter().clone();
    let right = bar.right();
    // a key picked: the curves and the keyframe buttons
    if tl.keyframe_mode && session.key_picked() {
        let curves_open = state.popover == Some(Popover::Easing);
        if icon_button(ui, sq(chrome::CURVES_X), Icon::Curves, curves_open, true, "curves").clicked() {
            state.popover = if curves_open { None } else { Some(Popover::Easing) };
            state.popover_anchor = pos2(bar.left() + chrome::CURVES_X + 22.0, bar.top());
        }
        let delete = Rect::from_min_size(
            pos2(right - chrome::DELETE_KEY_WIDTH - 20.0, bar.top()),
            vec2(chrome::DELETE_KEY_WIDTH, 44.0),
        );
        let add = Rect::from_min_size(
            pos2(delete.left() - 40.0 - chrome::ADD_KEY_WIDTH, bar.top()),
            vec2(chrome::ADD_KEY_WIDTH, 44.0),
        );
        for (text, r) in [("Add Keyframe", add), ("Delete Keyframe", delete)] {
            label(&p, r.center(), Align2::CENTER_CENTER, text, 16.5, c(DARK.icon));
            if ui.interact(r, ui.scope_id().with(text), Sense::click()).clicked() {
                if text == "Add Keyframe" {
                    session.add_keyframe();
                } else {
                    session.delete_keyframe();
                    state.popover = None;
                }
            }
        }
        return;
    }
    // the text buttons sit at the right end
    for (text, x, w, size) in [
        ("Add Drawing", right - 349.0, 106.0, 17.5),
        ("Duplicate", right - 206.0, 82.0, 16.0),
        ("Extend", right - 87.0, 63.0, 16.0),
    ] {
        let r = Rect::from_min_size(pos2(x, bar.top()), vec2(w, 44.0));
        label(&p, r.center(), Align2::CENTER_CENTER, text, size, c(DARK.icon));
        if ui.interact(r, ui.scope_id().with(text), Sense::click()).clicked() {
            match text {
                "Add Drawing" => session.add_drawing(),
                "Duplicate" => session.duplicate_drawing(),
                _ => session.extend_drawing(),
            }
        }
    }
}
