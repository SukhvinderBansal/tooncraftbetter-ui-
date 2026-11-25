//! Frame markers and Select From Markers, for the interfaces.

use crate::Session;
use crate::editor::markers::{self as m, CursorAction, CursorMenu, MarkerEdit, MarkerInfo};

/// The markers' measures (points; see `editor::markers`), for an interface that can't read the
/// constants.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct MarkerSizes {
    pub ruler: f32,
    pub ruler_with_markers: f32,
    pub strip: f32,
    pub pin: f32,
    pub cursor_menu_width: f32,
    pub cursor_menu_height: f32,
    pub cursor_menu_side: f32,
    pub info_width: f32,
    pub info_height: f32,
    pub picker_row: f32,
    pub picker_cell_width: f32,
    pub picker_cell_height: f32,
}

#[uniffi::export]
pub fn marker_sizes() -> MarkerSizes {
    MarkerSizes {
        ruler: m::RULER,
        ruler_with_markers: m::RULER_WITH_MARKERS,
        strip: m::STRIP,
        pin: m::PIN,
        cursor_menu_width: m::CURSOR_MENU_WIDTH,
        cursor_menu_height: m::CURSOR_MENU_HEIGHT,
        cursor_menu_side: m::CURSOR_MENU_SIDE,
        info_width: m::INFO_WIDTH,
        info_height: m::INFO_HEIGHT,
        picker_row: m::PICKER_ROW,
        picker_cell_width: m::PICKER_CELL_WIDTH,
        picker_cell_height: m::PICKER_CELL_HEIGHT,
    }
}

#[uniffi::export]
impl Session {
    /// The play cursor's menu at the current frame.
    pub fn cursor_menu(&self) -> CursorMenu {
        self.edit(|e| e.cursor_menu())
    }

    /// One of the play cursor menu's buttons; the index of a marker it made (its info opens).
    pub fn cursor_action(&self, action: CursorAction) -> Option<u32> {
        self.edit(|e| e.cursor_action(action))
    }

    /// A change from marker `index`'s info (one undo step); whether it was taken.
    pub fn edit_marker(&self, index: u32, edit: MarkerEdit) -> bool {
        self.edit(|e| e.edit_marker(index, edit))
    }

    /// The selected symbol layer's clip's markers, for Select From Markers' picker.
    pub fn marker_picker(&self) -> Vec<MarkerInfo> {
        self.edit(|e| e.marker_picker())
    }

    /// The picker's cell picture of marker `index`: the clip at its first frame, cut to fill
    /// `width` × `height` pixels (premultiplied RGBA).
    pub fn marker_thumbnail(&self, index: u32, width: u32, height: u32) -> Option<crate::Thumbnail> {
        self.edit(|e| e.marker_thumbnail(index, width, height))
    }

    /// The picker's pick of marker `index`: the symbol's Time keyed to play it from the current
    /// frame (one undo step).
    pub fn pick_marker(&self, index: u32) -> bool {
        self.edit(|e| e.pick_marker(index))
    }
}
