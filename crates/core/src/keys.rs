//! Keyboard shortcuts: which keys do what (Settings › Keyboard lists them, each one changeable or
//! cleared), and what each does. The command key of the reference's keyboard is Ctrl here (or
//! Cmd on a Mac). Interfaces pass each key press as a name (a letter or digit in lower case, or
//! `,` `.` `[` `]` `-` `=`, `delete`, `space`, `escape`, `left` `right` `up` `down`) with its
//! modifiers; the command runs in the core.

use serde_json::{Map, Value, json};

use crate::editor::{Editor, Tool};

/// What a shortcut does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Shortcut {
    Undo,
    Redo,
    Copy,
    Paste,
    CopyAnimationLayer,
    SelectAllLayers,
    Delete,
    Duplicate,
    AddDrawing,
    DuplicateDrawing,
    ExtendDrawing,
    AddAnimationLayer,
    AddDrawingLayer,
    AnimationLayerVisibility,
    DrawingLayerVisibility,
    AnimationLayerLock,
    DrawingLayerLock,
    PreviousFrame,
    NextFrame,
    PreviousDrawing,
    NextDrawing,
    FirstFrame,
    LastFrame,
    PlayPause,
    Tool { tool: Tool },
    SmallerBrush,
    LargerBrush,
    WeakerBrush,
    StrongerBrush,
    Export,
    Settings,
    Library,
    DrawingGuides,
    Ruler,
    EditDrawingGuides,
    Fullscreen,
    ColourPicker,
    Timeline,
    DrawingLayerList,
    Properties,
    CloseMenu,
    ZoomIn,
    ZoomOut,
    ZoomToFit,
    RotateClockwise,
    RotateAnticlockwise,
    FlipCanvasX,
    FlipCanvasY,
    MoveLeft,
    MoveRight,
    MoveUp,
    MoveDown,
    MoveLeftFar,
    MoveRightFar,
    MoveUpFar,
    MoveDownFar,
}

/// A key with the modifiers held.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct KeyCombo {
    pub key: String,
    pub command: bool,
    pub shift: bool,
    pub alt: bool,
}

impl KeyCombo {
    fn new(key: &str, command: bool, shift: bool, alt: bool) -> KeyCombo {
        KeyCombo { key: key.to_owned(), command, shift, alt }
    }

    /// The combo as Settings › Keyboard shows it: the modifiers' signs (option, shift, command)
    /// and the key; shift with a bracket shows the brace it types.
    pub fn text(&self) -> String {
        let key = match (self.key.as_str(), self.shift) {
            ("[", true) => return format!("{}{}{{", opt(self.alt), cmd(self.command)),
            ("]", true) => return format!("{}{}}}", opt(self.alt), cmd(self.command)),
            ("delete", _) => "\u{232B}".to_owned(),
            ("space", _) => "Space".to_owned(),
            ("escape", _) => "Esc".to_owned(),
            ("left", _) => "\u{2190}".to_owned(),
            ("right", _) => "\u{2192}".to_owned(),
            ("up", _) => "\u{2191}".to_owned(),
            ("down", _) => "\u{2193}".to_owned(),
            (k, _) => k.to_uppercase(),
        };
        format!("{}{}{}{key}", opt(self.alt), if self.shift { "\u{21E7}" } else { "" }, cmd(self.command))
    }
}

fn opt(on: bool) -> &'static str {
    if on { "\u{2325}" } else { "" }
}

fn cmd(on: bool) -> &'static str {
    if on { "\u{2318}" } else { "" }
}

/// The key name an interface passes, as kept (`backspace` is `delete`).
pub fn key_name(key: &str) -> String {
    match key.to_lowercase().as_str() {
        "backspace" | "del" => "delete".to_owned(),
        "esc" => "escape".to_owned(),
        "arrowleft" => "left".to_owned(),
        "arrowright" => "right".to_owned(),
        "arrowup" => "up".to_owned(),
        "arrowdown" => "down".to_owned(),
        "minus" => "-".to_owned(),
        "equals" | "plus" => "=".to_owned(),
        other => other.to_owned(),
    }
}

