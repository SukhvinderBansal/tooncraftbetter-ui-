//! The Library sheet in egui: the header (Select, the view mode, add folder, "+"), the title, the
//! tabs, the search field, the clips as a grid or a list, select mode with its bar, the view
//! popover, the "+" menu and the New Animation Clip sheet. What each does, and the sizes, are the
//! core's (`editor::clip_library`, `clips_api`, the projects screen's `projects`).

use std::collections::HashMap;

use crate::ui::{looks, theme};
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use tooncraft_core::projects as pj;
use tooncraft_core::{ClipAction, ClipAddItem, ClipLibraryItem, ClipLibraryView, Session, SortOrder, ViewMode};

use crate::icons::{self, Icon};
use crate::projects::{SheetOutcome, check_circle, popover_with_arrow, regular, text};
use crate::ui::{bold, c, medium};

/// What the sheet itself keeps while it is open.
#[derive(Default)]
pub struct ClipLibraryUi {
    /// How far its header has been pulled down.
    pull: f32,
    popover: Option<Pop>,
    /// The New Animation Clip sheet over it.
    sheet: Option<crate::projects::Sheet>,
    /// The clip whose name is being edited, and the name so far; focus it on the next frame.
    renaming: Option<(u64, String)>,
    focus_rename: bool,
    search: String,
    scroll: f32,
    /// A press closed a popover: until it is let go, it reaches nothing under it.
    swallow: bool,
    thumbs: HashMap<u64, (u64, [u32; 2], egui::TextureHandle)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pop {
    View,
    Add,
}

impl ClipLibraryUi {
    /// The sheet opens afresh.
    pub fn open(&mut self, session: &Session) {
        session.open_clip_library();
        *self = ClipLibraryUi::default();
    }

    /// The "+" menu shows (for the snapshot scenes).
    pub fn show_add_menu(&mut self) {
        self.popover = Some(Pop::Add);
    }

    /// The New Animation Clip sheet shows, filled with the open clip's size and rate.
    pub fn open_form(&mut self, session: &Session) {
        let mut form = crate::projects::Sheet::starting(session.animation_clip_config(), Vec::new());
        form.raised = true;
        self.sheet = Some(form);
    }

    /// The view popover shows (for the snapshot scenes).
    pub fn show_view_popover(&mut self) {
        self.popover = Some(Pop::View);
    }
}

/// Draws the sheet over `screen`; false once it is closed (a clip went in or opened, pulled down
/// by its header, or Escape).
pub fn sheet(ui: &mut Ui, session: &Session, st: &mut ClipLibraryUi, screen: Rect) -> bool {
    let z = tooncraft_core::library_sizes();
    let view = session.clip_library();
    let layer = egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("clip library"));
    let p = ui.ctx().layer_painter(layer);
    p.rect_filled(screen, 0, crate::ui::shade(theme().dim));
    let top = screen.top() + z.sheet_top + st.pull.max(0.0);
    let sheet = Rect::from_min_max(pos2(screen.left(), top), pos2(screen.right(), screen.bottom().max(top)));
    let r = z.sheet_radius as u8;
    p.rect_filled(sheet, CornerRadius { nw: r, ne: r, sw: 0, se: 0 }, c(looks().background));
    // everything under the sheet is out of reach
    hit(ui, "library sink", screen, Sense::click_and_drag());
    let modal = st.sheet.is_some();
    if st.swallow && ui.input(|i| !i.pointer.any_down()) {
        st.swallow = false;
    }
    let blocked = modal || st.popover.is_some() || st.swallow;
    let mut close = false;

    // pulled down by the title's band far enough, it closes
    let head = Rect::from_min_size(pos2(screen.left(), top), vec2(screen.width() * 0.5, pj::HEADER));
    let pull = hit(ui, "library pull", head, Sense::drag());
    if pull.dragged() {
        st.pull += pull.drag_delta().y;
    } else if pull.drag_stopped() {
        if st.pull > 80.0 {
            return false;
        }
        st.pull = 0.0;
    }

