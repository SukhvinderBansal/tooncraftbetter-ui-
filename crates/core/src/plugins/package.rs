//! A plugin's file (`docs/plugins.md`): a `.tooncraft-plugin` zip holding `manifest.json`,
//! `plugin.wasm` built against `tooncraft@1`, and optionally `assets/…`, `README.md`, `LICENSE` and
//! `CHANGELOG.md`. The manifest lists no files: as one is kept, the app writes the list itself
//! (`files.json` beside it), so a kept plugin whose files changed on the disk counts as absent.
//!
//! Every file is checked before anything in it is used: its size, how many entries it holds and how
//! far they unpack, plain safe paths, no links or folders posing as files, no entry shrunk past
//! reason (a zip bomb), the list and each entry's own header naming the same files, and the module
//! checked against the interface without running it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use tooncraft_engine::projfile::ZipReader;

/// The manifest's name, in a file and in its folder.
pub(crate) const MANIFEST: &str = "manifest.json";
/// The module's name.
pub(crate) const MODULE: &str = "plugin.wasm";
/// The list of a kept plugin's files, which the app writes as it keeps one.
pub(crate) const FILES: &str = "files.json";
/// What a plugin keeps beside its versions in its home: its own files, and its settings and what
/// it stores. An update keeps them, and removing the plugin deletes them.
pub(crate) const DATA: &str = "data";
pub(crate) const STORAGE: &str = "storage.json";
const KEPT_BESIDE: [&str; 2] = [DATA, STORAGE];
/// Another app's plugin manifest: a file holding it is for that app.
const OTHER_MANIFEST: &str = "craft-extension.json";
/// The app plugins are told they run in (`app.info`).
pub(crate) const APP_ID: &str = "tooncraft";
/// The newest plugin interface this app gives: `tooncraft@1`. Every older one stays.
pub(crate) const API: u32 = 1;
/// The app's version, which a plugin's `minAppVersion` is held to.
pub(crate) const APP_VERSION: &str = env!("TOONCRAFT_VERSION");
/// Ids a plugin can't take: the app's own.
const OWN_PREFIX: &str = "tooncraft.";

/// The most bytes of a plugin file, of its entries, of one entry, of all of them unpacked, and of
/// its manifest.
pub(crate) const MOST_FILE: usize = 32 << 20;
const MOST_ENTRIES: usize = 256;
pub(crate) const MOST_ENTRY: u64 = 16 << 20;
const MOST_UNPACKED: u64 = 64 << 20;
pub(crate) const MOST_MANIFEST: usize = 64 << 10;
/// How far an entry may shrink, from how big: more is a bomb.
const MOST_RATIO: u64 = 100;
const RATIO_FROM: u64 = 64 << 10;
/// The deepest and longest path inside a plugin.
const MOST_DEPTH: usize = 8;
const MOST_PATH: usize = 200;

/// Why a file can't be imported, in plain words for the import screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    NotAPlugin,
    TooBig,
    Unsafe,
    Damaged,
    Described,
    Code,
    Newer,
    OtherApp,
    NewerInstalled,
    NotKept,
}

impl Refusal {
    pub(crate) fn text(self) -> &'static str {
        match self {
            Refusal::NotAPlugin => "This isn't a ToonCraft plugin.",
            Refusal::TooBig => "This plugin is too big to import.",
            Refusal::Unsafe => "This plugin file isn't safe to open.",
            Refusal::Damaged => "This plugin file is damaged.",
            Refusal::Described => "This plugin describes itself wrongly.",
            Refusal::Code => "This plugin's code can't run in ToonCraft.",
            Refusal::Newer => "This plugin needs a newer ToonCraft.",
            Refusal::OtherApp => "This plugin is made for another app, not ToonCraft.",
            Refusal::NewerInstalled => "A newer version of this plugin is already imported.",
            Refusal::NotKept => "This plugin couldn't be saved.",
        }
    }
}

/// A file a plugin holds, as its list has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Listed {
    pub path: String,
    pub sha256: String,
    pub size: usize,
}