/// The shortcuts as Settings › Keyboard lists them: its cards (a title or none), each a list of
/// shortcuts.
pub fn cards() -> Vec<(Option<&'static str>, Vec<Shortcut>)> {
    use Shortcut as S;
    let tool = |tool| S::Tool { tool };
    vec![
        (None, vec![S::Undo, S::Redo]),
        (None, vec![S::Copy, S::Paste, S::CopyAnimationLayer]),
        (
            None,
            vec![
                S::SelectAllLayers,
                S::Delete,
                S::Duplicate,
                S::AddDrawing,
                S::DuplicateDrawing,
                S::ExtendDrawing,
                S::AddAnimationLayer,
                S::AddDrawingLayer,
            ],
        ),
        (
            None,
            vec![S::AnimationLayerVisibility, S::DrawingLayerVisibility, S::AnimationLayerLock, S::DrawingLayerLock],
        ),
        (
            None,
            vec![
                S::PreviousFrame,
                S::NextFrame,
                S::PreviousDrawing,
                S::NextDrawing,
                S::FirstFrame,
                S::LastFrame,
                S::PlayPause,
            ],
        ),
        (
            Some("Tools"),
            vec![
                tool(Tool::Pointer),
                tool(Tool::Selection),
                tool(Tool::Brush),
                tool(Tool::Eraser),
                tool(Tool::Smudge),
                tool(Tool::Fill),
                tool(Tool::Pipette),
                tool(Tool::Text),
                tool(Tool::Path),
            ],
        ),
        (None, vec![S::SmallerBrush, S::LargerBrush, S::WeakerBrush, S::StrongerBrush]),
        (
            None,
            vec![
                S::Export,
                S::Settings,
                S::Library,
                S::DrawingGuides,
                S::Ruler,
                S::EditDrawingGuides,
                S::Fullscreen,
                S::ColourPicker,
                S::Timeline,
                S::DrawingLayerList,
                S::Properties,
                S::CloseMenu,
            ],
        ),
        (
            None,
            vec![
                S::ZoomIn,
                S::ZoomOut,
                S::ZoomToFit,
                S::RotateClockwise,
                S::RotateAnticlockwise,
                S::FlipCanvasX,
                S::FlipCanvasY,
            ],
        ),
        (
            None,
            vec![
                S::MoveLeft,
                S::MoveRight,
                S::MoveUp,
                S::MoveDown,
                S::MoveLeftFar,
                S::MoveRightFar,
                S::MoveUpFar,
                S::MoveDownFar,
            ],
        ),
    ]
}

/// Every shortcut, in the order Settings lists them.
pub fn all() -> Vec<Shortcut> {
    cards().into_iter().flat_map(|(_, s)| s).collect()
}