    // the header, right-aligned: Select (in Import's place on the projects screen), the view mode,
    // add folder, "+"
    let select = Rect::from_min_size(
        pos2(screen.right() - z.select_right - z.select_width, top),
        vec2(z.select_width, pj::HEADER),
    );
    let label = if view.selecting { "Done" } else { "Select" };
    if area_text_button(ui, &p, select, label, pj::HEADER_TEXT_SIZE, c(looks().header_text), "library select")
        && !blocked
    {
        session.set_library_selecting(!view.selecting);
        st.renaming = None;
    }
    let mode_icon = if view.view == ViewMode::List { Icon::List } else { Icon::Grid };
    let icon_rect = |gap: f32| Rect::from_min_size(pos2(screen.right() - gap - pj::HEADER, top), vec2(50.0, 50.0));
    for (i, (gap, icon)) in pj::HEADER_ICONS.iter().zip([mode_icon, Icon::AddFolder, Icon::Add]).enumerate() {
        let r = icon_rect(*gap);
        icons::draw_on(&p, r, icon, c(looks().header_text), c(looks().background));
        if hit(ui, &format!("library icon {i}"), r, Sense::click()).clicked() && !blocked {
            match i {
                0 => st.popover = Some(Pop::View),
                // folders aren't made yet
                1 => {}
                _ => st.popover = Some(Pop::Add),
            }
        }
    }

    // the title and the tabs
    text(
        &p,
        pos2(screen.left() + pj::TITLE_X, top + pj::TITLE_MID),
        Align2::LEFT_CENTER,
        "Library",
        bold(pj::TITLE_SIZE),
        c(looks().title),
    );
    let seg = Rect::from_min_size(
        pos2(screen.center().x - z.segments_width / 2.0, top + z.segments_top),
        vec2(z.segments_width, z.segments_height),
    );
    p.rect_filled(seg, pj::SEGMENT_RADIUS, c(looks().segments));
    let tabs = tooncraft_core::library_tabs();
    let part_w = seg.width() / tabs.len().max(1) as f32;
    let chosen = tabs.iter().position(|t| *t == view.tab).unwrap_or(0);
    for (i, tab) in tabs.iter().enumerate() {
        let part = Rect::from_min_size(pos2(seg.left() + i as f32 * part_w, seg.top()), vec2(part_w, seg.height()));
        if i == chosen {
            p.rect_filled(
                part.shrink(pj::SEGMENT_INSET),
                pj::SEGMENT_RADIUS - pj::SEGMENT_INSET,
                c(looks().segment_selected),
            );
        } else if i > 0 && i - 1 != chosen {
            // a thin line between two parts neither chosen
            let x = part.left();
            p.line_segment(
                [pos2(x, seg.top() + 8.0), pos2(x, seg.bottom() - 8.0)],
                Stroke::new(1.5, c(theme().segment_divider)),
            );
        }
        let name = tooncraft_core::library_tab_label(*tab);
        text(&p, part.center(), Align2::CENTER_CENTER, &name, medium(pj::SEGMENT_TEXT_SIZE), c(theme().text));
        if hit(ui, &format!("library tab {i}"), part, Sense::click()).clicked() && !blocked {
            session.set_library_tab(*tab);
            st.scroll = 0.0;
        }
    }

