//! Plugins (`docs/plugins.md`): WebAssembly modules people import, or that come with the app, which
//! add to it: commands, menu items, panels, settings, filters, brushes, a brush engine, keys and the
//! interface's colours, and anything the app can do to a project. There is ONE plugin system: the
//! plugins that come with the app are files of the same kind, kept and run exactly as imported ones
//! are; the app holds no code for any one plugin.
//!
//! - The Plugins page lists them, turns each on and off, imports and removes them; what each is set
//!   to and whether it is on are kept in the plugin folder.
//! - Each plugin that is on runs on a thread of its own (`host.rs`), told everything as messages,
//!   calling the API (`api.rs`); what it puts in the app is read from it as the interfaces ask.
//! - **Restricted mode**: while it's on, plugins from outside the app (anything the app didn't come
//!   with, or a file imported over one it did) don't run. It's on as the app is installed.
//! - **Safe mode**: while the app is in the foreground with plugins running, a note in the plugin
//!   folder names them. Found on a start, the app ended there with them running (it crashed or was
//!   killed): until the app asks whether to start with them off, they don't start.
//! - The plugins the app comes with are added to the folder the first time it comes with each, off,
//!   and from then on are like any imported plugin (removed, they stay removed).

mod api;
mod artwork;
mod bundled;
pub(crate) mod caps;
pub(crate) mod commands;
mod host;
mod package;
mod panel;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use serde_json::{Value, json};

pub use commands::CommandInfo;
use host::{HostShared, PluginEvent, Stop};
pub use panel::{PanelBody, PanelRow, PluginPanel};

use crate::keys::{KeyCombo, Shortcut};

/// What a plugin's card shows, and what it put in the app.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub author: String,
    pub author_url: Option<String>,
    pub repo: Option<String>,
    /// It came with the app (and is the app's own file of it).
    pub bundled: bool,
    /// Whether it is running.
    pub on: bool,
    /// Why it does nothing, to show on it.
    pub problem: Option<String>,
    /// What it may reach, in a sentence.
    pub access: String,
    /// What it has put in the app while it runs, a phrase each ("3 commands", "a brush engine for
    /// .kpp files").
    pub adds: Vec<String>,
    /// Its settings and its card's rows, while it runs.
    pub settings: Vec<PluginSetting>,
    pub actions: Vec<PluginAction>,
}

/// One of a plugin's settings, shown on its card; `key` is `<plugin id>.<key>`.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum PluginSetting {
    Switch { key: String, label: String, on: bool },
    Slider { key: String, label: String, least: f32, most: f32, step: f32, value: f32, unit: String },
    Colour { key: String, label: String, rgb: u32 },
}

/// `value` stepped from `least` and kept between `least` and `most`.
pub(crate) fn stepped(value: f32, least: f32, most: f32, step: f32) -> f32 {
    if !value.is_finite() {
        return least;
    }
    let s = if step > 0.0 { least + ((value - least) / step).round() * step } else { value };
    s.clamp(least, most)
}

impl PluginSetting {
    pub(crate) fn key(&self) -> &str {
        match self {
            PluginSetting::Switch { key, .. }
            | PluginSetting::Slider { key, .. }
            | PluginSetting::Colour { key, .. } => key,
        }
    }

    /// Its value as a plugin is told it.
    pub(crate) fn value(&self) -> Value {
        match self {
            PluginSetting::Switch { on, .. } => json!(on),
            PluginSetting::Slider { value, .. } => json!(value),
            PluginSetting::Colour { rgb, .. } => json!(rgb),
        }
    }

    /// Set to `value`, if it is one of its kind: whether it took it.
    pub(crate) fn set(&mut self, value: &Value) -> Option<()> {
        match self {
            PluginSetting::Switch { on, .. } => *on = value.as_bool()?,
            PluginSetting::Slider { value: v, least, most, step, .. } => {
                *v = stepped(value.as_f64()? as f32, *least, *most, *step);
            }
            PluginSetting::Colour { rgb, .. } => {
                *rgb = u32::try_from(value.as_u64()?).ok().filter(|&c| c <= 0xFF_FFFF)?
            }
        }
        Some(())
    }
}

/// Something a plugin does when its row is tapped: `key` is `<plugin id>.<id>`.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PluginAction {
    pub key: String,
    pub label: String,
    pub place: PluginPlace,
}

/// Where a plugin's row is listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PluginPlace {
    /// On its card on the Plugins page.
    Card,
    /// In the editor's menu, under Plugins.
    Menu,
    /// In a timeline row's menu, after the app's own: run with that row selected.
    Row,
    /// In the drawing menu, after the app's own: run on the current drawing.
    Drawing,
    /// In the Layers panel's layer menu, after the app's own: run on the selected layer.
    Layer,
}

impl PluginPlace {
    pub(crate) fn named(name: &str) -> Option<PluginPlace> {
        match name {
            "card" => Some(PluginPlace::Card),
            "menu" => Some(PluginPlace::Menu),
            "row" => Some(PluginPlace::Row),
            "drawing" => Some(PluginPlace::Drawing),
            "layer" => Some(PluginPlace::Layer),
            _ => None,
        }
    }
}

/// A filter a plugin offers, as the menus list it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PluginFilterInfo {
    pub key: String,
    pub label: String,
    /// The plugin's name.
    pub plugin: String,
}

/// The interface's colours as plugins set them (`ui.look`): none, the app's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct PluginLook {
    pub accent: Option<u32>,
    pub surround: Option<u32>,
}

/// What a plugin file is, for the screen that asks whether to import it. `refused`: it can't be,
/// and why; nothing else is set.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PluginOffer {
    pub name: String,
    /// Its version and author (as it says, not checked), and what it can do.
    pub message: String,
    pub refused: Option<String>,
}

/// What the app asks on a start after it ended in the foreground with plugins running.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SafeModeOffer {
    pub ids: Vec<String>,
    pub names: Vec<String>,
    pub message: String,
}

/// A header of a request or an answer.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PluginHeader {
    pub name: String,
    pub value: String,
}

/// An HTTP request a plugin made.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PluginRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<PluginHeader>,
    pub body: Vec<u8>,
}

/// Its answer: `status` 0 and `error` if it couldn't be made.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PluginResponse {
    pub status: u16,
    pub headers: Vec<PluginHeader>,
    pub body: Vec<u8>,
    pub error: Option<String>,
}

/// The app's way to do what plugins ask that only the platform can: woken to read what a plugin
/// changed, a request made, a file picked. Called from plugins' threads, never the interface's.
#[uniffi::export(with_foreign)]
pub trait PluginPlatform: Send + Sync {
    /// A plugin changed something the interface shows (a panel, a menu item, a notice, a command
    /// for the app to do, the project): the app reads it again on its own thread, soon.
    fn wake(&self);
    /// An HTTP request a plugin made, done whole, waiting for the answer (on a thread of its own).
    fn fetch(&self, request: PluginRequest) -> PluginResponse;
    /// The system's file picker shown for plugin `plugin`'s request `request`, taking files of the
    /// `accept` types (MIME types; none: any); false if this app can't show one. The file comes back
    /// through [`Plugins::file_picked`].
    fn pick_file(&self, plugin: String, request: u64, accept: Vec<String>) -> bool;
}

