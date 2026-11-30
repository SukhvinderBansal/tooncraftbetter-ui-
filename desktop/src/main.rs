//! ToonCraft on the desktop: a thin egui interface over `tooncraft-core`. The window, its GPU
//! surface and the interface's drawing are here; what the canvas is and where it shows come from
//! the core's [`Session`], as they do for the Android app.

// no console window behind the app on Windows (a debug build keeps it, for the log)
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio_ui;
mod backup;
mod bones;
mod brushes;
mod camera;
mod clip_library;
mod colour;
mod crash;
mod crop;
#[cfg(feature = "drive")]
mod drive;
mod easing;
mod effects;
mod export;
mod fallback_fonts;
mod gestures;
mod gradient;
mod guides;
mod guides_card;
mod help_pages;
mod hierarchy;
mod icons;
mod layers;
mod liquify;
mod logfile;
mod markers;
mod media;
mod mesh;
mod paths;
mod pen;
mod popovers;
mod projects;
mod properties;
mod reorder;
mod screen;
mod selection;
mod settings;
mod shape_edit;
mod slider_preview;
mod snapshot;
mod sound;
mod text;
mod timeline;
mod transform;
mod ui;
#[cfg(test)]
mod ui_tests;
mod video;
mod video_decode;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tooncraft_core::{ProjectLibrary, Session};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let snapshot = args.first().is_some_and(|a| a == "--snapshot");
    if snapshot {
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    } else {
        // the app's own runs keep their log beside the projects (a crash's last lines with it),
        // with how the run before ended and the GPU start record
        logfile::start(&app_folder().join(tooncraft_core::applog::LOG_FILE));
        tooncraft_core::applog::log_kept_in(&app_folder());
    }
    log::info!("ToonCraft {} (core {})", env!("TOONCRAFT_VERSION"), tooncraft_core::core_version());
    if snapshot {
        if let Err(e) = snapshot::run(args.get(1..).unwrap_or_default()) {
            log::error!("snapshot: {e}");
        }
        return;
    }
    #[cfg(feature = "drive")]
    drive::start();
    let event_loop = match EventLoop::new() {
        Ok(l) => l,
        Err(e) => {
            log::error!("the window's event loop couldn't be made: {e}");
            return;
        }
    };
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = App {
        wake: event_loop.create_proxy(),
        in_front: Arc::new(AtomicBool::new(true)),
        video_busy: false,
        session: None,
        library: None,
        showing_projects: false,
        projects: projects::ProjectsUi::default(),
        screen: None,
        ui: ui::UiState::default(),
        settled: false,
    };
    match event_loop.run_app(&mut app) {
        // (the next run's log can tell the app closed as it should)
        Ok(()) => tooncraft_core::applog::log_app_closed(),
        Err(e) => log::error!("the window's event loop stopped: {e}"),
    }
}

/// The app's folder: the projects, the brushes, the settings and the log are in it.
fn app_folder() -> PathBuf {
    projects_folder().parent().map(std::path::Path::to_path_buf).unwrap_or_default()
}

/// The projects' folder: in the user's application data folder.
fn projects_folder() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_DATA_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("ToonCraft").join("projects")
}

/// The brush library's folder, beside the projects.
fn brushes_folder() -> PathBuf {
    projects_folder().with_file_name("brushes")
}

/// The settings' folder, beside the brushes.
fn settings_folder() -> PathBuf {
    projects_folder().with_file_name("settings")
}

/// The palettes' folder (with the recent colours), beside the brushes.
fn palettes_folder() -> PathBuf {
    projects_folder().with_file_name("palettes")
}

/// The Fonts folder (the fonts the user imported), beside the brushes.
fn fonts_folder() -> PathBuf {
    projects_folder().with_file_name("Fonts")
}

