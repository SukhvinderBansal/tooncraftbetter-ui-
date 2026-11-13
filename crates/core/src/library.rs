//! The projects screen's library: a folder of project files, one file per project, its subfolders
//! the screen's folders. It lists what the open folder holds (sorted and searched), makes, opens,
//! renames, duplicates and deletes projects and folders, takes project files in and hands them
//! out, keeps the New Project sheet's recent sizes, and remembers the project open last so that
//! the app opens it again.
//!
//! The folder also keeps, hidden from the screen, the library's own settings (`.library`) and the
//! projects and folders deleted in the last 30 days (`.deleted`), so a slip of the finger is never
//! final. Files are written whole (beside, then moved over) and read leniently: a file that isn't
//! a project shows as damaged, never as an error.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use parking_lot::Mutex;
use serde_json::{Value, json};
use tooncraft_engine::project::{DEFAULT_FPS, DEFAULT_SIZE, MAX_FPS, MAX_SIDE, MIN_FPS, MIN_SIDE, Project};
use tooncraft_engine::projfile::{self, EditState, Summary};

use crate::{FileError, Thumbnail, unix_now, write_whole};

/// The library's own settings, beside the projects.
const SETTINGS: &str = ".library";
/// Where deleted projects and folders wait before they go for good.
const DELETED: &str = ".deleted";
const KEEP_DELETED: i64 = 30 * 24 * 60 * 60;
/// The file both apps kept their one project in before there was a library.
const FORMER_PROJECT: &str = "current.tsproj";
/// The New Project sheet keeps this many recent sizes.
const RECENT_SIZES: usize = 4;
/// How deep folders are followed when one is duplicated.
const MOST_DEPTH: usize = 16;
/// The name of a new project or folder, and what a copy's name ends in.
pub const UNNAMED: &str = "Unnamed";
const COPY: &str = "Copy";

/// The orders the view popover offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SortOrder {
    Name,
    LastModified,
    LastCreated,
    /// Folders first, then projects, each by name.
    Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ViewMode {
    Grid,
    List,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ItemKind {
    Project,
    Folder,
    /// A project file that can't be read.
    Damaged,
}

/// One cell of the projects screen.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LibraryItem {
    /// Its path from the library's folder, `/`-separated (it changes when the item is renamed).
    pub id: String,
    pub kind: ItemKind,
    pub name: String,
    /// The line under the name: "1920 x 1080px 24fps", "3 items".
    pub detail: String,
    /// A project's canvas and rate (none for a folder).
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Seconds since 1970 (UTC).
    pub modified: i64,
    pub created: i64,
    /// Bytes on disk.
    pub size: u64,
    pub selected: bool,
    /// Changes whenever its picture does.
    pub version: u64,
}

/// Which of the select mode's bar buttons can be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SelectActions {
    pub edit: bool,
    pub rename: bool,
    pub export: bool,
    pub duplicate: bool,
    pub delete: bool,
}

/// Everything the projects screen shows.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LibraryView {
    /// "Projects", or the open folder's name.
    pub title: String,
    pub in_folder: bool,
    pub selecting: bool,
    pub sort: SortOrder,
    pub view: ViewMode,
    pub search: String,
    pub items: Vec<LibraryItem>,
    pub actions: SelectActions,
}

/// The New Project sheet's values.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ProjectConfig {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// The Keyframing workflow (else Traditional).
    pub keyframing: bool,
}

/// What a tap on a cell did.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum TapOutcome {
    /// Open the project file at `path` in the editor.
    OpenProject {
        path: String,
    },
    /// The folder is open now.
    OpenedFolder,
    /// In select mode: the cell was checked or unchecked.
    Toggled,
    Nothing,
}

/// A project file to hand out, and the name to give it.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ExportFile {
    pub path: String,
    pub file_name: String,
}

/// The sheet's values when it opens: "Unnamed", 1920 × 1080 at 24 fps, Traditional.
#[uniffi::export]
pub fn default_project_config() -> ProjectConfig {
    ProjectConfig {
        name: UNNAMED.to_owned(),
        width: DEFAULT_SIZE.0,
        height: DEFAULT_SIZE.1,
        fps: DEFAULT_FPS,
        keyframing: false,
    }
}

/// The sheet's fixed presets; the 720p one is for the Keyframing workflow.
#[uniffi::export]
pub fn project_presets() -> Vec<ProjectConfig> {
    let preset =
        |width, height, fps, keyframing| ProjectConfig { name: UNNAMED.to_owned(), width, height, fps, keyframing };
    vec![
        preset(1920, 1080, 24, false),
        preset(3840, 2160, 24, false),
        preset(1280, 720, 60, true),
        preset(2048, 2048, 24, false),
    ]
}

/// `config` within what a project may be: a name (blank is "Unnamed"), sides 1–4096, 1–60 fps.
#[uniffi::export]
pub fn checked_project_config(config: ProjectConfig) -> ProjectConfig {
    let name = config.name.trim();
    ProjectConfig {
        name: if name.is_empty() { UNNAMED.to_owned() } else { name.to_owned() },
        width: config.width.clamp(MIN_SIDE, MAX_SIDE),
        height: config.height.clamp(MIN_SIDE, MAX_SIDE),
        fps: config.fps.clamp(MIN_FPS, MAX_FPS),
        keyframing: config.keyframing,
    }
}

/// A number typed into one of the sheet's fields, kept within `min`..=`max`; `previous` when the
/// text holds no number.
#[uniffi::export]
pub fn number_from_text(text: String, min: u32, max: u32, previous: u32) -> u32 {
    let digits: String = text.chars().filter(char::is_ascii_digit).take(9).collect();
    match digits.parse::<u32>() {
        Ok(v) => v.clamp(min, max.max(min)),
        Err(_) => previous,
    }
}

/// The sheet's FPS slider: the rate at `t` (0..1 along it), and where a rate sits on it.
#[uniffi::export]
pub fn fps_at(t: f32) -> u32 {
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
    (MIN_FPS as f32 + t * (MAX_FPS - MIN_FPS) as f32).round() as u32
}

#[uniffi::export]
pub fn fps_slider(fps: u32) -> f32 {
    (fps.clamp(MIN_FPS, MAX_FPS) - MIN_FPS) as f32 / (MAX_FPS - MIN_FPS) as f32
}

/// A preset chip's two parts: "1920 x 1080 px" and "24 fps".
#[uniffi::export]
pub fn config_labels(config: ProjectConfig) -> Vec<String> {
    vec![format!("{} x {} px", config.width, config.height), format!("{} fps", config.fps)]
}