/// A shortcut's row label.
pub fn label(s: Shortcut) -> &'static str {
    use Shortcut as S;
    match s {
        S::Undo => "Undo",
        S::Redo => "Redo",
        S::Copy => "Copy",
        S::Paste => "Paste",
        S::CopyAnimationLayer => "Copy Animation Layer",
        S::SelectAllLayers => "Select All Layers",
        S::Delete => "Delete",
        S::Duplicate => "Duplicate",
        S::AddDrawing => "Add Drawing",
        S::DuplicateDrawing => "Duplicate Drawing",
        S::ExtendDrawing => "Extend Drawing",
        S::AddAnimationLayer => "Add Animation Layer",
        S::AddDrawingLayer => "Add Drawing Layer",
        S::AnimationLayerVisibility => "Animation Layer Visibility",
        S::DrawingLayerVisibility => "Drawing Layer Visibility",
        S::AnimationLayerLock => "Animation Layer Lock",
        S::DrawingLayerLock => "Drawing Layer Lock",
        S::PreviousFrame => "Previous Frame",
        S::NextFrame => "Next Frame",
        S::PreviousDrawing => "Previous Drawing",
        S::NextDrawing => "Next Drawing",
        S::FirstFrame => "First Frame",
        S::LastFrame => "Last Frame",
        S::PlayPause => "Play / Pause",
        S::Tool { tool } => match tool {
            Tool::Pointer => "Transform",
            Tool::Selection => "Selection",
            Tool::Brush => "Brush",
            Tool::Eraser => "Eraser",
            Tool::Smudge => "Smudge",
            Tool::Fill => "Fill",
            Tool::Pipette => "Pipette",
            Tool::Text => "Text",
            Tool::Path => "Path",
            Tool::Bone => "Bones",
            Tool::Mesh => "Mesh",
        },
        S::SmallerBrush => "Decrease Brush Size",
        S::LargerBrush => "Increase Brush Size",
        S::WeakerBrush => "Decrease Brush Strength",
        S::StrongerBrush => "Increase Brush Strength",
        S::Export => "Export",
        S::Settings => "Settings",
        S::Library => "Library",
        S::DrawingGuides => "Drawing Guides",
        S::Ruler => "Ruler",
        S::EditDrawingGuides => "Edit Drawing Guides",
        S::Fullscreen => "Fullscreen Mode",
        S::ColourPicker => "Color Picker",
        S::Timeline => "Timeline",
        S::DrawingLayerList => "Drawing Layer List",
        S::Properties => "Properties",
        S::CloseMenu => "Close Menu",
        S::ZoomIn => "Zoom In",
        S::ZoomOut => "Zoom Out",
        S::ZoomToFit => "Zoom To Fit",
        S::RotateClockwise => "Rotate Canvas by 15°",
        S::RotateAnticlockwise => "Rotate Canvas by -15°",
        S::FlipCanvasX => "Flip Canvas Horizontally",
        S::FlipCanvasY => "Flip Canvas Vertically",
        S::MoveLeft => "Move Left by 1 px",
        S::MoveRight => "Move Right by 1 px",
        S::MoveUp => "Move Up by 1 px",
        S::MoveDown => "Move Down by 1 px",
        S::MoveLeftFar => "Move Left by 10 px",
        S::MoveRightFar => "Move Right by 10 px",
        S::MoveUpFar => "Move Up by 10 px",
        S::MoveDownFar => "Move Down by 10 px",
    }
}

/// Its key in the settings file.
fn file_key(s: Shortcut) -> String {
    match s {
        Shortcut::Tool { tool } => format!("Tool{tool:?}"),
        other => format!("{other:?}"),
    }
}

/// The keys each shortcut has at first.
fn default_combo(s: Shortcut) -> Option<KeyCombo> {
    use Shortcut as S;
    let k = KeyCombo::new;
    Some(match s {
        S::Undo => k("z", true, false, false),
        S::Redo => k("z", true, true, false),
        S::Copy => k("c", true, false, false),
        S::Paste => k("v", true, false, false),
        S::CopyAnimationLayer => k("c", true, true, false),
        S::SelectAllLayers => k("a", true, false, false),
        S::Delete => k("delete", false, false, false),
        S::Duplicate => k("d", true, false, false),
        S::AddDrawing => k("a", false, true, false),
        S::DuplicateDrawing => k("d", false, true, false),
        S::ExtendDrawing => k("e", false, true, false),
        S::PreviousFrame => k(",", false, false, false),
        S::NextFrame => k(".", false, false, false),
        S::PreviousDrawing => k(",", false, true, false),
        S::NextDrawing => k(".", false, true, false),
        S::PlayPause => k("space", false, false, false),
        S::Tool { tool } => k(
            match tool {
                Tool::Pointer => "v",
                Tool::Selection => "m",
                Tool::Brush => "b",
                Tool::Eraser => "e",
                Tool::Smudge => "s",
                Tool::Fill => "g",
                Tool::Pipette => "i",
                Tool::Text => "t",
                Tool::Path => "p",
                // the bone and mesh tools have no key: each is picked from its own bar
                Tool::Bone | Tool::Mesh => "",
            },
            false,
            false,
            false,
        ),
        S::SmallerBrush => k("[", false, false, false),
        S::LargerBrush => k("]", false, false, false),
        S::WeakerBrush => k("[", false, true, false),
        S::StrongerBrush => k("]", false, true, false),
        S::Export => k("e", true, false, false),
        S::Settings => k(",", true, false, false),
        S::Library => k("l", false, false, true),
        S::DrawingGuides => k("g", false, false, true),
        S::Ruler => k("r", false, false, true),
        S::EditDrawingGuides => k("g", false, true, true),
        S::Fullscreen => k("f", false, false, false),
        _ => return None,
    })
}