/// The reader's languages as the system gives them (BCP 47 tags, the first preferred): Windows'
/// locale; elsewhere `LANGUAGE`'s list, else `LC_ALL`, `LC_MESSAGES` or `LANG`.
fn system_languages() -> Vec<String> {
    #[cfg(windows)]
    if let Some(tag) = windows_locale() {
        return vec![tag];
    }
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let tag = |v: &str| {
        let t = v.split(['.', '@']).next().unwrap_or_default().replace('_', "-");
        (!t.is_empty() && t != "C" && t != "POSIX").then_some(t)
    };
    if let Some(list) = var("LANGUAGE") {
        let tags: Vec<String> = list.split(':').filter_map(tag).collect();
        if !tags.is_empty() {
            return tags;
        }
    }
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| var(k).and_then(|v| tag(&v))).into_iter().collect()
}

/// The user's locale on Windows ("ja-JP").
#[cfg(windows)]
#[allow(unsafe_code)]
fn windows_locale() -> Option<String> {
    let mut name = [0u16; 85];
    // SAFETY: the buffer is LOCALE_NAME_MAX_LENGTH long; the call writes at most that, and says
    // how many characters it wrote (with the ending zero), 0 on failure
    let n = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut name) };
    let n = usize::try_from(n).ok().filter(|&n| n > 1)?;
    let tag = String::from_utf16_lossy(name.get(..n - 1)?);
    (!tag.is_empty()).then_some(tag)
}

/// Where movies are written for the system's decoder to read.
fn video_cache_folder() -> PathBuf {
    std::env::temp_dir().join("tooncraft-videos")
}

/// Saves the open project when the core's clock says (every 30 seconds, if it changed), while the
/// window is the one in front; on a thread of its own, so the window never waits for a save.
fn start_autosave(session: Arc<Session>, in_front: Arc<AtomicBool>) {
    let started = std::thread::Builder::new().name("autosave".into()).spawn(move || {
        loop {
            match session.autosave_due() {
                Some(due) if due <= 0.0 && in_front.load(Ordering::Relaxed) => {
                    if let Err(e) = session.autosave() {
                        log::error!("saving the project: {e}");
                    }
                }
                // looked at every second at most: a save made due at once (a scene opened) goes soon
                Some(due) if due > 0.0 => std::thread::sleep(Duration::from_secs_f64(due.min(1.0))),
                _ => std::thread::sleep(Duration::from_secs(1)),
            }
        }
    });
    if let Err(e) = started {
        log::error!("no autosave thread: {e}");
    }
}

/// Saves the open project (if it changed) on a thread of its own.
fn save_aside(session: &Arc<Session>) {
    let session = Arc::clone(session);
    let started = std::thread::Builder::new().name("save".into()).spawn(move || {
        if let Err(e) = session.save() {
            log::error!("saving the project: {e}");
        }
    });
    if let Err(e) = started {
        log::error!("no thread to save on: {e}");
    }
}

struct App {
    /// Wakes the app for what a pen read by the app itself did (on Wayland).
    wake: EventLoopProxy<()>,
    /// The window is the one in front (the clock's saves wait while it isn't).
    in_front: Arc<AtomicBool>,
    /// Videos' pictures were being decoded at the last frame (one more frame shows the last).
    video_busy: bool,
    /// The project open in the editor.
    session: Option<Arc<Session>>,
    library: Option<Arc<ProjectLibrary>>,
    /// The projects screen shows (else the editor).
    showing_projects: bool,
    projects: projects::ProjectsUi,
    screen: Option<screen::Screen>,
    ui: ui::UiState,
    /// The open project's first frame has been drawn and the library told.
    settled: bool,
}

