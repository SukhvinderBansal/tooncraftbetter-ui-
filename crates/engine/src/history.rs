//! Undo and redo by snapshots. A snapshot of a document is cheap: pictures share their tiles, so
//! only what a step changed takes new memory.

/// The steps that can be undone and redone, oldest first.
#[derive(Clone, Debug)]
pub struct History<T> {
    undo: Vec<T>,
    redo: Vec<T>,
    limit: usize,
}

impl<T> History<T> {
    /// A history keeping at most `limit` steps (at least one).
    pub fn new(limit: usize) -> History<T> {
        History { undo: Vec::new(), redo: Vec::new(), limit: limit.max(1) }
    }

    /// A step was taken: `before` is how things were. Whatever could be redone is gone.
    pub fn record(&mut self, before: T) {
        self.undo.push(before);
        if self.undo.len() > self.limit {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Puts `current` back as it was before the last step; false when there is nothing to undo.
    pub fn undo(&mut self, current: &mut T) -> bool {
        let Some(before) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(current, before));
        true
    }

    /// Takes the last undone step again; false when there is nothing to redo.
    pub fn redo(&mut self, current: &mut T) -> bool {
        let Some(after) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(current, after));
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// How many steps can be undone.
    pub fn len(&self) -> usize {
        self.undo.len()
    }

    /// Whether no step can be undone.
    pub fn is_empty(&self) -> bool {
        self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Forgets every step.
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_and_redo_swap_snapshots_and_a_new_step_drops_the_redo() {
        let mut h = History::new(2);
        let mut doc = 0;
        for next in 1..=3 {
            h.record(doc);
            doc = next;
        }
        // only two steps kept
        assert!(h.undo(&mut doc) && doc == 2);
        assert!(h.undo(&mut doc) && doc == 1);
        assert!(!h.undo(&mut doc) && doc == 1);
        assert!(h.redo(&mut doc) && doc == 2);
        h.record(doc);
        doc = 9;
        assert!(!h.can_redo() && h.can_undo());
        assert!(!h.redo(&mut doc));
        h.clear();
        assert!(!h.can_undo());
    }
}
