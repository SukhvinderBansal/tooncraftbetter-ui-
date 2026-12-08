//! The Library's Copy, Cut and Paste: library items (animation clips, pictures taken in, folders
//! with what is in them, videos and sounds) put on the clipboard with everything they need (the
//! clips their symbol layers show, in turn, and the videos and sounds they show and play), as a
//! part of the project of its own, so it pastes in this project or any other opened after.
//!
//! - **Copy** puts the checked items by; nothing changes and no undo step is taken. A video comes
//!   alone: its clip and its own sound are made again when it is put in.
//! - **Cut** is Copy and Delete in one undo step, refused (nothing changes) while an item is in use:
//!   shown or played in a scene, in a clip not cut with it, or open for editing. A video goes with
//!   its own clip and sound, which are part of it.
//! - **Paste** brings the items into the Library's open folder with new ids, in one undo step: each
//!   keeps its name, or takes a number after it when the Library has one of its kind so named; a
//!   video or sound the project has already (the same file) isn't taken in again, and what showed
//!   or played it shows or plays the project's own.
//! - **Paste on the stage** pastes them into the Library, then puts each clip, video and sound
//!   picked into the open clip as the Library's Insert does (a new row at the current frame; a sound
//!   on a sound row).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use tooncraft_engine::folders::FolderItem;
use tooncraft_engine::project::{Id, Project};
use tooncraft_engine::projfile::Kind;

use super::clipboard::Copied;
use super::{Editor, Step};

/// Told when Cut finds a checked item in use.
pub const IN_USE: &str = "It is used in a scene or another clip, so it can't be cut.";

/// Ids no project gives out: links to a video or sound the pasted part leaves out (the project
/// has it already) wait under these while the part is taken in.
const SENTINELS: Id = Id::MAX - (1 << 32);

/// What the Library's Copy put by.
#[derive(Clone, Debug)]
pub(crate) struct CopiedItems {
    /// The items and all they need, as a project of their own (no scene), keeping their ids.
    pub part: Arc<Project>,
    /// The clips, videos and sounds checked (not folders), by those ids, in the order checked.
    pub picked: Vec<Id>,
}

/// Whether two files are one: the same bytes.
fn same_file(a: &Arc<Vec<u8>>, b: &Arc<Vec<u8>>) -> bool {
    Arc::ptr_eq(a, b) || a.as_slice() == b.as_slice()
}

impl Editor {
    /// The checked items as the Library files them.
    fn checked_items(&self) -> Vec<FolderItem> {
        self.clip_library.checked.iter().filter_map(|id| self.library_item(*id)).collect()
    }

    /// The video or sound a folder's kept item names.
    fn media_id(&self, uuid: &str) -> Option<Id> {
        let named = |id: Id| self.project.file.uuid(Kind::Object, id) == uuid;
        self.project.videos.iter().map(|v| v.id).chain(self.project.sounds.iter().map(|s| s.id)).find(|id| named(*id))
    }

    /// Whether the clipboard holds library items.
    pub fn can_paste_library(&self) -> bool {
        matches!(self.clipboard, Some(Copied::Library(_)))
    }

    /// The Library's Copy: the checked items and all they need put by. False when none is checked.
    pub fn library_copy(&mut self) -> bool {
        let picked = self.checked_items();
        if picked.is_empty() {
            return false;
        }
        let part = self.project.subset_project(&self.project.subset(&picked));
        let ids = self.clip_library.checked.iter().copied().filter(|id| self.project.folder(*id).is_none()).collect();
        self.put_on_clipboard(Copied::Library(CopiedItems { part: Arc::new(part), picked: ids }));
        true
    }

    /// What Cut would take out: the clips (folders' too), videos and sounds, and the folders.
    fn cut_set(&self) -> (Vec<Id>, Vec<Id>, Vec<Id>) {
        let (mut clips, mut media, mut folders) = (Vec::new(), Vec::new(), Vec::new());
        let take = |item: FolderItem, clips: &mut Vec<Id>, media: &mut Vec<Id>| match item {
            FolderItem::Clip(c) if self.project.symbol(c).is_some() && !clips.contains(&c) => clips.push(c),
            FolderItem::Kept(uuid) => {
                if let Some(id) = self.media_id(&uuid).filter(|id| !media.contains(id)) {
                    media.push(id);
                }
            }
            _ => {}
        };
        for item in self.checked_items() {
            if let FolderItem::Folder(f) = item {
                folders.push(f);
                for inner in self.project.folder_contents(f) {
                    take(inner, &mut clips, &mut media);
                }
            } else {
                take(item, &mut clips, &mut media);
            }
        }
        (clips, media, folders)
    }