/// What a plugin says it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub min_app_version: String,
    pub api: u32,
    pub author: String,
    pub description: String,
    pub author_url: Option<String>,
    pub repo: Option<String>,
    pub funding_url: Option<String>,
    /// Its settings as `ui.settings` takes them (rows of switch, slider and colour): what its card
    /// shows before it first runs.
    pub settings: Vec<serde_json::Value>,
    /// Its files, as checked.
    pub files: Vec<Listed>,
    /// What its file holds ([`content_digest`]): the app's own plugins are known by it alone.
    pub digest: String,
}

/// A plugin file read and checked: its manifest, the manifest's text and every file it holds.
#[derive(Clone, Debug)]
pub(crate) struct Package {
    pub manifest: Manifest,
    pub text: Vec<u8>,
    pub files: Vec<(String, Vec<u8>)>,
}

// ---- words, names and versions

/// Whether `text`, at most `most` characters, is fit to show: nothing that hides, reorders or
/// imitates what is around it (controls, bidi marks, zero-width and other invisible characters).
pub(crate) fn shows_plainly(text: &str, most: usize) -> bool {
    text.chars().count() <= most && !text.chars().any(|c| c.is_control() || invisible(c))
}

/// Characters drawn as nothing, or that move the text around them.
fn invisible(c: char) -> bool {
    matches!(
        u32::from(c),
        0xAD | 0x34F | 0x61C | 0x115F..=0x1160 | 0x17B4..=0x17B5 | 0x180B..=0x180E
            | 0x200B..=0x200F | 0x2028..=0x202E | 0x2060..=0x206F | 0x3164
            | 0xE000..=0xF8FF | 0xFE00..=0xFE0F | 0xFEFF | 0xFFA0 | 0xFFF0..=0xFFFB
            | 0xE0000..=0xE0FFF | 0xF0000..=0x10FFFF
    )
}

/// A name Windows keeps for itself, with or without an extension.
fn windows_keeps(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).to_ascii_lowercase();
    let numbered =
        |prefix: &str| stem.strip_prefix(prefix).is_some_and(|n| n.len() == 1 && n.bytes().all(|b| b.is_ascii_digit()));
    matches!(stem.as_str(), "con" | "prn" | "aux" | "nul") || numbered("com") || numbered("lpt")
}

/// An id: lowercase, dotted, each part plain, and at least two of them.
pub(crate) fn valid_id(id: &str) -> bool {
    let plain = |part: &str| {
        !part.is_empty()
            && !part.starts_with('-')
            && !part.ends_with('-')
            && part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    id.len() <= 100 && id.split('.').count() >= 2 && id.split('.').all(plain) && !windows_keeps(id)
}

/// A setting's or a menu item's key: one plain word.
pub(crate) fn valid_key(key: &str) -> bool {
    let mut bytes = key.bytes();
    key.len() <= 32
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// `MAJOR.MINOR.PATCH` in numbers, also a folder's name.
pub(crate) fn valid_version(version: &str) -> bool {
    version_parts(version).is_some() && !version.contains('-') && version.len() <= 24
}

/// A version's numbers, what comes after a `-` left out.
pub(crate) fn version_parts(version: &str) -> Option<[u32; 3]> {
    let numbers = version.split('-').next()?;
    let mut parts = numbers
        .split('.')
        .map(|p| (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())).then(|| p.parse::<u32>().ok()).flatten());
    let version = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(version)
}

/// Whether `version` comes before `other` (neither being a version says nothing either way).
pub(crate) fn version_is_older(version: &str, other: &str) -> bool {
    version_parts(version).zip(version_parts(other)).is_some_and(|(a, b)| a < b)
}

/// A path inside a plugin: relative, plain at every step, never out of its folder.
pub(crate) fn safe_path(path: &str) -> bool {
    let plain = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && !part.ends_with('.')
            && !windows_keeps(part)
            && part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    };
    path.len() <= MOST_PATH && path.split('/').count() <= MOST_DEPTH && path.split('/').all(plain)
}

