//! Editing a timeline row: finding the drawing on a frame, adding, copying, lengthening and
//! removing drawings. Drawings on a row stay in order and never overlap: one that would land on
//! the next pushes it, and every one after it, along by as much as needed.

use crate::project::{AnimationLayer, Drawing, Id};

/// How far past the clip's end the timeline reaches (frames).
pub const ROOM_PAST_END: u32 = 40;

impl AnimationLayer {
    /// The drawing showing on `frame`.
    pub fn drawing_at(&self, frame: u32) -> Option<usize> {
        self.drawings.iter().position(|d| d.covers(frame))
    }

    pub fn drawing_index(&self, id: Id) -> Option<usize> {
        self.drawings.iter().position(|d| d.id == id)
    }

    /// The last drawing that ends before `frame`.
    pub fn drawing_before(&self, frame: u32) -> Option<usize> {
        self.drawings.iter().rposition(|d| d.end() < frame)
    }

    /// The first drawing that starts after `frame`.
    pub fn drawing_after(&self, frame: u32) -> Option<usize> {
        self.drawings.iter().position(|d| d.start > frame)
    }

    /// Frames free from `frame` on before the next drawing (`u32::MAX` when none follows); 0 when
    /// a drawing shows on `frame`.
    pub fn room_at(&self, frame: u32) -> u32 {
        if self.drawing_at(frame).is_some() {
            return 0;
        }
        self.drawing_after(frame).and_then(|i| self.drawings.get(i)).map_or(u32::MAX, |d| d.start - frame)
    }

    /// Moves every drawing that starts on or after `frame` along by `by` frames.
    fn push_from(&mut self, frame: u32, by: u32) {
        for d in self.drawings.iter_mut().filter(|d| d.start >= frame) {
            d.start = d.start.saturating_add(by);
        }
    }

    /// Puts `drawing` on the row at its start, pushing the drawings after it along if it would
    /// land on them. A drawing already showing on its start frame is shortened to end before it.
    /// Returns where it went.
    pub fn insert(&mut self, drawing: Drawing) -> usize {
        let (start, length) = (drawing.start.max(1), drawing.length.max(1));
        if let Some(i) = self.drawing_at(start)
            && let Some(d) = self.drawings.get_mut(i)
            && d.start < start
        {
            // the one it lands inside ends where the new one starts
            d.length = start - d.start;
        }
        let room = self.room_at(start);
        if room < length {
            self.push_from(start, length - room);
        }
        let at = self.drawings.iter().position(|d| d.start > start).unwrap_or(self.drawings.len());
        self.drawings.insert(at, Drawing { start, length, ..drawing });
        at
    }

    /// Lengthens drawing `index` by `by` frames, pushing the ones after it along if needed.
    pub fn extend(&mut self, index: usize, by: u32) {
        let Some(end) = self.drawings.get(index).map(Drawing::end) else { return };
        let room = self.room_at(end.saturating_add(1));
        if room < by {
            self.push_from(end.saturating_add(1), by - room);
        }
        if let Some(d) = self.drawings.get_mut(index) {
            d.length = d.length.saturating_add(by);
        }
    }

    /// Takes drawing `index` off the row, leaving its frames empty.
    pub fn remove(&mut self, index: usize) -> Option<Drawing> {
        (index < self.drawings.len()).then(|| self.drawings.remove(index))
    }

    /// Whether the row is in order with no overlaps (a check for tests and files read in).
    pub fn is_well_formed(&self) -> bool {
        self.drawings.iter().all(|d| d.start >= 1 && d.length >= 1)
            && self.drawings.windows(2).all(|w| matches!(w, [a, b] if a.end() < b.start))
    }
}

#[cfg(test)]
mod tests {
    use crate::project::Project;

    fn row(spans: &[(u32, u32)]) -> (Project, crate::project::AnimationLayer) {
        let mut p = Project::new("t", 8, 8, 24);
        let mut layer = p.new_animation_layer("L");
        layer.drawings = spans.iter().map(|&(s, n)| p.new_drawing(s, n)).collect();
        (p, layer)
    }

    fn spans(layer: &crate::project::AnimationLayer) -> Vec<(u32, u32)> {
        layer.drawings.iter().map(|d| (d.start, d.length)).collect()
    }

    #[test]
    fn finding_drawings_by_frame() {
        let (_, l) = row(&[(1, 2), (5, 1)]);
        assert_eq!(l.drawing_at(2), Some(0));
        assert_eq!(l.drawing_at(3), None);
        assert_eq!(l.drawing_before(5), Some(0));
        assert_eq!(l.drawing_after(2), Some(1));
        assert_eq!(l.room_at(3), 2);
        assert_eq!(l.room_at(6), u32::MAX);
        assert_eq!(l.room_at(5), 0);
    }

    #[test]
    fn inserting_into_room_moves_nothing_and_without_room_pushes_the_rest() {
        let (mut p, mut l) = row(&[(1, 1), (4, 2), (7, 1)]);
        let d = p.new_drawing(2, 1);
        assert_eq!(l.insert(d), 1);
        assert_eq!(spans(&l), vec![(1, 1), (2, 1), (4, 2), (7, 1)]);
        let d = p.new_drawing(3, 3);
        l.insert(d);
        // frames 3..5 wanted, one free: everything from 4 on moves two along
        assert_eq!(spans(&l), vec![(1, 1), (2, 1), (3, 3), (6, 2), (9, 1)]);
        assert!(l.is_well_formed());
    }

    #[test]
    fn inserting_inside_a_long_drawing_shortens_it() {
        let (mut p, mut l) = row(&[(1, 4), (5, 1)]);
        let d = p.new_drawing(3, 1);
        l.insert(d);
        assert_eq!(spans(&l), vec![(1, 2), (3, 1), (5, 1)]);
        assert!(l.is_well_formed());
    }

    #[test]
    fn extending_pushes_only_when_the_next_frame_is_taken() {
        let (_, mut l) = row(&[(1, 1), (3, 1), (4, 2)]);
        l.extend(0, 1);
        assert_eq!(spans(&l), vec![(1, 2), (3, 1), (4, 2)]);
        l.extend(0, 1);
        assert_eq!(spans(&l), vec![(1, 3), (4, 1), (5, 2)]);
        l.extend(9, 1);
        assert!(l.is_well_formed());
        let gone = l.remove(1).unwrap();
        assert_eq!(gone.start, 4);
        assert_eq!(spans(&l), vec![(1, 3), (5, 2)]);
        assert!(l.remove(5).is_none());
    }
}