    /// Whether any of `clips`, `media` is shown or played where Cut leaves it: in a scene, in a clip
    /// not among `clips`, or open for editing.
    fn used_elsewhere(&self, clips: &[Id], media: &[Id]) -> bool {
        if self.entered.iter().any(|e| clips.contains(&e.clip)) {
            return true;
        }
        let (mut seeds, mut videos, mut sounds) = (Vec::new(), Vec::new(), Vec::new());
        for row in self.project.scenes.iter().flat_map(|c| c.layers.iter()) {
            videos.extend(row.video);
            for l in row.drawings.iter().flat_map(|d| d.layers.iter()) {
                seeds.extend(l.symbol.as_ref().map(|u| u.clip));
                sounds.extend(l.audio.as_ref().map(|a| a.sound));
            }
        }
        seeds.extend(self.project.symbols.iter().map(|s| s.clip.id).filter(|id| !clips.contains(id)));
        let needed = self.project.needed_by(&seeds, &videos, &sounds);
        clips.iter().any(|c| needed.clips.contains(c))
            || media.iter().any(|m| needed.videos.contains(m) || needed.sounds.contains(m))
    }

    /// The Library's Cut: Copy, then the checked items deleted, in one undo step. Refused while one
    /// is in use (the line to tell; empty when nothing is checked), nothing changed then.
    pub fn library_cut(&mut self) -> Result<(), String> {
        let (mut clips, media, folders) = self.cut_set();
        if clips.is_empty() && media.is_empty() && folders.is_empty() {
            return Err(String::new());
        }
        // a video's own clip goes with it
        for m in &media {
            if let Some(c) = self.project.video_clip_of(*m).filter(|c| !clips.contains(c)) {
                clips.push(c);
            }
        }
        if self.used_elsewhere(&clips, &media) {
            return Err(IN_USE.to_owned());
        }
        self.library_copy();
        self.clip_library.checked.clear();
        self.clip_library.selecting = false;
        let now = crate::unix_now_ms();
        self.step(Step::LibraryCut, |e| {
            for &f in &folders {
                e.project.remove_folder(f, now);
            }
            for &id in &clips {
                e.project.unfile(&FolderItem::Clip(id), now);
                e.project.delete_symbol(id);
            }
            for &id in &media {
                let uuid = e.project.file.uuid(Kind::Object, id);
                e.project.unfile(&FolderItem::Kept(uuid), now);
                e.project.delete_video(id);
                // the sound, or the video's own
                e.project.sounds.retain(|s| (s.id != id || s.video.is_some()) && s.video != Some(id));
            }
            true
        });
        Ok(())
    }

    /// The Library's Paste: what was copied brought into the open folder (see the module). False
    /// when no library items were copied.
    pub fn library_paste(&mut self) -> bool {
        self.paste_items().is_some()
    }

    /// Paste on the stage: the items pasted into the Library, then each clip, video and sound
    /// picked put into the open clip as Insert puts it.
    pub fn library_paste_on_stage(&mut self) -> bool {
        let Some(new) = self.paste_items() else { return false };
        for id in new {
            self.insert_item(id);
        }
        true
    }

