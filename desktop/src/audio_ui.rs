//! Sound on the desktop's interface: the Add Audio alert and its imports, the Audio Recording
//! sheet, sound rows' cells (their waveforms) and the Properties panel's Audio card, and keeping
//! the speakers and the microphone running while they are needed. What any of it means is the
//! core's.

use std::sync::mpsc;

use egui::{Align2, Color32, FontId, Rect, Sense, Ui, pos2, vec2};
use tooncraft_core::{RecordingStage, Session, SoundAddItem, chrome};

use crate::ui::{UiState, c, theme};

/// The microphone's samples as they come: 16-bit little-endian, their rate and channels.
type MicSamples = (Vec<u8>, u32, u16);

/// The sound parts of the interface's state.
#[derive(Default)]
pub struct SoundUi {
    output: Option<crate::sound::Output>,
    /// The microphone, its samples coming to the interface's thread.
    input: Option<(crate::sound::Input, mpsc::Receiver<MicSamples>)>,
    /// The output couldn't be started (tried once a run); no microphone is to be opened.
    output_failed: bool,
    no_microphone: bool,
    /// The Add Audio alert is open.
    pub add_alert: bool,
    /// A failure to tell once.
    message: Option<String>,
}

impl SoundUi {
    /// Opens no sound device (the snapshot).
    pub fn quiet(&mut self) {
        self.output_failed = true;
        self.no_microphone = true;
    }
}

/// Each frame: the speakers while the scene has sound, the microphone while recording, the alert
/// and the sheet.
pub fn frame(ui: &mut Ui, session: &Session, state: &mut UiState, screen: Rect) {
    let st = &mut state.sound;
    if st.output.is_none() && !st.output_failed && session.has_sound() {
        match crate::sound::Output::start(session.sound_out()) {
            Ok(o) => st.output = Some(o),
            Err(e) => {
                log::warn!("no sound output: {e}");
                st.output_failed = true;
            }
        }
    }
    if st.add_alert {
        let items = tooncraft_core::sound_add_menu();
        let mut buttons: Vec<(String, bool)> =
            items.iter().map(|i| (tooncraft_core::sound_add_label(*i), false)).collect();
        buttons.push(("Cancel".to_owned(), false));
        let refs: Vec<(&str, bool)> = buttons.iter().map(|(t, d)| (t.as_str(), *d)).collect();
        if let Some(i) = crate::projects::top_alert(ui, screen, &tooncraft_core::sound_add_title(), "", &refs) {
            st.add_alert = false;
            match items.get(i) {
                Some(SoundAddItem::Record) => session.recording_open(),
                Some(SoundAddItem::ImportFiles) => import(session, st, false),
                Some(SoundAddItem::ImportPhotos) => import(session, st, true),
                None => {}
            }
        }
    }
    if let Some(m) = st.message.clone()
        && crate::projects::top_alert(ui, screen, "Audio", &m, &[("OK", false)]).is_some()
    {
        st.message = None;
    }
    recording_sheet(ui, session, state, screen);
}

/// Import from Files (sounds and movies) or from Photos (movies: their sound).
fn import(session: &Session, st: &mut SoundUi, movies_only: bool) {
    let sounds = ["wav", "aif", "aiff", "mp3", "m4a", "aac", "flac"];
    let movies = ["mov", "mp4", "m4v"];
    let mut dialog = rfd::FileDialog::new();
    dialog = if movies_only {
        dialog.add_filter("Movies", &movies)
    } else {
        dialog.add_filter("Sounds and movies", &[&sounds[..], &movies[..]].concat())
    };
    let Some(path) = dialog.pick_file() else { return };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => {
            st.message = Some(e.to_string());
            return;
        }
    };
    // WAV and AIFF the core reads; anything else the system decodes first
    let decoded = if session.sound_needs_decoding(&name, bytes.clone()) || !session.is_sound_file(&name) {
        match crate::sound::decode(&path) {
            Ok(d) => Some(d),
            Err(e) => {
                st.message = Some(format!("The sound couldn't be read: {e}"));
                return;
            }
        }
    } else {
        None
    };
    if !session.import_sound(name, bytes, decoded) {
        st.message = Some("The sound couldn't be read.".to_owned());
    }
}