/// Which keys each shortcut has.
#[derive(Clone, Debug, PartialEq)]
pub struct Keymap {
    keys: Vec<(Shortcut, Option<KeyCombo>)>,
}

impl Default for Keymap {
    fn default() -> Keymap {
        Keymap { keys: all().into_iter().map(|s| (s, default_combo(s))).collect() }
    }
}

impl Keymap {
    /// The keys of `s`, if any.
    pub fn combo(&self, s: Shortcut) -> Option<&KeyCombo> {
        self.keys.iter().find(|(x, _)| *x == s).and_then(|(_, c)| c.as_ref())
    }

    /// The shortcut `combo` runs.
    pub fn shortcut(&self, combo: &KeyCombo) -> Option<Shortcut> {
        self.keys.iter().find(|(_, c)| c.as_ref() == Some(combo)).map(|(s, _)| *s)
    }

    /// Gives `s` the keys `combo` (none clears them); another shortcut holding the same keys
    /// loses them. True when anything changed.
    pub fn set(&mut self, s: Shortcut, combo: Option<KeyCombo>) -> bool {
        let mut changed = false;
        if let Some(c) = &combo {
            for (x, held) in &mut self.keys {
                if *x != s && held.as_ref() == Some(c) {
                    *held = None;
                    changed = true;
                }
            }
        }
        if let Some((_, held)) = self.keys.iter_mut().find(|(x, _)| *x == s)
            && *held != combo
        {
            *held = combo;
            changed = true;
        }
        changed
    }

    pub(crate) fn from_json(v: &Value) -> Keymap {
        let mut map = Keymap::default();
        let Some(obj) = v.as_object() else { return map };
        for (s, held) in &mut map.keys {
            match obj.get(&file_key(*s)) {
                Some(Value::Null) => *held = None,
                Some(c) => {
                    let key = c.get("key").and_then(Value::as_str).filter(|k| !k.is_empty());
                    if let Some(key) = key {
                        let flag = |name: &str| c.get(name).and_then(Value::as_bool).unwrap_or(false);
                        *held = Some(KeyCombo::new(&key_name(key), flag("command"), flag("shift"), flag("alt")));
                    }
                }
                None => {}
            }
        }
        map
    }

    pub(crate) fn to_json(&self) -> Value {
        let mut obj = Map::new();
        for (s, held) in &self.keys {
            let v = held
                .as_ref()
                .map_or(Value::Null, |c| json!({"key": c.key, "command": c.command, "shift": c.shift, "alt": c.alt}));
            obj.insert(file_key(*s), v);
        }
        Value::Object(obj)
    }
}

/// The shortcut for `key` with the modifiers held, by the keys each has at first.
#[uniffi::export]
pub fn shortcut_for(key: String, command: bool, shift: bool, alt: bool) -> Option<Shortcut> {
    Keymap::default().shortcut(&KeyCombo { key: key_name(&key), command, shift, alt })
}

/// How far one press of the size and strength keys moves their sliders.
pub const SLIDER_STEP: f32 = 0.01;
/// How much one press of the zoom keys zooms, and of the rotate keys turns (radians).
pub const ZOOM_STEP: f32 = 1.25;
pub const ROTATE_STEP: f32 = std::f32::consts::PI / 12.0;

