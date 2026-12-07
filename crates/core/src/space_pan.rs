//! The Space key held over the canvas, as in most drawing apps on a computer: a press on the
//! canvas while it is held pans the view (no stroke, no tool) until that pointer lifts, and Space
//! let go with no such press in between runs its shortcut then (Play / Pause at first). The
//! system's repeats while it is held run nothing.

/// Where the Space key and the pointer panning with it are.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct SpacePan {
    /// Space is held down (its shortcut waits for its release).
    held: bool,
    /// A press panned while Space was held: letting it go runs nothing.
    used: bool,
    /// The pointer panning and where it was last.
    pointer: Option<(u64, f32, f32)>,
}

impl SpacePan {
    /// Space went down; `repeat`: the system's repeat of a key held, which changes nothing.
    pub fn key_down(&mut self, repeat: bool) {
        if !repeat {
            self.held = true;
            self.used = false;
        }
    }

    /// Space let go: true when its shortcut runs now (no press panned while it was held). A
    /// release whose press wasn't held back (taken by a field, say) runs nothing.
    pub fn key_up(&mut self) -> bool {
        let tap = self.held && !self.used;
        self.held = false;
        self.used = false;
        tap
    }

    /// Space's release won't be heard (the window lost the keyboard, or a field took it): the key
    /// counts as let go, running nothing. A pan under way goes on until its pointer lifts.
    pub fn forget_key(&mut self) {
        self.held = false;
        self.used = false;
    }

    /// Space is held down.
    pub fn held(&self) -> bool {
        self.held
    }

    /// A pointer is panning the view.
    pub fn panning(&self) -> bool {
        self.pointer.is_some()
    }

    /// Whether `id` is the pointer panning.
    pub fn pans(&self, id: u64) -> bool {
        self.pointer.is_some_and(|(p, _, _)| p == id)
    }

    /// The pointer `id` pressed on the canvas at (`x`, `y`): true when it pans (Space is held and
    /// no other pointer pans), and none of its events go to the canvas until it lifts.
    pub fn press(&mut self, id: u64, x: f32, y: f32) -> bool {
        if !self.held || self.pointer.is_some() {
            return false;
        }
        self.used = true;
        self.pointer = Some((id, x, y));
        true
    }

    /// The pointer `id` moved to (`x`, `y`): how far the view moves, when it is the one panning.
    pub fn moved(&mut self, id: u64, x: f32, y: f32) -> Option<(f32, f32)> {
        let last = self.pointer.as_mut().filter(|p| p.0 == id)?;
        let d = (x - last.1, y - last.2);
        (last.1, last.2) = (x, y);
        Some(d)
    }

    /// The pointer `id` lifted (or was cancelled): true when it was the one panning (its lift is
    /// the pan's end, not the canvas's).
    pub fn lift(&mut self, id: u64) -> bool {
        if self.pans(id) {
            self.pointer = None;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SpacePan;

    #[test]
    fn a_tap_runs_spaces_shortcut_when_let_go() {
        let mut s = SpacePan::default();
        s.key_down(false);
        assert!(s.held());
        assert!(s.key_up());
        assert!(!s.held());
    }

    #[test]
    fn held_with_no_press_it_still_runs_when_let_go_however_long() {
        let mut s = SpacePan::default();
        s.key_down(false);
        for _ in 0..40 {
            s.key_down(true);
        }
        // a pointer moving without pressing (hovering) is no pan
        assert_eq!(s.moved(0, 10.0, 10.0), None);
        assert!(s.key_up());
    }

    #[test]
    fn a_press_while_held_pans_by_each_move_until_it_lifts_and_the_release_runs_nothing() {
        let mut s = SpacePan::default();
        s.key_down(false);
        assert!(s.press(7, 100.0, 50.0));
        assert!(s.panning() && s.pans(7) && !s.pans(8));
        assert_eq!(s.moved(7, 110.0, 45.0), Some((10.0, -5.0)));
        assert_eq!(s.moved(7, 130.0, 45.0), Some((20.0, 0.0)));
        // another pointer neither pans nor moves the view meanwhile
        assert!(!s.press(8, 0.0, 0.0));
        assert_eq!(s.moved(8, 5.0, 5.0), None);
        // Space let go mid-drag: nothing runs, the pan goes on until the pointer lifts
        assert!(!s.key_up());
        assert_eq!(s.moved(7, 131.0, 46.0), Some((1.0, 1.0)));
        assert!(!s.lift(8));
        assert!(s.lift(7));
        assert!(!s.panning());
        assert_eq!(s.moved(7, 200.0, 200.0), None);
        // a press with Space up draws as ever
        assert!(!s.press(7, 0.0, 0.0));
    }

    #[test]
    fn a_click_without_a_drag_while_held_counts_as_a_pan() {
        let mut s = SpacePan::default();
        s.key_down(false);
        assert!(s.press(1, 5.0, 5.0));
        assert!(s.lift(1));
        assert!(!s.key_up(), "the press was the hold's: no playback");
    }

    #[test]
    fn repeats_never_run_anything_nor_start_a_hold() {
        let mut s = SpacePan::default();
        s.key_down(true);
        assert!(!s.held());
        assert!(!s.key_up(), "a release whose press wasn't seen");
        s.key_down(false);
        assert!(s.press(1, 0.0, 0.0));
        // the repeats while dragging keep the hold used
        s.key_down(true);
        assert!(!s.key_up());
    }

    #[test]
    fn a_forgotten_key_runs_nothing_and_a_pan_under_way_goes_on() {
        let mut s = SpacePan::default();
        s.key_down(false);
        assert!(s.press(3, 0.0, 0.0));
        s.forget_key();
        assert!(!s.held() && s.panning());
        assert!(!s.key_up());
        assert_eq!(s.moved(3, 2.0, 0.0), Some((2.0, 0.0)));
        assert!(s.lift(3));
        s.key_down(false);
        s.forget_key();
        assert!(!s.key_up());
    }
}
