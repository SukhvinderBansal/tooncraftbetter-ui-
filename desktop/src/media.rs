//! Media on the desktop's interface: Add Layer's Video, Image and Image Sequence (the system's
//! file dialogs, the Import Image alert, what went wrong) and a video row's cell. What any of it
//! means is the core's.

use egui::{Rect, Ui, pos2, vec2};
use tooncraft_core::{ImportFile, RowAddItem, Session, chrome};

use crate::ui::{UiState, c, theme};

/// The media parts of the interface's state.
#[derive(Default)]
pub struct MediaUi {
    /// The Import Image alert is open.
    image_alert: bool,
    /// A failure to tell once: its title and message.
    message: Option<(String, String)>,
}

/// Add Layer's Video, Image or Image Sequence picked; false for any other item (the core's).
pub fn add(session: &Session, state: &mut UiState, item: RowAddItem) -> bool {
    match item {
        RowAddItem::Video => import_video(session, &mut state.media),
        RowAddItem::Image => state.media.image_alert = true,
        RowAddItem::ImageSequence => import_sequence(session, &mut state.media),
        _ => return false,
    }
    true
}

/// Each frame: the Import Image alert and any failure to tell.
pub fn frame(ui: &mut Ui, session: &Session, state: &mut UiState, screen: Rect) {
    let st = &mut state.media;
    if st.image_alert {
        let text = tooncraft_core::image_add_text();
        let buttons: Vec<(&str, bool)> = text.iter().skip(1).map(|t| (t.as_str(), false)).collect();
        if let Some(i) = crate::projects::top_alert(ui, screen, text.first().map_or("", String::as_str), "", &buttons) {
            st.image_alert = false;
            // the desktop has no photo library: both take a picture file
            if i < 2 {
                import_image(session, st);
            }
        }
    }
    if let Some((title, message)) = st.message.clone()
        && crate::projects::top_alert(ui, screen, &title, &message, &[("OK", false)]).is_some()
    {
        st.message = None;
    }
}

fn picture_endings() -> Vec<String> {
    tooncraft_core::library_import_endings(true)
}

fn import_video(session: &Session, st: &mut MediaUi) {
    let endings = tooncraft_core::video_import_endings();
    let Some(path) = rfd::FileDialog::new().add_filter("Movies", &endings).pick_file() else { return };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if let Some(why) = session.import_video(name, path.to_string_lossy().into_owned()) {
        let text = tooncraft_core::video_refusal_text(why);
        st.message = Some((text.first().cloned().unwrap_or_default(), text.get(1).cloned().unwrap_or_default()));
    }
}

fn import_image(session: &Session, st: &mut MediaUi) {
    let Some(path) = rfd::FileDialog::new().add_filter("Pictures", &picture_endings()).pick_file() else { return };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ok = std::fs::read(&path).is_ok_and(|bytes| session.import_image(name, bytes));
    if !ok {
        st.message = Some(("Import Failed".to_owned(), "The picture couldn't be read.".to_owned()));
    }
}

fn import_sequence(session: &Session, st: &mut MediaUi) {
    let Some(paths) = rfd::FileDialog::new().add_filter("Pictures", &picture_endings()).pick_files() else { return };
    let files: Vec<ImportFile> = paths
        .iter()
        .filter_map(|p| {
            let name = p.file_name()?.to_string_lossy().into_owned();
            Some(ImportFile { name, bytes: std::fs::read(p).ok()? })
        })
        .collect();
    if session.import_image_sequence(files) == 0 {
        st.message = Some(("Import Failed".to_owned(), "No picture could be read.".to_owned()));
    }
}

/// A video row's one cell from `x0` to `x1` at the row whose top is `y`: a strip of the cell's
/// ground with a film's perforations along its edges, every 10 points.
pub fn video_cell(p: &egui::Painter, x0: f32, x1: f32, y: f32) {
    let h = chrome::TIMELINE_ROW;
    let span = Rect::from_min_max(pos2(x0 + 1.0, y + 1.0), pos2(x1 - 1.0, y + h - 1.0));
    p.rect_filled(span, chrome::CELL_RADIUS, c(theme().camera_cell));
    let hole = c(theme().camera_glyph).gamma_multiply(0.4);
    let mut x = span.left() + 3.0;
    while x + 4.0 < span.right() {
        for top in [span.top() + 3.0, span.bottom() - 7.0] {
            p.rect_filled(Rect::from_min_size(pos2(x, top), vec2(4.0, 4.0)), 1.0, hole);
        }
        x += 10.0;
    }
}
