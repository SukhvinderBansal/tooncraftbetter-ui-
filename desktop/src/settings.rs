//! The settings sheet as the fill tool's More opens it: Settings on its Tools tab, at the Fill
//! section (the only part made so far). What each row shows and does is the core's.

use egui::{Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, Ui, pos2, vec2};
use tooncraft_core::chrome::DARK;
use tooncraft_core::{FillControl, RowKind, Session};

use crate::icons::{self, Icon};
use crate::ui::{bold, c, semibold};

/// Measured on the reference.
const LABEL: u32 = 0xB5B5B5;
const CARD: u32 = 0x2D2D2D;
const TRACK: u32 = 0x636363;
const TOGGLE_OFF: u32 = 0x454545;
const SEPARATOR: u32 = 0x3A3A3A;
const TAB_OFF: u32 = 0x898989;
const TAB_CHIP: u32 = 0x59828C;
const PICKER_SELECTED: u32 = 0x3C4F54;
/// The sheet's top (below the screen's top), its corners, the tabs' column and the card's place.
const SHEET_TOP: f32 = 54.0;
const SHEET_RADIUS: u8 = 10;
const TABS_TOP: f32 = 65.0;
const TAB_ROW: f32 = 50.0;
const CARD_X: f32 = 221.0;
const CARD_RIGHT_GAP: f32 = 7.5;
const CARD_TOP: f32 = 11.0;
const INSET: f32 = 11.0;
/// A section's title from the line above it, and its rows from that line.
const TITLE_Y: f32 = 25.0;
const ROWS_Y: f32 = 43.5;
const ROW: f32 = 47.0;
const SLIDER_ROW: f32 = 63.0;
const SEGMENT_ROW: f32 = 77.0;
const PICKER_ROW: f32 = 43.0;

/// The sheet's own state between frames.
#[derive(Default)]
pub struct SettingsUi {
    /// The list a choice row pushed, the content's scroll, a drag on the header (to close), and
    /// the slider held.
    picker: Option<FillControl>,
    scroll: f32,
    pull: f32,
    dragging: Option<FillControl>,
}

fn text(p: &egui::Painter, at: egui::Pos2, align: Align2, s: &str, font: FontId, colour: u32) {
    p.text(at, align, s, font, c(colour));
}

/// Draws the sheet over `screen`; None once it is closed (pulled down by its header, or Escape).
pub fn fill_sheet(ui: &mut Ui, session: &Session, st: &mut SettingsUi, screen: Rect) -> Option<Rect> {
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        *st = SettingsUi::default();
        return None;
    }
    let layer = egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("settings sheet"));
    let p = ui.ctx().layer_painter(layer);
    p.rect_filled(screen, 0, Color32::from_black_alpha(150));
    let top = screen.top() + SHEET_TOP + st.pull.max(0.0);
    let sheet = Rect::from_min_max(pos2(screen.left(), top), pos2(screen.right(), screen.bottom().max(top)));
    p.rect_filled(sheet, CornerRadius { nw: SHEET_RADIUS, ne: SHEET_RADIUS, sw: 0, se: 0 }, c(DARK.background3));
    let area = |r: Rect, id: egui::Id, sense: Sense| -> egui::Response {
        egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(r.min)
            .show(ui.ctx(), |ui| ui.allocate_rect(r, sense))
            .inner
    };
    // pulled down by the header far enough, it closes
    let head = Rect::from_min_size(pos2(screen.left(), top), vec2(screen.width(), 60.0));
    let pull = area(head, ui.scope_id().with("settings pull"), Sense::drag());
    if pull.dragged() {
        st.pull += pull.drag_delta().y;
    } else if pull.drag_stopped() {
        if st.pull > 80.0 {
            *st = SettingsUi::default();
            return None;
        }
        st.pull = 0.0;
    }
    let x = screen.left();
    text(&p, pos2(x + 20.0, top + 32.5), Align2::LEFT_CENTER, "Settings", bold(34.0), DARK.foreground);
    // the tabs: only Tools is made so far
    let tabs = ["General", "Tools", "Import", "Appearance", "Gestures", "Keyboard", "Backup", "Info"];
    for (i, name) in tabs.iter().enumerate() {
        let y = top + TABS_TOP + i as f32 * TAB_ROW;
        let on = i == 1;
        if on {
            p.rect_filled(Rect::from_min_max(pos2(x + 19.0, y), pos2(x + 195.0, y + TAB_ROW)), 8, c(TAB_CHIP));
            icons::draw_on(
                &p,
                Rect::from_center_size(pos2(x + 44.0, y + TAB_ROW / 2.0), vec2(40.0, 40.0)),
                Icon::Fill,
                c(DARK.foreground),
                c(TAB_CHIP),
            );
        }
        let colour = if on { DARK.foreground } else { TAB_OFF };
        text(&p, pos2(x + 74.5, y + TAB_ROW / 2.0), Align2::LEFT_CENTER, name, semibold(19.0), colour);
    }
    let card_x0 = x + CARD_X;
    let card_x1 = screen.right() - CARD_RIGHT_GAP;
    let content = Rect::from_min_max(pos2(card_x0, top + CARD_TOP), pos2(card_x1, sheet.bottom()));
    let pc = p.with_clip_rect(content);
    if let Some(control) = st.picker {
        picker(ui, session, st, &pc, content, control);
        return Some(screen);
    }
    let sections = session.fill_settings_sections();
    let height: f32 =
        sections.iter().map(|s| ROWS_Y + s.rows.iter().map(|r| row_height(&r.kind)).sum::<f32>()).sum::<f32>() - 6.0
            + 3.5;
    if ui.rect_contains_pointer(content) {
        let wheel = ui.input(|i| i.smooth_scroll_delta.y);
        st.scroll = (st.scroll - wheel).clamp(0.0, (height - content.height() + 20.0).max(0.0));
    }
    let card_top = content.top() - st.scroll;
    pc.rect_filled(Rect::from_min_max(pos2(card_x0, card_top), pos2(card_x1, card_top + height)), 10, c(CARD));
    let (x0, x1) = (card_x0 + INSET, card_x1 - INSET);
    // the line above the first section is the card's top, less a little
    let mut line = card_top - 6.0;
    for (k, section) in sections.iter().enumerate() {
        if k > 0 {
            pc.line_segment([pos2(x0, line), pos2(x1, line)], Stroke::new(1.0, c(SEPARATOR)));
        }
        text(&pc, pos2(x0, line + TITLE_Y), Align2::LEFT_CENTER, &section.title, semibold(17.0), LABEL);
        let mut y = line + ROWS_Y;
        for row in &section.rows {
            let h = row_height(&row.kind);
            let r = Rect::from_min_max(pos2(card_x0, y), pos2(card_x1, y + h));
            if r.bottom() > content.top() && r.top() < content.bottom() {
                draw_row(ui, session, st, &pc, row, r, (x0, x1), content);
            }
            y += h;
        }
        line = y;
    }
    Some(screen)
}