fn sha_digits(sha: &str) -> bool {
    sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A web address a manifest gives: http or https, plain, at most 200 characters.
fn web_address(url: &str) -> bool {
    let after = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    after.is_some_and(|rest| !rest.is_empty())
        && url.len() <= 200
        && shows_plainly(url, 200)
        && !url.chars().any(char::is_whitespace)
}

/// A GitHub repository as `owner/name`.
fn repository(repo: &str) -> bool {
    let plain = |part: &str| {
        !part.is_empty() && part.len() <= 100 && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    let mut parts = repo.split('/');
    matches!((parts.next(), parts.next(), parts.next()), (Some(owner), Some(name), None) if plain(owner) && plain(name))
}

// ---- the manifest

/// `text` as a manifest, if it holds up and this app can run what it describes; its files are
/// `files`. Fields this app doesn't know are passed over.
pub(crate) fn read_manifest(text: &[u8], files: Vec<Listed>) -> Result<Manifest, Refusal> {
    use serde_json::Value;
    if text.len() > MOST_MANIFEST {
        return Err(Refusal::TooBig);
    }
    let value: Value = serde_json::from_slice(text).map_err(|_| Refusal::Described)?;
    let object = value.as_object().ok_or(Refusal::Described)?;
    let field = |name: &str| object.get(name).and_then(Value::as_str).map(str::to_owned);
    let optional = |name: &str| match object.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(Refusal::Described),
    };
    let required = |name: &str| field(name).ok_or(Refusal::Described);
    let (id, name, version) = (required("id")?, required("name")?, required("version")?);
    let (min_app_version, author, description) =
        (required("minAppVersion")?, required("author")?, required("description")?);
    let api = object.get("api").and_then(Value::as_u64).ok_or(Refusal::Described)?;
    let (author_url, repo, funding_url) = (optional("authorUrl")?, optional("repo")?, optional("fundingUrl")?);
    let named = |text: &str, most: usize| !text.trim().is_empty() && shows_plainly(text, most);
    if !valid_id(&id) || id.starts_with(OWN_PREFIX) || !valid_version(&version) {
        return Err(Refusal::Described);
    }
    if !named(&name, 60) || !named(&author, 60) || !named(&description, 200) {
        return Err(Refusal::Described);
    }
    if [&author_url, &funding_url].iter().any(|url| url.as_deref().is_some_and(|url| !web_address(url))) {
        return Err(Refusal::Described);
    }
    if repo.as_deref().is_some_and(|repo| !repository(repo)) {
        return Err(Refusal::Described);
    }
    // what it needs: an interface this app has, and an app at least this one
    let needs = version_parts(&min_app_version).ok_or(Refusal::Described)?;
    let api = u32::try_from(api).map_err(|_| Refusal::Newer)?;
    if api == 0 {
        return Err(Refusal::Described);
    }
    if api > API || version_parts(APP_VERSION).is_some_and(|app| needs > app) {
        return Err(Refusal::Newer);
    }
    // its settings before it first runs, as the card would take them from `ui.settings`
    let settings = match object.get("settings") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(rows)) => rows.clone(),
        Some(_) => return Err(Refusal::Described),
    };
    if super::api::read_settings(&settings, &id, &serde_json::Map::new()).is_err() {
        return Err(Refusal::Described);
    }
    let digest = content_digest(text, &files);
    Ok(Manifest {
        id,
        name,
        version,
        min_app_version,
        api,
        author,
        description,
        author_url,
        repo,
        funding_url,
        settings,
        files,
        digest,
    })
}

/// What a plugin's file holds, as one SHA-256: of its manifest's text and of the list of its other
/// files the app makes (each path, size and SHA-256, in path order). The same for a file however it
/// was zipped, and for the plugin kept from it.
pub(crate) fn content_digest(manifest: &[u8], files: &[Listed]) -> String {
    let mut listed: Vec<&Listed> = files.iter().collect();
    listed.sort_by(|a, b| a.path.cmp(&b.path));
    let mut all = Vec::with_capacity(manifest.len() + 80 * listed.len());
    all.extend_from_slice(format!("{}\n", manifest.len()).as_bytes());
    all.extend_from_slice(manifest);
    for f in listed {
        all.extend_from_slice(format!("\n{}\n{}\n{}", f.path, f.size, f.sha256).as_bytes());
    }
    sha256(&all)
}

// ---- the file