/// A folder's line: "1 item", "3 items".
fn folder_detail(count: usize) -> String {
    if count == 1 { "1 item".to_owned() } else { format!("{count} items") }
}

/// The settings the library keeps.
#[derive(Clone, Debug, PartialEq)]
struct Settings {
    sort: SortOrder,
    view: ViewMode,
    recent: Vec<ProjectConfig>,
    /// The project open in the editor when the app last closed, from the library's folder.
    last: Option<String>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { sort: SortOrder::LastModified, view: ViewMode::Grid, recent: Vec::new(), last: None }
    }
}

impl Settings {
    fn read(bytes: &[u8]) -> Settings {
        let Ok(v) = serde_json::from_slice::<Value>(bytes) else { return Settings::default() };
        let text = |k: &str| v.get(k).and_then(Value::as_str);
        let sort = match text("sort") {
            Some("name") => SortOrder::Name,
            Some("created") => SortOrder::LastCreated,
            Some("kind") => SortOrder::Kind,
            _ => SortOrder::LastModified,
        };
        let view = if text("view") == Some("list") { ViewMode::List } else { ViewMode::Grid };
        let num = |c: &Value, k: &str, d: u32| {
            c.get(k).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).unwrap_or(d)
        };
        let recent = v
            .get("recent")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .take(RECENT_SIZES)
                    .map(|c| {
                        checked_project_config(ProjectConfig {
                            name: UNNAMED.to_owned(),
                            width: num(c, "w", DEFAULT_SIZE.0),
                            height: num(c, "h", DEFAULT_SIZE.1),
                            fps: num(c, "fps", DEFAULT_FPS),
                            keyframing: num(c, "workflow", 0) == 1,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let last = text("last").filter(|p| parts(p).is_some()).map(str::to_owned);
        Settings { sort, view, recent, last }
    }

    fn bytes(&self) -> Vec<u8> {
        let sort = match self.sort {
            SortOrder::Name => "name",
            SortOrder::LastModified => "modified",
            SortOrder::LastCreated => "created",
            SortOrder::Kind => "kind",
        };
        let recent: Vec<Value> = self
            .recent
            .iter()
            .map(|c| json!({"w": c.width, "h": c.height, "fps": c.fps, "workflow": u8::from(c.keyframing)}))
            .collect();
        let v = json!({
            "v": 1,
            "sort": sort,
            "view": if self.view == ViewMode::List { "list" } else { "grid" },
            "recent": recent,
            "last": self.last,
        });
        serde_json::to_vec_pretty(&v).unwrap_or_default()
    }
}

/// An id's names, each a plain file name (nothing that leads out of the library); none if any
/// isn't.
fn parts(id: &str) -> Option<Vec<&str>> {
    let parts: Vec<&str> = id.split('/').collect();
    let plain = |p: &&str| {
        !p.is_empty()
            && *p != "."
            && *p != ".."
            && !p.starts_with('.')
            && !p.chars().any(|c| c.is_control() || c == '\\' || c == ':')
    };
    (parts.len() <= MOST_DEPTH + 1 && parts.iter().all(plain)).then_some(parts)
}

/// Whether a directory entry's name is one of ours to show: no hidden files, no half-written ones.
fn shown(name: &str) -> bool {
    !name.starts_with('.') && !name.ends_with(".saving")
}

fn is_project_file(name: &str) -> bool {
    Path::new(name).extension().is_some_and(|e| e.eq_ignore_ascii_case(projfile::EXTENSION))
}

fn seconds(t: std::io::Result<SystemTime>) -> Option<i64> {
    let d = t.ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    i64::try_from(d.as_secs()).ok()
}

fn nanos(t: std::io::Result<SystemTime>) -> u128 {
    t.ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos())
}

/// A file name's stem for `name`: what a file name can't hold made `_`.
fn safe_stem(name: &str) -> String {
    let file = projfile::file_name(name);
    file.strip_suffix(&format!(".{}", projfile::EXTENSION)).unwrap_or(&file).to_owned()
}

/// A path in `dir` for `stem` (with `ext`, if any) that nothing holds yet, or that is `keep`:
/// `stem`, then `stem 2`, `stem 3` …
fn unused(dir: &Path, stem: &str, ext: Option<&str>, keep: Option<&Path>) -> Option<PathBuf> {
    let name = |n: u32| {
        let s = if n < 2 { stem.to_owned() } else { format!("{stem} {n}") };
        match ext {
            Some(e) => format!("{s}.{e}"),
            None => s,
        }
    };
    (1..10_000)
        .map(|n| dir.join(name(n)))
        .find(|p| keep.is_some_and(|k| k == p || same_file_name(k, p)) || std::fs::symlink_metadata(p).is_err())
}

/// Whether two paths in one folder differ only in case (one file on most systems).
fn same_file_name(a: &Path, b: &Path) -> bool {
    a.parent() == b.parent()
        && a.file_name().map(|n| n.to_string_lossy().to_lowercase())
            == b.file_name().map(|n| n.to_string_lossy().to_lowercase())
}

fn io(e: std::io::Error, at: &Path) -> FileError {
    FileError::Io { reason: format!("{}: {e}", at.display()) }
}

/// A project's summary, read once per version of its file.
struct Cached {
    stamp: (u128, u64),
    /// None: the file isn't a project we can read.
    summary: Option<Arc<Summary>>,
    /// Its picture when the file has none: rendered from the project.
    rendered: Option<Arc<(u32, u32, Vec<u8>)>>,
}

/// One entry of a folder, as listed.
struct Entry {
    id: String,
    path: PathBuf,
    folder: bool,
    meta: std::fs::Metadata,
}

struct Inner {
    root: PathBuf,
    /// The open folder's names, from the library's folder.
    folder: Vec<String>,
    search: String,
    selecting: bool,
    selected: BTreeSet<String>,
    settings: Settings,
    cache: HashMap<PathBuf, Cached>,
}

/// The projects in a folder, for the projects screen.
#[derive(uniffi::Object)]
pub struct ProjectLibrary {
    inner: Mutex<Inner>,
}

impl std::fmt::Debug for ProjectLibrary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProjectLibrary").finish_non_exhaustive()
    }
}

impl Inner {
    fn path_of(&self, id: &str) -> Option<PathBuf> {
        Some(parts(id)?.iter().fold(self.root.clone(), |p, n| p.join(n)))
    }