impl App {
    /// Opens the project file at `path` in the editor; false (and why, on the projects screen) if
    /// it can't be read.
    fn open(&mut self, path: &str) -> bool {
        let Some(session) = &self.session else { return false };
        match session.open_project(path.to_owned()) {
            Ok(opened) => {
                log::info!("opened {} ({} scenes)", opened.name, opened.scenes);
                self.showing_projects = false;
                self.settled = false;
                self.ui = ui::UiState::default();
                // the editor comes on: its quick guide the first time
                session.editor_shown();
                true
            }
            Err(e) => {
                log::error!("opening {path}: {e}");
                self.projects.message = Some(format!("The project couldn't be opened: {e}"));
                false
            }
        }
    }

    /// Help's Share Log (the projects screen's Help card, or the editor menu's): the log saved
    /// where the person picks and shown in its folder; what to say if it couldn't be.
    fn share_log(&self) -> Option<String> {
        logfile::share(&app_folder()).err()
    }

    /// The pen's barrel button pressed (it stands in for a double tap on the pen): what Settings'
    /// Pen Button says, the colour picker shown when it says so.
    fn pen_button(&mut self) {
        let Some(session) = &self.session else { return };
        if self.showing_projects {
            return;
        }
        if session.press_pen_button() == tooncraft_core::editor::PenButtonOutcome::ShowColourPicker {
            self.ui.popover = Some(ui::Popover::Colour);
            self.ui.popover_anchor = self.ui.colour_anchor;
        }
        if let Some(screen) = self.screen.as_ref() {
            screen.window.request_redraw();
        }
    }

    /// Back to the projects screen: the project is saved and let go of first.
    fn show_projects(&mut self) {
        if let Some(session) = &self.session
            && let Err(e) = session.close_project()
        {
            // never left with changes that couldn't be saved: the editor stays
            log::error!("saving the project: {e}");
            return;
        }
        if let Some(library) = &self.library {
            library.closed();
        }
        self.showing_projects = true;
    }
}

impl ApplicationHandler for App {
    /// A pen read by the app itself (on Wayland) did something: its touches and hovering handed on
    /// as winit's would come, its lean beside them; a barrel button as the pen's button.
    fn user_event(&mut self, event_loop: &ActiveEventLoop, (): ()) {
        let Some((id, scale)) = self.screen.as_ref().map(|s| (s.window.id(), s.window.scale_factor())) else { return };
        for sample in pen::take_samples() {
            let Some(event) = pen::window_event(&sample, scale) else {
                self.pen_button();
                continue;
            };
            match sample.lean {
                Some(lean) => self.ui.pen_lean.insert(sample.id, lean),
                None => self.ui.pen_lean.remove(&sample.id),
            };
            self.window_event(event_loop, id, event);
        }
    }

