//! The Library sheet: the project's own animation clips (the symbol clips, never its scenes), as
//! a grid or a list like the projects screen's, searched and sorted. A tap puts the clip in as a
//! symbol (a new row named after it, holding one drawing that shows it once, centred on the canvas
//! and shrunk to fit) and the sheet closes; select mode's bar inserts, opens (Edit), renames,
//! duplicates and deletes them; "+" › Create Animation Clip makes a new empty clip and opens it.
//!
//! Opening a clip from the Library is no undo step; the breadcrumb leads back to where the editor
//! was, with nothing drawn behind it. Renaming a clip is no undo step either; the rest are one each.
//! The Videos and Audio Clips tabs list the project's videos and sounds, which it has none of yet.

use tooncraft_engine::clips::InsertAt;
use tooncraft_engine::project::{Id, Project};

use super::{Editor, open_clip};
use crate::Thumbnail;
use crate::library::{ProjectConfig, SortOrder, UNNAMED, ViewMode};

/// The Library's tabs, in their order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum LibraryTab {
    #[default]
    AnimationClips,
    Videos,
    AudioClips,
}

impl LibraryTab {
    pub const ALL: [LibraryTab; 3] = [LibraryTab::AnimationClips, LibraryTab::Videos, LibraryTab::AudioClips];

    pub fn label(self) -> &'static str {
        match self {
            LibraryTab::AnimationClips => "Animation Clips",
            LibraryTab::Videos => "Videos",
            LibraryTab::AudioClips => "Audio Clips",
        }
    }
}

/// The orders the Library's view popover offers.
pub const LIBRARY_SORTS: [SortOrder; 3] = [SortOrder::Name, SortOrder::LastModified, SortOrder::Kind];

/// Select mode's bar, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ClipAction {
    Insert,
    Edit,
    Rename,
    Export,
    Duplicate,
    Delete,
}

impl ClipAction {
    pub const ALL: [ClipAction; 6] = [
        ClipAction::Insert,
        ClipAction::Edit,
        ClipAction::Rename,
        ClipAction::Export,
        ClipAction::Duplicate,
        ClipAction::Delete,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ClipAction::Insert => "Insert",
            ClipAction::Edit => "Edit",
            ClipAction::Rename => "Rename",
            ClipAction::Export => "Export",
            ClipAction::Duplicate => "Duplicate",
            ClipAction::Delete => "Delete",
        }
    }
}

/// One of select mode's bar buttons: whether it shows and whether it can be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ClipActionState {
    pub action: ClipAction,
    pub shown: bool,
    pub enabled: bool,
}

/// One cell of the Library.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ClipLibraryItem {
    /// The clip's id.
    pub id: u64,
    pub name: String,
    /// The line under the name: "1920 x 1080px 24fps".
    pub detail: String,
    /// Its canvas, for the thumbnail's shape.
    pub width: u32,
    pub height: u32,
    pub selected: bool,
    /// Changes whenever its picture does.
    pub version: u64,
}

/// Everything the Library sheet shows.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ClipLibraryView {
    pub tab: LibraryTab,
    pub selecting: bool,
    pub search: String,
    pub sort: SortOrder,
    pub view: ViewMode,
    pub items: Vec<ClipLibraryItem>,
    /// Select mode's bar.
    pub actions: Vec<ClipActionState>,
}

/// What the Library keeps while the editor is open: its tab (kept between openings), for one
/// opening its select mode, what is checked and the search; its order and view.
#[derive(Clone, Debug)]
pub(crate) struct LibraryState {
    pub tab: LibraryTab,
    pub selecting: bool,
    /// The clips checked, in the order they were.
    pub checked: Vec<Id>,
    pub search: String,
    pub sort: SortOrder,
    pub view: ViewMode,
    /// Settings: new drawings start on the first frame (else the current one); a one-frame clip
    /// goes into the current drawing (else a new row).
    pub first_frame: bool,
    pub into_drawing: bool,
}

impl Default for LibraryState {
    fn default() -> LibraryState {
        LibraryState {
            tab: LibraryTab::AnimationClips,
            selecting: false,
            checked: Vec::new(),
            search: String::new(),
            sort: SortOrder::LastModified,
            view: ViewMode::Grid,
            first_frame: false,
            into_drawing: false,
        }
    }
}