    fn dir(&self) -> PathBuf {
        self.folder.iter().fold(self.root.clone(), |p, n| p.join(n))
    }

    fn id_in(&self, dir_id: &[String], name: &str) -> String {
        let mut parts: Vec<&str> = dir_id.iter().map(String::as_str).collect();
        parts.push(name);
        parts.join("/")
    }

    fn save_settings(&self) {
        if let Err(e) = write_whole(&self.root.join(SETTINGS), &self.settings.bytes()) {
            log::warn!("the library's settings weren't saved: {e}");
        }
    }

    /// What the folder `dir` (`dir_id` its names) shows.
    fn entries(&self, dir: &Path, dir_id: &[String]) -> Vec<Entry> {
        let Ok(list) = std::fs::read_dir(dir) else { return Vec::new() };
        let mut out = Vec::new();
        for entry in list.flatten() {
            let Ok(name) = entry.file_name().into_string() else { continue };
            if !shown(&name) {
                continue;
            }
            let Ok(meta) = std::fs::metadata(entry.path()) else { continue };
            let folder = meta.is_dir();
            if !folder && !(meta.is_file() && is_project_file(&name)) {
                continue;
            }
            out.push(Entry { id: self.id_in(dir_id, &name), path: entry.path(), folder, meta });
        }
        out
    }

    /// The summary of the project file at `path` (as it is on disk now).
    fn summary(&mut self, path: &Path, meta: &std::fs::Metadata) -> Option<Arc<Summary>> {
        let stamp = (nanos(meta.modified()), meta.len());
        if let Some(c) = self.cache.get(path).filter(|c| c.stamp == stamp) {
            return c.summary.clone();
        }
        let summary = std::fs::read(path).ok().and_then(|b| projfile::peek(&b).ok()).map(Arc::new);
        self.cache.insert(path.to_path_buf(), Cached { stamp, summary: summary.clone(), rendered: None });
        summary
    }

