//! What the interfaces ask of the path tool: Add Shape's popover (its presets, their pictures and
//! its sizes) and putting a preset in.

use crate::editor::{ICON_BOX, ShapePreset, preset_picture};
use crate::{Session, Thumbnail};

/// The presets in the popover's order, two to a row.
#[uniffi::export]
pub fn shape_presets() -> Vec<ShapePreset> {
    ShapePreset::ALL.to_vec()
}

/// Preset `preset`'s picture for its cell, `side` pixels square (for the cell's 60-unit box): its
/// silhouette in white, premultiplied, for the interface to tint.
#[uniffi::export]
pub fn shape_preset_picture(preset: ShapePreset, side: u32) -> Thumbnail {
    let side = side.clamp(1, 1024);
    Thumbnail { width: side, height: side, pixels: preset_picture(preset, side) }
}

/// Add Shape's popover: its size; its title, where its line sits (left, top, height) and its size;
/// where the grid starts, its columns and cells; the picture's box in a cell (inset each side)
/// and how strongly the foreground colour tints it; the arrow pointing at the tool (the gap from
/// the tool bar to its tip, its depth and half its height).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ShapePopoverLooks {
    pub width: f32,
    pub height: f32,
    pub title: String,
    pub title_x: f32,
    pub title_y: f32,
    pub title_height: f32,
    pub title_size: f32,
    pub grid_top: f32,
    pub columns: u32,
    pub cell: f32,
    pub icon: f32,
    pub icon_inset: f32,
    pub icon_alpha: f32,
    pub arrow_gap: f32,
    pub arrow_depth: f32,
    pub arrow_half: f32,
}

#[uniffi::export]
pub fn shape_popover_looks() -> ShapePopoverLooks {
    let (columns, rows, cell) = (2u32, 5u32, 80.0);
    ShapePopoverLooks {
        width: columns as f32 * cell,
        height: rows as f32 * cell + 40.0,
        title: "Add Shape".to_owned(),
        title_x: 10.0,
        title_y: 10.0,
        title_height: 30.0,
        title_size: 20.0,
        grid_top: 40.0,
        columns,
        cell,
        icon: ICON_BOX,
        icon_inset: 10.0,
        icon_alpha: 0.9,
        arrow_gap: 11.5,
        arrow_depth: 12.5,
        arrow_half: 12.0,
    }
}

#[uniffi::export]
impl Session {
    /// Add Shape's `preset` put in as a new path layer in the middle of what shows; the transform
    /// tool picked. One undo step; false when nothing could take it (a locked layer or row).
    pub fn add_shape(&self, preset: ShapePreset) -> bool {
        self.edit(|e| e.add_shape(preset))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_popover_is_two_columns_of_five_cells_under_its_title() {
        let l = shape_popover_looks();
        assert_eq!((l.width, l.height), (160.0, 440.0));
        assert_eq!(shape_presets().len() as u32, l.columns * 5 - 1);
        assert_eq!(l.icon + 2.0 * l.icon_inset, l.cell);
        let pic = shape_preset_picture(ShapePreset::Star, 4096);
        assert_eq!((pic.width, pic.height, pic.pixels.len()), (1024, 1024, 1024 * 1024 * 4));
    }

    #[test]
    fn the_session_puts_a_shape_in_and_picks_the_transform_tool() {
        let s = Session::new();
        s.set_viewport(1000.0, 800.0, 1.0, 50.0, 50.0, 50.0, 200.0);
        assert!(s.add_shape(ShapePreset::Hexagon));
        assert_eq!(s.tool_state().tool, crate::Tool::Pointer);
        let layers = s.drawing_layers();
        assert!(layers.first().is_some_and(|l| l.path && l.name == "Shape 1"));
    }
}
