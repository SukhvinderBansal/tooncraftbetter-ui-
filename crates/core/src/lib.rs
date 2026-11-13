//! The session both ToonCraft apps drive. All app logic lives here (state, commands, touch and pen
//! handling), over `tooncraft-engine` and `tooncraft-gpu`. The two interfaces are thin native
//! shells over it: the Android app (Kotlin / Jetpack Compose) reaches it through UniFFI's Kotlin
//! bindings, and the desktop app (egui) calls it directly. They draw what it says and hand it
//! input; only interface and OS services (windows, files, the pen's events, sharing) stay native.
//!
//! On Android the session draws the canvas itself, on a render thread of its own, into the window
//! Kotlin hands over (`attach_window`); the desktop app draws it with its own device through
//! [`Session::render`].

uniffi::setup_scaffolding!();

pub mod chrome;
pub mod editor;
pub mod icons;
pub mod touch;

#[cfg(target_os = "android")]
mod render;
#[cfg(target_os = "android")]
mod window;

use std::sync::Arc;
use std::time::Instant;

use parking_lot::{Condvar, Mutex};
use tooncraft_engine::colour::Rgba;
use tooncraft_engine::geom::Vec2;
use tooncraft_engine::project::{DEFAULT_FPS, DEFAULT_SIZE, Project};
use tooncraft_gpu::{Renderer, wgpu};

pub use editor::{CellInfo, DrawingLayerInfo, Editor, RowInfo, TimelineInfo, Tool, Viewport};
pub use tooncraft_gpu as gpu;
pub use touch::{GestureSettings, Phase, PointerEvent, PointerKind, TouchOutcome};

/// A canvas's size in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CanvasSize {
    pub width: u32,
    pub height: u32,
}

/// The size and strength sliders and the colour of the tool in hand.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct ToolState {
    pub tool: Tool,
    /// 0..1 along the slider, and the size it gives in pixels.
    pub size: f32,
    pub size_px: f32,
    pub strength: f32,
    /// `0xRRGGBB`.
    pub colour: u32,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// A small picture: premultiplied RGBA, row by row.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// What the menu of a drawing layer offers, in its groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum LayerAction {
    Rename,
    Lock,
    Unlock,
    Copy,
    Duplicate,
    SetAsFillReference,
    Clear,
    Delete,
    ToggleMask,
    Rasterize,
    MergeDown,
    MergeAllVisible,
}

/// The layer menu's groups for a layer that is `locked` or not.
#[uniffi::export]
pub fn layer_actions(locked: bool) -> Vec<Vec<LayerAction>> {
    use LayerAction as A;
    vec![
        vec![A::Rename, if locked { A::Unlock } else { A::Lock }, A::Copy, A::Duplicate],
        vec![A::SetAsFillReference],
        vec![A::Clear, A::Delete],
        vec![A::ToggleMask],
        vec![A::Rasterize, A::MergeDown, A::MergeAllVisible],
    ]
}

/// What a layer action reads as in the menu.
#[uniffi::export]
pub fn layer_action_label(action: LayerAction) -> String {
    match action {
        LayerAction::Rename => "Rename",
        LayerAction::Lock => "Lock",
        LayerAction::Unlock => "Unlock",
        LayerAction::Copy => "Copy",
        LayerAction::Duplicate => "Duplicate",
        LayerAction::SetAsFillReference => "Set as Fill Reference",
        LayerAction::Clear => "Clear",
        LayerAction::Delete => "Delete",
        LayerAction::ToggleMask => "Toggle Mask",
        LayerAction::Rasterize => "Rasterize",
        LayerAction::MergeDown => "Merge Down",
        LayerAction::MergeAllVisible => "Merge All Visible",
    }
    .to_owned()
}

/// Why the session couldn't do something with a window.
#[derive(Debug, uniffi::Error)]
pub enum SessionError {
    Window { reason: String },
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SessionError::Window { reason } => write!(f, "window: {reason}"),
        }
    }
}

