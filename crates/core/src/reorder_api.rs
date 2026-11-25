//! What the interfaces hand the core while a row of the Layers panel or the timeline is pressed,
//! held and dragged to a new place, and what they draw while it is (see `editor::reorder`).

use tooncraft_engine::geom::Vec2;

use crate::Session;
use crate::editor::reorder::{COUNT_BADGE, COUNT_FILL, COUNT_TEXT};
use crate::editor::{LayerList, ListDragView};

/// How the count on several dragged rows' picture looks (the strip behind a swiped row is the
/// theme's `background3`).
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct ListLooks {
    /// The count's disc: its width and fill; its number's size (white).
    pub count_badge: f32,
    pub count_fill: u32,
    pub count_text: f32,
}

#[uniffi::export]
pub fn list_looks() -> ListLooks {
    ListLooks { count_badge: COUNT_BADGE, count_fill: COUNT_FILL, count_text: COUNT_TEXT }
}

#[uniffi::export]
impl Session {
    /// A press on row `index` of `list` at `x`, `y` (from the list's top left: the first row's
    /// top), the list `width` wide and `visible` tall on the screen, at time `now` (seconds, any
    /// clock that keeps going). False when the row can't be held (the timeline's paper row).
    #[allow(clippy::too_many_arguments)]
    pub fn list_press(&self, list: LayerList, index: u32, x: f32, y: f32, width: f32, visible: f32, now: f64) -> bool {
        self.edit(|e| e.list_press(list, index as usize, Vec2::new(x, y), width, visible, now))
    }

    /// The press has moved to `x`, `y` (from the list's top left).
    pub fn list_move(&self, x: f32, y: f32, now: f64) {
        self.edit(|e| e.list_move(Vec2::new(x, y), now));
    }

    /// The press is let go: a dragged row lands (one undo step) or, let go beside the list, goes
    /// back. True when it was a tap, to handle as one.
    pub fn list_release(&self, now: f64) -> bool {
        self.edit(|e| e.list_release(now))
    }

    /// The press moved off up or down before the lift: the list scrolls with it.
    pub fn list_scrolling(&self) -> bool {
        self.edit(|e| e.list_scrolling())
    }

    /// The system took the press away.
    pub fn list_cancel(&self, now: f64) {
        self.edit(|e| e.list_cancel(now));
    }

    /// What the list being pressed or dragged in shows at `now`: each row's top, the held row's
    /// size in its place, the picture following the pointer; none when nothing is.
    pub fn list_drag(&self, now: f64) -> Option<ListDragView> {
        self.edit(|e| e.list_drag(now))
    }
}
