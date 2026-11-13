//! The project file (`.tsproj`): a zip of stored entries holding one folder, named after the
//! project's UUID, with
//!
//! - `data`: the project (its name, canvas, scenes, the pictures' places, the editor's state),
//! - `Animations/<scene>.tsanim`: each scene's rows, drawings and layers,
//! - `Textures/<picture>`: each painted layer's picture, cropped (see `texture`),
//! - `Thumbnails/<scene>.png`: each scene's first frame, 600 pixels on its long side.
//!
//! `data` and the scenes are SQLite databases whose rows hold JSON with two-letter keys; older
//! files hold the same JSON as plain files, which we read too. We write the database form.
//!
//! What our model doesn't hold (symbols, text, paths, cameras, sound, effects, blend modes,
//! keyframes beyond the first) is left out on reading, and said so in [`Opened::skipped`].

mod ids;
mod json;
mod png;
mod read;
mod sqlite;
mod sqlitewrite;
mod write;
mod zip;

use std::path::Path;

pub use ids::{FileIds, Kind};

use crate::onion::OnionSkin;
use crate::playback::Loop;
use crate::project::Project;

/// The project file's extension.
pub const EXTENSION: &str = "tsproj";

/// Why a project couldn't be read or written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Neither a project file nor a project folder.
    NotAProject(String),
    /// Made by a newer version than we read.
    Unsupported(String),
    /// A project file missing what every project has.
    Damaged(String),
    /// The system couldn't read or write a file.
    Io(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotAProject(why) => write!(f, "not a project: {why}"),
            Error::Unsupported(why) => write!(f, "made by a newer version: {why}"),
            Error::Damaged(why) => write!(f, "damaged: {why}"),
            Error::Io(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for Error {}

/// The editor's state the file keeps with the project.
#[derive(Clone, Debug, PartialEq)]
pub struct EditState {
    /// The open scene.
    pub scene: usize,
    /// The current frame, from 1.
    pub frame: u32,
    /// The selected row, counted from the top.
    pub layer: usize,
    /// The selected layer of the current drawing, counted from the top.
    pub drawing_layer: usize,
    pub onion: OnionSkin,
    pub onion_enabled: bool,
    pub looping: Loop,
    pub magnetic: bool,
    pub keyframe_mode: bool,
}

impl Default for EditState {
    fn default() -> EditState {
        EditState {
            scene: 0,
            frame: 1,
            layer: 0,
            drawing_layer: 0,
            onion: OnionSkin::default(),
            onion_enabled: false,
            looping: Loop::default(),
            magnetic: true,
            keyframe_mode: false,
        }
    }
}

/// A project read from a file.
#[derive(Clone, Debug)]
pub struct Opened {
    pub project: Project,
    pub state: EditState,
    /// What was left out or changed, in our words ("text layer", "symbol scene" …), and how many.
    pub skipped: Vec<(String, usize)>,
}

/// Reads a project file (a zip holding one project folder).
pub fn read(bytes: &[u8]) -> Result<Opened, Error> {
    let zip = zip::ZipReader::new(bytes).ok_or_else(|| Error::NotAProject("not a zip archive".into()))?;
    // the folder holding `data`: the shallowest, other than a system's own side folders
    let folder = zip
        .names()
        .filter(|n| !n.starts_with("__MACOSX/"))
        .filter_map(|n| n.strip_suffix("data").filter(|p| p.is_empty() || p.ends_with('/')))
        .min_by_key(|p| p.matches('/').count())
        .map(str::to_owned)
        .ok_or_else(|| Error::NotAProject("no project folder in the archive".into()))?;
    read::project(&ZipSource { zip, folder })
}

/// Reads an unpacked project folder.
pub fn read_folder(path: &Path) -> Result<Opened, Error> {
    if !path.join("data").is_file() {
        return Err(Error::NotAProject(format!("no project data in {}", path.display())));
    }
    read::project(&FolderSource { root: path.to_path_buf() })
}

/// The project file for `project` and the editor's `state`, dated `unix_seconds` (UTC).
pub fn write(project: &Project, state: &EditState, unix_seconds: i64) -> Result<Vec<u8>, Error> {
    write::project(project, state, unix_seconds)
}

/// The file name for a project called `name`: the characters a file name can't hold become `_`.
pub fn file_name(name: &str) -> String {
    let parts: Vec<&str> =
        name.split(|c: char| c.is_control() || "/\\:*?\"<>|".contains(c)).filter(|p| !p.is_empty()).collect();
    let stem = parts.join("_");
    let stem = stem.trim();
    format!("{}.{EXTENSION}", if stem.is_empty() || stem.starts_with('.') { "_" } else { stem })
}

/// Where the project's files come from: inside an archive, or a folder.
trait Source {
    /// The file at `path` (inside the project folder, `/`-separated), if there is one.
    fn file(&self, path: &str) -> Option<Vec<u8>>;
}

struct ZipSource<'a> {
    zip: zip::ZipReader<'a>,
    /// The project folder's path in the archive, with its `/`.
    folder: String,
}

impl Source for ZipSource<'_> {
    fn file(&self, path: &str) -> Option<Vec<u8>> {
        self.zip.read(&format!("{}{path}", self.folder))
    }
}

struct FolderSource {
    root: std::path::PathBuf,
}

impl Source for FolderSource {
    fn file(&self, path: &str) -> Option<Vec<u8>> {
        let mut at = self.root.clone();
        for part in path.split('/') {
            // only plain names: nothing read from the file may lead out of the folder
            if part.is_empty() || part == "." || part == ".." || part.contains('\\') || part.contains(':') {
                return None;
            }
            at.push(part);
        }
        let len = std::fs::metadata(&at).ok()?.len();
        if len > zip::MAX_ENTRY {
            return None;
        }
        std::fs::read(at).ok()
    }
}

#[cfg(test)]
pub(crate) mod tests;
