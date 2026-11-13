//! The timeline in egui: the header with the transport, the frame ruler, the rows (the layer
//! column and the drawings' cells) and the bottom bar. What it shows and what each control does
//! come from the core.

use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use tooncraft_core::chrome::{self, DARK};
use tooncraft_core::{Session, TimelineInfo};

use crate::icons::Icon;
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
    let clip = p.with_clip_rect(Rect::from_min_max(pos2(cells.left(), ruler.top()), cells.max));

    // the ruler: numbers centred in their cells, ticks at the boundaries, the current frame's tab
    let first = chrome::frame_at(0.0, fw, scroll);
    let last = chrome::frame_at(cells.width(), fw, scroll);
    for f in first..=last {
        let x = x_of(f);
        let strong = (f - 1) % 4 == 0 && f > 1;
        clip.rect_filled(
            Rect::from_min_max(pos2(x - 1.0, ruler.bottom() - 10.0), pos2(x + 1.0, ruler.bottom())),
            1,
            c(if strong { DARK.tick_strong } else { DARK.tick }),
        );
        let centre = pos2(x + fw / 2.0, ruler.top() + 15.0);
        if f == tl.frame {
            let tab = Rect::from_min_max(pos2(x, ruler.top()), pos2(x + fw + 2.0, ruler.bottom() + 2.0));
            clip.rect_filled(tab, egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, c(DARK.accent1));
            label(&clip, centre, Align2::CENTER_CENTER, &f.to_string(), 14.0, c(DARK.background2));
        } else {
            label(&clip, centre, Align2::CENTER_CENTER, &f.to_string(), 14.0, c(DARK.icon));
        }
    }

    // the rows: the layers, then the paper's
    let n = tl.rows.len();
    for i in 0..=n {
        let y = rows.top() + i as f32 * chrome::TIMELINE_ROW;
        if y >= rows.bottom() {
            break;
        }
        let row_rect = Rect::from_min_size(pos2(rect.left(), y), vec2(chrome::LAYER_COLUMN, chrome::TIMELINE_ROW));
        let cells_row = Rect::from_min_max(pos2(cells.left(), y), pos2(cells.right(), y + chrome::TIMELINE_ROW));
        let row = tl.rows.get(i);
        let selected = row.is_some_and(|r| r.selected);
        p.rect_filled(row_rect, 0, c(if selected { DARK.row_selected } else { DARK.row }));
        let name = row.map_or("Background", |r| r.name.as_str());
        label(
            &p,
            pos2(row_rect.left() + 14.0, row_rect.center().y),
            Align2::LEFT_CENTER,
            name,
            15.0,
            c(DARK.foreground),
        );
        let visible = row.map_or(tl.background_visible, |r| r.visible);
        let eye = Rect::from_center_size(pos2(row_rect.left() + 187.0, row_rect.center().y), vec2(38.0, 38.0));
        let eye_clicked =
            icon_button(ui, eye, if visible { Icon::Eye } else { Icon::EyeClosed }, false, true, &format!("eye {i}"))
                .clicked();
        if eye_clicked {
            match row {
                Some(_) => session.set_layer_visible(i as u32, !visible),
                None => session.set_background_visible(!visible),
            }
        } else if row.is_some() && ui.interact(row_rect, ui.scope_id().with(("row", i)), Sense::click()).clicked() {
            session.select_layer(i as u32);
        }
        // the cells
        match row {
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
                    let radius = (cr.width() / 2.0).min(chrome::CELL_RADIUS) as u8;
                    clip.rect_filled(cr, radius, c(DARK.cell));
                    if cell.length > 1 {
                        // the frames the drawing is held for
                        let hold = Rect::from_min_max(pos2(x + fw - 1.0, y + 18.0), pos2(cr.right(), y + 32.0));
                        clip.rect_filled(hold, 0, c(DARK.cell_hold));
                    }
                }
            }
            None => {
                let paper =
                    Rect::from_min_max(pos2(cells.left(), y), pos2(cells.right(), y + chrome::TIMELINE_ROW - 1.0));
                clip.rect_filled(paper, 0, if tl.background_visible { Color32::WHITE } else { c(DARK.background0) });
            }
        }
        // a tap on the cells picks the row and the frame
        let response = ui.interact(cells_row, ui.scope_id().with(("cells", i)), Sense::click());
        if response.clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            if row.is_some() {
                session.select_layer(i as u32);
            }
            session.go_to_frame(chrome::frame_at(at.x - cells.left(), fw, scroll));
        }
    }

    // the current frame's column: tinted, the selected row's cell framed in the accent
    let x = x_of(tl.frame);
    let column = Rect::from_min_max(pos2(x, rows.top()), pos2(x + fw - 1.0, rows.bottom()));
    clip.rect_filled(column, 0, Color32::from_black_alpha(153));
    clip.rect_filled(column, 0, c(DARK.accent1).gamma_multiply(0.4));
    if let Some(sel) = tl.rows.iter().position(|r| r.selected) {
        let y = rows.top() + sel as f32 * chrome::TIMELINE_ROW;
        let frame = Rect::from_min_size(pos2(x, y), vec2(fw - 1.0, chrome::TIMELINE_ROW));
        clip.rect_stroke(frame, 4, Stroke::new(2.0, c(DARK.accent1)), StrokeKind::Inside);
    }

    bottom_bar(ui, session, bottom, tl);
}

fn header_bar(ui: &mut Ui, session: &Session, state: &mut UiState, header: Rect, tl: &TimelineInfo) {
    let xs = chrome::header_layout(header.width());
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
    if icon_button(ui, at(2, 51.0), Icon::Onion, tl.onion_skin, true, "onion").clicked() {
        session.set_onion_skin(!tl.onion_skin);
    }
    if icon_button(ui, at(3, 51.0), Icon::Loop, tl.looping, true, "loop").clicked() {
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
    let fps = at(8, 55.0);
    label(&p, fps.center(), Align2::CENTER_CENTER, &format!("{} fps", tl.fps), 16.5, c(DARK.icon));
    if ui.interact(fps, ui.scope_id().with("fps"), Sense::click()).clicked() {
        state.popover = if state.popover == Some(Popover::Fps) { None } else { Some(Popover::Fps) };
    }
    let eject = at(9, 50.0);
    if icon_button(ui, eject, if tl.expanded { Icon::UnEject } else { Icon::Eject }, false, true, "eject").clicked() {
        session.set_timeline_expanded(!tl.expanded);
    }
}

fn bottom_bar(ui: &mut Ui, session: &Session, bar: Rect, tl: &TimelineInfo) {
    let sq = |x: f32| Rect::from_min_size(pos2(bar.left() + x, bar.top()), vec2(44.0, 44.0));
    if icon_button(ui, sq(0.0), Icon::Add, false, true, "add layer").clicked() {
        session.add_layer();
    }
    if icon_button(ui, sq(220.0), Icon::Magnet, tl.magnetic, true, "magnetic").clicked() {
        session.set_magnetic(!tl.magnetic);
    }
    icon_button(ui, sq(264.0), Icon::Hierarchy, false, true, "hierarchy");
    if icon_button(ui, sq(308.0), Icon::Keyframe, tl.keyframe_mode, true, "keyframes").clicked() {
        session.set_keyframe_mode(!tl.keyframe_mode);
    }
    let p = ui.painter().clone();
    // the text buttons sit at the right end
    let right = bar.right();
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