/// `bytes` as a plugin file: every entry checked for what it claims (sizes, paths, how far it
/// shrinks), its manifest read and its module checked; nothing run.
pub(crate) fn read_package(bytes: &[u8]) -> Result<Package, Refusal> {
    if bytes.len() > MOST_FILE {
        return Err(Refusal::TooBig);
    }
    let zip = ZipReader::new(bytes).ok_or(Refusal::NotAPlugin)?;
    let mut seen = HashSet::new();
    let (mut count, mut unpacked) = (0_usize, 0_u64);
    for entry in zip.facts() {
        count += 1;
        unpacked = unpacked.saturating_add(entry.size);
        let manifest_too_big = entry.name == MANIFEST && entry.size > MOST_MANIFEST as u64;
        if count > MOST_ENTRIES || entry.size > MOST_ENTRY || unpacked > MOST_UNPACKED || manifest_too_big {
            return Err(Refusal::TooBig);
        }
        let shrunk = entry.size >= RATIO_FROM && entry.size / entry.compressed.max(1) > MOST_RATIO;
        if !entry.plain || entry.encrypted || shrunk || !safe_path(entry.name) {
            return Err(Refusal::Unsafe);
        }
        if !seen.insert(entry.name.to_ascii_lowercase()) {
            return Err(Refusal::Unsafe);
        }
    }
    if !zip.names_agree() {
        return Err(Refusal::Unsafe);
    }
    let names: Vec<String> = zip.names().map(str::to_owned).collect();
    if zip.size(MANIFEST).is_none() {
        return Err(if names.iter().any(|n| n == OTHER_MANIFEST) { Refusal::OtherApp } else { Refusal::NotAPlugin });
    }
    let text = zip.read(MANIFEST).ok_or(Refusal::Damaged)?;
    // the list is the app's to write; and code it must have
    if names.iter().any(|n| n == FILES) || !names.iter().any(|n| n == MODULE) {
        return Err(Refusal::Described);
    }
    let mut files = Vec::with_capacity(names.len());
    let mut listed = Vec::with_capacity(names.len());
    for name in names.into_iter().filter(|n| n != MANIFEST) {
        let data = zip.read(&name).ok_or(Refusal::Damaged)?;
        if name == MODULE {
            match super::host::check_module(&data) {
                super::host::ModuleCheck::Fits => {}
                super::host::ModuleCheck::OtherApp => return Err(Refusal::OtherApp),
                super::host::ModuleCheck::Unfit => return Err(Refusal::Code),
            }
        }
        listed.push(Listed { path: name.clone(), sha256: sha256(&data), size: data.len() });
        files.push((name, data));
    }
    let manifest = read_manifest(&text, listed)?;
    Ok(Package { manifest, text, files })
}

/// What a plugin file at `path` holds, read if it is a plain file of a size worth reading: a pipe
/// would block for ever, a device has no end.
pub(crate) fn read_plugin_file(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(MOST_FILE as u64 + 1).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

// ---- kept on the disk

/// `path`, if it is a plain file of at most `most` bytes.
pub(crate) fn read_capped(path: &Path, most: usize) -> Option<Vec<u8>> {
    let facts = std::fs::symlink_metadata(path).ok()?;
    if !facts.is_file() || facts.len() > most as u64 {
        return None;
    }
    std::fs::read(path).ok()
}

/// `bytes` written to `path` whole: beside it first, then moved into place, its folder made.
pub(crate) fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    crate::write_whole(path, bytes)
}

/// The list of a kept plugin's files, as the app writes it beside them.
fn files_list(files: &[Listed]) -> Vec<u8> {
    let listed: Vec<serde_json::Value> =
        files.iter().map(|f| serde_json::json!({ "path": f.path, "sha256": f.sha256, "size": f.size })).collect();
    serde_json::to_vec_pretty(&listed).unwrap_or_default()
}

/// The plugin `package` kept in `store` (`<store>/<id>/<version>/`): written beside its place and
/// moved in whole, its older versions let go of, what it keeps beside them left as it is. False if
/// it couldn't be.
pub(crate) fn keep(store: &Path, package: &Package) -> bool {
    let m = &package.manifest;
    let home = store.join(&m.id);
    let fresh = home.join(format!(".{}.incoming", m.version));
    let _ = std::fs::remove_dir_all(&fresh);
    let written = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(&fresh)?;
        for (path, data) in &package.files {
            let to = fresh.join(path);
            if let Some(folder) = to.parent() {
                std::fs::create_dir_all(folder)?;
            }
            std::fs::write(&to, data)?;
        }
        std::fs::write(fresh.join(MANIFEST), &package.text)?;
        std::fs::write(fresh.join(FILES), files_list(&m.files))?;
        let place = home.join(&m.version);
        let _ = std::fs::remove_dir_all(&place);
        std::fs::rename(&fresh, &place)
    })();
    if let Err(e) = written {
        log::warn!("a plugin couldn't be kept: {}: {e}", m.id);
        let _ = std::fs::remove_dir_all(&fresh);
        return false;
    }
    // the other versions go; what it keeps beside them stays
    if let Ok(entries) = std::fs::read_dir(&home) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name != m.version && !KEPT_BESIDE.contains(&name.as_str()) && !name.starts_with('.') {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
    true
}