    fn item(&mut self, e: &Entry) -> LibraryItem {
        let modified = seconds(e.meta.modified()).unwrap_or(0);
        let made = seconds(e.meta.created()).unwrap_or(modified);
        let mut item = LibraryItem {
            id: e.id.clone(),
            kind: ItemKind::Folder,
            name: String::new(),
            detail: String::new(),
            width: 0,
            height: 0,
            fps: 0,
            modified,
            created: made,
            size: e.meta.len(),
            selected: self.selected.contains(&e.id),
            version: 0,
        };
        let file_name = e.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if e.folder {
            let inside: Vec<String> = e.id.split('/').map(str::to_owned).collect();
            item.name = file_name;
            item.detail = folder_detail(self.entries(&e.path, &inside).len());
            return item;
        }
        let stamp = nanos(e.meta.modified());
        item.version = (stamp as u64) ^ e.meta.len().rotate_left(32);
        match self.summary(&e.path, &e.meta) {
            Some(s) => {
                item.kind = ItemKind::Project;
                item.name = s.name.clone();
                item.detail = format!("{} x {}px {}fps", s.width, s.height, s.fps);
                (item.width, item.height, item.fps) = (s.width, s.height, s.fps);
                item.created = s.created.unwrap_or(made);
            }
            None => {
                item.kind = ItemKind::Damaged;
                item.name = "Corrupted".to_owned();
                item.detail =
                    Path::new(&file_name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            }
        }
        item
    }

    /// The open folder's items, searched and sorted.
    fn items(&mut self) -> Vec<LibraryItem> {
        let dir = self.dir();
        let folder = self.folder.clone();
        let entries = self.entries(&dir, &folder);
        let mut items: Vec<LibraryItem> = entries.iter().map(|e| self.item(e)).collect();
        let search = self.search.trim().to_lowercase();
        if !search.is_empty() {
            items.retain(|i| i.name.to_lowercase().contains(&search));
        }
        sort(&mut items, self.settings.sort);
        // what was checked and is gone (or searched away) is no longer checked
        let ids: BTreeSet<&String> = items.iter().map(|i| &i.id).collect();
        self.selected.retain(|s| ids.contains(s));
        items
    }

    fn selected_items(&mut self) -> Vec<LibraryItem> {
        self.items().into_iter().filter(|i| i.selected).collect()
    }

    fn actions(items: &[LibraryItem]) -> SelectActions {
        let picked: Vec<&LibraryItem> = items.iter().filter(|i| i.selected).collect();
        let n = picked.len();
        let all = |k: ItemKind| picked.iter().all(|i| i.kind == k);
        SelectActions {
            edit: n == 1 && all(ItemKind::Project),
            rename: n == 1 && !picked.iter().any(|i| i.kind == ItemKind::Damaged),
            export: n >= 1 && all(ItemKind::Project),
            duplicate: n >= 1 && !picked.iter().any(|i| i.kind == ItemKind::Damaged),
            delete: n >= 1,
        }
    }

    fn leave_select_mode(&mut self) {
        self.selecting = false;
        self.selected.clear();
    }

    /// Remembers `id` as the project open in the editor.
    fn opened(&mut self, id: &str) -> Option<String> {
        let path = self.path_of(id)?;
        self.settings.last = Some(id.to_owned());
        self.save_settings();
        Some(path.to_string_lossy().into_owned())
    }

    /// An id moved from `old` to `new`: what pointed at it (or into it) follows.
    fn moved(&mut self, old: &str, new: &str) {
        let follow = |id: &str| -> Option<String> {
            if id == old {
                Some(new.to_owned())
            } else {
                id.strip_prefix(old).and_then(|r| r.strip_prefix('/')).map(|r| format!("{new}/{r}"))
            }
        };
        self.selected = self.selected.iter().map(|s| follow(s).unwrap_or_else(|| s.clone())).collect();
        if let Some(last) = self.settings.last.clone()
            && let Some(to) = follow(&last)
        {
            self.settings.last = Some(to);
            self.save_settings();
        }
    }

    /// The project at `path` read whole, `change` made to it, written to `to` (beside, then over).
    fn rewrite(&mut self, path: &Path, to: &Path, change: impl FnOnce(&mut Project)) -> Result<(), FileError> {
        let bytes = std::fs::read(path).map_err(|e| io(e, path))?;
        let mut opened = projfile::read(&bytes)?;
        change(&mut opened.project);
        let out = projfile::write(&opened.project, &opened.state, unix_now())?;
        write_whole(to, &out).map_err(|e| io(e, to))
    }

    fn duplicate_project(&mut self, path: &Path, dir: &Path) -> Result<PathBuf, FileError> {
        let bytes = std::fs::read(path).map_err(|e| io(e, path))?;
        let mut opened = projfile::read(&bytes)?;
        let p = &mut opened.project;
        p.name = format!("{} {COPY}", p.name);
        // a copy is a project of its own: its own id, made now
        p.file.project = projfile::random_uuid();
        p.file.created = None;
        let to = unused(dir, &safe_stem(&p.name), Some(projfile::EXTENSION), None)
            .ok_or_else(|| FileError::Io { reason: "no free name for the copy".into() })?;
        let out = projfile::write(&opened.project, &opened.state, unix_now())?;
        write_whole(&to, &out).map_err(|e| io(e, &to))?;
        Ok(to)
    }

    fn duplicate_folder(&mut self, from: &Path, to: &Path, depth: usize) -> Result<(), FileError> {
        std::fs::create_dir(to).map_err(|e| io(e, to))?;
        if depth > MOST_DEPTH {
            return Ok(());
        }
        let mut first_error = None;
        for entry in std::fs::read_dir(from).map_err(|e| io(e, from))?.flatten() {
            let Ok(name) = entry.file_name().into_string() else { continue };
            if !shown(&name) {
                continue;
            }
            let Ok(meta) = std::fs::metadata(entry.path()) else { continue };
            let result = if meta.is_dir() {
                self.duplicate_folder(&entry.path(), &to.join(&name), depth + 1)
            } else if is_project_file(&name) {
                // each project inside keeps its name: only the folder is the copy
                let bytes = std::fs::read(entry.path()).map_err(|e| io(e, &entry.path()));
                bytes.and_then(|b| {
                    let mut opened = projfile::read(&b)?;
                    opened.project.file.project = projfile::random_uuid();
                    opened.project.file.created = None;
                    let out = projfile::write(&opened.project, &opened.state, unix_now())?;
                    write_whole(&to.join(&name), &out).map_err(|e| io(e, &to.join(&name)))
                })
            } else {
                Ok(())
            };
            if let Err(e) = result {
                first_error.get_or_insert(e);
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    /// Moves `path` into the deleted items' folder.
    fn put_away(&self, path: &Path) -> Result<(), FileError> {
        let bin = self.root.join(DELETED);
        std::fs::create_dir_all(&bin).map_err(|e| io(e, &bin))?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let to = unused(&bin, &format!("{} {name}", unix_now()), None, None)
            .ok_or_else(|| FileError::Io { reason: "no free name in the deleted items".into() })?;
        std::fs::rename(path, &to).map_err(|e| io(e, path))
    }

    /// Lets go for good of what was deleted more than 30 days ago.
    fn empty_old_deleted(&self) {
        let Ok(list) = std::fs::read_dir(self.root.join(DELETED)) else { return };
        let now = unix_now();
        for entry in list.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let when = name.split(' ').next().and_then(|t| t.parse::<i64>().ok());
            if when.is_some_and(|t| now - t > KEEP_DELETED) {
                let p = entry.path();
                let gone = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
                if let Err(e) = gone {
                    log::warn!("a deleted item stays: {}: {e}", p.display());
                }
            }
        }
    }

    /// The file both apps kept their project in before the library: it becomes a project of the
    /// library, under its own name, and the one the app opens.
    fn take_in_former_project(&mut self) {
        let former = self.root.join(FORMER_PROJECT);
        if !former.is_file() {
            return;
        }
        let name = std::fs::read(&former).ok().and_then(|b| projfile::peek(&b).ok()).map(|s| s.name);
        let stem = safe_stem(name.as_deref().unwrap_or(UNNAMED));
        // never over a project of that name already there
        let Some(to) = unused(&self.root, &stem, Some(projfile::EXTENSION), None).filter(|p| *p != former) else {
            return;
        };
        match std::fs::rename(&former, &to) {
            Ok(()) => {
                log::info!("the kept project is now {}", to.display());
                if self.settings.last.is_none() {
                    self.settings.last = to.file_name().map(|n| n.to_string_lossy().into_owned());
                    self.save_settings();
                }
            }
            Err(e) => log::warn!("the kept project stays where it was: {e}"),
        }
    }
}

/// Sorts `items` in `order`.
fn sort(items: &mut [LibraryItem], order: SortOrder) {
    let by_name = |a: &LibraryItem, b: &LibraryItem| {
        a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.id.cmp(&b.id))
    };
    match order {
        SortOrder::Name => items.sort_by(by_name),
        SortOrder::LastModified => items.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| by_name(a, b))),
        SortOrder::LastCreated => items.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| by_name(a, b))),
        SortOrder::Kind => items.sort_by(|a, b| {
            (a.kind != ItemKind::Folder).cmp(&(b.kind != ItemKind::Folder)).then_with(|| by_name(a, b))
        }),
    }
}