/// `text` folded for the search: lower case, the common accented letters as their plain ones.
fn folded(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => 'a',
            'ç' | 'ć' | 'č' => 'c',
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' => 'e',
            'ì' | 'í' | 'î' | 'ï' | 'ī' => 'i',
            'ñ' | 'ń' | 'ň' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => 'o',
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' => 'u',
            'ý' | 'ÿ' => 'y',
            'š' | 'ś' => 's',
            'ž' | 'ź' | 'ż' => 'z',
            other => other,
        })
        .collect()
}

/// Whether `name` is found by the search `text`: it holds it, in any case and with or without
/// accents (an empty search finds everything).
fn found(name: &str, text: &str) -> bool {
    let text = text.trim();
    text.is_empty() || folded(name).contains(&folded(text))
}

impl Editor {
    /// The Library opens: out of select mode, nothing checked, no search; on the tab it was left on.
    pub fn open_clip_library(&mut self) {
        let st = &mut self.clip_library;
        st.selecting = false;
        st.checked.clear();
        st.search.clear();
        self.changed();
    }

    /// The clips the Animation Clips tab lists, in its order (searched).
    fn listed_clips(&self) -> Vec<Id> {
        let st = &self.clip_library;
        if st.tab != LibraryTab::AnimationClips {
            return Vec::new();
        }
        let mut clips: Vec<(usize, Id, String)> = self
            .project
            .symbols
            .iter()
            .enumerate()
            .filter(|(_, s)| found(&s.clip.name, &st.search))
            .map(|(i, s)| (i, s.clip.id, folded(&s.clip.name)))
            .collect();
        match st.sort {
            // the newest made first: the project keeps no dates of change for its clips
            SortOrder::LastModified | SortOrder::LastCreated => clips.reverse(),
            // folders first (there are none yet), then by name
            SortOrder::Name | SortOrder::Kind => clips.sort_by(|a, b| a.2.cmp(&b.2).then(a.0.cmp(&b.0))),
        }
        clips.into_iter().map(|(_, id, _)| id).collect()
    }

    /// The Library as it shows now.
    pub fn clip_library(&self) -> ClipLibraryView {
        let st = &self.clip_library;
        let items = self
            .listed_clips()
            .into_iter()
            .filter_map(|id| self.project.symbol(id))
            .map(|s| ClipLibraryItem {
                id: s.clip.id,
                name: s.clip.name.clone(),
                detail: format!("{} x {}px {}fps", s.width, s.height, s.clip.fps),
                width: s.width,
                height: s.height,
                selected: st.checked.contains(&s.clip.id),
                version: self.revision,
            })
            .collect();
        ClipLibraryView {
            tab: st.tab,
            selecting: st.selecting,
            search: st.search.clone(),
            sort: st.sort,
            view: st.view,
            items,
            actions: self.clip_actions(),
        }
    }

    /// Select mode's bar: Insert, Edit (on the Animation Clips tab) and Rename want one clip
    /// checked, Duplicate and Delete one or more; Export isn't made yet.
    fn clip_actions(&self) -> Vec<ClipActionState> {
        let st = &self.clip_library;
        let checked = st.checked.iter().filter(|id| self.project.symbol(**id).is_some()).count();
        ClipAction::ALL
            .iter()
            .map(|&action| ClipActionState {
                action,
                shown: action != ClipAction::Edit || st.tab == LibraryTab::AnimationClips,
                enabled: match action {
                    ClipAction::Insert | ClipAction::Edit | ClipAction::Rename => checked == 1,
                    ClipAction::Duplicate | ClipAction::Delete => checked >= 1,
                    ClipAction::Export => false,
                },
            })
            .collect()
    }

    pub fn set_library_tab(&mut self, tab: LibraryTab) {
        if self.clip_library.tab != tab {
            self.clip_library.tab = tab;
            self.clip_library.checked.clear();
            self.changed();
        }
    }

    pub fn set_library_search(&mut self, text: &str) {
        if self.clip_library.search != text {
            text.clone_into(&mut self.clip_library.search);
            self.changed();
        }
    }

    pub fn set_library_sort(&mut self, sort: SortOrder) {
        if self.clip_library.sort != sort && LIBRARY_SORTS.contains(&sort) {
            self.clip_library.sort = sort;
            self.changed();
        }
    }

