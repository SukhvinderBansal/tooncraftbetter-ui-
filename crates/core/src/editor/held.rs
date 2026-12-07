//! What the editor keeps in memory beside the pictures the project shows, counted for the log
//! (see `crate::memory_held`).

use super::Editor;

impl Editor {
    /// The bytes of the effects' pictures kept for frames out of sight.
    pub(crate) fn effects_kept_bytes(&self) -> u64 {
        self.effects.kept_bytes()
    }

    /// The bytes the project's sound files take, and their decoded samples.
    pub(crate) fn sound_bytes(&self) -> (u64, u64) {
        self.project.sounds.iter().fold((0, 0), |(files, samples), s| {
            let decoded = s.pcm.as_ref().map_or(0, |p| p.samples.len() as u64 * 2);
            (files + s.bytes.len() as u64, samples + decoded)
        })
    }

    /// The oldest `steps` undo steps' pictures that no newer state holds moved out of memory into
    /// files (the app is out of sight; each is read back when its step is undone to). Without a
    /// folder for them they stay.
    pub(crate) fn store_undo_pictures(&mut self, steps: usize) {
        if steps > 0 {
            self.store_oldest_steps(steps);
        }
    }
}