    /// The paste's step: the new ids of the items picked, in their order.
    fn paste_items(&mut self) -> Option<Vec<Id>> {
        let Some(Copied::Library(items)) = self.clipboard.clone() else { return None };
        let into = self.open_folder();
        let now = crate::unix_now_ms();
        let mut picked_new = Vec::new();
        self.step(Step::LibraryPasted, |e| {
            let (part, own) = e.leave_out_held_media(Project::clone(&items.part));
            // the names each kind has before the paste
            let clip_names: HashSet<String> = e.project.symbols.iter().map(|s| s.clip.name.clone()).collect();
            let video_names: HashSet<String> = e.project.videos.iter().map(|v| v.name.clone()).collect();
            let sound_names: HashSet<String> = e.project.sounds.iter().map(|s| s.name.clone()).collect();
            let (_, map) = e.project.merge_mapped(part, into, now);
            let new: HashSet<Id> = map.values().copied().collect();
            // links to the project's own videos and sounds
            let held = |id: &mut Id| {
                if let Some(to) = own.iter().find(|(old, _)| sentinel(**old) == *id).map(|(_, to)| *to) {
                    *id = to;
                }
            };
            for s in e.project.symbols.iter_mut().filter(|s| new.contains(&s.clip.id)) {
                for row in &mut s.clip.layers {
                    if let Some(v) = row.video.as_mut() {
                        held(v);
                    }
                    for l in row.drawings.iter_mut().flat_map(|d| d.layers.iter_mut()) {
                        if let Some(a) = l.audio.as_mut() {
                            held(&mut a.sound);
                        }
                    }
                }
            }
            for v in e.project.videos.iter_mut().filter(|v| new.contains(&v.id)) {
                v.name = free(&v.name, &video_names);
            }
            for s in e.project.sounds.iter_mut().filter(|s| new.contains(&s.id)) {
                if let Some(v) = s.video.as_mut() {
                    held(v);
                }
                if s.video.is_none() {
                    s.name = free(&s.name, &sound_names);
                }
            }
            for s in e.project.symbols.iter_mut().filter(|s| new.contains(&s.clip.id)) {
                if clip_names.contains(&s.clip.name) {
                    let name = free(&s.clip.name, &clip_names);
                    s.clip.name = name;
                }
            }
            picked_new = items.picked.iter().filter_map(|old| map.get(old).or_else(|| own.get(old)).copied()).collect();
            true
        });
        Some(picked_new)
    }

    /// `part` without the videos and sounds this project has already (the same files), the links to
    /// them waiting under their [`sentinel`] ids; the project's own id of each left out, by its id
    /// in the part.
    fn leave_out_held_media(&self, mut part: Project) -> (Project, HashMap<Id, Id>) {
        let mut own: HashMap<Id, Id> = HashMap::new();
        for v in &part.videos {
            if let Some(o) = self.project.videos.iter().find(|o| same_file(&o.bytes, &v.bytes)) {
                own.insert(v.id, o.id);
            }
        }
        for s in &part.sounds {
            let mine = match s.video {
                // a video's own sound goes with its video
                Some(v) => own.get(&v).and_then(|o| self.project.sounds.iter().find(|x| x.video == Some(*o))),
                None => self.project.sounds.iter().find(|o| o.video.is_none() && same_file(&o.bytes, &s.bytes)),
            };
            if let Some(o) = mine {
                own.insert(s.id, o.id);
            }
        }
        if own.is_empty() {
            return (part, own);
        }
        let gone: Vec<String> = own.keys().map(|id| part.file.uuid(Kind::Object, *id)).collect();
        part.videos.retain(|v| !own.contains_key(&v.id));
        part.sounds.retain(|s| !own.contains_key(&s.id));
        for f in &mut part.folders {
            f.children.retain(|c| !matches!(c, FolderItem::Kept(u) if gone.contains(u)));
        }
        let swap = |id: &mut Id| {
            if own.contains_key(&*id) {
                *id = sentinel(*id);
            }
        };
        for s in part.symbols.iter_mut() {
            for row in &mut s.clip.layers {
                if let Some(v) = row.video.as_mut() {
                    swap(v);
                }
                for l in row.drawings.iter_mut().flat_map(|d| d.layers.iter_mut()) {
                    if let Some(a) = l.audio.as_mut() {
                        swap(&mut a.sound);
                    }
                }
            }
        }
        for s in &mut part.sounds {
            if let Some(v) = s.video.as_mut() {
                swap(v);
            }
        }
        (part, own)
    }
}

/// The id a link to left-out video or sound `id` waits under while the part is taken in.
fn sentinel(id: Id) -> Id {
    SENTINELS + id % (1 << 31)
}

/// `name`, or a free one like it when `taken` has it.
fn free(name: &str, taken: &HashSet<String>) -> String {
    if taken.contains(name) { Project::free_name(name, taken.iter().map(String::as_str)) } else { name.to_owned() }
}

#[cfg(test)]
mod tests;