    pub fn set_library_view(&mut self, view: ViewMode) {
        if self.clip_library.view != view {
            self.clip_library.view = view;
            self.changed();
        }
    }

    /// Select (on) or Done (off).
    pub fn set_library_selecting(&mut self, on: bool) {
        let st = &mut self.clip_library;
        st.selecting = on;
        st.checked.clear();
        self.changed();
    }

    /// Settings › Drawings' Start Frame of New Drawings (the first frame, else the current one) and
    /// Settings › Import's Insert Images Into Existing Drawing.
    pub fn set_library_insert(&mut self, first_frame: bool, into_drawing: bool) {
        self.clip_library.first_frame = first_frame;
        self.clip_library.into_drawing = into_drawing;
    }

    /// A tap on clip `id`: in select mode it is checked or unchecked (false); else it goes in as a
    /// symbol, and the Library is to close (true).
    pub fn library_tap(&mut self, id: Id) -> bool {
        if self.clip_library.selecting {
            let checked = &mut self.clip_library.checked;
            match checked.iter().position(|c| *c == id) {
                Some(i) => {
                    checked.remove(i);
                }
                None => checked.push(id),
            }
            self.changed();
            return false;
        }
        self.insert_clip(id)
    }

    /// A long press on clip `id`: select mode, with it checked.
    pub fn library_long_press(&mut self, id: Id) {
        let st = &mut self.clip_library;
        st.selecting = true;
        if !st.checked.contains(&id) {
            st.checked.push(id);
        }
        self.changed();
    }

    /// The one clip checked, if exactly one is.
    pub fn library_checked_one(&self) -> Option<Id> {
        match self.clip_library.checked.as_slice() {
            [id] => Some(*id).filter(|id| self.project.symbol(*id).is_some()),
            _ => None,
        }
    }

    /// One of select mode's bar buttons, on the clips checked; true when the Library is to close
    /// (Insert, Edit). Each leaves select mode; after Rename the interface edits the clip's name in
    /// place.
    pub fn library_action(&mut self, action: ClipAction) -> bool {
        let enabled = self.clip_actions().iter().any(|a| a.action == action && a.shown && a.enabled);
        if !enabled {
            return false;
        }
        let one = self.library_checked_one();
        let checked = std::mem::take(&mut self.clip_library.checked);
        self.clip_library.selecting = false;
        self.changed();
        match action {
            ClipAction::Insert => one.is_some_and(|id| self.insert_clip(id)),
            ClipAction::Edit => one.is_some_and(|id| self.edit_library_clip(id)),
            ClipAction::Duplicate => {
                self.duplicate_clips(&checked);
                false
            }
            ClipAction::Delete => {
                self.delete_clips(&checked);
                false
            }
            ClipAction::Rename | ClipAction::Export => false,
        }
    }

    /// Clip `id` put into the open clip as a symbol: a new row named after it right above the
    /// selected row (or into a top-level group selected), holding one drawing from the current
    /// frame that shows it once, centred on the canvas and shrunk to fit; the row is selected. A
    /// one-frame clip with Settings' Insert Images Into Existing Drawing goes on top of the current
    /// drawing instead. One undo step.
    pub fn insert_clip(&mut self, id: Id) -> bool {
        let Some(n) = self.project.symbol(id).map(|s| s.clip.length()) else { return false };
        if n <= 1 && self.clip_library.into_drawing {
            return self.insert_clip_into_drawing(id);
        }
        self.step(|e| {
            let canvas = e.canvas_size();
            let (scene, open, frame) = (e.scene, e.open_symbol(), e.frame);
            let Some(mut clip) = e.clip().cloned() else { return false };
            let at = InsertAt {
                selected: (e.layer < clip.layers.len()).then_some(e.layer),
                frame,
                first_frame: e.clip_library.first_frame,
                drawing_length: e.drawing_length,
            };
            let Some(place) = e.project.insert_symbol_row(&mut clip, canvas, id, at) else { return false };
            e.project.show_row_symbols(&mut clip, place, frame, canvas);
            let Some(slot) = open_clip(&mut e.project, scene, open) else { return false };
            *slot = clip;
            e.layer = place;
            e.drawing_layer = 0;
            e.clear_secondary_in_step();
            true
        })
    }

