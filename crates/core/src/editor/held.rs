//! What the editor keeps in memory beside the pictures the project shows, counted for the log
//! (see `crate::memory_held`).

use tooncraft_engine::projfile;

use super::Editor;

impl Editor {
    /// The bytes of the effects' pictures kept for frames out of sight.
    pub(crate) fn effects_kept_bytes(&self) -> u64 {
        self.effects.kept_bytes()
    }

    /// The bytes the project's sound files take, and their decoded samples beside them (none for
    /// those read in place from their files).
    pub(crate) fn sound_bytes(&self) -> (u64, u64) {
        self.project.sounds.iter().fold((0, 0), |(files, samples), s| {
            let decoded = s.pcm.as_ref().map_or(0, |p| p.samples.own_bytes() as u64);
            (files + s.bytes.len() as u64, samples + decoded)
        })
    }

    /// The pictures the save that made `packs` packed backed by their packed bytes, in the project
    /// and in every undo and redo step (see [`projfile::Packs::back`]): from now on they are let go
    /// of as the file's own pictures are when memory is short. `made`: those backed already, by
    /// their stamps (every copy shares one). How many of the project's changed.
    pub(crate) fn back_pictures(
        &mut self,
        packs: &projfile::Packs,
        made: &mut std::collections::HashMap<u64, tooncraft_engine::raster::Raster>,
    ) -> usize {
        let changed = packs.back(&mut self.project, made);
        for s in self.history.undo_steps_mut() {
            packs.back(&mut s.project, made);
        }
        for s in self.history.redo_steps_mut() {
            packs.back(&mut s.project, made);
        }
        changed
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