/// `rgba` (`sw` × `sh`, straight alpha) cut to fill `w` × `h` (scaled to cover it, centred, the
/// overflow cut off), each pixel the average of samples under it; premultiplied.
fn cover(sw: u32, sh: u32, rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut out = vec![0u8; w as usize * h as usize * 4];
    if sw == 0 || sh == 0 || rgba.len() < sw as usize * sh as usize * 4 {
        return out;
    }
    let scale = (w as f32 / sw as f32).max(h as f32 / sh as f32);
    let (ox, oy) = ((sw as f32 - w as f32 / scale) / 2.0, (sh as f32 - h as f32 / scale) / 2.0);
    let n = (1.0 / scale).ceil().clamp(1.0, 6.0) as u32;
    let step = 1.0 / (scale * n as f32);
    for (i, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i as u32 % w) as f32, (i as u32 / w) as f32);
        let mut sum = [0.0f32; 4];
        for j in 0..n {
            for k in 0..n {
                let sx = (ox + x / scale + (k as f32 + 0.5) * step).clamp(0.0, sw as f32 - 1.0) as usize;
                let sy = (oy + y / scale + (j as f32 + 0.5) * step).clamp(0.0, sh as f32 - 1.0) as usize;
                let at = (sy * sw as usize + sx) * 4;
                if let Some(&[r, g, b, a]) = rgba.get(at..at + 4).and_then(|s| s.as_array::<4>()) {
                    let a = f32::from(a) / 255.0;
                    sum[0] += f32::from(r) * a;
                    sum[1] += f32::from(g) * a;
                    sum[2] += f32::from(b) * a;
                    sum[3] += a * 255.0;
                }
            }
        }
        let count = (n * n) as f32;
        for (p, s) in px.iter_mut().zip(sum) {
            *p = (s / count).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

#[uniffi::export]
impl ProjectLibrary {
    /// The library in the folder at `root` (made if it isn't there). The project file the apps
    /// kept before there was a library becomes one of its projects; what was deleted more than 30
    /// days ago goes for good.
    #[uniffi::constructor]
    pub fn new(root: String) -> Arc<ProjectLibrary> {
        let root = PathBuf::from(root);
        if let Err(e) = std::fs::create_dir_all(&root) {
            log::error!("the projects folder {} can't be made: {e}", root.display());
        }
        let settings = std::fs::read(root.join(SETTINGS)).map(|b| Settings::read(&b)).unwrap_or_default();
        let mut inner = Inner {
            root,
            folder: Vec::new(),
            search: String::new(),
            selecting: false,
            selected: BTreeSet::new(),
            settings,
            cache: HashMap::new(),
        };
        inner.take_in_former_project();
        inner.empty_old_deleted();
        Arc::new(ProjectLibrary { inner: Mutex::new(inner) })
    }

    /// Everything the projects screen shows now.
    pub fn view(&self) -> LibraryView {
        let mut st = self.inner.lock();
        let items = st.items();
        LibraryView {
            title: st.folder.last().cloned().unwrap_or_else(|| "Projects".to_owned()),
            in_folder: !st.folder.is_empty(),
            selecting: st.selecting,
            sort: st.settings.sort,
            view: st.settings.view,
            search: st.search.clone(),
            actions: Inner::actions(&items),
            items,
        }
    }

    /// Item `id`'s picture cut to fill `width` × `height` pixels (premultiplied RGBA); none for a
    /// folder or a damaged file. A project file without a picture gets one drawn from it.
    pub fn thumbnail(&self, id: String, width: u32, height: u32) -> Option<Thumbnail> {
        let (w, h) = (width.clamp(1, 2048), height.clamp(1, 2048));
        let mut st = self.inner.lock();
        let path = st.path_of(&id)?;
        let meta = std::fs::metadata(&path).ok().filter(std::fs::Metadata::is_file)?;
        let summary = st.summary(&path, &meta)?;
        let picture = match &summary.thumbnail {
            Some((sw, sh, px)) => cover(*sw, *sh, px, w, h),
            None => {
                let rendered = match st.cache.get(&path).and_then(|c| c.rendered.clone()) {
                    Some(r) => r,
                    None => {
                        let bytes = std::fs::read(&path).ok()?;
                        let opened = projfile::read(&bytes).ok()?;
                        let r = Arc::new(projfile::thumbnail(&opened.project)?);
                        if let Some(c) = st.cache.get_mut(&path) {
                            c.rendered = Some(Arc::clone(&r));
                        }
                        r
                    }
                };
                cover(rendered.0, rendered.1, &rendered.2, w, h)
            }
        };
        Some(Thumbnail { width: w, height: h, pixels: picture })
    }

    pub fn set_sort(&self, order: SortOrder) {
        let mut st = self.inner.lock();
        if st.settings.sort != order {
            st.settings.sort = order;
            st.save_settings();
        }
    }

    pub fn set_view_mode(&self, mode: ViewMode) {
        let mut st = self.inner.lock();
        if st.settings.view != mode {
            st.settings.view = mode;
            st.save_settings();
        }
    }

    pub fn set_search(&self, text: String) {
        self.inner.lock().search = text;
    }

    /// A tap on cell `id`: in select mode it checks or unchecks it; else a folder opens and a
    /// project is to open in the editor.
    pub fn tap(&self, id: String) -> TapOutcome {
        let mut st = self.inner.lock();
        let items = st.items();
        let Some(item) = items.iter().find(|i| i.id == id) else { return TapOutcome::Nothing };
        if st.selecting {
            if !st.selected.remove(&id) {
                st.selected.insert(id);
            }
            return TapOutcome::Toggled;
        }
        match item.kind {
            ItemKind::Folder => {
                st.folder = id.split('/').map(str::to_owned).collect();
                st.search.clear();
                TapOutcome::OpenedFolder
            }
            ItemKind::Project => match st.opened(&id) {
                Some(path) => TapOutcome::OpenProject { path },
                None => TapOutcome::Nothing,
            },
            ItemKind::Damaged => TapOutcome::Nothing,
        }
    }

    /// A long press on cell `id`: select mode, with it checked.
    pub fn long_press(&self, id: String) {
        let mut st = self.inner.lock();
        if !st.items().iter().any(|i| i.id == id) {
            return;
        }
        if !st.selecting {
            st.selecting = true;
            st.selected.clear();
        }
        st.selected.insert(id);
    }

    /// Select (on) or Done (off, nothing checked).
    pub fn set_selecting(&self, on: bool) {
        let mut st = self.inner.lock();
        if on {
            st.selecting = true;
        } else {
            st.leave_select_mode();
        }
    }

    /// Back out of the open folder; false at the top.
    pub fn back(&self) -> bool {
        let mut st = self.inner.lock();
        if st.folder.pop().is_none() {
            return false;
        }
        st.search.clear();
        st.leave_select_mode();
        true
    }

    /// Edit in the select bar: the one checked project, to open in the editor.
    pub fn edit_selected(&self) -> Option<String> {
        let mut st = self.inner.lock();
        let picked = st.selected_items();
        let [one] = picked.as_slice() else { return None };
        if one.kind != ItemKind::Project {
            return None;
        }
        let id = one.id.clone();
        st.leave_select_mode();
        st.opened(&id)
    }

    /// The one checked item, for Rename in the select bar.
    pub fn selected_one(&self) -> Option<LibraryItem> {
        let mut st = self.inner.lock();
        let picked = st.selected_items();
        match picked.as_slice() {
            [one] => Some(one.clone()),
            _ => None,
        }
    }

    /// Names project or folder `id` `name` (its file follows); returns its id now. A blank name
    /// leaves it as it was.
    pub fn rename(&self, id: String, name: String) -> Result<String, FileError> {
        let mut st = self.inner.lock();
        let name = name.trim().to_owned();
        let path = st.path_of(&id).ok_or_else(|| FileError::Io { reason: format!("no item {id}") })?;
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_else(|| st.root.clone());
        let meta = std::fs::metadata(&path).map_err(|e| io(e, &path))?;
        if name.is_empty() {
            return Ok(id);
        }
        let to = if meta.is_dir() {
            if path.file_name().is_some_and(|n| n.to_string_lossy() == name.as_str()) {
                return Ok(id);
            }
            let to = unused(&dir, &safe_stem(&name), None, Some(&path))
                .ok_or_else(|| FileError::Io { reason: "no free folder name".into() })?;
            std::fs::rename(&path, &to).map_err(|e| io(e, &path))?;
            to
        } else {
            let to = unused(&dir, &safe_stem(&name), Some(projfile::EXTENSION), Some(&path))
                .ok_or_else(|| FileError::Io { reason: "no free file name".into() })?;
            st.rewrite(&path, &to, |p| p.name = name.clone())?;
            if to != path && !same_file_name(&to, &path) {
                std::fs::remove_file(&path).map_err(|e| io(e, &path))?;
            }
            to
        };
        let new_id = match id.rsplit_once('/') {
            Some((up, _)) => format!("{up}/{}", to.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()),
            None => to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        };
        st.moved(&id, &new_id);
        Ok(new_id)
    }

    /// Duplicate in the select bar: a copy of each checked project ("… Copy", an id of its own)
    /// and folder, beside it. Leaves select mode.
    pub fn duplicate_selected(&self) -> Result<(), FileError> {
        let mut st = self.inner.lock();
        let picked = st.selected_items();
        st.leave_select_mode();
        let dir = st.dir();
        let mut first_error = None;
        for item in picked {
            let Some(path) = st.path_of(&item.id) else { continue };
            let result = match item.kind {
                ItemKind::Project => st.duplicate_project(&path, &dir).map(|_| ()),
                ItemKind::Folder => match unused(&dir, &safe_stem(&format!("{} {COPY}", item.name)), None, None) {
                    Some(to) => st.duplicate_folder(&path, &to, 0),
                    None => Err(FileError::Io { reason: "no free folder name".into() }),
                },
                ItemKind::Damaged => Ok(()),
            };
            if let Err(e) = result {
                log::error!("duplicating {}: {e}", item.id);
                first_error.get_or_insert(e);
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    /// Delete in the select bar: the checked items go to the deleted items (kept 30 days, out of
    /// sight). Leaves select mode.
    pub fn delete_selected(&self) -> Result<(), FileError> {
        let mut st = self.inner.lock();
        let picked = st.selected_items();
        st.leave_select_mode();
        let mut first_error = None;
        for item in picked {
            let Some(path) = st.path_of(&item.id) else { continue };
            match st.put_away(&path) {
                Ok(()) => {
                    let last = st.settings.last.clone();
                    if last.is_some_and(|l| l == item.id || l.starts_with(&format!("{}/", item.id))) {
                        st.settings.last = None;
                        st.save_settings();
                    }
                }
                Err(e) => {
                    log::error!("deleting {}: {e}", item.id);
                    first_error.get_or_insert(e);
                }
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    /// Export in the select bar: the checked projects' files and the names to hand them out
    /// under. Leaves select mode.
    pub fn export_selected(&self) -> Vec<ExportFile> {
        let mut st = self.inner.lock();
        let picked = st.selected_items();
        st.leave_select_mode();
        picked
            .iter()
            .filter(|i| i.kind == ItemKind::Project)
            .filter_map(|i| {
                Some(ExportFile {
                    path: st.path_of(&i.id)?.to_string_lossy().into_owned(),
                    file_name: projfile::file_name(&i.name),
                })
            })
            .collect()
    }

    /// A new folder, "Unnamed", in the open folder; returns its id (to rename it at once).
    pub fn add_folder(&self) -> Result<String, FileError> {
        let st = self.inner.lock();
        let dir = st.dir();
        let to =
            unused(&dir, UNNAMED, None, None).ok_or_else(|| FileError::Io { reason: "no free folder name".into() })?;
        std::fs::create_dir_all(&to).map_err(|e| io(e, &to))?;
        let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(st.id_in(&st.folder, &name))
    }

    /// Create in the New Project sheet: a new project of `config` in the open folder, kept among
    /// the recent sizes; returns its file's path, to open in the editor.
    pub fn create(&self, config: ProjectConfig) -> Result<String, FileError> {
        let config = checked_project_config(config);
        let mut st = self.inner.lock();
        let project = Project::new(&config.name, config.width, config.height, config.fps);
        let state = EditState { keyframe_mode: config.keyframing, ..EditState::default() };
        let bytes = projfile::write(&project, &state, unix_now())?;
        let dir = st.dir();
        std::fs::create_dir_all(&dir).map_err(|e| io(e, &dir))?;
        let to = unused(&dir, &safe_stem(&config.name), Some(projfile::EXTENSION), None)
            .ok_or_else(|| FileError::Io { reason: "no free file name".into() })?;
        write_whole(&to, &bytes).map_err(|e| io(e, &to))?;
        let size = ProjectConfig { name: UNNAMED.to_owned(), ..config };
        st.settings.recent.retain(|c| *c != size);
        st.settings.recent.insert(0, size);
        st.settings.recent.truncate(RECENT_SIZES);
        let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let id = st.id_in(&st.folder, &name);
        st.leave_select_mode();
        st.opened(&id).ok_or_else(|| FileError::Io { reason: format!("no item {id}") })
    }

    /// The sizes used last in the New Project sheet, newest first.
    pub fn recent_configs(&self) -> Vec<ProjectConfig> {
        self.inner.lock().settings.recent.clone()
    }

    /// Import: the project file in `bytes` becomes a project in the open folder; returns its id.
    /// Anything that isn't a project file is refused.
    pub fn import(&self, bytes: Vec<u8>) -> Result<String, FileError> {
        let summary = projfile::peek(&bytes)?;
        let st = self.inner.lock();
        let dir = st.dir();
        let to = unused(&dir, &safe_stem(&summary.name), Some(projfile::EXTENSION), None)
            .ok_or_else(|| FileError::Io { reason: "no free file name".into() })?;
        write_whole(&to, &bytes).map_err(|e| io(e, &to))?;
        let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(st.id_in(&st.folder, &name))
    }

    /// The project open in the editor when the app last closed, if it is still there: the app
    /// opens it again.
    pub fn reopen(&self) -> Option<String> {
        let st = self.inner.lock();
        let path = st.path_of(st.settings.last.as_deref()?)?;
        path.is_file().then(|| path.to_string_lossy().into_owned())
    }

    /// The editor has closed its project (back to the projects screen).
    pub fn closed(&self) {
        let mut st = self.inner.lock();
        if st.settings.last.take().is_some() {
            st.save_settings();
        }
    }

    /// The library's folder.
    pub fn root(&self) -> String {
        self.inner.lock().root.to_string_lossy().into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A library in a folder of its own, gone when the test ends.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir = std::env::temp_dir().join(format!("tooncraft-library-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }

        fn library(&self) -> Arc<ProjectLibrary> {
            ProjectLibrary::new(self.0.to_string_lossy().into_owned())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn config(name: &str, width: u32, height: u32, fps: u32) -> ProjectConfig {
        ProjectConfig { name: name.into(), width, height, fps, keyframing: false }
    }

    fn names(l: &ProjectLibrary) -> Vec<String> {
        l.view().items.iter().map(|i| i.name.clone()).collect()
    }

    #[test]
    fn a_new_project_is_listed_with_its_size_and_opens_again_next_time() {
        let dir = Scratch::new("create");
        let l = dir.library();
        let v = l.view();
        assert_eq!((v.title.as_str(), v.in_folder, v.selecting, v.items.len()), ("Projects", false, false, 0));
        assert_eq!((v.sort, v.view), (SortOrder::LastModified, ViewMode::Grid));
        let path = l.create(config("Walk", 640, 360, 12)).unwrap();
        let item = l.view().items[0].clone();
        assert_eq!(
            (item.kind, item.name.as_str(), item.detail.as_str()),
            (ItemKind::Project, "Walk", "640 x 360px 12fps")
        );
        assert_eq!((item.width, item.height, item.fps), (640, 360, 12));
        assert!(item.created > 1_700_000_000 && item.size > 0);
        // its picture: the white paper of a new project, cut to the cell
        let t = l.thumbnail(item.id.clone(), 48, 48).unwrap();
        assert_eq!((t.width, t.height, &t.pixels[..4]), (48, 48, &[255u8, 255, 255, 255][..]));
        assert!(l.thumbnail("Nothing.tsproj".into(), 10, 10).is_none());
        assert!(l.thumbnail("../escape".into(), 10, 10).is_none());
        // the next run opens it again, until the editor closes it
        assert_eq!(dir.library().reopen(), Some(path.clone()));
        l.closed();
        assert_eq!(dir.library().reopen(), None);
        // a tap opens it, and it is the one to reopen
        assert_eq!(l.tap(item.id), TapOutcome::OpenProject { path: path.clone() });
        assert_eq!(dir.library().reopen(), Some(path));
        // the keyframing workflow opens the editor keyframing
        let kf = l.create(ProjectConfig { keyframing: true, ..config("Keys", 1280, 720, 60) }).unwrap();
        let opened = projfile::read(&std::fs::read(kf).unwrap()).unwrap();
        assert!(opened.state.keyframe_mode);
    }

    #[test]
    fn the_sheet_keeps_four_recent_sizes_and_checks_its_values() {
        let dir = Scratch::new("recent");
        let l = dir.library();
        assert!(l.recent_configs().is_empty());
        for (w, h) in [(100, 100), (200, 100), (100, 100), (300, 300), (400, 400), (500, 500)] {
            l.create(config("", w, h, 24)).unwrap();
        }
        let recent: Vec<(u32, u32)> = l.recent_configs().iter().map(|c| (c.width, c.height)).collect();
        assert_eq!(recent, [(500, 500), (400, 400), (300, 300), (100, 100)]);
        // kept between runs
        assert_eq!(dir.library().recent_configs(), l.recent_configs());
        // a blank name is "Unnamed"; the files get names of their own
        assert!(names(&l).iter().all(|n| n == UNNAMED));
        assert!(dir.0.join("Unnamed 6.tsproj").is_file());
        let c = checked_project_config(config("  ", 0, 9000, 99));
        assert_eq!((c.name.as_str(), c.width, c.height, c.fps), ("Unnamed", 1, 4096, 60));
        assert_eq!(number_from_text("1,920 px".into(), 1, 4096, 5), 1920);
        assert_eq!(number_from_text("".into(), 1, 4096, 5), 5);
        assert_eq!(number_from_text("99999999999".into(), 1, 4096, 5), 4096);
        assert_eq!((fps_at(0.0), fps_at(1.0), fps_at(f32::NAN)), (1, 60, 1));
        assert_eq!(fps_at(fps_slider(24)), 24);
        let presets = project_presets();
        assert_eq!(presets.len(), 4);
        assert!(presets[2].keyframing && presets[2].fps == 60);
        assert_eq!(config_labels(presets[1].clone()), ["3840 x 2160 px", "24 fps"]);
        assert_eq!(default_project_config(), config(UNNAMED, 1920, 1080, 24));
    }

    #[test]
    fn sorting_and_searching_order_the_cells() {
        let dir = Scratch::new("sort");
        let l = dir.library();
        for name in ["beta", "Alpha", "gamma"] {
            l.create(config(name, 64, 64, 24)).unwrap();
        }
        let folder = l.add_folder().unwrap();
        // dates as the files would have them, oldest first
        let set = |name: &str, t: u64| {
            let f = std::fs::File::options().write(true).open(dir.0.join(name)).unwrap();
            f.set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(t)).unwrap();
        };
        set("gamma.tsproj", 1_000);
        set("Alpha.tsproj", 2_000);
        set("beta.tsproj", 3_000);
        assert_eq!(folder, "Unnamed");
        // last modified: the new folder, then beta, Alpha, gamma
        assert_eq!(names(&l), ["Unnamed", "beta", "Alpha", "gamma"]);
        l.set_sort(SortOrder::Name);
        assert_eq!(names(&l), ["Alpha", "beta", "gamma", "Unnamed"]);
        l.set_sort(SortOrder::Kind);
        assert_eq!(names(&l), ["Unnamed", "Alpha", "beta", "gamma"]);
        l.set_sort(SortOrder::LastCreated);
        assert_eq!(l.view().items.len(), 4);
        l.set_view_mode(ViewMode::List);
        // kept between runs
        let again = dir.library().view();
        assert_eq!((again.sort, again.view), (SortOrder::LastCreated, ViewMode::List));
        l.set_sort(SortOrder::Name);
        l.set_search("A".into());
        assert_eq!(names(&l), ["Alpha", "beta", "gamma", "Unnamed"]);
        l.set_search(" GAM ".into());
        assert_eq!(names(&l), ["gamma"]);
        l.set_search(String::new());
        // the folder says how much it holds
        assert_eq!(l.view().items.iter().find(|i| i.kind == ItemKind::Folder).unwrap().detail, "0 items");
    }

    #[test]
    fn folders_open_hold_their_own_projects_and_go_back() {
        let dir = Scratch::new("folders");
        let l = dir.library();
        let id = l.add_folder().unwrap();
        let id = l.rename(id, "Scenes".into()).unwrap();
        assert_eq!(id, "Scenes");
        assert_eq!(l.tap(id.clone()), TapOutcome::OpenedFolder);
        let v = l.view();
        assert_eq!((v.title.as_str(), v.in_folder, v.items.len()), ("Scenes", true, 0));
        let path = l.create(config("Inside", 32, 32, 24)).unwrap();
        assert!(Path::new(&path).starts_with(dir.0.join("Scenes")));
        assert_eq!(l.view().items[0].id, "Scenes/Inside.tsproj");
        assert!(l.back());
        assert!(!l.back());
        assert_eq!(l.view().items[0].detail, "1 item");
        // renaming the folder takes the project to reopen along
        l.rename("Scenes".into(), "Shots".into()).unwrap();
        assert_eq!(dir.library().reopen(), Some(dir.0.join("Shots").join("Inside.tsproj").to_string_lossy().into()));
        // a second folder of the same name gets one of its own
        let other = l.add_folder().unwrap();
        assert_eq!(l.rename(other, "Shots".into()).unwrap(), "Shots 2");
    }

    #[test]
    fn select_mode_checks_cells_and_its_bar_acts_on_them() {
        let dir = Scratch::new("select");
        let l = dir.library();
        l.create(config("One", 32, 32, 24)).unwrap();
        l.create(config("Two", 32, 32, 24)).unwrap();
        let none = l.view().actions;
        assert!(!none.edit && !none.rename && !none.export && !none.duplicate && !none.delete);
        // a long press: select mode with that cell checked
        l.long_press("One.tsproj".into());
        let v = l.view();
        assert!(v.selecting);
        assert_eq!(v.items.iter().filter(|i| i.selected).count(), 1);
        assert_eq!(v.actions, SelectActions { edit: true, rename: true, export: true, duplicate: true, delete: true });
        assert_eq!(l.tap("Two.tsproj".into()), TapOutcome::Toggled);
        let two = l.view().actions;
        assert!(!two.edit && !two.rename && two.export && two.duplicate && two.delete);
        let files = l.export_selected();
        assert_eq!(files.len(), 2);
        assert!(files.iter().any(|f| f.file_name == "One.tsproj"));
        assert!(!l.view().selecting);
        // duplicate: a copy beside it, an id of its own
        l.long_press("One.tsproj".into());
        l.duplicate_selected().unwrap();
        let copy = dir.0.join("One Copy.tsproj");
        let a = projfile::peek(&std::fs::read(dir.0.join("One.tsproj")).unwrap()).unwrap();
        let b = projfile::peek(&std::fs::read(&copy).unwrap()).unwrap();
        assert_eq!(b.name, "One Copy");
        assert_ne!(a.id, b.id);
        // rename: the name inside and the file
        let id = l.rename("One Copy.tsproj".into(), "Three".into()).unwrap();
        assert_eq!(id, "Three.tsproj");
        assert!(!copy.exists());
        assert!(names(&l).contains(&"Three".to_owned()));
        // edit opens the one checked project
        l.set_selecting(true);
        l.tap(id.clone());
        assert_eq!(l.selected_one().map(|i| i.name), Some("Three".to_owned()));
        let path = l.edit_selected().unwrap();
        assert!(path.ends_with("Three.tsproj"));
        assert!(!l.view().selecting);
        // delete: out of sight, kept for a while, and no longer the one to reopen
        l.long_press(id);
        l.delete_selected().unwrap();
        assert!(!names(&l).contains(&"Three".to_owned()));
        assert_eq!(std::fs::read_dir(dir.0.join(DELETED)).unwrap().count(), 1);
        assert_eq!(l.reopen(), None);
        // what was deleted long ago goes for good
        std::fs::write(dir.0.join(DELETED).join("1000 Old.tsproj"), b"x").unwrap();
        let _ = dir.library();
        assert_eq!(std::fs::read_dir(dir.0.join(DELETED)).unwrap().count(), 1);
    }

    #[test]
    fn the_former_kept_project_joins_the_library_and_damaged_files_show_as_such() {
        let dir = Scratch::new("former");
        let session = crate::Session::with_canvas(64, 48, 24);
        session.save_project(dir.0.join(FORMER_PROJECT).to_string_lossy().into_owned()).unwrap();
        std::fs::write(dir.0.join("Broken.tsproj"), b"not a project").unwrap();
        std::fs::write(dir.0.join("notes.txt"), b"not shown").unwrap();
        std::fs::write(dir.0.join("half.tsproj.saving"), b"not shown").unwrap();
        let l = dir.library();
        assert!(!dir.0.join(FORMER_PROJECT).exists());
        let reopen = l.reopen().unwrap();
        assert!(reopen.ends_with("Unnamed.tsproj"));
        let mut kinds: Vec<(ItemKind, String)> = l.view().items.iter().map(|i| (i.kind, i.name.clone())).collect();
        kinds.sort_by(|a, b| a.1.cmp(&b.1));
        assert_eq!(kinds, [(ItemKind::Damaged, "Corrupted".to_owned()), (ItemKind::Project, "Unnamed".to_owned())]);
        assert_eq!(l.tap("Broken.tsproj".into()), TapOutcome::Nothing);
        assert!(l.thumbnail("Broken.tsproj".into(), 8, 8).is_none());
        // imports take project files only
        let bytes = std::fs::read(&reopen).unwrap();
        assert_eq!(l.import(bytes).unwrap(), "Unnamed 2.tsproj");
        assert!(matches!(l.import(b"nope".to_vec()), Err(FileError::NotAProject { .. })));
        // damaged settings read as the defaults
        std::fs::write(dir.0.join(SETTINGS), b"{broken").unwrap();
        assert_eq!(dir.library().view().sort, SortOrder::LastModified);
    }

    #[test]
    fn ids_never_lead_out_of_the_library() {
        assert!(parts("a/b.tsproj").is_some());
        for bad in ["", "../x", "a/../b", "a//b", ".library", "a/.deleted", "c:/x", "a\\b"] {
            assert!(parts(bad).is_none(), "{bad}");
        }
        let px = cover(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255], 2, 2);
        assert_eq!(px.len(), 16);
        assert_eq!(&px[..4], &[255, 0, 0, 255]);
        assert_eq!(cover(0, 0, &[], 3, 3), vec![0; 36]);
    }
}