/// The Audio Recording sheet, while open: the title, the name, the two meters and the red button.
fn recording_sheet(ui: &mut Ui, session: &Session, state: &mut UiState, screen: Rect) {
    let st = &mut state.sound;
    let Some(view) = session.recording_view() else {
        st.input = None;
        return;
    };
    // the microphone: asked for as the sheet opens (the system asks the user where it must)
    if view.stage == RecordingStage::WaitingForPermission && !st.no_microphone {
        let (tx, rx) = mpsc::channel();
        match crate::sound::Input::start(tx) {
            Ok(i) => {
                st.input = Some((i, rx));
                session.recording_permission(true);
            }
            Err(e) => {
                log::warn!("no microphone: {e}");
                session.recording_permission(false);
            }
        }
    }
    if let Some((_, rx)) = &st.input {
        for (bytes, rate, channels) in rx.try_iter() {
            session.recording_push(bytes, rate, channels);
        }
    }
    if view.stage == RecordingStage::Denied {
        let text = tooncraft_core::recording_denied_text();
        let (title, message) = (text.first().cloned().unwrap_or_default(), text.get(1).cloned().unwrap_or_default());
        if crate::projects::top_alert(ui, screen, &title, &message, &[("OK", false)]).is_some() {
            session.recording_close();
        }
        return;
    }
    let z = tooncraft_core::recording_sizes();
    let layer = egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("recording sheet"));
    let p = ui.ctx().layer_painter(layer);
    p.rect_filled(screen, 0, crate::ui::shade(theme().dim));
    let sheet = Rect::from_center_size(screen.center(), vec2(z.width, z.height));
    let area =
        egui::Area::new(ui.scope_id().with("recording sink")).order(egui::Order::Foreground).fixed_pos(screen.min);
    let outside = area.show(ui.ctx(), |ui| ui.allocate_rect(screen, Sense::click())).inner;
    // a tap beside the sheet puts it away (what was recorded goes)
    if outside.clicked() && outside.interact_pointer_pos().is_some_and(|at| !sheet.contains(at)) {
        session.recording_close();
        return;
    }
    p.rect_filled(sheet, z.corner, c(theme().background3));
    p.text(
        pos2(sheet.left() + z.title_inset, sheet.top() + z.title_top + z.title_height / 2.0),
        Align2::LEFT_CENTER,
        tooncraft_core::recording_title(),
        FontId::proportional(z.title_size),
        c(theme().foreground),
    );
    let inner = Rect::from_min_max(
        pos2(sheet.left() + z.stack_side, sheet.top() + z.stack_top),
        pos2(sheet.right() - z.stack_side, sheet.bottom() - z.stack_bottom),
    );
    // the name, the meters and the button, spaced evenly down the stack
    let used = z.name_height + z.meters_height + z.button;
    let gap = ((inner.height() - used) / 2.0).max(0.0);
    let name = Rect::from_min_size(inner.min, vec2(inner.width(), z.name_height));
    let meters = Rect::from_min_size(pos2(inner.left(), name.bottom() + gap), vec2(inner.width(), z.meters_height));
    let button = Rect::from_center_size(
        pos2(inner.center().x, meters.bottom() + gap + z.button / 2.0),
        vec2(z.button, z.button),
    );
    let area =
        egui::Area::new(ui.scope_id().with("recording sheet ui")).order(egui::Order::Foreground).fixed_pos(sheet.min);
    area.show(ui.ctx(), |ui| {
        if view.name_editable {
            let mut text = view.name.clone();
            let edit = egui::TextEdit::singleline(&mut text)
                .align(egui::Align2::CENTER_CENTER)
                .font(FontId::proportional(z.name_size))
                .frame(egui::Frame::NONE);
            if ui.put(name, edit).changed() {
                session.set_recording_name(text);
            }
        } else {
            p.text(
                name.center(),
                Align2::CENTER_CENTER,
                &view.name,
                FontId::proportional(z.name_size),
                c(theme().foreground),
            );
        }
        meter(&p, Rect::from_min_size(meters.min, vec2(meters.width(), z.meter_height)), view.left);
        meter(&p, Rect::from_min_max(pos2(meters.left(), meters.bottom() - z.meter_height), meters.max), view.right);
        let fill = Color32::from_rgba_unmultiplied(0xF4, 0x67, 0x67, if view.button_enabled { 255 } else { 90 });
        p.circle_filled(button.center(), z.button / 2.0, fill);
        let icon = if view.recording { crate::icons::Icon::Stop } else { crate::icons::Icon::Microphone };
        crate::icons::draw_on(&p, button.shrink(5.0), icon, Color32::WHITE, fill);
        if view.button_enabled && ui.interact(button, ui.scope_id().with("record button"), Sense::click()).clicked() {
            if view.recording {
                session.recording_stop();
            } else {
                session.recording_start();
            }
        }
    });
}