    // the search field
    let search = Rect::from_min_size(
        pos2(screen.left() + pj::INSET, top + pj::SEARCH_TOP),
        vec2(screen.width() - 2.0 * pj::INSET, pj::SEARCH_HEIGHT),
    );
    p.rect_filled(search, pj::SEARCH_RADIUS, c(looks().search_fill));
    let glass =
        Rect::from_center_size(pos2(search.left() + pj::SEARCH_GLYPH_X + 8.25, search.center().y), vec2(50.0, 50.0));
    icons::draw_on(&p, glass, Icon::Search, c(looks().search_glyph), c(looks().search_fill));
    if st.search != view.search {
        st.search = view.search.clone();
    }
    let field = Rect::from_min_max(pos2(search.left() + 34.0, search.top()), search.max);
    let area =
        egui::Area::new(ui.scope_id().with("library search")).order(egui::Order::Foreground).fixed_pos(field.min);
    let edit = area
        .show(ui.ctx(), |ui| {
            ui.put(
                Rect::from_min_size(field.min, field.size()),
                egui::TextEdit::singleline(&mut st.search)
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::symmetric(0, 8))
                    .font(regular(16.5))
                    .text_color(c(looks().title))
                    .align(Align2::LEFT_CENTER),
            )
        })
        .inner;
    if edit.changed() {
        session.set_library_search(st.search.clone());
    }

    // the cells, under the search field, scrolled
    let bar_h = if view.selecting { pj::SELECT_BAR } else { 0.0 };
    let list =
        Rect::from_min_max(pos2(screen.left(), top + pj::LIST_TOP), pos2(screen.right(), screen.bottom() - bar_h));
    let grid = pj::grid_layout(screen.width());
    let content_h = match view.view {
        ViewMode::Grid => {
            let rows = view.items.len().div_ceil(grid.columns.max(1) as usize) as f32;
            pj::GRID_TOP - pj::LIST_TOP + rows * grid.pitch - pj::ROW_GAP + pj::BOTTOM_INSET
        }
        ViewMode::List => view.items.len() as f32 * pj::LIST_ROW,
    };
    let hovered = ui.input(|i| i.pointer.hover_pos()).is_some_and(|at| list.contains(at));
    if hovered && !blocked {
        st.scroll -= ui.input(|i| i.smooth_scroll_delta.y);
    }
    st.scroll = st.scroll.clamp(0.0, (content_h - list.height()).max(0.0));
    let ppp = ui.ctx().pixels_per_point();
    let cells = p.with_clip_rect(list);
    for (i, item) in view.items.iter().enumerate() {
        let tapped = match view.view {
            ViewMode::Grid => {
                let cols = grid.columns.max(1) as usize;
                let cell = Rect::from_min_size(
                    pos2(
                        screen.left() + pj::INSET + (i % cols) as f32 * (grid.cell_width + grid.gap),
                        top + pj::GRID_TOP + (i / cols) as f32 * grid.pitch - st.scroll,
                    ),
                    vec2(grid.cell_width, pj::CELL_HEIGHT),
                );
                if !cell.intersects(list) {
                    continue;
                }
                grid_cell(ui, &cells, session, st, &view, item, cell, grid.thumb_height, ppp, list, blocked)
            }
            ViewMode::List => {
                let row = Rect::from_min_size(
                    pos2(screen.left(), list.top() + i as f32 * pj::LIST_ROW - st.scroll),
                    vec2(screen.width(), pj::LIST_ROW),
                );
                if !row.intersects(list) {
                    continue;
                }
                list_row(ui, &cells, session, st, &view, item, row, ppp, list, blocked)
            }
        };
        close |= tapped;
    }

    if view.selecting {
        close |= select_bar(ui, &p, session, st, &view, screen, blocked);
    }
    match st.popover {
        Some(Pop::View) => view_popover(ui, session, st, &view, icon_rect(pj::HEADER_ICONS[0]).center_bottom()),
        Some(Pop::Add) => add_menu(ui, session, st, icon_rect(pj::HEADER_ICONS[2]).center_bottom(), screen),
        None => {}
    }
    if let Some(form) = st.sheet.as_mut() {
        match crate::projects::config_sheet(ui, form, screen, "New Animation Clip") {
            SheetOutcome::Create(config) => {
                st.sheet = None;
                if session.create_animation_clip(config) {
                    close = true;
                }
            }
            SheetOutcome::Close => st.sheet = None,
            SheetOutcome::Stay => {}
        }
    }
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        if st.sheet.is_some() {
            st.sheet = None;
        } else if st.popover.is_some() {
            st.popover = None;
        } else if st.renaming.is_none() {
            return false;
        }
    }
    // what a tap changed shows on the next frame
    if ui.input(|i| !i.events.is_empty()) {
        ui.ctx().request_repaint();
    }
    !close
}

/// Takes presses on `rect` above the editor (the sheet lies over it).
fn hit(ui: &Ui, id: &str, rect: Rect, sense: Sense) -> egui::Response {
    let area =
        egui::Area::new(ui.scope_id().with(("library hit", id))).order(egui::Order::Foreground).fixed_pos(rect.min);
    area.show(ui.ctx(), |ui| ui.allocate_rect(Rect::from_min_size(rect.min, rect.size()), sense)).inner
}

/// A text button drawn on the sheet's painter; whether it was clicked.
fn area_text_button(ui: &Ui, p: &egui::Painter, rect: Rect, label: &str, size: f32, colour: Color32, id: &str) -> bool {
    text(p, rect.center(), Align2::CENTER_CENTER, label, regular(size), colour);
    hit(ui, id, rect, Sense::click()).clicked()
}