/// What turning Restricted mode off asks first.
pub const FULL_ACCESS_WARNING: &str = "Plugins can do anything ToonCraft can do, including reading and changing your projects and using the internet. Only turn on plugins from people you trust.";
/// What the import screen says a plugin can do.
const FULL_ACCESS_SENTENCE: &str = "This plugin can do anything ToonCraft can do, including reading and changing your projects, reading and writing its own files and using the internet. Only turn it on if you trust who made it.";
/// What a card says of a plugin's reach.
const BUNDLED_ACCESS: &str = "Comes with ToonCraft. Full access: it can do anything ToonCraft can do.";
const OUTSIDE_ACCESS: &str = "From outside ToonCraft. Full access: it can do anything ToonCraft can do, including reading and changing your projects and using the internet.";
/// What a plugin from outside the app shows on its card while Restricted mode is on.
pub(crate) const RESTRICTED_NOTE: &str = "Restricted mode is on, so plugins from outside ToonCraft don't run. Turn it off at the top of this page to use this one.";
/// What the import screen adds while Restricted mode is on.
const RESTRICTED_OFFER: &str = " Restricted mode is on: turn it off on the Plugins page to use this plugin.";

/// Files in the plugin folder: Restricted mode (`on`/`off`), the plugins running in the
/// foreground, those on, the app's own added, and those someone imported another file over.
const RESTRICTED_FILE: &str = "restricted";
const LIVE_FILE: &str = "live";
const ON_FILE: &str = "on.json";
const ADDED_FILE: &str = "added";

/// One plugin kept, as the list has it.
#[derive(Clone, Debug)]
struct Kept {
    manifest: package::Manifest,
    on: bool,
    problem: Option<String>,
}

#[derive(Debug, Default)]
struct Listed {
    files: Vec<Kept>,
    /// The ids of the plugins the app came with that it has added (removed, they stay removed).
    added: HashSet<String>,
    /// The plugins from outside the app someone has on, held off while Restricted mode is on.
    restricted_on: HashSet<String>,
}

/// Safe mode's state.
#[derive(Debug, Default)]
struct SafeMode {
    offer: Option<Vec<String>>,
    foreground: bool,
    noted: Vec<String>,
}

/// What the plugins were last told of the project, to tell what changed.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Watched {
    opens: u64,
    revision: u64,
    strokes: u64,
    layers: usize,
    colour: u32,
    tool: Option<crate::editor::Tool>,
    frame: u32,
}

/// The plugins: the list, those running and what they reach.
#[derive(uniffi::Object)]
pub struct Plugins {
    list: Mutex<Listed>,
    /// The folder plugins are kept in, `<id>/<version>/` each. None: none can be.
    store: Option<PathBuf>,
    /// The plugin files the app comes with, by name, and their ids.
    bundled: Vec<(String, Vec<u8>)>,
    /// The app's own file of each plugin it comes with, by id: what it holds ([`package::content_digest`]).
    /// Restricted mode trusts a plugin by this alone.
    shipped: HashMap<String, String>,
    /// The plugins running.
    hosts: Mutex<Vec<Arc<HostShared>>>,
    /// Those that stopped by themselves since the list was last read, and why.
    stopped: Mutex<Vec<(String, Stop)>>,
    /// The events any plugin running listens for.
    listening: AtomicU64,
    /// ToonCraft's side (the session plugins work on), and its capabilities as each plugin's host
    /// is handed them.
    app: Arc<artwork::ToonApp>,
    side: caps::AppSide,
    /// The app's commands plugins ran that only the interface can do, for its next turn.
    commands_queue: Mutex<Vec<Shortcut>>,
    platform: Mutex<Option<Arc<dyn PluginPlatform>>>,
    /// The plugin whose panel shows, if one does.
    panel: Mutex<Option<Arc<HostShared>>>,
    restricted: AtomicBool,
    safe: Mutex<SafeMode>,
    watched: Mutex<Watched>,
    /// Moves on with every change the interfaces show (the list, a card, the look).
    generation: AtomicU64,
    /// The look as last gathered, and the generation it was gathered at.
    look_cache: Mutex<(u64, PluginLook)>,
    /// The values held as last gathered, and the generation they were gathered at.
    held_cache: Mutex<(u64, crate::app_values::Held)>,
    me: Weak<Plugins>,
}

impl Drop for Plugins {
    /// Gone (the app closing, or killed): every plugin's thread ends. The note safe mode reads is
    /// left as it is: only going to the background clears it.
    fn drop(&mut self) {
        for host in lock(&self.hosts).drain(..) {
            host.stop();
        }
    }
}

impl std::fmt::Debug for Plugins {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Plugins").field("store", &self.store).finish_non_exhaustive()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn read_lines(path: &Path) -> Vec<String> {
    let text = package::read_capped(path, 64 << 10).unwrap_or_default();
    String::from_utf8_lossy(&text).lines().map(str::trim).filter(|l| package::valid_id(l)).map(str::to_owned).collect()
}

fn write_lines(path: &Path, ids: &HashSet<String>) -> bool {
    let mut lines: Vec<&str> = ids.iter().map(String::as_str).collect();
    lines.sort_unstable();
    package::write_whole(path, lines.join("\n").as_bytes())
        .map_err(|e| log::warn!("the plugin folder couldn't be written: {e}"))
        .is_ok()
}