pub(crate) struct State {
    pub(crate) editor: Editor,
    touches: touch::Touches,
    /// The window drawn into (Android), in pixels.
    pub(crate) window_size: (u32, u32),
    pub(crate) reconfigure: bool,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) stop: bool,
    /// The revision last drawn into the window.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) drawn: u64,
}

pub(crate) struct Shared {
    pub(crate) state: Mutex<State>,
    pub(crate) wake: Condvar,
    started: Instant,
}

impl Shared {
    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }
}

/// One project open in an app.
#[derive(uniffi::Object)]
pub struct Session {
    shared: Arc<Shared>,
    #[cfg(target_os = "android")]
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session").finish_non_exhaustive()
    }
}

impl Session {
    fn with<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        let mut st = self.shared.state.lock();
        let out = f(&mut st);
        self.shared.wake.notify_all();
        out
    }

    fn edit<T>(&self, f: impl FnOnce(&mut Editor) -> T) -> T {
        self.with(|st| f(&mut st.editor))
    }

    /// Draws the canvas into `target` (`size` pixels) with `renderer`, over the surround colour;
    /// the commands are returned to be submitted before the interface drawn over them.
    pub fn render(
        &self,
        renderer: &mut Renderer,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        size: (u32, u32),
    ) -> wgpu::CommandBuffer {
        let st = self.shared.state.lock();
        draw(&st.editor, renderer, device, queue, target, size)
    }
}

/// Draws the editor's frame through its view.
pub(crate) fn draw(
    editor: &Editor,
    renderer: &mut Renderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    target: &wgpu::TextureView,
    size: (u32, u32),
) -> wgpu::CommandBuffer {
    let frame = editor.render_frame();
    let m = editor.view().to_screen();
    let surround = Rgba::from_rgb_hex(chrome::DARK.background0);
    renderer.render(
        device,
        queue,
        &frame,
        target,
        size,
        [m.a, m.b, m.c, m.d, m.e, m.f],
        [surround.r, surround.g, surround.b, 1.0],
    )
}