/// The clip's picture, cut to fill `rect`, as a texture made once per version and size.
fn thumbnail(
    ui: &Ui,
    session: &Session,
    st: &mut ClipLibraryUi,
    item: &ClipLibraryItem,
    rect: Rect,
    ppp: f32,
) -> Option<egui::TextureHandle> {
    let size = [(rect.width() * ppp).round().max(1.0) as u32, (rect.height() * ppp).round().max(1.0) as u32];
    if let Some((version, made, tex)) = st.thumbs.get(&item.id)
        && *version == item.version
        && *made == size
    {
        return Some(tex.clone());
    }
    let t = session.clip_thumbnail(item.id, size[0], size[1])?;
    let image = egui::ColorImage::from_rgba_premultiplied([t.width as usize, t.height as usize], &t.pixels);
    let tex = ui.ctx().load_texture(format!("clip {}", item.id), image, egui::TextureOptions::LINEAR);
    st.thumbs.insert(item.id, (item.version, size, tex.clone()));
    Some(tex)
}

/// Paints a clip's picture in `rect` (on white, its corners rounded).
fn picture(
    ui: &Ui,
    p: &egui::Painter,
    session: &Session,
    st: &mut ClipLibraryUi,
    item: &ClipLibraryItem,
    rect: Rect,
    ppp: f32,
) {
    p.rect_filled(rect, pj::THUMB_RADIUS, Color32::WHITE);
    if let Some(tex) = thumbnail(ui, session, st, item, rect, ppp) {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let shape = egui::epaint::RectShape::filled(rect, pj::THUMB_RADIUS, Color32::WHITE).with_texture(tex.id(), uv);
        p.add(shape);
    }
}

/// The name under a cell, or its field while it is being renamed.
#[allow(clippy::too_many_arguments)]
fn name_line(
    ui: &mut Ui,
    p: &egui::Painter,
    session: &Session,
    st: &mut ClipLibraryUi,
    item: &ClipLibraryItem,
    rect: Rect,
    font: FontId,
    blocked: bool,
    selecting: bool,
) {
    let editing = st.renaming.as_ref().is_some_and(|(id, _)| *id == item.id);
    if editing {
        let mut done = false;
        let area = egui::Area::new(ui.scope_id().with(("clip name", item.id)))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min);
        if let Some((_, name)) = st.renaming.as_mut() {
            let edit = area
                .show(ui.ctx(), |ui| {
                    ui.put(
                        Rect::from_min_size(rect.min, rect.size()),
                        egui::TextEdit::singleline(name)
                            .frame(egui::Frame::NONE)
                            .margin(egui::Margin::ZERO)
                            .font(font)
                            .text_color(c(looks().name))
                            .align(Align2::LEFT_CENTER),
                    )
                })
                .inner;
            if st.focus_rename {
                edit.request_focus();
                st.focus_rename = false;
            }
            done = edit.lost_focus();
        }
        if done && let Some((id, name)) = st.renaming.take() {
            session.rename_clip(id, name);
        }
        return;
    }
    text(p, pos2(rect.left(), rect.center().y), Align2::LEFT_CENTER, &item.name, font, c(looks().name));
    // tapping the name renames it in place
    if hit(ui, &format!("clip name {}", item.id), rect, Sense::click()).clicked() && !blocked && !selecting {
        st.renaming = Some((item.id, item.name.clone()));
        st.focus_rename = true;
    }
}

/// What a tap or long press on a cell's picture does; true when the Library is to close.
fn press(response: &egui::Response, session: &Session, st: &mut ClipLibraryUi, item: &ClipLibraryItem) -> bool {
    if response.long_touched() || response.secondary_clicked() {
        session.library_long_press(item.id);
        st.renaming = None;
        return false;
    }
    response.clicked() && session.library_tap(item.id)
}