    /// The loop ends: the pens stop being read before winit closes their connection.
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        pen::stop();
    }

    /// A frame asked for later (the text caret's next blink) is due.
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } = cause {
            event_loop.set_control_flow(ControlFlow::Wait);
            if let Some(screen) = self.screen.as_ref() {
                screen.window.request_redraw();
            }
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.screen.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("ToonCraft")
            .with_window_icon(blank_icon())
            .with_inner_size(LogicalSize::new(1440.0, 900.0))
            .with_min_inner_size(LogicalSize::new(
                tooncraft_core::interface_size::LEAST_ROOM_LONG,
                tooncraft_core::interface_size::LEAST_ROOM_SHORT,
            ));
        let window = match event_loop.create_window(attributes) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                log::error!("the window couldn't be opened: {e}");
                event_loop.exit();
                return;
            }
        };
        // the computer, at the top of the log (the screen the window is on)
        tooncraft_core::applog::log_device(logfile::device_facts(&window));
        // a pen winit doesn't read (on Wayland), read by the app itself
        pen::watch(&window, self.wake.clone());
        let library = ProjectLibrary::new(projects_folder().to_string_lossy().into_owned());
        let session = Session::new();
        session.set_brush_folder(brushes_folder().to_string_lossy().into_owned());
        session.set_palette_folder(palettes_folder().to_string_lossy().into_owned());
        session.set_settings_folder(settings_folder().to_string_lossy().into_owned());
        // the fonts text layers can name: those imported, then the system's (only their names
        // are read now), before a project is opened
        session.set_font_folder(fonts_folder().to_string_lossy().into_owned());
        session.set_languages(system_languages());
        session.use_system_fonts();
        session.set_video_decoder(
            Arc::new(video_decode::Decoder::default()),
            video_cache_folder().to_string_lossy().into_owned(),
        );
        start_autosave(Arc::clone(&session), Arc::clone(&self.in_front));
        self.session = Some(Arc::clone(&session));
        // a project named on the command line (or a PSD, opened with the app: taken in as a new
        // project), else the one open when the app last closed, else the projects screen
        let named = std::env::args()
            .skip_while(|a| a != "--open")
            .nth(1)
            .or_else(|| std::env::args().skip(1).find(|a| !a.starts_with("--") && std::path::Path::new(a).is_file()));
        // (a PSD goes in under the projects screen's progress sheet, its project opened after)
        self.projects.session = Some(Arc::clone(&session));
        let mut importing = false;
        let named = named.and_then(|path| {
            let p = std::path::PathBuf::from(&path);
            let ending = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if !tooncraft_core::psd_import::PSD_ENDINGS.contains(&ending.as_str()) {
                return Some(path);
            }
            importing = projects::start_import(&library, &mut self.projects, &[p]);
            None
        });
        let first = if importing { None } else { named.or_else(|| library.reopen()) };
        // the project open last time froze or crashed the app as it opened: said on the screen
        if let Some(told) = library.reopen_notice() {
            self.projects.message = Some(told);
        }
        self.library = Some(library);
        self.showing_projects = !first.is_some_and(|path| self.open(&path));
        match screen::Screen::new(window, &event_loop.owned_display_handle()) {
            Ok(screen) => {
                screen.window.request_redraw();
                self.screen = Some(screen);
            }
            Err(e) => {
                log::error!("no GPU for the window: {e}");
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(screen) = self.screen.as_mut() else { return };
        let before = screen.egui.egui_input().events.len();
        let response = screen.egui.on_window_event(&screen.window, &event);
        // when each pointer event came (egui hands a frame's events over at the frame's time)
        let came = std::time::Instant::now();
        for e in screen.egui.egui_input().events.get(before..).unwrap_or_default() {
            self.ui.pointer_came(e, came);
        }
        // a release egui may leave out (the pointer gone from the window): the canvas's stroke ends
        if let WindowEvent::MouseInput {
            state: winit::event::ElementState::Released,
            button: winit::event::MouseButton::Left,
            ..
        } = &event
        {
            self.ui.mouse_releases += 1;
        }
        // egui hands on a pen's pressure but not its lean: kept here where the system gives it (a
        // pen the app reads itself has its lean set with its samples)
        if let WindowEvent::Touch(t) = &event
            && !pen::reads(t.id)
        {
            if let Some(winit::event::Force::Calibrated { altitude_angle: Some(a), .. }) = t.force {
                self.ui.pen_lean.insert(t.id, ((std::f64::consts::FRAC_PI_2 - a) as f32, 0.0));
            } else {
                self.ui.pen_lean.remove(&t.id);
            }
        }
        match event {
            WindowEvent::CloseRequested => {
                // the project open is saved, to open again next time
                if let Some(session) = &self.session
                    && let Err(e) = session.save()
                {
                    log::error!("saving the project: {e}");
                }
                event_loop.exit();
            }
            WindowEvent::Focused(front) => {
                self.in_front.store(front, Ordering::Relaxed);
                // no longer in front: the project is saved, as when the app goes
                if !front && let Some(session) = &self.session {
                    save_aside(session);
                }
            }
            WindowEvent::Resized(size) => {
                screen.resize(size.width, size.height);
                screen.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                let Some(session) = self.session.clone() else { return };
                if self.showing_projects {
                    let Some(library) = self.library.clone() else { return };
                    let mut picked = None;
                    self.projects.session = Some(Arc::clone(&session));
                    screen.frame(&session, false, |ui| {
                        ui::projects_keys(ui, &session);
                        picked = projects::show(ui, &library, &mut self.projects);
                    });
                    self.ui.frame_ends();
                    // a frame asked for later (fonts being read for a project's name): woken then
                    if let Some(after) = screen.repaint_after {
                        event_loop.set_control_flow(ControlFlow::WaitUntil(std::time::Instant::now() + after));
                    }
                    #[cfg(feature = "drive")]
                    if drive::active() {
                        event_loop.set_control_flow(ControlFlow::WaitUntil(
                            std::time::Instant::now() + std::time::Duration::from_millis(16),
                        ));
                    }
                    if std::mem::take(&mut self.projects.share_log) {
                        self.projects.message = self.share_log();
                        if let Some(screen) = self.screen.as_ref() {
                            screen.window.request_redraw();
                        }
                    }
                    if let Some(path) = picked
                        && self.open(&path)
                        && let Some(screen) = self.screen.as_ref()
                    {
                        screen.window.request_redraw();
                    }
                    return;
                }
                // playback steps on every frame it shows, and so do a Liquify stroke (which goes on
                // while the pen rests) and the canvas gliding after a two-finger gesture
                let liquifying = session.wants_frames();
                if session.is_playing() || liquifying {
                    session.tick();
                }
                let before = session.revision();
                // the text tool's edit menu offers Paste while the clipboard holds text
                let menu_open = session.text_gizmo(true).is_some_and(|g| !g.menu.is_empty());
                self.ui.clipboard =
                    if menu_open { screen.egui.clipboard_text().filter(|t| !t.is_empty()) } else { None };
                self.ui.frame_begins(std::time::Instant::now());
                screen.frame(&session, true, |ui| ui::editor(ui, &session, &mut self.ui));
                self.ui.frame_ends();
                // the project's first frame drawn: its open is over (the next run may open it again)
                if !self.settled && session.project_shown() {
                    self.settled = true;
                    if let Some(library) = &self.library {
                        library.settled();
                    }
                }
                // releases are the canvas's to count in the frame they came before
                self.ui.mouse_releases = 0;
                // a frame asked for later: woken then
                #[cfg(feature = "drive")]
                if drive::active() {
                    screen.repaint_after = Some(std::time::Duration::from_millis(16));
                }
                if let Some(after) = screen.repaint_after {
                    event_loop.set_control_flow(ControlFlow::WaitUntil(std::time::Instant::now() + after));
                }
                // the selection's hatching keeps moving
                // videos' pictures being decoded: drawn again until the last one shows
                let busy = session.videos_busy();
                let videos = busy || std::mem::replace(&mut self.video_busy, busy);
                if session.is_playing()
                    || liquifying
                    || session.revision() != before
                    || session.has_selection()
                    || videos
                {
                    screen.window.request_redraw();
                }
                if std::mem::take(&mut self.ui.share_log) {
                    self.ui.log_trouble = self.share_log();
                    if let Some(screen) = self.screen.as_ref() {
                        screen.window.request_redraw();
                    }
                }
                if std::mem::take(&mut self.ui.to_projects) {
                    self.show_projects();
                    if let Some(screen) = self.screen.as_ref() {
                        screen.window.request_redraw();
                    }
                }
            }
            _ => {
                if response.repaint {
                    screen.window.request_redraw();
                }
            }
        }
    }
}

/// The window's icon for now: a plain black square, until the app has its own.
fn blank_icon() -> Option<winit::window::Icon> {
    const SIDE: u32 = 32;
    let pixels = [0u8, 0, 0, 255].repeat((SIDE * SIDE) as usize);
    winit::window::Icon::from_rgba(pixels, SIDE, SIDE).ok()
}
