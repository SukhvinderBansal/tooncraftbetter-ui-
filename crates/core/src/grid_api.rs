//! What the interfaces hand the core while the timeline's frames grid is pressed, and what they draw
//! while it is (see `editor::grid`). Places are in interface units from the grid's top left with
//! no scroll: x from the cells' left (frame `f`'s cell starts at `frame_x(f, frame_width, 0)`), y
//! from the first row's top.

use tooncraft_engine::geom::Vec2;

use crate::Session;
use crate::editor::grid::{BOX_ALPHA, BOX_RADIUS};
use crate::editor::{DrawingMenuAt, GridView, GridWindow};

/// How the selecting rectangle looks: the accent at this strength, its corners rounded this much.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct GridLooks {
    pub box_fill: u32,
    pub box_alpha: f32,
    pub box_radius: f32,
}

#[uniffi::export]
pub fn grid_looks() -> GridLooks {
    GridLooks { box_fill: crate::chrome::DARK.accent1, box_alpha: BOX_ALPHA, box_radius: BOX_RADIUS }
}

#[uniffi::export]
impl Session {
    /// A press on the frames grid at `x`, `y`, its frames `frame_width` wide, the part of it on the
    /// screen `window`, at time `now` (seconds, any clock that keeps going).
    pub fn grid_press(&self, x: f32, y: f32, frame_width: f32, window: GridWindow, now: f64) {
        self.edit(|e| e.grid_press(Vec2::new(x, y), frame_width, window, now));
    }

    /// The press has moved to `x`, `y`.
    pub fn grid_move(&self, x: f32, y: f32, now: f64) {
        self.edit(|e| e.grid_move(Vec2::new(x, y), now));
    }

    /// The press is let go. After a tap on the current drawing or one selected beside it: where the
    /// drawing menu opens.
    pub fn grid_release(&self, now: f64) -> Option<DrawingMenuAt> {
        self.edit(|e| e.grid_release(now))
    }

    /// The system took the press away.
    pub fn grid_cancel(&self, now: f64) {
        self.edit(|e| e.grid_cancel(now));
    }

    /// What the grid shows at `now` while it is pressed (and while what the press did settles): the
    /// selecting rectangle, a lifted cell, dragged cells where they would land, the picture
    /// following the pointer, or that the press scrolls it.
    pub fn grid_view(&self, now: f64) -> Option<GridView> {
        self.edit(|e| e.grid_view(now))
    }
}