fn row_height(kind: &RowKind) -> f32 {
    match kind {
        RowKind::Slider { .. } => SLIDER_ROW,
        RowKind::Segments { .. } => SEGMENT_ROW,
        _ => ROW,
    }
}

fn draw_row(
    ui: &mut Ui,
    session: &Session,
    st: &mut SettingsUi,
    p: &egui::Painter,
    row: &tooncraft_core::SettingsRow,
    r: Rect,
    (x0, x1): (f32, f32),
    clip: Rect,
) {
    let id = ui.scope_id().with(("fill row", row.label.as_str()));
    let hit = |ui: &Ui, rect: Rect, sense: Sense| -> egui::Response {
        let rect = rect.intersect(clip);
        egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .show(ui.ctx(), |ui| ui.allocate_rect(rect, sense))
            .inner
    };
    match &row.kind {
        RowKind::Slider { position, text: value } => {
            text(p, pos2(x0, r.top() + 22.0), Align2::LEFT_CENTER, &row.label, FontId::proportional(14.0), LABEL);
            text(p, pos2(x1, r.top() + 22.0), Align2::RIGHT_CENTER, value, FontId::proportional(14.0), LABEL);
            let ty = r.top() + 43.5;
            let response = hit(ui, r, Sense::click_and_drag());
            let mut pos = position.clamp(0.0, 1.0);
            if (response.dragged() || response.clicked())
                && let Some(at) = response.interact_pointer_pos()
            {
                pos = ((at.x - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0);
                session.set_fill_slider(row.control, pos);
            }
            st.dragging =
                if response.dragged() { Some(row.control) } else { st.dragging.filter(|c| *c != row.control) };
            let track = Rect::from_min_max(pos2(x0, ty - 2.0), pos2(x1, ty + 2.0));
            let tx = x0 + (x1 - x0) * pos;
            p.rect_filled(track, 2, c(TRACK));
            p.rect_filled(Rect::from_min_max(track.min, pos2(tx, track.bottom())), 2, c(DARK.foreground));
            let radius = if st.dragging == Some(row.control) { 15.0 } else { 6.0 };
            p.circle_filled(pos2(tx, ty), radius, Color32::WHITE);
        }
        RowKind::Toggle { on } => {
            text(p, pos2(x0, r.center().y), Align2::LEFT_CENTER, &row.label, FontId::proportional(14.0), LABEL);
            let sw = Rect::from_min_size(pos2(x1 - 51.0, r.center().y - 15.5), vec2(51.0, 31.0));
            p.rect_filled(sw, 15.5, c(if *on { DARK.accent1 } else { TOGGLE_OFF }));
            let kx = if *on { sw.right() - 15.5 } else { sw.left() + 15.5 };
            p.circle_filled(pos2(kx, sw.center().y), 13.5, Color32::WHITE);
            if hit(ui, r, Sense::click()).clicked() {
                session.set_fill_toggle(row.control, !on);
            }
        }
        RowKind::Choice { value } => {
            text(p, pos2(x0, r.center().y), Align2::LEFT_CENTER, &row.label, FontId::proportional(14.0), LABEL);
            text(
                p,
                pos2(x1 - 22.0, r.center().y),
                Align2::RIGHT_CENTER,
                value,
                FontId::proportional(16.1),
                DARK.foreground,
            );
            icons::draw_on(
                p,
                Rect::from_center_size(pos2(x1 - 7.5, r.center().y), vec2(25.0, 25.0)),
                Icon::Chevron,
                c(DARK.foreground),
                c(CARD),
            );
            if hit(ui, r, Sense::click()).clicked() {
                st.picker = Some(row.control);
            }
        }
        RowKind::Segments { labels, chosen } => {
            text(p, pos2(x0, r.top() + 15.5), Align2::LEFT_CENTER, &row.label, FontId::proportional(14.0), LABEL);
            let seg = Rect::from_min_max(pos2(x0, r.top() + 33.5), pos2(x1, r.top() + 65.5));
            p.rect_filled(seg, 8, c(0x383838));
            let w = seg.width() / labels.len().max(1) as f32;
            for (i, label) in labels.iter().enumerate() {
                let part = Rect::from_min_size(pos2(seg.left() + i as f32 * w, seg.top()), vec2(w, seg.height()));
                if i == *chosen as usize {
                    p.rect_filled(part.shrink(2.0), 6, c(0x737373));
                }
                text(p, part.center(), Align2::CENTER_CENTER, label, FontId::proportional(13.3), 0xFFFFFF);
                let part_hit = part.intersect(clip);
                let clicked = egui::Area::new(id.with(i))
                    .order(egui::Order::Foreground)
                    .fixed_pos(part_hit.min)
                    .show(ui.ctx(), |ui| ui.allocate_rect(part_hit, Sense::click()).clicked())
                    .inner;
                if clicked {
                    session.set_fill_segment(row.control, i as u32);
                }
            }
        }
        _ => {}
    }
}

/// A choice row's list pushed over the section: a way back, then its items.
fn picker(ui: &mut Ui, session: &Session, st: &mut SettingsUi, p: &egui::Painter, content: Rect, control: FillControl) {
    let (x0, x1) = (content.left(), content.right());
    let head = Rect::from_min_size(content.min, vec2(content.width(), 44.0));
    icons::draw_on(
        p,
        Rect::from_center_size(pos2(x0 + 12.0, head.center().y), vec2(40.0, 40.0)),
        Icon::Back,
        c(0x9D9D9D),
        c(DARK.background3),
    );
    text(p, pos2(x0 + 27.0, head.center().y), Align2::LEFT_CENTER, "Tools", FontId::proportional(17.0), 0x9D9D9D);
    let back = egui::Area::new(ui.scope_id().with("settings back"))
        .order(egui::Order::Foreground)
        .fixed_pos(head.min)
        .show(ui.ctx(), |ui| {
            ui.allocate_rect(Rect::from_min_size(head.min, vec2(120.0, head.height())), Sense::click()).clicked()
        })
        .inner;
    if back {
        st.picker = None;
        return;
    }
    let choices = session.fill_choices(control);
    let mut y = head.bottom();
    for (i, item) in choices.items.iter().enumerate() {
        let row = Rect::from_min_max(pos2(x0, y), pos2(x1, y + PICKER_ROW));
        let on = choices.chosen == Some(i as u32);
        p.rect_filled(row, 0, c(if on { PICKER_SELECTED } else { DARK.background3 }));
        text(p, pos2(x0 + 16.0, row.center().y), Align2::LEFT_CENTER, item, FontId::proportional(16.0), 0xFFFFFF);
        p.line_segment(
            [pos2(x0, row.bottom() + 0.5), pos2(x1, row.bottom() + 0.5)],
            Stroke::new(1.0, c(DARK.background4)),
        );
        let picked = egui::Area::new(ui.scope_id().with(("settings pick", i)))
            .order(egui::Order::Foreground)
            .fixed_pos(row.min)
            .show(ui.ctx(), |ui| ui.allocate_rect(row, Sense::click()).clicked())
            .inner;
        if picked {
            session.choose_fill(control, i as u32);
            st.picker = None;
        }
        y += PICKER_ROW + 1.0;
    }
}