#[allow(clippy::too_many_arguments)]
fn grid_cell(
    ui: &mut Ui,
    p: &egui::Painter,
    session: &Session,
    st: &mut ClipLibraryUi,
    view: &ClipLibraryView,
    item: &ClipLibraryItem,
    cell: Rect,
    thumb_h: f32,
    ppp: f32,
    list: Rect,
    blocked: bool,
) -> bool {
    let frame = pj::thumb_frame(cell.width(), item.width, item.height);
    let (tx, tw) = (frame.first().copied().unwrap_or(0.0), frame.get(1).copied().unwrap_or(cell.width()));
    let thumb = Rect::from_min_size(pos2(cell.left() + tx, cell.top()), vec2(tw, thumb_h));
    picture(ui, p, session, st, item, thumb, ppp);
    if view.selecting {
        if item.selected {
            p.rect_stroke(
                thumb,
                pj::THUMB_RADIUS,
                Stroke::new(pj::CHECK_BORDER, c(looks().check_fill)),
                StrokeKind::Inside,
            );
        }
        check_circle(p, pos2(cell.center().x, cell.top() + pj::CHECK_Y), item.selected);
    }
    let desc = pj::description_frame(cell.width(), tw);
    let (dx, dw) = (desc.first().copied().unwrap_or(0.0), desc.get(1).copied().unwrap_or(cell.width()));
    let name = Rect::from_min_size(pos2(cell.left() + dx, thumb.bottom() + pj::NAME_GAP), vec2(dw, pj::NAME_HEIGHT));
    if name.intersects(list) {
        name_line(ui, p, session, st, item, name, medium(pj::NAME_SIZE), blocked, view.selecting);
    }
    text(
        p,
        pos2(name.left(), thumb.bottom() + pj::DETAIL_MID),
        Align2::LEFT_CENTER,
        &item.detail,
        regular(pj::DETAIL_SIZE),
        c(looks().detail),
    );
    let response = hit(ui, &format!("clip cell {}", item.id), thumb.intersect(list), Sense::click());
    !blocked && press(&response, session, st, item)
}

#[allow(clippy::too_many_arguments)]
fn list_row(
    ui: &mut Ui,
    p: &egui::Painter,
    session: &Session,
    st: &mut ClipLibraryUi,
    view: &ClipLibraryView,
    item: &ClipLibraryItem,
    row: Rect,
    ppp: f32,
    list: Rect,
    blocked: bool,
) -> bool {
    let thumb = Rect::from_min_size(
        pos2(row.left() + pj::LIST_THUMB_X, row.top() + pj::LIST_THUMB_Y),
        vec2(pj::LIST_THUMB, pj::LIST_THUMB),
    );
    picture(ui, p, session, st, item, thumb, ppp);
    if view.selecting {
        check_circle(p, thumb.center(), item.selected);
    }
    let name = Rect::from_min_size(
        pos2(row.left() + pj::LIST_TEXT_X, row.top() + pj::LIST_NAME_MID - pj::NAME_HEIGHT / 2.0),
        vec2(row.width() - pj::LIST_TEXT_X - pj::INSET, pj::NAME_HEIGHT),
    );
    let whole = Rect::from_min_max(row.min, pos2(name.left() - 4.0, row.bottom())).intersect(list);
    if name.intersects(list) {
        name_line(ui, p, session, st, item, name, medium(pj::NAME_SIZE), blocked, view.selecting);
    }
    text(
        p,
        pos2(name.left(), row.top() + pj::LIST_DETAIL_MID),
        Align2::LEFT_CENTER,
        &item.detail,
        regular(pj::DETAIL_SIZE),
        c(looks().detail),
    );
    let y = row.bottom() - 0.5;
    p.line_segment(
        [pos2(row.left() + pj::LIST_TEXT_X, y), pos2(row.right() - pj::INSET, y)],
        Stroke::new(1.0, c(looks().separator)),
    );
    let response = hit(ui, &format!("clip row {}", item.id), whole, Sense::click());
    !blocked && press(&response, session, st, item)
}