/// Plugin `id` gone from `store`, with everything it kept. False if some of it stayed.
pub(crate) fn forget(store: &Path, id: &str) -> bool {
    if !valid_id(id) {
        return false;
    }
    let home = store.join(id);
    match std::fs::remove_dir_all(&home) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(e) => {
            log::warn!("a plugin couldn't be removed: {id}: {e}");
            false
        }
    }
}

/// The paths of the files under `folder`, `prefix` before each.
fn paths_under(folder: &Path, prefix: &str, found: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            paths_under(&entry.path(), &format!("{prefix}{name}/"), found);
        } else {
            found.push(format!("{prefix}{name}"));
        }
        if found.len() > MOST_ENTRIES + 2 {
            return;
        }
    }
}

/// The plugin kept in `folder`, if all of it is as the list written as it was kept says, and it
/// is `id` at `version`.
pub(crate) fn read_folder(folder: &Path, id: &str, version: &str) -> Option<Manifest> {
    let text = read_capped(&folder.join(MANIFEST), MOST_MANIFEST)?;
    let list = read_capped(&folder.join(FILES), MOST_MANIFEST)?;
    let listed: serde_json::Value = serde_json::from_slice(&list).ok()?;
    let mut found = Vec::new();
    paths_under(folder, "", &mut found);
    let mut paths = HashSet::new();
    let mut files = Vec::new();
    for item in listed.as_array()? {
        let path = item.get("path")?.as_str()?.to_owned();
        let sha = item.get("sha256")?.as_str()?.to_owned();
        let size = usize::try_from(item.get("size")?.as_u64()?).ok()?;
        if !safe_path(&path) || !sha_digits(&sha) || !paths.insert(path.clone()) {
            return None;
        }
        files.push(Listed { path, sha256: sha, size });
    }
    // exactly what is listed, besides the manifest and the list
    if found.len() != files.len() + 2 || !found.iter().all(|f| f == MANIFEST || f == FILES || paths.contains(f)) {
        return None;
    }
    for f in &files {
        let data = read_capped(&folder.join(&f.path), f.size)?;
        if data.len() != f.size || sha256(&data) != f.sha256 {
            return None;
        }
        if f.path == MODULE && super::host::check_module(&data) != super::host::ModuleCheck::Fits {
            return None;
        }
    }
    let manifest = read_manifest(&text, files).ok()?;
    (manifest.id == id && manifest.version == version).then_some(manifest)
}

/// Every plugin kept in `store` that holds up, the newest of each, by id. What was left half done
/// goes; a folder that doesn't hold up is passed over and left, in case the fault is ours.
pub(crate) fn read_all(store: &Path) -> Vec<Manifest> {
    let mut kept = Vec::new();
    let Ok(entries) = std::fs::read_dir(store) else { return kept };
    for entry in entries.flatten() {
        let Some(id) = entry.file_name().to_str().map(str::to_owned) else { continue };
        if !valid_id(&id) || !entry.file_type().is_ok_and(|k| k.is_dir()) {
            continue;
        }
        let mut newest: Option<Manifest> = None;
        let Ok(versions) = std::fs::read_dir(entry.path()) else { continue };
        for version in versions.flatten() {
            let name = version.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                let _ = std::fs::remove_dir_all(version.path());
                continue;
            }
            if KEPT_BESIDE.contains(&name.as_str()) || !valid_version(&name) {
                continue;
            }
            match read_folder(&version.path(), &id, &name) {
                Some(m) if newest.as_ref().is_none_or(|n| version_is_older(&n.version, &m.version)) => newest = Some(m),
                Some(_) => {}
                None => log::warn!("a kept plugin doesn't hold up: {id} {name}"),
            }
        }
        kept.extend(newest);
    }
    kept.sort_by(|a, b| a.id.cmp(&b.id));
    kept
}

