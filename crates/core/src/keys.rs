//! Keyboard shortcuts: which key does what, as the settings list them by default. The command key
//! of the reference's keyboard is Ctrl here (or Cmd on a Mac). Interfaces pass each key press as
//! a name (a letter or digit in lower case, or `,` `.` `[` `]`, `delete`, `space`) with its
//! modifiers; the command runs in the core.

use crate::editor::{Editor, Tool};

/// What a shortcut does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Shortcut {
    Undo,
    Redo,
    AddDrawing,
    DuplicateDrawing,
    ExtendDrawing,
    PreviousFrame,
    NextFrame,
    PreviousDrawing,
    NextDrawing,
    Tool { tool: Tool },
    SmallerBrush,
    LargerBrush,
    WeakerBrush,
    StrongerBrush,
    PlayPause,
    Fullscreen,
}

/// The shortcut for `key` with the modifiers held, if any.
#[uniffi::export]
pub fn shortcut_for(key: String, command: bool, shift: bool, alt: bool) -> Option<Shortcut> {
    use Shortcut as S;
    let tool = |tool| Some(S::Tool { tool });
    match (key.as_str(), command, shift, alt) {
        ("z", true, false, false) => Some(S::Undo),
        ("z", true, true, false) => Some(S::Redo),
        ("a", false, true, false) => Some(S::AddDrawing),
        ("d", false, true, false) => Some(S::DuplicateDrawing),
        ("e", false, true, false) => Some(S::ExtendDrawing),
        (",", false, false, false) => Some(S::PreviousFrame),
        (".", false, false, false) => Some(S::NextFrame),
        (",", false, true, false) => Some(S::PreviousDrawing),
        (".", false, true, false) => Some(S::NextDrawing),
        ("v", false, false, false) => tool(Tool::Pointer),
        ("m", false, false, false) => tool(Tool::Selection),
        ("b", false, false, false) => tool(Tool::Brush),
        ("e", false, false, false) => tool(Tool::Eraser),
        ("s", false, false, false) => tool(Tool::Smudge),
        ("g", false, false, false) => tool(Tool::Fill),
        ("i", false, false, false) => tool(Tool::Pipette),
        ("t", false, false, false) => tool(Tool::Text),
        ("p", false, false, false) => tool(Tool::Path),
        ("[", false, false, false) => Some(S::SmallerBrush),
        ("]", false, false, false) => Some(S::LargerBrush),
        ("[", false, true, false) => Some(S::WeakerBrush),
        ("]", false, true, false) => Some(S::StrongerBrush),
        ("space", false, false, false) => Some(S::PlayPause),
        ("f", false, false, false) => Some(S::Fullscreen),
        _ => None,
    }
}

/// How far one press of the size and strength keys moves their sliders.
pub const SLIDER_STEP: f32 = 0.01;

/// Runs `shortcut` at time `now`; fullscreen is the interface's to do (it returns false).
pub fn run(e: &mut Editor, shortcut: Shortcut, now: f64) -> bool {
    match shortcut {
        Shortcut::Undo => e.undo(),
        Shortcut::Redo => e.redo(),
        Shortcut::AddDrawing => e.add_drawing(),
        Shortcut::DuplicateDrawing => e.duplicate_drawing(),
        Shortcut::ExtendDrawing => e.extend_drawing(),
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
        Shortcut::Tool { tool } => {
            e.tap_tool(tool);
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
        Shortcut::Fullscreen => false,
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
        assert_eq!(shortcut_for("b".to_owned(), false, false, true), None);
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
        run(&mut e, Shortcut::Undo, 0.0);
        assert_eq!(e.timeline().rows[0].cells.len(), 2);
        let before = e.brush_size();
        run(&mut e, Shortcut::LargerBrush, 0.0);
        assert!((e.brush_size() - before - SLIDER_STEP).abs() < 1e-6);
        run(&mut e, Shortcut::Tool { tool: Tool::Eraser }, 0.0);
        assert_eq!(e.tool(), Tool::Eraser);
        assert!(!run(&mut e, Shortcut::Fullscreen, 0.0));
    }
}