/// Select mode's bar at the bottom; true when the Library is to close (Insert, Edit).
fn select_bar(
    ui: &mut Ui,
    p: &egui::Painter,
    session: &Session,
    st: &mut ClipLibraryUi,
    view: &ClipLibraryView,
    screen: Rect,
    blocked: bool,
) -> bool {
    let bar = Rect::from_min_max(pos2(screen.left(), screen.bottom() - pj::SELECT_BAR), screen.max);
    p.rect_filled(bar, 0, c(looks().bar));
    hit(ui, "library bar", bar, Sense::click());
    let shown: Vec<_> = view.actions.iter().filter(|a| a.shown).collect();
    let labels: Vec<String> = shown.iter().map(|a| tooncraft_core::clip_action_label(a.action)).collect();
    let widths: Vec<f32> = labels
        .iter()
        .map(|l| p.layout_no_wrap(l.clone(), regular(pj::SELECT_TEXT_SIZE), Color32::WHITE).size().x)
        .collect();
    let xs = pj::select_bar_layout(screen.width(), widths.clone());
    let mut close = false;
    for (i, (a, x)) in shown.iter().zip(xs).enumerate() {
        let w = widths.get(i).copied().unwrap_or(40.0);
        let r = Rect::from_min_size(
            pos2(screen.left() + x - pj::SELECT_PAD, bar.top()),
            vec2(w + 2.0 * pj::SELECT_PAD, pj::SELECT_BAR),
        );
        let colour = c(if a.enabled { looks().bar_text } else { looks().bar_text_disabled });
        let label = labels.get(i).cloned().unwrap_or_default();
        if !area_text_button(ui, p, r, &label, pj::SELECT_TEXT_SIZE, colour, &format!("library bar {i}"))
            || !a.enabled
            || blocked
        {
            continue;
        }
        let one = session.library_checked_one();
        let name = one.and_then(|id| view.items.iter().find(|item| item.id == id)).map(|item| item.name.clone());
        close |= session.library_action(a.action);
        if a.action == ClipAction::Rename
            && let (Some(id), Some(name)) = (one, name)
        {
            st.renaming = Some((id, name));
            st.focus_rename = true;
        }
    }
    close
}

/// The view popover under the view mode button (`anchor` its bottom middle): Grid or List, and
/// the order.
fn view_popover(ui: &mut Ui, session: &Session, st: &mut ClipLibraryUi, view: &ClipLibraryView, anchor: Pos2) {
    let layer = egui::LayerId::new(egui::Order::Tooltip, ui.scope_id().with("library view popover"));
    let p = ui.ctx().layer_painter(layer);
    let tip = anchor + vec2(0.0, 1.5);
    let sorts = tooncraft_core::library_sorts();
    let height = 2.0 * pj::POPOVER_PAD
        + (2 + sorts.len()) as f32 * pj::POPOVER_ROW
        + 2.0 * pj::POPOVER_GAP
        + 1.0
        + pj::POPOVER_SECTION;
    let card = Rect::from_min_size(
        pos2(anchor.x - pj::POPOVER_WIDTH / 2.0, tip.y + pj::ARROW),
        vec2(pj::POPOVER_WIDTH, height),
    );
    popover_with_arrow(&p, card, tip, c(looks().background), c(looks().popover_border));
    hit(ui, "library view card", card, Sense::click());
    let mut y = card.top() + pj::POPOVER_PAD;
    let glyph_at =
        |r: Rect| Rect::from_center_size(pos2(card.left() + pj::POPOVER_ICON_X + 20.0, r.center().y), vec2(50.0, 50.0));
    let label_at = |p: &egui::Painter, r: Rect, label: &str| {
        text(
            p,
            pos2(card.left() + pj::POPOVER_LABEL_X, r.center().y),
            Align2::LEFT_CENTER,
            label,
            regular(pj::POPOVER_TEXT_SIZE),
            c(looks().title),
        );
    };
    for (label, icon, mode) in [("Grid", Icon::Grid, ViewMode::Grid), ("List", Icon::List, ViewMode::List)] {
        let r = Rect::from_min_size(pos2(card.left(), y), vec2(card.width(), pj::POPOVER_ROW));
        icons::draw_on(&p, glyph_at(r), icon, c(looks().title), c(looks().background));
        label_at(&p, r, label);
        if hit(ui, &format!("library view {label}"), r, Sense::click()).clicked() {
            session.set_library_view(mode);
            st.scroll = 0.0;
        }
        y += pj::POPOVER_ROW;
    }
    y += pj::POPOVER_GAP;
    p.line_segment(
        [pos2(card.left(), y + 0.5), pos2(card.right(), y + 0.5)],
        Stroke::new(1.0, c(looks().popover_separator)),
    );
    y += 1.0 + pj::POPOVER_GAP;
    text(
        &p,
        pos2(card.left() + 15.5, y + pj::POPOVER_SECTION / 2.0),
        Align2::LEFT_CENTER,
        "Sort by",
        regular(pj::POPOVER_SECTION_SIZE),
        c(looks().title),
    );
    y += pj::POPOVER_SECTION;
    for order in sorts {
        let r = Rect::from_min_size(pos2(card.left(), y), vec2(card.width(), pj::POPOVER_ROW));
        if view.sort == order {
            icons::draw_on(&p, glyph_at(r), Icon::Tick, c(looks().title), c(looks().background));
        }
        let label = match order {
            SortOrder::Name => "Name",
            SortOrder::LastModified => "Last Modified",
            SortOrder::LastCreated => "Last Created",
            SortOrder::Kind => "Kind",
        };
        label_at(&p, r, label);
        if hit(ui, &format!("library sort {label}"), r, Sense::click()).clicked() {
            session.set_library_sort(order);
        }
        y += pj::POPOVER_ROW;
    }
    close_on_click_outside(ui, st, card.expand2(vec2(0.0, pj::ARROW)));
}