    /// Clip `id` on top of the current drawing's layers (a new row first when the selected one
    /// can't take it, a new drawing on an empty frame), chosen.
    fn insert_clip_into_drawing(&mut self, id: Id) -> bool {
        self.step(|e| {
            let canvas = e.canvas_size();
            let usable = e.clip().and_then(|c| c.layers.get(e.layer)).is_some_and(|r| !r.is_group() && !r.locked);
            if !usable {
                let name = {
                    let Some(clip) = e.clip() else { return false };
                    Project::free_name("Layer", clip.layers.iter().map(|l| l.name.as_str()))
                };
                let mut row = e.project.new_animation_layer(&name);
                row.drawings.clear();
                let at = e.layer;
                let Some(clip) = e.clip_mut() else { return false };
                let (place, depth) = super::groups::place_new(&clip.layers, at);
                row.depth = depth;
                clip.layers.insert(place.min(clip.layers.len()), row);
                e.layer = place;
            }
            if e.current_drawing_index().is_none() {
                let (k, frame) = (e.layer, e.frame);
                let mut drawing = e.project.new_drawing(frame, e.drawing_length.max(1));
                drawing.layers.clear();
                if !e.add_on_row(k, drawing) {
                    return false;
                }
            }
            let Some(layer) = e.project.placed_symbol_layer(id, canvas) else { return false };
            let Some(d) = e.current_drawing_mut() else { return false };
            d.layers.insert(0, layer);
            e.drawing_layer = 0;
            e.clear_secondary_in_step();
            true
        })
    }

    /// Clip `id` opened to edit in place of the one open (Edit), at its first frame, with nothing
    /// drawn behind it; the breadcrumb leads back. No undo step.
    pub fn edit_library_clip(&mut self, id: Id) -> bool {
        if self.project.symbol(id).is_none() {
            return false;
        }
        self.end_stroke();
        self.drop_lift();
        self.player.pause();
        // a clip open further out: back to it
        if let Some(i) = self.entered.iter().position(|e| e.clip == id) {
            while self.entered.len() > i + 1 {
                self.leave_symbol();
            }
            self.opened_clip(1);
            return true;
        }
        self.entered.push(super::symbols::Entered {
            clip: id,
            parent_frame: self.frame,
            parent_view: self.view,
            parent_fitted: self.fitted,
            parent_layer: self.layer,
            parent_drawing_layer: self.selected_drawing_layer(),
            through: None,
            alone: false,
        });
        self.opened_clip(1);
        true
    }

    /// What the New Animation Clip sheet starts with: "Unnamed", the open clip's canvas, rate and
    /// workflow.
    pub fn animation_clip_config(&self) -> ProjectConfig {
        let (width, height) = self.canvas_size();
        let fps = self.clip().map_or(tooncraft_engine::project::DEFAULT_FPS, |c| c.fps);
        ProjectConfig { name: UNNAMED.to_owned(), width, height, fps, keyframing: self.keyframe_mode }
    }

    /// The New Animation Clip sheet's Create: a new empty clip (a white paper, one row "Layer 1")
    /// of the size and rate asked for, on the Animation Clips tab, opened to edit. One undo step.
    pub fn create_animation_clip(&mut self, config: &ProjectConfig) -> bool {
        let config = crate::library::checked_project_config(config.clone());
        let mut made = None;
        let done = self.step(|e| {
            made = Some(e.project.new_clip(&config.name, (config.width, config.height), config.fps));
            true
        });
        self.clip_library.tab = LibraryTab::AnimationClips;
        done && made.is_some_and(|id| self.edit_library_clip(id))
    }

    /// Clip `id` renamed `name` (an empty name keeps the old one). No undo step.
    pub fn rename_clip(&mut self, id: Id, name: &str) -> bool {
        let name = name.trim();
        let Some(s) = self.project.symbol_mut(id).filter(|_| !name.is_empty()) else { return false };
        if s.clip.name == name {
            return false;
        }
        name.clone_into(&mut s.clip.name);
        self.changed();
        true
    }

    /// Copies of `clips` ("<name> Copy", each right after its own). One undo step.
    fn duplicate_clips(&mut self, clips: &[Id]) -> bool {
        self.step(|e| {
            let mut any = false;
            for &id in clips {
                any |= e.project.duplicate_symbol(id).is_some();
            }
            any
        })
    }

