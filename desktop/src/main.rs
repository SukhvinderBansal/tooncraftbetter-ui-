//! ToonCraft on the desktop: a thin egui interface over `tooncraft-core`. The window, its GPU
//! surface and the interface's drawing are here; what the canvas is and where it shows come from
//! the core's [`Session`], as they do for the Android app.

// no console window behind the app on Windows (a debug build keeps it, for the log)
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod colour;
mod icons;
mod layers;
mod popovers;
mod properties;
mod screen;
mod snapshot;
mod timeline;
mod ui;

use std::sync::Arc;

use tooncraft_core::Session;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    log::info!("ToonCraft {} (core {})", env!("TOONCRAFT_VERSION"), tooncraft_core::core_version());
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--snapshot") {
        if let Err(e) = snapshot::run(args.get(1..).unwrap_or_default()) {
            log::error!("snapshot: {e}");
        }
        return;
    }
    let event_loop = match EventLoop::new() {
        Ok(l) => l,
        Err(e) => {
            log::error!("the window's event loop couldn't be made: {e}");
            return;
        }
    };
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = App { session: None, screen: None, ui: ui::UiState::default() };
    if let Err(e) = event_loop.run_app(&mut app) {
        log::error!("the window's event loop stopped: {e}");
    }
}

struct App {
    /// The project open.
    session: Option<Arc<Session>>,
    screen: Option<screen::Screen>,
    ui: ui::UiState,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.screen.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("ToonCraft")
            .with_inner_size(LogicalSize::new(1440.0, 900.0))
            .with_min_inner_size(LogicalSize::new(640.0, 480.0));
        let window = match event_loop.create_window(attributes) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                log::error!("the window couldn't be opened: {e}");
                event_loop.exit();
                return;
            }
        };
        self.session = Some(Session::new());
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
        let response = screen.egui.on_window_event(&screen.window, &event);
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                screen.resize(size.width, size.height);
                screen.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Some(session) = &self.session {
                    // playback steps on every frame it shows
                    if session.is_playing() {
                        session.tick();
                    }
                    let before = session.revision();
                    screen.frame(session, &mut self.ui);
                    if session.is_playing() || session.revision() != before {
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