/// The "+" menu under the "+" button (`anchor` its bottom middle), its right edge near the
/// screen's: Create Animation Clip | Import from Photos, Import from Files.
fn add_menu(ui: &mut Ui, session: &Session, st: &mut ClipLibraryUi, anchor: Pos2, screen: Rect) {
    let z = tooncraft_core::library_sizes();
    let layer = egui::LayerId::new(egui::Order::Tooltip, ui.scope_id().with("library add menu"));
    let p = ui.ctx().layer_painter(layer);
    let groups = tooncraft_core::clip_add_menu();
    let rows: usize = groups.iter().map(Vec::len).sum();
    let height =
        2.0 * z.menu_pad + rows as f32 * z.menu_row + groups.len().saturating_sub(1) as f32 * (2.0 * z.menu_gap + 1.0);
    let tip = anchor + vec2(0.0, 1.5);
    let right = (screen.right() - 9.5).max(anchor.x + 20.0);
    let card = Rect::from_min_size(pos2(right - z.menu_width, tip.y + pj::ARROW), vec2(z.menu_width, height));
    popover_with_arrow(&p, card, tip, c(looks().background), c(looks().popover_border));
    hit(ui, "library add card", card, Sense::click());
    let mut y = card.top() + z.menu_pad;
    for (g, group) in groups.iter().enumerate() {
        if g > 0 {
            y += z.menu_gap;
            p.line_segment(
                [pos2(card.left(), y + 0.5), pos2(card.right(), y + 0.5)],
                Stroke::new(1.0, c(looks().popover_separator)),
            );
            y += 1.0 + z.menu_gap;
        }
        for item in group {
            let r = Rect::from_min_size(pos2(card.left(), y), vec2(card.width(), z.menu_row));
            let icon = match item {
                ClipAddItem::CreateClip => Icon::Add,
                ClipAddItem::ImportPhotos => Icon::ExportImage,
                ClipAddItem::ImportFiles => Icon::ExportProject,
            };
            let glyph = Rect::from_center_size(pos2(card.left() + z.menu_icon_x, r.center().y), vec2(44.0, 44.0));
            icons::draw_on(&p, glyph, icon, c(looks().title), c(looks().background));
            text(
                &p,
                pos2(card.left() + z.menu_label_x, r.center().y),
                Align2::LEFT_CENTER,
                &tooncraft_core::clip_add_label(*item),
                regular(z.menu_text_size),
                c(looks().title),
            );
            if hit(ui, &format!("library add {item:?}"), r, Sense::click()).clicked() {
                st.popover = None;
                st.swallow = true;
                // importing pictures and films into the Library isn't made yet
                if *item == ClipAddItem::CreateClip {
                    session.set_library_tab(tooncraft_core::LibraryTab::AnimationClips);
                    st.open_form(session);
                }
            }
            y += z.menu_row;
        }
    }
    close_on_click_outside(ui, st, card.expand2(vec2(0.0, pj::ARROW)));
}

fn close_on_click_outside(ui: &Ui, st: &mut ClipLibraryUi, keep: Rect) {
    let outside =
        ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|at| !keep.contains(at)));
    if outside {
        st.popover = None;
        st.swallow = true;
    }
}