/// A level meter: 64 cells, each a bar half its width, lit up to `lit`, the rest faint.
fn meter(p: &egui::Painter, r: Rect, lit: u32) {
    let n = 64u32;
    let w = r.width() / n as f32;
    for i in 0..n {
        let rgb = tooncraft_core::meter_colour(i);
        let alpha = if i < lit { 255 } else { 51 };
        let colour = Color32::from_rgba_unmultiplied((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, alpha);
        let bar =
            Rect::from_center_size(pos2(r.left() + w * (i as f32 + 0.5), r.center().y), vec2(w / 2.0, r.height()));
        p.rect_filled(bar, w * 0.25, colour);
    }
}

/// A sound row's cell from `at`, `width` wide: the cell's colour and the waveform's bars (one a
/// point) over its height less 2-point margins.
pub fn sound_cell(session: &Session, p: &egui::Painter, id: u64, at: egui::Pos2, width: f32, cull: Rect) {
    let whole = Rect::from_min_size(at, vec2(width, chrome::TIMELINE_ROW));
    if whole.right() < cull.left() || whole.left() > cull.right() {
        return;
    }
    p.rect_filled(whole, chrome::CELL_RADIUS, c(theme().sound_cell));
    let columns = width.max(1.0) as u32;
    let bars = session.cell_wave(id, columns);
    let tall = whole.height() - 4.0;
    let colour = c(theme().sound_wave);
    for (k, h) in bars.iter().enumerate() {
        let x = whole.left() + k as f32;
        if x < cull.left() || x > cull.right() || *h <= 0.0 {
            continue;
        }
        let bar = Rect::from_center_size(pos2(x + 0.5, whole.center().y), vec2(1.0, (h * tall).max(1.0)));
        p.rect_filled(bar, 0, colour);
    }
}

/// The Properties panel's Audio card from `top`: Volume (−30 "Muted" … +10 dB) and Offset (frames).
/// Its bottom.
pub fn card(ui: &mut Ui, session: &Session, left: f32, top: f32, w: f32) -> Option<f32> {
    let card = session.sound_card()?;
    let r = Rect::from_min_size(pos2(left, top), vec2(w, 40.0 + 63.0 * 2.0));
    let p = ui.painter().clone();
    p.rect_filled(r, 10, c(theme().card));
    p.text(r.min + vec2(15.0, 13.0), Align2::LEFT_TOP, "Audio", FontId::proportional(16.3), c(theme().card_title));
    let span = card.volume_max - card.volume_min;
    let volume = Rect::from_min_size(pos2(r.left(), r.top() + 40.0), vec2(w, 63.0));
    let at = (card.volume - card.volume_min) / span;
    if let Some(v) = slider(ui, &p, volume, "Volume", &card.volume_label, at, "sound volume") {
        session.set_sound_volume(card.volume_min + v * span);
    }
    let offset = Rect::from_min_size(pos2(r.left(), volume.bottom()), vec2(w, 63.0));
    let most = card.offset_max.max(1) as f32;
    if let Some(v) =
        slider(ui, &p, offset, "Offset", &card.offset.to_string(), card.offset as f32 / most, "sound offset")
    {
        session.set_sound_offset(v * most);
    }
    Some(r.bottom())
}

/// A slider row: its label and value, the track under them. A new position (0..1) when moved.
fn slider(ui: &mut Ui, p: &egui::Painter, r: Rect, label: &str, value: &str, at: f32, id: &str) -> Option<f32> {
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
        value,
        FontId::proportional(15.0),
        c(theme().foreground),
    );
    let track = Rect::from_min_max(pos2(r.left() + 15.0, r.top() + 38.0), pos2(r.right() - 15.0, r.top() + 42.0));
    let response = ui.interact(track.expand2(vec2(6.0, 12.0)), ui.scope_id().with(id), Sense::click_and_drag());
    let mut out = None;
    if (response.dragged() || response.clicked())
        && let Some(pt) = response.interact_pointer_pos()
    {
        out = Some(((pt.x - track.left()) / track.width()).clamp(0.0, 1.0));
    }
    let v = out.unwrap_or(at).clamp(0.0, 1.0);
    let x = track.left() + track.width() * v;
    p.rect_filled(track, 2, c(theme().card_track));
    p.rect_filled(Rect::from_min_max(track.min, pos2(x, track.bottom())), 2, c(theme().slider_fill));
    p.circle_filled(pos2(x, track.center().y), 6.0, c(theme().slider_fill));
    out
}
