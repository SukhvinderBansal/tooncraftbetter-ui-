//! The session both ToonCraft apps drive. All app logic lives here (state, commands, touch and pen
//! handling), over `tooncraft-engine` and `tooncraft-gpu`. The two interfaces are thin native
//! shells over it: the Android app (Kotlin / Jetpack Compose) reaches it through UniFFI's Kotlin
//! bindings, and the desktop app (egui) calls it directly. They draw what it says and hand it
//! input; only interface and OS services (windows, files, the pen's events, sharing) stay native.

uniffi::setup_scaffolding!();

use std::sync::Arc;

use parking_lot::Mutex;

/// A canvas's size in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CanvasSize {
    pub width: u32,
    pub height: u32,
}

/// Where the canvas shows in a view: its top-left corner and its size, in the view's units.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct CanvasPlacement {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// One artwork open in an app: its canvas, and where it shows.
#[derive(Debug, uniffi::Object)]
pub struct Session {
    size: Mutex<CanvasSize>,
}

#[uniffi::export]
impl Session {
    /// A session with a canvas of `width` by `height` pixels (at least one each way).
    #[uniffi::constructor]
    pub fn new(width: u32, height: u32) -> Arc<Self> {
        #[cfg(target_os = "android")]
        android_logger::init_once(android_logger::Config::default().with_tag("tooncraft"));
        let size = CanvasSize { width: width.max(1), height: height.max(1) };
        log::info!("session with a {}×{} canvas", size.width, size.height);
        Arc::new(Session { size: Mutex::new(size) })
    }

    /// The canvas's size in pixels.
    pub fn canvas_size(&self) -> CanvasSize {
        *self.size.lock()
    }

    /// Gives the canvas a new size (at least one pixel each way).
    pub fn set_canvas_size(&self, width: u32, height: u32) {
        *self.size.lock() = CanvasSize { width: width.max(1), height: height.max(1) };
    }

    /// Where the whole canvas fits in a view of `width` by `height`, as large as it can be and
    /// centred. A view of no size (or not a number) shows it nowhere.
    pub fn placement_in(&self, width: f32, height: f32) -> CanvasPlacement {
        let size = self.canvas_size();
        let (view_w, view_h) = (width.max(0.0), height.max(0.0));
        let scale = (view_w / size.width as f32).min(view_h / size.height as f32);
        let (w, h) = (size.width as f32 * scale, size.height as f32 * scale);
        CanvasPlacement { x: (view_w - w) / 2.0, y: (view_h - h) / 2.0, width: w, height: h }
    }
}

/// The core's version, as both apps show it.
#[uniffi::export]
pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_fits_the_canvas_whole_and_centred() {
        let session = Session::new(1000, 500);
        // a taller view: the width fills, the canvas centred up and down
        let p = session.placement_in(200.0, 300.0);
        assert_eq!(p, CanvasPlacement { x: 0.0, y: 100.0, width: 200.0, height: 100.0 });
        // a wider view: the height fills
        let p = session.placement_in(800.0, 100.0);
        assert_eq!(p, CanvasPlacement { x: 300.0, y: 0.0, width: 200.0, height: 100.0 });
    }

    #[test]
    fn placement_in_a_view_of_no_size_is_empty() {
        let session = Session::new(1000, 500);
        for (w, h) in [(0.0, 0.0), (-5.0, 10.0), (f32::NAN, 10.0)] {
            let p = session.placement_in(w, h);
            assert!(p.width == 0.0 && p.height == 0.0, "{w}×{h} gave {p:?}");
        }
    }

    #[test]
    fn a_canvas_is_never_smaller_than_a_pixel() {
        let session = Session::new(0, 0);
        assert_eq!(session.canvas_size(), CanvasSize { width: 1, height: 1 });
        session.set_canvas_size(640, 0);
        assert_eq!(session.canvas_size(), CanvasSize { width: 640, height: 1 });
    }
}