/// Runs `shortcut` at time `now`; false for what the interface does itself (menus, panels,
/// fullscreen) or what can't be done yet.
pub fn run(e: &mut Editor, shortcut: Shortcut, now: f64) -> bool {
    use tooncraft_engine::geom::Vec2;
    let vp = e.viewport();
    let [l, t, r, b] = vp.insets;
    let centre = Vec2::new(l + (vp.width - l - r) / 2.0, t + (vp.height - t - b) / 2.0);
    match shortcut {
        Shortcut::Undo => e.undo(),
        Shortcut::Redo => e.redo(),
        Shortcut::Copy => e.keyboard_copy(),
        Shortcut::Paste => e.paste(),
        Shortcut::CopyAnimationLayer => e.copy_chosen_rows(),
        // copy, then paste: the selected layer (or what is selected on it, or the selected group of
        // rows) again
        Shortcut::Duplicate => e.keyboard_copy() && e.paste(),
        Shortcut::AddDrawing => e.add_drawing(),
        Shortcut::DuplicateDrawing => e.duplicate_drawing(),
        Shortcut::ExtendDrawing => e.extend_drawing(),
        Shortcut::AddAnimationLayer => e.add_layer(),
        Shortcut::AddDrawingLayer => e.add_drawing_layer(),
        Shortcut::PreviousFrame => {
            e.previous_frame();
            true
        }
        Shortcut::NextFrame => {
            e.next_frame();
            true
        }
        Shortcut::PreviousDrawing => e.previous_drawing(),
        Shortcut::NextDrawing => e.next_drawing(),
        Shortcut::FirstFrame => {
            e.go_to_frame(1);
            true
        }
        Shortcut::LastFrame => {
            e.go_to_last_frame();
            true
        }
        Shortcut::Tool { tool } => {
            e.pick_tool(tool);
            true
        }
        Shortcut::SmallerBrush | Shortcut::LargerBrush => {
            let step = if shortcut == Shortcut::LargerBrush { SLIDER_STEP } else { -SLIDER_STEP };
            e.set_brush_size(e.brush_size() + step);
            true
        }
        Shortcut::WeakerBrush | Shortcut::StrongerBrush => {
            let step = if shortcut == Shortcut::StrongerBrush { SLIDER_STEP } else { -SLIDER_STEP };
            e.set_brush_strength(e.brush_strength() + step);
            true
        }
        Shortcut::PlayPause => {
            e.play_pause(now);
            true
        }
        Shortcut::ZoomIn | Shortcut::ZoomOut => {
            let scale = if shortcut == Shortcut::ZoomIn { ZOOM_STEP } else { 1.0 / ZOOM_STEP };
            e.gesture(centre, Vec2::ZERO, scale, 0.0);
            true
        }
        Shortcut::ZoomToFit => {
            e.fit();
            true
        }
        Shortcut::RotateClockwise | Shortcut::RotateAnticlockwise => {
            let turn = if shortcut == Shortcut::RotateClockwise { ROTATE_STEP } else { -ROTATE_STEP };
            e.gesture(centre, Vec2::ZERO, 1.0, turn);
            true
        }
        Shortcut::FlipCanvasX | Shortcut::FlipCanvasY => {
            e.flip_canvas(shortcut == Shortcut::FlipCanvasX);
            true
        }
        Shortcut::DrawingGuides => e.toggle_guides(),
        Shortcut::Ruler => e.toggle_ruler(),
        // the interface shows the Properties column for the page
        Shortcut::EditDrawingGuides => {
            e.edit_guides();
            true
        }
        Shortcut::SelectAllLayers => e.select_all_layers(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::Viewport;
    use tooncraft_engine::project::Project;

    #[test]
    fn the_default_keys_map_to_their_commands() {
        let k = |key: &str, command, shift| shortcut_for(key.to_owned(), command, shift, false);
        assert_eq!(k("z", true, false), Some(Shortcut::Undo));
        assert_eq!(k("z", true, true), Some(Shortcut::Redo));
        assert_eq!(k("z", false, false), None);
        assert_eq!(k("a", false, true), Some(Shortcut::AddDrawing));
        assert_eq!(k("e", false, false), Some(Shortcut::Tool { tool: Tool::Eraser }));
        assert_eq!(k("e", false, true), Some(Shortcut::ExtendDrawing));
        assert_eq!(k(".", false, true), Some(Shortcut::NextDrawing));
        assert_eq!(k("Backspace", false, false), Some(Shortcut::Delete));
        assert_eq!(k(",", true, false), Some(Shortcut::Settings));
        assert_eq!(shortcut_for("b".to_owned(), false, false, true), None);
        assert_eq!(shortcut_for("g".to_owned(), false, true, true), Some(Shortcut::EditDrawingGuides));
    }

    #[test]
    fn the_keys_show_as_settings_lists_them() {
        let map = Keymap::default();
        let text = |s| map.combo(s).map(KeyCombo::text);
        assert_eq!(text(Shortcut::Undo).as_deref(), Some("\u{2318}Z"));
        assert_eq!(text(Shortcut::Redo).as_deref(), Some("\u{21E7}\u{2318}Z"));
        assert_eq!(text(Shortcut::EditDrawingGuides).as_deref(), Some("\u{2325}\u{21E7}G"));
        assert_eq!(text(Shortcut::PreviousDrawing).as_deref(), Some("\u{21E7},"));
        assert_eq!(text(Shortcut::WeakerBrush).as_deref(), Some("{"));
        assert_eq!(text(Shortcut::Delete).as_deref(), Some("\u{232B}"));
        assert_eq!(text(Shortcut::AddAnimationLayer), None);
        assert_eq!(all().len(), 64);
        let unique: std::collections::HashSet<_> = all().into_iter().collect();
        assert_eq!(unique.len(), 64);
        let keys: std::collections::HashSet<_> = all().into_iter().map(file_key).collect();
        assert_eq!(keys.len(), 64);
    }

    #[test]
    fn keys_can_be_changed_cleared_and_kept() {
        let mut map = Keymap::default();
        let b = KeyCombo::new("b", false, false, false);
        // taking the brush's key from it
        assert!(map.set(Shortcut::AddAnimationLayer, Some(b.clone())));
        assert_eq!(map.shortcut(&b), Some(Shortcut::AddAnimationLayer));
        assert_eq!(map.combo(Shortcut::Tool { tool: Tool::Brush }), None);
        assert!(map.set(Shortcut::Undo, None));
        assert!(!map.set(Shortcut::Undo, None));
        let back = Keymap::from_json(&map.to_json());
        assert_eq!(back, map);
        // an unreadable entry keeps its default
        let odd = json!({"Redo": {"key": 4}, "Undo": null});
        let m = Keymap::from_json(&odd);
        assert_eq!(m.combo(Shortcut::Redo), Keymap::default().combo(Shortcut::Redo));
        assert_eq!(m.combo(Shortcut::Undo), None);
    }

    #[test]
    fn shortcuts_run_the_editor_commands() {
        let mut e = Editor::new(Project::new("t", 100, 100, 24));
        e.set_viewport(Viewport { width: 200.0, height: 200.0, density: 1.0, insets: [0.0; 4] });
        assert!(run(&mut e, Shortcut::AddDrawing, 0.0));
        assert!(run(&mut e, Shortcut::AddDrawing, 0.0));
        assert_eq!(e.frame(), 3);
        run(&mut e, Shortcut::PreviousDrawing, 0.0);
        assert_eq!(e.frame(), 2);
        run(&mut e, Shortcut::FirstFrame, 0.0);
        assert_eq!(e.frame(), 1);
        run(&mut e, Shortcut::LastFrame, 0.0);
        assert_eq!(e.frame(), 3);
        run(&mut e, Shortcut::Undo, 0.0);
        assert_eq!(e.timeline().rows[0].cells.len(), 2);
        let before = e.brush_size();
        run(&mut e, Shortcut::LargerBrush, 0.0);
        assert!((e.brush_size() - before - SLIDER_STEP).abs() < 1e-6);
        run(&mut e, Shortcut::Tool { tool: Tool::Eraser }, 0.0);
        assert_eq!(e.tool(), Tool::Eraser);
        let zoom = e.view().zoom();
        run(&mut e, Shortcut::ZoomIn, 0.0);
        assert!((e.view().zoom() / zoom - ZOOM_STEP).abs() < 1e-4);
        run(&mut e, Shortcut::ZoomToFit, 0.0);
        assert!((e.view().zoom() - zoom).abs() < 1e-4);
        run(&mut e, Shortcut::FlipCanvasX, 0.0);
        assert_eq!(e.flipped(), (true, false));
        assert!(!run(&mut e, Shortcut::Fullscreen, 0.0));
        // copy takes the layer (nothing selected) for paste, copy animation layer the row; duplicate
        // copies and pastes the layer
        assert!(run(&mut e, Shortcut::Copy, 0.0));
        assert!(run(&mut e, Shortcut::CopyAnimationLayer, 0.0));
        assert!(e.can_paste_rows() && !e.can_paste_layers());
        assert!(run(&mut e, Shortcut::Duplicate, 0.0));
        assert_eq!(e.drawing_layers().len(), 2);
    }
}