    /// `clips` taken out of the project, no questions asked; symbol layers showing them show
    /// nothing. One that is open closes: the first scene opens. One undo step.
    fn delete_clips(&mut self, clips: &[Id]) -> bool {
        let open_one = self.entered.iter().any(|e| clips.contains(&e.clip));
        self.step(|e| {
            let mut any = false;
            for &id in clips {
                any |= e.project.delete_symbol(id);
            }
            if any && open_one {
                e.entered.clear();
                e.scene = 0;
                e.opened_clip(1);
            }
            any
        })
    }

    /// Clip `id`'s picture cut to fill `width` × `height` pixels (premultiplied RGBA).
    pub fn clip_thumbnail(&self, id: Id, width: u32, height: u32) -> Option<Thumbnail> {
        let (w, h) = (width.clamp(1, 2048), height.clamp(1, 2048));
        let (sw, sh, rgba) = tooncraft_engine::projfile::symbol_thumbnail(&self.project, id)?;
        Some(Thumbnail { width: w, height: h, pixels: crate::library::cover(sw, sh, &rgba, w, h) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::Viewport;

    /// An editor on a 40 × 20 scene at 24 fps whose four-frame drawing (a red block) was made
    /// "Symbol 1" by Create Symbol, then a row "Layer 2" added above it (selected).
    fn editor() -> Editor {
        let mut p = Project::new("t", 40, 20, 24);
        let d = &mut p.scenes[0].layers[0].drawings[0];
        d.length = 4;
        d.layers[0].pixels.paste(10, 5, 4, 4, &[255, 0, 0, 255].repeat(16));
        let mut e = Editor::new(p);
        e.set_viewport(Viewport { width: 300.0, height: 200.0, density: 1.0, insets: [0.0; 4] });
        let id = e.current_drawing_id().unwrap();
        assert!(e.create_symbol_from_drawing(0, id));
        assert!(e.add_layer());
        e
    }

    fn names(e: &Editor) -> Vec<String> {
        e.clip().unwrap().layers.iter().map(|r| r.name.clone()).collect()
    }

    #[test]
    fn the_library_lists_clips_not_scenes_searched_and_sorted() {
        let mut e = editor();
        assert!(e.create_animation_clip(&ProjectConfig { name: "Walk".into(), ..e.animation_clip_config() }));
        let walk = e.open_symbol().unwrap();
        assert!(e.leave_symbol());
        let listed = |e: &Editor| e.clip_library().items.iter().map(|i| i.name.clone()).collect::<Vec<_>>();
        // newest first by default
        assert_eq!(listed(&e), ["Walk", "Symbol 1"]);
        e.set_library_sort(SortOrder::Name);
        assert_eq!(listed(&e), ["Symbol 1", "Walk"]);
        // by name and searched without regard to case or accents
        assert!(e.rename_clip(walk, "Ébauche"));
        assert_eq!(listed(&e), ["Ébauche", "Symbol 1"]);
        e.set_library_search("EBAU");
        assert_eq!(listed(&e), ["Ébauche"]);
        e.set_library_search("sym");
        assert_eq!(listed(&e), ["Symbol 1"]);
        assert_eq!(e.clip_library().items[0].detail, "40 x 20px 24fps");
        e.set_library_tab(LibraryTab::Videos);
        assert!(e.clip_library().items.is_empty());
        // the tab stays; the rest starts over on opening
        e.open_clip_library();
        let v = e.clip_library();
        assert_eq!((v.tab, v.search.as_str(), v.selecting), (LibraryTab::Videos, "", false));
    }

    #[test]
    fn a_tap_puts_the_clip_in_as_a_row_above_the_selected_one_in_one_undo_step() {
        let mut e = editor();
        let id = e.project.symbols[0].clip.id;
        assert_eq!(names(&e), ["Layer 2", "Layer 1"]);
        e.select_layer(1);
        e.go_to_frame(3);
        assert!(e.library_tap(id));
        assert_eq!(names(&e), ["Layer 2", "Symbol 1", "Layer 1"]);
        assert_eq!(e.selected_layer(), 1);
        let row = &e.clip().unwrap().layers[1];
        // four frames from the current frame
        assert_eq!((row.drawings[0].start, row.drawings[0].length), (3, 4));
        let layers = e.drawing_layers();
        assert_eq!((layers.len(), layers[0].name.as_str(), layers[0].symbol), (1, "Layer 1", true));
        assert!(e.undo());
        assert_eq!(names(&e), ["Layer 2", "Layer 1"]);
    }

    #[test]
    fn with_the_import_setting_a_one_frame_clip_goes_on_top_of_the_current_drawing() {
        let mut e = editor();
        assert!(e.create_animation_clip(&e.animation_clip_config()));
        let fresh = e.open_symbol().unwrap();
        assert!(e.leave_symbol());
        e.set_library_insert(false, true);
        e.select_layer(1);
        assert!(e.insert_clip(fresh));
        assert_eq!(names(&e), ["Layer 2", "Layer 1"]);
        let layers = e.drawing_layers();
        assert_eq!(layers.len(), 2);
        assert!(layers[0].symbol && layers[0].selected);
        // a clip of more frames still makes a row
        let walk = e.project.symbols[0].clip.id;
        assert!(e.insert_clip(walk));
        assert_eq!(names(&e), ["Layer 2", "Symbol 1", "Layer 1"]);
    }

    #[test]
    fn select_mode_checks_clips_and_its_bar_duplicates_renames_edits_and_deletes() {
        let mut e = editor();
        let id = e.project.symbols[0].clip.id;
        let enabled = |e: &Editor, a: ClipAction| e.clip_library().actions.iter().any(|s| s.action == a && s.enabled);
        e.set_library_selecting(true);
        assert!(!enabled(&e, ClipAction::Insert) && !enabled(&e, ClipAction::Delete));
        assert!(!e.library_tap(id));
        assert!(e.clip_library().items[0].selected);
        assert!(enabled(&e, ClipAction::Insert) && enabled(&e, ClipAction::Edit) && !enabled(&e, ClipAction::Export));
        assert!(!e.library_action(ClipAction::Duplicate));
        let listed: Vec<String> = e.project.symbols.iter().map(|s| s.clip.name.clone()).collect();
        assert_eq!(listed, ["Symbol 1", "Symbol 1 Copy"]);
        assert!(!e.clip_library().selecting);
        // renaming is no undo step
        assert!(e.rename_clip(id, "Walk"));
        assert!(!e.rename_clip(id, "  "));
        assert_eq!(e.project.symbol(id).unwrap().clip.name, "Walk");
        // Edit opens it with the breadcrumb back and nothing behind
        e.library_long_press(id);
        assert!(e.library_action(ClipAction::Edit));
        assert_eq!(e.open_symbol(), Some(id));
        let path = e.symbol_path().unwrap();
        assert_eq!((path.parent.as_str(), path.current.as_str()), ("Scene 1", "Walk"));
        let _ = e.render_frame();
        assert!(e.symbol_context_picture().is_none());
        // deleting the open clip goes back to the first scene; its symbol layer stays
        e.library_long_press(id);
        assert!(!e.library_action(ClipAction::Delete));
        assert!(e.open_symbol().is_none() && e.project.symbol(id).is_none());
        assert!(e.clip().unwrap().layers[1].drawings[0].layers[0].is_symbol());
        assert!(e.undo());
        assert!(e.project.symbol(id).is_some());
    }

    #[test]
    fn create_animation_clip_makes_an_empty_clip_and_opens_it_and_back_returns() {
        let mut e = editor();
        e.go_to_frame(2);
        let config = e.animation_clip_config();
        assert_eq!((config.name.as_str(), config.width, config.height, config.fps), ("Unnamed", 40, 20, 24));
        assert!(e.create_animation_clip(&ProjectConfig { width: 64, height: 32, fps: 12, ..config }));
        assert_eq!(e.canvas_size(), (64, 32));
        assert_eq!(names(&e), ["Layer 1"]);
        assert!(e.clip().unwrap().layers[0].drawings.is_empty());
        assert_eq!(e.symbol_path().map(|p| p.current), Some("Unnamed".to_owned()));
        assert!(e.leave_symbol());
        assert!(e.open_symbol().is_none());
        assert_eq!(e.frame(), 2);
        assert_eq!(e.project.symbols.len(), 2);
        assert!(e.undo());
        assert_eq!(e.project.symbols.len(), 1);
    }
}