#[uniffi::export]
impl Session {
    /// A session on a new project: "Unnamed", 1920 × 1080 at 24 fps.
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Session::with_canvas(DEFAULT_SIZE.0, DEFAULT_SIZE.1, DEFAULT_FPS)
    }

    /// A session on a new project of `width` × `height` pixels at `fps`.
    #[uniffi::constructor]
    pub fn with_canvas(width: u32, height: u32, fps: u32) -> Arc<Self> {
        #[cfg(target_os = "android")]
        android_logger::init_once(android_logger::Config::default().with_tag("tooncraft"));
        let project = Project::new("Unnamed", width, height, fps);
        log::info!("session on a {}×{} project at {} fps", project.width, project.height, fps);
        let state = State {
            editor: Editor::new(project),
            touches: touch::Touches::default(),
            window_size: (1, 1),
            reconfigure: true,
            stop: false,
            drawn: 0,
        };
        Arc::new(Session {
            shared: Arc::new(Shared { state: Mutex::new(state), wake: Condvar::new(), started: Instant::now() }),
            #[cfg(target_os = "android")]
            thread: std::sync::Mutex::new(None),
        })
    }

    pub fn canvas_size(&self) -> CanvasSize {
        self.edit(|e| {
            let (width, height) = e.canvas_size();
            CanvasSize { width, height }
        })
    }

    /// Changes whenever anything shown changes.
    pub fn revision(&self) -> u64 {
        self.edit(|e| e.revision())
    }

    // ---- the screen ----

    /// The screen the canvas shows on, in screen units, `density` screen units per interface
    /// unit, the bars covering `left`, `top`, `right` and `bottom`.
    pub fn set_viewport(&self, width: f32, height: f32, density: f32, left: f32, top: f32, right: f32, bottom: f32) {
        self.edit(|e| e.set_viewport(Viewport { width, height, density, insets: [left, top, right, bottom] }));
    }

    /// The canvas-to-screen map `[a, b, c, d, e, f]`: `(a·x + c·y + e, b·x + d·y + f)`.
    pub fn view_map(&self) -> Vec<f32> {
        self.edit(|e| {
            let m = e.view().to_screen();
            vec![m.a, m.b, m.c, m.d, m.e, m.f]
        })
    }

    /// Fits the whole canvas on the screen again.
    pub fn fit(&self) {
        self.edit(Editor::fit);
    }

    /// Moves, zooms and turns the canvas: by `scale` and `rotation` (radians) round `pivot`, then
    /// along by `pan` (screen units). For the mouse's wheel and drags on the desktop.
    pub fn move_view(&self, pivot_x: f32, pivot_y: f32, pan_x: f32, pan_y: f32, scale: f32, rotation: f32) {
        self.edit(|e| e.gesture(Vec2::new(pivot_x, pivot_y), Vec2::new(pan_x, pan_y), scale, rotation));
    }

    /// A pointer event on the canvas; returns what it did beyond drawing and moving the canvas.
    pub fn pointer(&self, event: PointerEvent) -> Option<TouchOutcome> {
        self.with(|st| st.touches.handle(&mut st.editor, event))
    }

    /// A pointer event stamped with the session's clock.
    pub fn pointer_now(
        &self,
        id: u64,
        phase: Phase,
        kind: PointerKind,
        x: f32,
        y: f32,
        pressure: f32,
        radius: f32,
    ) -> Option<TouchOutcome> {
        let time = self.shared.now();
        self.pointer(PointerEvent { id, phase, kind, x, y, pressure, radius, time })
    }

    pub fn set_gesture_settings(&self, settings: GestureSettings) {
        self.with(|st| st.touches.settings = settings);
    }

    // ---- tools ----

    pub fn tool_state(&self) -> ToolState {
        self.edit(|e| {
            let b = e.brush();
            ToolState {
                tool: e.tool(),
                size: b.size,
                size_px: b.size_px(),
                strength: b.strength,
                colour: e.colour().rgb_hex(),
                can_undo: e.can_undo(),
                can_redo: e.can_redo(),
            }
        })
    }

    /// Picks `tool`; true when it was already in hand (a second tap opens its options).
    pub fn tap_tool(&self, tool: Tool) -> bool {
        self.edit(|e| e.tap_tool(tool))
    }

    pub fn set_brush_size(&self, slider: f32) {
        self.edit(|e| e.set_brush_size(slider));
    }

    pub fn set_brush_strength(&self, slider: f32) {
        self.edit(|e| e.set_brush_strength(slider));
    }

    /// The colour, `0xRRGGBB`.
    pub fn set_colour(&self, rgb: u32) {
        self.edit(|e| e.set_colour(Rgba::from_rgb_hex(rgb)));
    }

    pub fn undo(&self) -> bool {
        self.edit(Editor::undo)
    }

    pub fn redo(&self) -> bool {
        self.edit(Editor::redo)
    }

    // ---- the timeline ----

    pub fn timeline(&self) -> TimelineInfo {
        self.edit(|e| e.timeline())
    }

    /// Drawing `drawing`'s thumbnail on row `row`, `width` × `height` pixels (see
    /// [`CellInfo::version`] for when to ask again).
    pub fn thumbnail(&self, row: u32, drawing: u64, width: u32, height: u32) -> Option<Thumbnail> {
        let (w, h) = (width.clamp(1, 1024), height.clamp(1, 1024));
        self.edit(|e| e.thumbnail(row as usize, drawing, w, h)).map(|pixels| Thumbnail { width: w, height: h, pixels })
    }

    // ---- the current drawing's layers ----

    /// The current drawing's layers, the top one first.
    pub fn drawing_layers(&self) -> Vec<DrawingLayerInfo> {
        self.edit(|e| e.drawing_layers())
    }

    /// Layer `index`'s thumbnail, `width` x `height` pixels.
    pub fn drawing_layer_thumbnail(&self, index: u32, width: u32, height: u32) -> Option<Thumbnail> {
        let (w, h) = (width.clamp(1, 1024), height.clamp(1, 1024));
        self.edit(|e| e.drawing_layer_thumbnail(index as usize, w, h)).map(|pixels| Thumbnail {
            width: w,
            height: h,
            pixels,
        })
    }

    pub fn select_drawing_layer(&self, index: u32) {
        self.edit(|e| e.select_drawing_layer(index as usize));
    }

    pub fn add_drawing_layer(&self) {
        self.edit(Editor::add_drawing_layer);
    }

    pub fn set_drawing_layer_visible(&self, index: u32, visible: bool) {
        self.edit(|e| e.set_drawing_layer_visible(index as usize, visible));
    }

    pub fn rename_drawing_layer(&self, index: u32, name: String) {
        self.edit(|e| e.rename_drawing_layer(index as usize, &name));
    }

    /// Runs a layer menu's action on layer `index`; false when it did nothing (or isn't made yet).
    pub fn layer_action(&self, index: u32, action: LayerAction) -> bool {
        let i = index as usize;
        self.edit(|e| match action {
            LayerAction::Lock => e.set_drawing_layer_locked(i, true),
            LayerAction::Unlock => e.set_drawing_layer_locked(i, false),
            LayerAction::Duplicate => e.duplicate_drawing_layer(i),
            LayerAction::Clear => e.clear_drawing_layer(i),
            LayerAction::Delete => e.delete_drawing_layer(i),
            LayerAction::MergeDown => e.merge_down(i),
            // renaming asks the interface for the name (rename_drawing_layer); the rest come later
            LayerAction::Rename
            | LayerAction::Copy
            | LayerAction::SetAsFillReference
            | LayerAction::ToggleMask
            | LayerAction::Rasterize
            | LayerAction::MergeAllVisible => false,
        })
    }

    pub fn go_to_frame(&self, frame: u32) {
        self.edit(|e| e.go_to_frame(frame));
    }

    pub fn previous_frame(&self) {
        self.edit(Editor::previous_frame);
    }

    pub fn next_frame(&self) {
        self.edit(Editor::next_frame);
    }

    pub fn select_layer(&self, index: u32) {
        self.edit(|e| e.select_layer(index as usize));
    }

    pub fn set_layer_visible(&self, index: u32, visible: bool) {
        self.edit(|e| e.set_layer_visible(index as usize, visible));
    }

    pub fn set_background_visible(&self, visible: bool) {
        self.edit(|e| e.set_background_visible(visible));
    }

    pub fn add_layer(&self) {
        self.edit(Editor::add_layer);
    }

    pub fn add_drawing(&self) {
        self.edit(Editor::add_drawing);
    }

    pub fn duplicate_drawing(&self) {
        self.edit(Editor::duplicate_drawing);
    }

    pub fn extend_drawing(&self) {
        self.edit(Editor::extend_drawing);
    }

    pub fn delete_drawing(&self) {
        self.edit(Editor::delete_drawing);
    }

    pub fn set_fps(&self, fps: u32) {
        self.edit(|e| e.set_fps(fps));
    }

    pub fn set_onion_skin(&self, on: bool) {
        self.edit(|e| e.set_onion_skin(on));
    }

    pub fn set_looping(&self, on: bool) {
        self.edit(|e| e.set_looping(on));
    }

    pub fn set_magnetic(&self, on: bool) {
        self.edit(|e| e.set_magnetic(on));
    }

    pub fn set_keyframe_mode(&self, on: bool) {
        self.edit(|e| e.set_keyframe_mode(on));
    }

    pub fn set_timeline_expanded(&self, on: bool) {
        self.edit(|e| e.set_timeline_expanded(on));
    }

    pub fn play_pause(&self) {
        let now = self.shared.now();
        self.edit(|e| e.play_pause(now));
    }

    /// Steps playback to now; true when the frame changed. Called every display frame while
    /// playing.
    pub fn tick(&self) -> bool {
        let now = self.shared.now();
        self.edit(|e| e.tick(now))
    }

    pub fn is_playing(&self) -> bool {
        self.edit(|e| e.playing())
    }

    pub fn fast_reverse(&self) {
        self.edit(Editor::fast_reverse);
    }

    pub fn fast_forward(&self) {
        self.edit(Editor::fast_forward);
    }

    // ---- the window (Android) ----

    /// Starts drawing into the window `window` (an id from `NativeWindows.acquire`), `width` ×
    /// `height` pixels. The session owns the window from here on.
    pub fn attach_window(&self, window: u64, width: u32, height: u32) -> Result<(), SessionError> {
        self.detach_window();
        #[cfg(target_os = "android")]
        {
            let native =
                window::take(window).ok_or_else(|| SessionError::Window { reason: format!("no window {window}") })?;
            self.with(|st| {
                st.window_size = (width.max(1), height.max(1));
                st.stop = false;
                st.reconfigure = true;
                st.drawn = 0;
            });
            let shared = Arc::clone(&self.shared);
            let handle = std::thread::Builder::new()
                .name("tooncraft-render".to_owned())
                .spawn(move || render::run(shared, native))
                .map_err(|e| SessionError::Window { reason: e.to_string() })?;
            *self.thread.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
            Ok(())
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (width, height);
            Err(SessionError::Window { reason: format!("windows are the Android app's only (asked for {window})") })
        }
    }

    pub fn resize_window(&self, width: u32, height: u32) {
        self.with(|st| {
            let size = (width.max(1), height.max(1));
            if st.window_size != size {
                st.window_size = size;
                st.reconfigure = true;
            }
        });
    }

    /// Stops drawing and lets go of the window (call before the platform destroys it). Returns
    /// once the render thread has finished.
    pub fn detach_window(&self) {
        #[cfg(target_os = "android")]
        {
            let handle = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(handle) = handle {
                self.with(|st| st.stop = true);
                let _ = handle.join();
                self.with(|st| st.stop = false);
            }
        }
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
    fn a_new_session_holds_the_default_project() {
        let s = Session::new();
        assert_eq!(s.canvas_size(), CanvasSize { width: 1920, height: 1080 });
        let t = s.timeline();
        assert_eq!((t.frame, t.length, t.fps, t.rows.len()), (1, 1, 24, 1));
        assert!(!t.expanded && t.magnetic && !t.onion_skin && !t.looping);
        let tools = s.tool_state();
        assert_eq!((tools.tool, tools.size_px, tools.strength, tools.colour), (Tool::Brush, 52.0, 1.0, 0x000000));
    }

    #[test]
    fn the_session_draws_with_the_pen_and_undoes() {
        let s = Session::with_canvas(200, 100, 12);
        s.set_viewport(300.0, 200.0, 1.0, 0.0, 0.0, 0.0, 0.0);
        let r0 = s.revision();
        for (phase, x) in [(Phase::Down, 100.0), (Phase::Move, 150.0), (Phase::Up, 200.0)] {
            s.pointer(PointerEvent {
                id: 1,
                phase,
                kind: PointerKind::Pen,
                x,
                y: 100.0,
                pressure: 0.5,
                radius: 0.0,
                time: 0.0,
            });
        }
        assert!(s.revision() != r0);
        assert!(!s.timeline().rows[0].cells[0].clear);
        assert!(s.tool_state().can_undo);
        assert!(s.undo());
        assert!(s.timeline().rows[0].cells[0].clear);
    }

    #[test]
    fn windows_belong_to_the_android_app() {
        let s = Session::new();
        if cfg!(not(target_os = "android")) {
            assert!(s.attach_window(1, 10, 10).is_err());
        }
        s.detach_window();
    }
}