/// The folder plugin `id` at `version` is kept in.
pub(crate) fn version_folder(store: &Path, id: &str, version: &str) -> PathBuf {
    store.join(id).join(version)
}

/// The module of plugin `id` at `version` kept in `store`, if all of it holds up as it did.
pub(crate) fn read_code(store: &Path, id: &str, version: &str) -> Option<Vec<u8>> {
    let folder = version_folder(store, id, version);
    let manifest = read_folder(&folder, id, version)?;
    let listed = manifest.files.iter().find(|f| f.path == MODULE)?;
    let data = read_capped(&folder.join(MODULE), listed.size)?;
    (sha256(&data) == listed.sha256).then_some(data)
}

/// File `path` of plugin `id` at `version`'s `assets/`, if it is one it was kept with.
pub(crate) fn read_asset(store: &Path, id: &str, version: &str, path: &str) -> Option<Vec<u8>> {
    if !safe_path(path) {
        return None;
    }
    let full = format!("assets/{path}");
    let folder = version_folder(store, id, version);
    let list = read_capped(&folder.join(FILES), MOST_MANIFEST)?;
    let listed: serde_json::Value = serde_json::from_slice(&list).ok()?;
    let item = listed.as_array()?.iter().find(|i| i.get("path").and_then(serde_json::Value::as_str) == Some(&full))?;
    let size = usize::try_from(item.get("size")?.as_u64()?).ok()?;
    let sha = item.get("sha256")?.as_str()?;
    let data = read_capped(&folder.join(&full), size)?;
    (sha256(&data) == sha).then_some(data)
}

/// SHA-256 of `data`, in lowercase hex.
pub(crate) fn sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];
    let mut h: [u32; 8] =
        [0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a, 0x510e_527f, 0x9b05_688c, 0x1f83_d9ab, 0x5be0_cd19];
    let mut message = data.to_vec();
    message.push(0x80);
    message.resize(message.len() + (64 + 56 - message.len() % 64) % 64, 0);
    message.extend_from_slice(&(data.len() as u64 * 8).to_be_bytes());
    for block in message.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (word, bytes) in w.iter_mut().zip(block.as_chunks::<4>().0) {
            *word = u32::from_be_bytes(*bytes);
        }
        for i in 16..64 {
            let at = |back: usize| w.get(i - back).copied().unwrap_or(0);
            let (a, b) = (at(15), at(2));
            let s0 = a.rotate_right(7) ^ a.rotate_right(18) ^ (a >> 3);
            let s1 = b.rotate_right(17) ^ b.rotate_right(19) ^ (b >> 10);
            let word = at(16).wrapping_add(s0).wrapping_add(at(7)).wrapping_add(s1);
            if let Some(slot) = w.get_mut(i) {
                *slot = word;
            }
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut last] = h;
        for (k, word) in K.iter().zip(&w) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ (!e & g);
            let t1 = last.wrapping_add(s1).wrapping_add(choice).wrapping_add(*k).wrapping_add(*word);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(majority);
            last = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (sum, add) in h.iter_mut().zip([a, b, c, d, e, f, g, last]) {
            *sum = sum.wrapping_add(add);
        }
    }
    h.iter().map(|word| format!("{word:08x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_is_the_standard_one() {
        assert_eq!(sha256(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn names_paths_and_versions_hold_up_or_not() {
        assert!(valid_id("jane.grid-tools") && valid_id("io.github.artcraftandroid.colour-tools"));
        assert!(!valid_id("jane") && !valid_id("Jane.grid") && !valid_id("jane..grid") && !valid_id("con.x"));
        assert!(safe_path("assets/a.png") && !safe_path("../a") && !safe_path("/a") && !safe_path("a/.b"));
        assert!(!safe_path("assets\\a.png") && !safe_path("aux/a"));
        assert_eq!(version_parts("0.0.1-beta"), Some([0, 0, 1]));
        assert!(valid_version("1.2.3") && !valid_version("1.2") && !valid_version("1.2.3-beta"));
        assert!(version_is_older("1.2.3", "1.10.0"));
        assert!(shows_plainly("Grid Tools", 60) && !shows_plainly("a\u{202E}b", 60) && !shows_plainly("a\nb", 60));
    }
}