/// Restricted mode as written down in `store`; none if it never was.
fn read_restricted(store: &Path) -> Option<bool> {
    let text = package::read_capped(&store.join(RESTRICTED_FILE), 16)?;
    match String::from_utf8_lossy(&text).trim() {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

fn write_restricted(store: &Path, on: bool) -> bool {
    package::write_whole(&store.join(RESTRICTED_FILE), if on { b"on" } else { b"off" })
        .map_err(|e| log::warn!("Restricted mode couldn't be kept: {e}"))
        .is_ok()
}

/// Which plugins are on, as `store` has it.
fn read_on(store: &Path) -> serde_json::Map<String, Value> {
    let read = package::read_capped(&store.join(ON_FILE), 1 << 20);
    read.and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

impl Plugins {
    /// The plugins kept in `store` (none: kept nowhere), the app's own `bundled` added the first time
    /// it comes with each.
    pub(crate) fn kept_in(store: Option<PathBuf>, bundled: &[(&str, &[u8])]) -> Arc<Plugins> {
        if let Some(store) = &store
            && let Err(e) = std::fs::create_dir_all(store)
        {
            log::warn!("the plugin folder couldn't be made: {e}");
        }
        let restricted = store.as_deref().and_then(read_restricted);
        let live = store.as_deref().map(|s| read_lines(&s.join(LIVE_FILE))).unwrap_or_default();
        let shipped = bundled
            .iter()
            .filter_map(|(_, b)| package::read_package(b).ok().map(|p| (p.manifest.id, p.manifest.digest)))
            .collect();
        let plugins = Arc::new_cyclic(|me| {
            let app = artwork::ToonApp::new(me.clone());
            let side = app.side();
            Plugins {
                list: Mutex::new(Listed::default()),
                store,
                bundled: bundled.iter().map(|(n, b)| ((*n).to_owned(), b.to_vec())).collect(),
                shipped,
                hosts: Mutex::new(Vec::new()),
                stopped: Mutex::new(Vec::new()),
                listening: AtomicU64::new(0),
                app,
                side,
                commands_queue: Mutex::new(Vec::new()),
                platform: Mutex::new(None),
                panel: Mutex::new(None),
                restricted: AtomicBool::new(restricted.unwrap_or(true)),
                safe: Mutex::new(SafeMode::default()),
                watched: Mutex::new(Watched::default()),
                generation: AtomicU64::new(1),
                look_cache: Mutex::new((0, PluginLook::default())),
                held_cache: Mutex::new((0, crate::app_values::Held::default())),
                me: me.clone(),
            }
        });
        plugins.read_store();
        plugins.add_bundled();
        // Restricted mode as the app first comes to it: on, unless plugins from outside the app were
        // kept before (they go on as they were); written down once
        if restricted.is_none() {
            let on = {
                let list = plugins.listed();
                !list.files.iter().any(|p| plugins.community(&list, &p.manifest.id))
            };
            plugins.restricted.store(on, Ordering::Relaxed);
            if let Some(store) = plugins.store.as_deref() {
                write_restricted(store, on);
            }
        }
        // the plugins running in the foreground when the app last ended, held until it asks
        {
            let list = plugins.listed();
            let held: Vec<String> =
                live.iter().filter(|id| list.files.iter().any(|p| p.manifest.id == **id)).cloned().collect();
            let mut safe = lock(&plugins.safe);
            safe.offer = (!held.is_empty()).then_some(held);
            safe.noted = live;
        }
        plugins.start_those_on();
        plugins
    }

    /// The list read from the folder: each plugin that holds up, on as it was kept.
    fn read_store(&self) {
        let Some(store) = self.store.clone() else { return };
        let on = read_on(&store);
        let mut list = self.listed();
        list.files = package::read_all(&store)
            .into_iter()
            .map(|manifest| {
                let on = on.get(&manifest.id).and_then(Value::as_bool).unwrap_or(false);
                Kept { manifest, on, problem: None }
            })
            .collect();
        list.added = read_lines(&store.join(ADDED_FILE)).into_iter().collect();
    }

    /// Each plugin the app comes with, added the first time it comes with it: through the door an
    /// import goes by, off, and from then on like any other plugin. One the folder holds older
    /// takes the newer file, as an import of it would, kept on or off as it was, its settings kept.
    /// Written down as added before it is, so one removed since stays removed.
    fn add_bundled(&self) {
        let Some(store) = self.store.clone() else { return };
        let mut taking = Vec::new();
        {
            let mut list = self.listed();
            for (name, bytes) in &self.bundled {
                let package = match package::read_package(bytes) {
                    Ok(p) => p,
                    Err(refusal) => {
                        log::warn!("{name}, which comes with the app, doesn't hold up: {refusal:?}");
                        continue;
                    }
                };
                let id = package.manifest.id.clone();
                let kept = list.files.iter().find(|p| p.manifest.id == id).map(|p| p.manifest.version.clone());
                let noted = list.added.contains(&id);
                let take = match &kept {
                    // removed since it was added
                    None => !noted,
                    // taken again only if this one is newer
                    Some(kept) => package::version_is_older(kept, &package.manifest.version),
                };
                list.added.insert(id.clone());
                if take {
                    taking.push((name.clone(), package, kept.is_none()));
                }
            }
            write_lines(&store.join(ADDED_FILE), &list.added);
        }
        let mut failed = Vec::new();
        for (name, package, new) in taking {
            let id = package.manifest.id.clone();
            // kept as any imported file is, by the same door
            if let Err(refusal) = self.take_in(package, false) {
                log::warn!("{name}, which comes with the app, couldn't be added: {refusal:?}");
                if new {
                    failed.push(id);
                }
            }
        }
        // to be tried again on the next start
        if !failed.is_empty() {
            let mut list = self.listed();
            for id in failed {
                list.added.remove(&id);
            }
            write_lines(&store.join(ADDED_FILE), &list.added);
        }
    }

    /// The list, with whatever stopped by itself since it was last read shown as stopped.
    fn listed(&self) -> MutexGuard<'_, Listed> {
        let mut list = lock(&self.list);
        let stopped = std::mem::take(&mut *lock(&self.stopped));
        if !stopped.is_empty() {
            for (id, stop) in stopped {
                if let Some(p) = list.files.iter_mut().find(|p| p.manifest.id == id) {
                    p.on = false;
                    p.problem = Some(stop.text().to_owned());
                }
            }
            self.keep_on(&list);
        }
        list
    }

    /// Which plugins are on, kept in the folder.
    fn keep_on(&self, list: &Listed) {
        let Some(store) = self.store.as_deref() else { return };
        // those held by Restricted mode stay on in the file
        let on: serde_json::Map<String, Value> = list
            .files
            .iter()
            .map(|p| (p.manifest.id.clone(), Value::Bool(p.on || list.restricted_on.contains(&p.manifest.id))))
            .collect();
        if let Err(e) = package::write_whole(&store.join(ON_FILE), Value::Object(on).to_string().as_bytes()) {
            log::warn!("which plugins are on couldn't be kept: {e}");
        }
    }

    /// Whether plugin `id` is from outside the app: kept from any file but the app's own file of it,
    /// known by what the file holds ([`package::content_digest`]) and nothing else, whatever its id
    /// or where it came from.
    fn community(&self, list: &Listed, id: &str) -> bool {
        let kept = list.files.iter().find(|p| p.manifest.id == id).map(|p| p.manifest.digest.as_str());
        !self.apps_own(id, kept)
    }

    /// Whether a file of plugin `id` holding `digest` is the app's own file of it.
    fn apps_own(&self, id: &str, digest: Option<&str>) -> bool {
        matches!((self.shipped.get(id), digest), (Some(own), Some(digest)) if own == digest)
    }

    /// Starts every plugin on that may run now.
    fn start_those_on(&self) {
        let ids: Vec<String> = self.listed().files.iter().filter(|p| p.on).map(|p| p.manifest.id.clone()).collect();
        for id in ids {
            self.start(&id);
        }
        self.bump();
    }

    /// Starts plugin `id` on a thread of its own if it may run: not held by Restricted mode or safe
    /// mode, its files holding up.
    fn start(&self, id: &str) {
        if self.host(id).is_some() {
            return;
        }
        let mut list = self.listed();
        let community = self.community(&list, id);
        let restricted = self.is_restricted();
        let Some(p) = list.files.iter_mut().find(|p| p.manifest.id == id) else { return };
        if restricted && community {
            p.on = false;
            p.problem = Some(RESTRICTED_NOTE.to_owned());
            list.restricted_on.insert(id.to_owned());
            return;
        }
        if self.held_by_safe_mode(id) {
            return;
        }
        let version = p.manifest.version.clone();
        let code = self.store.as_deref().and_then(|s| package::read_code(s, id, &version));
        let Some(bytes) = code else {
            p.on = false;
            p.problem = Some(Stop::Damaged.text().to_owned());
            self.keep_on(&list);
            return;
        };
        p.problem = None;
        drop(list);
        let shared = HostShared::new(id.to_owned(), version, self.store.clone(), self.me.clone(), self.side.clone());
        lock(&self.hosts).push(Arc::clone(&shared));
        let (me, host) = (self.me.clone(), Arc::clone(&shared));
        let ended = Box::new(move |stop: Option<Stop>| {
            if let Some(plugins) = me.upgrade() {
                plugins.ended(&host, stop);
            }
        });
        if !host::run(shared, bytes, ended) {
            lock(&self.hosts).retain(|h| h.id != id);
            let mut list = self.listed();
            if let Some(p) = list.files.iter_mut().find(|p| p.manifest.id == id) {
                p.on = false;
                p.problem = Some(Stop::Damaged.text().to_owned());
            }
            return;
        }
        self.note_live();
    }

    /// Plugin `host` ended by itself (`stop` says why; none: asked to).
    fn ended(&self, host: &Arc<HostShared>, stop: Option<Stop>) {
        lock(&self.hosts).retain(|h| !Arc::ptr_eq(h, host));
        self.release_panel(host);
        if let Some(stop) = stop {
            lock(&self.stopped).push((host.id.clone(), stop));
        }
        self.rehook();
        self.note_live();
        self.bump();
        self.wake();
    }

    /// Plugin `id` stopped, if it runs: it ends after the message it is on.
    fn take_off(&self, id: &str) {
        let host = {
            let mut hosts = lock(&self.hosts);
            let at = hosts.iter().position(|h| h.id == id);
            at.map(|at| hosts.remove(at))
        };
        if let Some(host) = host {
            host.stop();
            self.release_panel(&host);
        }
        self.rehook();
        self.note_live();
    }

    /// The plugin running with id `id`.
    pub(crate) fn host(&self, id: &str) -> Option<Arc<HostShared>> {
        lock(&self.hosts).iter().find(|h| h.id == id).cloned()
    }

    fn hosts(&self) -> Vec<Arc<HostShared>> {
        lock(&self.hosts).clone()
    }

    /// The events the plugins running listen for, gathered again.
    pub(crate) fn rehook(&self) {
        let bits = self.hosts().iter().fold(0, |b, h| b | h.events());
        self.listening.store(bits, Ordering::Relaxed);
    }

    /// The interfaces' list and cards are read again.
    pub(crate) fn bump(&self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    /// The app woken to read what plugins changed.
    pub(crate) fn wake(&self) {
        self.bump();
        let platform = self.platform();
        if let Some(platform) = platform {
            platform.wake();
        }
    }

    pub(crate) fn platform(&self) -> Option<Arc<dyn PluginPlatform>> {
        lock(&self.platform).clone()
    }

    /// A short notice over the canvas, as the app's own.
    pub(crate) fn say(&self, words: &str) {
        self.side.artwork.notice(words);
    }

    /// One of the app's commands only the interface can do, for its next turn.
    pub(crate) fn queue_command(&self, command: Shortcut) {
        let mut queue = lock(&self.commands_queue);
        if queue.len() < 4096 {
            queue.push(command);
        }
    }

    /// The plugin command `name` (`<plugin id>:<name>`) sent to the plugin that registered it, with
    /// `args`; false if no plugin running has it.
    pub(crate) fn run_plugin_command(&self, name: &str, args: Value) -> bool {
        let Some(host) = self.hosts().into_iter().find(|h| h.registry().commands.iter().any(|c| c.name == name)) else {
            return false;
        };
        host.post(json!({ "type": "command", "command": name, "args": args }));
        true
    }

    // ---- Restricted mode and safe mode

    pub(crate) fn is_restricted(&self) -> bool {
        self.restricted.load(Ordering::Relaxed)
    }

    fn held_by_safe_mode(&self, id: &str) -> bool {
        lock(&self.safe).offer.as_ref().is_some_and(|ids| ids.iter().any(|held| held == id))
    }

    /// The note of the plugins running in the foreground, written again if it changed: none while
    /// the app is in the background or a question about it waits.
    fn note_live(&self) {
        let Some(store) = self.store.as_deref() else { return };
        let mut running: Vec<String> = self.hosts().iter().map(|h| h.id.clone()).collect();
        running.sort();
        let mut safe = lock(&self.safe);
        if safe.offer.is_some() {
            return;
        }
        let noted = if safe.foreground { running } else { Vec::new() };
        if noted == safe.noted {
            return;
        }
        let path = store.join(LIVE_FILE);
        let written = if noted.is_empty() {
            std::fs::remove_file(&path)
                .or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
        } else {
            package::write_whole(&path, noted.join("\n").as_bytes())
        };
        match written {
            Ok(()) => safe.noted = noted,
            Err(e) => log::warn!("the running plugins couldn't be noted: {e}"),
        }
    }

    // ---- panels

    /// `host`'s panel is the one showing: any other closes (its plugin told so).
    pub(crate) fn claim_panel(&self, host: &Arc<HostShared>) {
        let was = lock(&self.panel).replace(Arc::clone(host));
        if let Some(was) = was.filter(|was| !Arc::ptr_eq(was, host)) {
            let closed = was.registry().panel.take();
            if let Some(closed) = closed {
                was.post(json!({ "type": "panel_closed", "panel": closed.id }));
            }
        }
        self.bump();
    }

    /// `host`'s panel no longer shows.
    pub(crate) fn release_panel(&self, host: &Arc<HostShared>) {
        let mut slot = lock(&self.panel);
        if slot.as_ref().is_some_and(|h| Arc::ptr_eq(h, host)) {
            *slot = None;
        }
        drop(slot);
        self.bump();
    }

    // ---- what the session tells

    /// The session's state as plugins were last told it is `st` (their own changes tell nothing).
    pub(crate) fn seen(&self, st: &crate::State) {
        *lock(&self.watched) = watched_of(st);
    }

    /// The session's state `st` looked at after the interface's call: the events of what changed,
    /// to the plugins listening for them.
    pub(crate) fn notice_changes(&self, st: &crate::State) {
        let bits = self.listening.load(Ordering::Relaxed);
        if bits == 0 {
            return;
        }
        let now = watched_of(st);
        let before = std::mem::replace(&mut *lock(&self.watched), now);
        if before == now {
            return;
        }
        let mut tell: Vec<(PluginEvent, Value)> = Vec::new();
        if now.opens != before.opens {
            let (w, h) = st.editor.canvas_size();
            tell.push((PluginEvent::DocumentOpen, json!({ "width": w, "height": h })));
        } else {
            if now.strokes > before.strokes {
                tell.push((PluginEvent::StrokeEnd, json!({})));
            }
            if now.layers > before.layers {
                tell.push((PluginEvent::LayerAdd, json!({})));
            }
            if now.revision != before.revision && (now.layers != before.layers || now.strokes != before.strokes) {
                tell.push((PluginEvent::LayerChange, json!({ "revision": now.revision })));
            }
        }
        if now.colour != before.colour {
            tell.push((PluginEvent::ColourChange, json!({ "rgb": now.colour })));
        }
        if now.tool != before.tool {
            let tool = now.tool.map(commands::tool_label).unwrap_or_default();
            tell.push((PluginEvent::ToolChange, json!({ "tool": tool })));
        }
        if now.frame != before.frame {
            tell.push((PluginEvent::FrameChange, json!({ "frame": now.frame })));
        }
        let hosts = self.hosts();
        for (event, fields) in tell.into_iter().filter(|(e, _)| bits & e.bit() != 0) {
            for host in &hosts {
                host.post_event(event, &fields);
            }
        }
    }

    /// The project was saved: plugins listening are told.
    pub(crate) fn saved(&self) {
        if self.listening.load(Ordering::Relaxed) & PluginEvent::DocumentSave.bit() != 0 {
            for host in self.hosts() {
                host.post_event(PluginEvent::DocumentSave, &json!({}));
            }
        }
    }

    /// Keys pressed that the app's own keys don't use, offered to the plugins' bindings: the
    /// command bound to them run. The app's shortcut it is, for the interface to do its part; none
    /// if a plugin's command ran or no plugin bound them.
    pub(crate) fn key_press(&self, st: &mut crate::State, keys: &KeyCombo, now: f64) -> (bool, Option<Shortcut>) {
        let bound = self.hosts().iter().find_map(|h| {
            let registry = h.registry();
            registry.keys.iter().find(|k| k.keys == *keys).map(|k| k.command.clone())
        });
        let Some(command) = bound else { return (false, None) };
        if command.contains(':') {
            return (self.run_plugin_command(&command, Value::Null), None);
        }
        match commands::resolve(&command, &Value::Null) {
            Ok(commands::AppCommand::Shortcut(s)) => {
                if !commands::interface_only(s) {
                    commands::run(st, commands::AppCommand::Shortcut(s), now);
                }
                (true, Some(s))
            }
            Ok(other) => (commands::run(st, other, now), None),
            Err(_) => (false, None),
        }
    }

    /// A brush file named `file_name` handed to the brush engine of a plugin running that reads its
    /// ending: copied into the plugin's folder (`imported/`) and the plugin told. False if none
    /// reads it (the app takes it in itself).
    pub(crate) fn hand_brush_file(&self, bytes: &[u8], file_name: &str) -> bool {
        let ending =
            Path::new(file_name).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        if ending.is_empty() {
            return false;
        }
        let found = self.hosts().into_iter().find_map(|h| {
            let engine = h.registry().engines.iter().find(|e| e.accepts.contains(&ending)).map(|e| e.id.clone())?;
            Some((h, engine))
        });
        let (Some((host, engine)), Some(store)) = (found, self.store.as_deref()) else { return false };
        let path = format!("imported/{}", plain_file_name(file_name));
        let to = store.join(&host.id).join(package::DATA).join(&path);
        if package::write_whole(&to, bytes).is_err() {
            return false;
        }
        host.post(json!({ "type": "brush_file", "engine": engine, "name": file_name, "path": path }));
        true
    }

    /// The interface's colours as the plugins running set them: the first that sets each wins
    /// (gathered again only when something changed).
    pub(crate) fn look_now(&self) -> PluginLook {
        let generation = self.generation.load(Ordering::Relaxed);
        let mut cache = lock(&self.look_cache);
        if cache.0 == generation {
            return cache.1;
        }
        let mut look = PluginLook::default();
        for host in self.hosts() {
            let theirs = host.registry().look;
            look.accent = look.accent.or(theirs.accent);
            look.surround = look.surround.or(theirs.surround);
        }
        *cache = (generation, look);
        look
    }

    /// The values of the app's own features the plugins running hold (`app.hold`): when two hold
    /// the same, the first by id counts.
    pub(crate) fn held_now(&self) -> crate::app_values::Held {
        let generation = self.generation.load(Ordering::Relaxed);
        let mut cache = lock(&self.held_cache);
        if cache.0 == generation {
            return cache.1.clone();
        }
        let mut hosts = self.hosts();
        hosts.sort_by(|a, b| a.id.cmp(&b.id));
        let mut held: Vec<(String, i64)> = Vec::new();
        for host in hosts {
            for (key, value) in &host.registry().holds {
                if !held.iter().any(|(k, _)| k == key) {
                    held.push((key.clone(), *value));
                }
            }
        }
        let held = crate::app_values::Held::new(held);
        *cache = (generation, held.clone());
        held
    }

    /// The card of `p`, as it is now.
    fn info(&self, list: &Listed, p: &Kept) -> PluginInfo {
        let m = &p.manifest;
        let community = self.community(list, &m.id);
        let mut info = PluginInfo {
            id: m.id.clone(),
            name: m.name.clone(),
            description: m.description.clone(),
            version: m.version.clone(),
            author: m.author.clone(),
            author_url: m.author_url.clone(),
            repo: m.repo.clone(),
            bundled: !community,
            on: p.on,
            problem: p.problem.clone(),
            access: if community { OUTSIDE_ACCESS } else { BUNDLED_ACCESS }.to_owned(),
            adds: Vec::new(),
            settings: Vec::new(),
            actions: Vec::new(),
        };
        if p.on
            && let Some(host) = self.host(&m.id)
        {
            let r = host.registry();
            info.settings = r.settings.clone();
            info.actions = r.menu_items.iter().map(|i| i.action.clone()).collect();
            let count = |n: usize, one: &str, many: &str| match n {
                0 => None,
                1 => Some(format!("a {one}")),
                n => Some(format!("{n} {many}")),
            };
            info.adds.extend(count(r.commands.len(), "command", "commands"));
            info.adds.extend(count(
                r.menu_items.iter().filter(|i| i.action.place != PluginPlace::Card).count(),
                "menu item",
                "menu items",
            ));
            info.adds.extend(count(r.filters.len(), "filter", "filters"));
            info.adds.extend(count(r.keys.len(), "key", "keys"));
            if !r.holds.is_empty() {
                let keys: Vec<&str> = r.holds.iter().map(|(k, _)| k.as_str()).collect();
                info.adds.push(format!("holds {}", keys.join(", ")));
            }
            for e in &r.engines {
                let endings: Vec<String> = e.accepts.iter().map(|a| format!(".{a}")).collect();
                info.adds.push(format!("a brush engine for {} files", endings.join(", ")));
            }
            if r.look != PluginLook::default() {
                info.adds.push("the interface's colours".to_owned());
            }
            let events = host.events();
            if events != 0 {
                let names: Vec<&str> =
                    PluginEvent::ALL.into_iter().filter(|e| events & e.bit() != 0).map(PluginEvent::name).collect();
                info.adds.push(format!("listens for {}", names.join(", ")));
            }
        } else {
            // off: its settings as it last gave them (or as its manifest does), at the values kept
            info.settings = api::Kept::read(self.store.as_deref(), &m.id).settings_of(&m.id, &m.settings);
        }
        info
    }

    /// The import of `bytes` as `package`: kept, listed, its older copy stopped. The refusal if it
    /// couldn't be.
    /// With `restart`, one that was running starts again as the new file.
    fn take_in(&self, package: package::Package, restart: bool) -> Result<String, package::Refusal> {
        let store = self.store.clone().ok_or(package::Refusal::NotKept)?;
        let id = package.manifest.id.clone();
        {
            let list = self.listed();
            if let Some(here) = list.files.iter().find(|p| p.manifest.id == id)
                && package::version_is_older(&package.manifest.version, &here.manifest.version)
            {
                return Err(package::Refusal::NewerInstalled);
            }
        }
        let was_on = self.listed().files.iter().any(|p| p.manifest.id == id && p.on);
        self.take_off(&id);
        if !package::keep(&store, &package) {
            if was_on && restart {
                self.start(&id);
            }
            return Err(package::Refusal::NotKept);
        }
        let mut list = self.listed();
        let kept = Kept { manifest: package.manifest, on: was_on, problem: None };
        match list.files.iter_mut().find(|p| p.manifest.id == id) {
            Some(slot) => *slot = kept,
            None => {
                list.files.push(kept);
                list.files.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
            }
        }
        self.keep_on(&list);
        drop(list);
        if was_on && restart {
            self.start(&id);
        }
        self.bump();
        Ok(id)
    }
}

/// The theme Settings picks (`light` or not) with a plugin's `accent` (`ui.look`; none, the theme as
/// it is), for the interfaces to draw with.
#[uniffi::export]
pub fn plugin_theme(light: bool, accent: Option<u32>) -> crate::chrome::Theme {
    let mut theme = *crate::chrome::theme_of(light);
    if let Some(accent) = accent {
        shade_accent(&mut theme, accent & 0xFF_FFFF);
    }
    theme
}

/// `theme` with `accent` as its accent: the accent itself, and its shades over the theme's ground as
/// the dark theme shades its own (63 % for the chosen and second shade, 38 % for the third, the
/// highlight and a selected row).
pub(crate) fn shade_accent(theme: &mut crate::chrome::Theme, accent: u32) {
    let ground = theme.background0;
    let second = crate::chrome::over(accent, 0.63, ground);
    let third = crate::chrome::over(accent, 0.38, ground);
    theme.accent1 = accent;
    theme.accent2 = second;
    theme.accent3 = third;
    theme.chosen = second;
    theme.highlight = third;
    theme.loop_highlight = third;
    theme.row_selected = third;
}

/// What plugins watch of `st`.
fn watched_of(st: &crate::State) -> Watched {
    let e = &st.editor;
    Watched {
        opens: st.opens,
        revision: e.revision(),
        strokes: e.strokes_kept(),
        layers: e.layers_count(),
        colour: e.colour().rgb_hex(),
        tool: Some(e.tool()),
        frame: e.frame(),
    }
}

#[uniffi::export]
impl Plugins {
    /// The plugins kept in folder `dir`, with those the app comes with.
    #[uniffi::constructor]
    pub fn new(dir: String) -> Arc<Plugins> {
        Plugins::kept_in(Some(PathBuf::from(dir)), bundled::BUNDLED)
    }

    /// Every plugin's card, by id.
    pub fn plugins(&self) -> Vec<PluginInfo> {
        let list = self.listed();
        list.files.iter().map(|p| self.info(&list, p)).collect()
    }

    /// Moves on whenever the list, a card, a panel or the look changes: read them again then.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    /// What plugin file `bytes` is, for the screen asking whether to import it.
    pub fn inspect(&self, bytes: Vec<u8>) -> PluginOffer {
        match package::read_package(&bytes) {
            Ok(package) => {
                let m = &package.manifest;
                let mut message = format!(
                    "Version {} by {} (as the plugin says; not checked). {FULL_ACCESS_SENTENCE}",
                    m.version, m.author
                );
                let outside = !self.apps_own(&m.id, Some(&m.digest));
                if outside && self.is_restricted() {
                    message.push_str(RESTRICTED_OFFER);
                }
                PluginOffer { name: m.name.clone(), message, refused: None }
            }
            Err(refusal) => {
                PluginOffer { name: String::new(), message: String::new(), refused: Some(refusal.text().to_owned()) }
            }
        }
    }

    /// Imports plugin file `bytes`: kept, on its card (off, or as its older copy was). None when it
    /// went in; why not, if it didn't.
    pub fn install(&self, bytes: Vec<u8>) -> Option<String> {
        let started = std::time::Instant::now();
        let outcome = package::read_package(&bytes).and_then(|package| self.take_in(package, true));
        match outcome {
            Ok(id) => {
                log::info!("a plugin was imported: {id} in {} ms", started.elapsed().as_millis());
                None
            }
            Err(refusal) => {
                log::info!("a plugin file was refused: {refusal:?}");
                Some(refusal.text().to_owned())
            }
        }
    }

    /// Imports the plugin file at `path` (read if it is a plain file of a size worth reading), as
    /// [`Plugins::install`] does: none when it went in, else why not.
    pub fn install_path(&self, path: String) -> Option<String> {
        match package::read_plugin_file(std::path::Path::new(&path)) {
            Some(bytes) => self.install(bytes),
            None => Some(package::Refusal::NotAPlugin.text().to_owned()),
        }
    }

    /// What the plugin file at `path` is, as [`Plugins::inspect`] says.
    pub fn inspect_path(&self, path: String) -> PluginOffer {
        match package::read_plugin_file(std::path::Path::new(&path)) {
            Some(bytes) => self.inspect(bytes),
            None => PluginOffer {
                name: String::new(),
                message: String::new(),
                refused: Some(package::Refusal::NotAPlugin.text().to_owned()),
            },
        }
    }

    /// Removes plugin `id` with all it kept. False if it couldn't be (it stays on the page).
    pub fn remove(&self, id: String) -> bool {
        self.take_off(&id);
        let Some(store) = self.store.clone() else { return false };
        if !package::forget(&store, &id) {
            return false;
        }
        let mut list = self.listed();
        list.files.retain(|p| p.manifest.id != id);
        list.restricted_on.remove(&id);
        self.keep_on(&list);
        drop(list);
        self.bump();
        true
    }

    /// Turns plugin `id` on or off, kept for the next start. Why it couldn't go on, if it couldn't.
    pub fn set_on(&self, id: String, on: bool) -> Option<String> {
        {
            let mut list = self.listed();
            let Some(p) = list.files.iter_mut().find(|p| p.manifest.id == id) else {
                return Some("This plugin isn't here any more.".to_owned());
            };
            p.on = on;
            p.problem = None;
            if !on {
                list.restricted_on.remove(&id);
            }
            self.keep_on(&list);
        }
        if on {
            // asked about: no longer held by safe mode
            if let Some(held) = lock(&self.safe).offer.as_mut() {
                held.retain(|h| *h != id);
            }
            self.start(&id);
        } else {
            self.take_off(&id);
        }
        self.bump();
        let list = self.listed();
        list.files.iter().find(|p| p.manifest.id == id).and_then(|p| p.problem.clone())
    }

    /// A setting on a card set to on or off.
    pub fn set_switch(&self, key: String, on: bool) -> bool {
        self.set_setting(&key, &Value::Bool(on)).is_some()
    }

    /// A slider on a card set: the value it took.
    pub fn set_slider(&self, key: String, value: f32) -> Option<f32> {
        self.set_setting(&key, &json!(value)).and_then(|v| v.as_f64()).map(|v| v as f32)
    }

    /// A colour on a card set (`0xRRGGBB`).
    pub fn set_colour(&self, key: String, rgb: u32) -> bool {
        self.set_setting(&key, &json!(rgb)).is_some()
    }

    /// The rows the plugins running put in `place`.
    pub fn actions_in(&self, place: PluginPlace) -> Vec<PluginAction> {
        self.hosts()
            .iter()
            .flat_map(|h| {
                h.registry()
                    .menu_items
                    .iter()
                    .filter(|m| m.action.place == place)
                    .map(|m| m.action.clone())
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// A plugin's row `key` tapped: what it runs is run (a plugin's command is told the row, drawing,
    /// layer and frame selected). False if it is no plugin's row.
    pub fn run_action(&self, key: String) -> bool {
        let found = self.hosts().into_iter().find_map(|h| {
            let command = h.registry().menu_items.iter().find(|m| m.action.key == key).map(|m| m.command.clone())?;
            Some((h, command))
        });
        let Some((host, command)) = found else { return false };
        let context = self.side.artwork.context();
        let ran = if command.contains(':') {
            self.run_plugin_command(&command, context)
        } else {
            self.run_command(command, String::new())
        };
        host.mark_dirty();
        self.wake();
        ran
    }

    /// The panel a plugin shows, if one does.
    pub fn panel(&self) -> Option<PluginPanel> {
        let host = lock(&self.panel).clone()?;
        let registry = host.registry();
        registry.panel.as_ref().map(|p| p.shows.clone())
    }

    /// Row `row` of the panel showing touched with `value`: shown at once, and its plugin told (a
    /// filter's Apply runs the filter). False if no panel shows or the row takes no touch.
    pub fn panel_touched(&self, row: u32, value: f32) -> bool {
        let Some(host) = lock(&self.panel).clone() else { return false };
        let row = row as usize;
        let told = {
            let mut registry = host.registry();
            let Some(panel) = registry.panel.as_mut() else { return false };
            let Some(value) = panel::touched(&panel.shows, row, value) else { return false };
            panel.shows = panel::with_value(panel.shows.clone(), row, value);
            (panel.id.clone(), panel.keys.get(row).cloned().flatten(), value, panel.filter.clone(), panel.shows.clone())
        };
        let (id, key, value, filter, shows) = told;
        match filter {
            Some(filter) => self.filter_touched(&host, &filter, key.as_deref(), &shows),
            None => host.post(json!({ "type": "panel", "panel": id, "row": row, "key": key, "value": value })),
        }
        self.bump();
        true
    }

    /// The panel showing closed by the person: its plugin told.
    pub fn close_panel(&self) {
        let Some(host) = lock(&self.panel).take() else { return };
        let closed = host.registry().panel.take();
        if let Some(closed) = closed
            && closed.filter.is_none()
        {
            host.post(json!({ "type": "panel_closed", "panel": closed.id }));
        }
        self.bump();
    }

    /// The filters the plugins running offer.
    pub fn filters(&self) -> Vec<PluginFilterInfo> {
        let names: Vec<(String, String)> =
            self.listed().files.iter().map(|p| (p.manifest.id.clone(), p.manifest.name.clone())).collect();
        self.hosts()
            .iter()
            .flat_map(|h| {
                let plugin = names.iter().find(|(id, _)| *id == h.id).map(|(_, n)| n.clone()).unwrap_or_default();
                h.registry()
                    .filters
                    .iter()
                    .map(|f| PluginFilterInfo { key: f.key.clone(), label: f.label.clone(), plugin: plugin.clone() })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// Filter `key`'s panel shown: its settings, where it goes (the selected layer, or every
    /// layer on the current frame) and Apply. False if no plugin running offers it.
    pub fn open_filter(&self, key: String) -> bool {
        let Some(host) = self.hosts().into_iter().find(|h| h.registry().filters.iter().any(|f| f.key == key)) else {
            return false;
        };
        let shown = {
            let registry = host.registry();
            let Some(filter) = registry.filters.iter().find(|f| f.key == key) else { return false };
            let mut keys = Vec::new();
            let mut rows = Vec::new();
            for s in &filter.settings {
                let short = s.key().rsplit('.').next().map(str::to_owned);
                match s {
                    PluginSetting::Switch { label, on, .. } => {
                        rows.push(PanelRow::Switch { label: label.clone(), on: *on })
                    }
                    PluginSetting::Slider { label, least, most, step, value, unit, .. } => {
                        rows.push(PanelRow::Slider {
                            label: label.clone(),
                            least: *least,
                            most: *most,
                            step: *step,
                            value: *value,
                            unit: unit.clone(),
                        })
                    }
                    PluginSetting::Colour { label, rgb, .. } => {
                        rows.push(PanelRow::Colours { label: label.clone(), colours: vec![*rgb], chosen: Some(0) });
                    }
                }
                keys.push(short);
            }
            rows.push(PanelRow::Choice {
                label: "Apply to".to_owned(),
                options: vec!["Selected Layer".to_owned(), "Whole Frame".to_owned()],
                chosen: 0,
            });
            keys.push(Some(FILTER_TARGET.to_owned()));
            rows.push(PanelRow::Button { label: "Apply".to_owned() });
            keys.push(Some(FILTER_APPLY.to_owned()));
            host::ShownPanel {
                id: filter.id.clone(),
                keys,
                shows: PluginPanel::of_rows(filter.label.clone(), rows),
                filter: Some(key),
            }
        };
        host.registry().panel = Some(shown);
        self.claim_panel(&host);
        self.wake();
        true
    }

    /// The app's commands plugins ran that only the interface can do, in order, for it to do as its
    /// own keys do them.
    pub fn take_commands(&self) -> Vec<Shortcut> {
        std::mem::take(&mut *lock(&self.commands_queue))
    }

    /// Every command there is to run: the app's, then those of the plugins running.
    pub fn commands(&self) -> Vec<CommandInfo> {
        let mut listed = self.side.commands.list();
        for host in self.hosts() {
            let registry = host.registry();
            listed.extend(registry.commands.iter().map(|c| CommandInfo {
                name: c.name.clone(),
                label: c.label.clone(),
                group: c.group.clone(),
                args: Vec::new(),
            }));
        }
        listed
    }

    /// Runs command `name` with `args` (JSON text; empty for none): a plugin's is sent to it, the
    /// app's done on the session (one only the interface can do queued for it). False if there's no
    /// such command or its arguments make no sense.
    pub fn run_command(&self, name: String, args: String) -> bool {
        let args: Value = if args.trim().is_empty() {
            Value::Null
        } else {
            match serde_json::from_str(&args) {
                Ok(args) => args,
                Err(_) => return false,
            }
        };
        if name.contains(':') {
            return self.run_plugin_command(&name, args);
        }
        match self.side.commands.run(None, &name, &args) {
            Ok(answer) => answer.get("done").and_then(Value::as_bool).unwrap_or(true),
            Err(_) => false,
        }
    }

    /// The interface's colours as plugins set them.
    pub fn look(&self) -> PluginLook {
        self.look_now()
    }

    /// The endings of the brush files the brush engines of the plugins running read.
    pub fn brush_endings(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .hosts()
            .iter()
            .flat_map(|h| h.registry().engines.iter().flat_map(|e| e.accepts.clone()).collect::<Vec<_>>())
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// The app's way to do what plugins ask that only it can (see [`PluginPlatform`]).
    pub fn use_platform(&self, platform: Arc<dyn PluginPlatform>) {
        *lock(&self.platform) = Some(platform);
    }

    /// The file picked for plugin `plugin`'s request `request` (none: cancelled): copied into the
    /// plugin's folder (`picked/`) and the plugin told.
    pub fn file_picked(&self, plugin: String, request: u64, name: String, bytes: Option<Vec<u8>>) {
        let Some(host) = self.host(&plugin) else { return };
        let mut files = Vec::new();
        if let (Some(bytes), Some(store)) = (bytes, self.store.as_deref()) {
            let path = format!("picked/{}", plain_file_name(&name));
            let to = store.join(&plugin).join(package::DATA).join(&path);
            if package::write_whole(&to, &bytes).is_ok() {
                files.push(json!({ "name": name, "path": path }));
            }
        }
        host.post(json!({ "type": "picked", "request": request, "files": files }));
    }

    /// Whether Restricted mode is on: plugins from outside the app don't run.
    pub fn restricted(&self) -> bool {
        self.is_restricted()
    }

    /// Turns Restricted mode on or off, kept for the next start. On, every plugin from outside the
    /// app stops at once (what each had set kept); off, those that were on start again. False if it
    /// couldn't be written down (it is as asked meanwhile).
    pub fn set_restricted(&self, on: bool) -> bool {
        let kept = self.store.as_deref().is_none_or(|store| write_restricted(store, on));
        self.restricted.store(on, Ordering::Relaxed);
        let ids: Vec<String> = {
            let list = self.listed();
            list.files.iter().filter(|p| self.community(&list, &p.manifest.id)).map(|p| p.manifest.id.clone()).collect()
        };
        if on {
            for id in ids {
                let running = self.host(&id).is_some();
                if running {
                    self.take_off(&id);
                }
                let mut list = self.listed();
                let was_on = list.files.iter().any(|p| p.manifest.id == id && p.on);
                if was_on || running {
                    list.restricted_on.insert(id.clone());
                }
                let held = list_holds(&list.restricted_on, &id);
                if let Some(p) = list.files.iter_mut().find(|p| p.manifest.id == id)
                    && (p.on || held)
                {
                    p.on = false;
                    p.problem = Some(RESTRICTED_NOTE.to_owned());
                }
            }
        } else {
            let was_on = std::mem::take(&mut self.listed().restricted_on);
            for id in ids {
                {
                    let mut list = self.listed();
                    let Some(p) = list.files.iter_mut().find(|p| p.manifest.id == id) else { continue };
                    if p.problem.as_deref() == Some(RESTRICTED_NOTE) {
                        p.problem = None;
                    }
                    if was_on.contains(&id) {
                        p.on = true;
                    }
                }
                if was_on.contains(&id) {
                    self.start(&id);
                }
            }
        }
        let list = self.listed();
        self.keep_on(&list);
        drop(list);
        self.bump();
        kept
    }

    /// What turning Restricted mode off asks first.
    pub fn full_access_warning(&self) -> String {
        FULL_ACCESS_WARNING.to_owned()
    }

    /// What to ask on this start, if the app last ended in the foreground with plugins running:
    /// whether to start with them off. Until it's answered, they don't start.
    pub fn safe_mode_offer(&self) -> Option<SafeModeOffer> {
        let ids = lock(&self.safe).offer.clone()?;
        let names: Vec<String> = {
            let list = self.listed();
            ids.iter()
                .filter_map(|id| list.files.iter().find(|p| p.manifest.id == *id).map(|p| p.manifest.name.clone()))
                .collect()
        };
        let named = match names.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
            Some((last, _)) => last.clone(),
            None => "some plugins".to_owned(),
        };
        let message = format!(
            "ToonCraft closed unexpectedly while these plugins were on: {named}. Start with them turned off? You can turn each on again on the Plugins page."
        );
        Some(SafeModeOffer { ids, names, message })
    }

    /// The answer to [`Plugins::safe_mode_offer`]: `turn_off` switches those plugins off, else they
    /// start as usual.
    pub fn answer_safe_mode(&self, turn_off: bool) {
        let Some(ids) = lock(&self.safe).offer.take() else { return };
        for id in ids {
            if turn_off {
                let mut list = self.listed();
                if let Some(p) = list.files.iter_mut().find(|p| p.manifest.id == id) {
                    p.on = false;
                }
                self.keep_on(&list);
            } else if self.listed().files.iter().any(|p| p.manifest.id == id && p.on) {
                self.start(&id);
            }
        }
        self.note_live();
        self.bump();
    }

    /// The app came to the foreground (`true`), or went to the background or is closing as it
    /// should (`false`): the note safe mode reads is kept, or cleared.
    pub fn set_foreground(&self, foreground: bool) {
        lock(&self.safe).foreground = foreground;
        self.note_live();
    }

    /// Every plugin stopped, as the app closes.
    pub fn stop_all(&self) {
        let ids: Vec<String> = self.hosts().iter().map(|h| h.id.clone()).collect();
        for id in ids {
            self.take_off(&id);
        }
        self.set_foreground(false);
    }

    /// What it would say on a card of a plugin file named as the app's own, for the tests and the
    /// log: how many plugins run.
    pub fn running_count(&self) -> u32 {
        u32::try_from(self.hosts().len()).unwrap_or(u32::MAX)
    }
}

/// The key of a filter panel's target choice, and of its Apply.
const FILTER_TARGET: &str = "target";
const FILTER_APPLY: &str = "apply";

fn list_holds(set: &HashSet<String>, id: &str) -> bool {
    set.contains(id)
}

/// A picked file's name made plain enough to keep.
fn plain_file_name(name: &str) -> String {
    let plain: String =
        name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' }).collect();
    let plain: String = plain.trim_start_matches('.').chars().take(100).collect();
    if package::safe_path(&plain) { plain } else { "picked".to_owned() }
}

impl Plugins {
    /// A setting kept under `key` set to `value`, kept and its plugin told.
    fn set_setting(&self, key: &str, value: &Value) -> Option<Value> {
        let id = key.rsplit_once('.').map(|(id, _)| id)?;
        let set = match self.host(id) {
            Some(host) => api::set_setting(&host, key, value),
            // off: kept for it, read as it starts
            None => {
                let given = self.listed().files.iter().find(|p| p.manifest.id == id)?.manifest.settings.clone();
                api::set_kept_setting(self.store.as_deref(), id, &given, key, value)
            }
        };
        self.bump();
        set
    }

    /// A touch on a filter's panel: its Apply sends the filter, with its values and the layers it
    /// goes over, to its plugin.
    fn filter_touched(&self, host: &Arc<HostShared>, filter: &str, key: Option<&str>, shows: &PluginPanel) {
        if key != Some(FILTER_APPLY) {
            return;
        }
        let keys: Vec<Option<String>> = host.registry().panel.as_ref().map(|p| p.keys.clone()).unwrap_or_default();
        let mut values = serde_json::Map::new();
        let mut frame = false;
        for (row, key) in shows.rows().iter().zip(&keys) {
            let Some(key) = key else { continue };
            if key == FILTER_TARGET {
                frame = matches!(row, PanelRow::Choice { chosen: 1, .. });
            } else if key != FILTER_APPLY
                && let Some(v) = panel::row_value(row)
            {
                values.insert(key.clone(), v);
            }
        }
        let layers = self.side.artwork.filter_layers(frame);
        let id = filter.rsplit('.').next().unwrap_or_default();
        host.post(json!({ "type": "filter", "filter": id, "values": values, "layers": layers, "frame": frame }));
        // applied, its panel closes
        host.registry().panel = None;
        self.release_panel(host);
    }

    /// The plugins hand over to the session `shared`: what they read and change.
    pub(crate) fn take_session(&self, shared: &Arc<crate::Shared>) {
        self.app.take_session(shared);
        self.seen(&shared.state.lock());
    }
}
