//! The API a plugin calls through `tooncraft@1`'s `call(method, args)`, JSON in and JSON out
//! (`docs/plugins.md`, The API). Methods are only ever added: none is taken away or changes what
//! it does, a reply may gain fields but never loses one, and an argument added is optional. An
//! unknown method answers `unknown_method`, so a plugin can tell what a newer app offers.
//!
//! Each method that changes the project begins the message's step ([`HostState::change`]): what
//! one message changes is one step undo takes back.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value, json};
use tooncraft_engine::colour::Rgba;
use tooncraft_engine::project::{AnimationLayer, DrawingLayer};

use super::commands::{self, AppCommand, CommandRefused};
use super::host::{
    BrushEngine, Filter, HostShared, HostState, KeyBinding, MenuItem, OwnCommand, PluginEvent, ShownPanel,
};
use super::package::{self, safe_path, shows_plainly, valid_key};
use super::{PluginAction, PluginPlace, PluginSetting};
use crate::keys::KeyCombo;

/// What went wrong with a call: a code a plugin can act on, and words for a person.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ApiError {
    pub(crate) code: &'static str,
    message: String,
}

impl ApiError {
    fn new(code: &'static str, message: impl Into<String>) -> ApiError {
        ApiError { code, message: message.into() }
    }

    pub(crate) fn bad(message: impl Into<String>) -> ApiError {
        ApiError::new("bad_arguments", message)
    }

    pub(crate) fn too_big() -> ApiError {
        ApiError::new("too_big", "the reply is too big")
    }

    fn no_document() -> ApiError {
        ApiError::new("no_document", "no project is open")
    }

    fn not_found(what: impl Into<String>) -> ApiError {
        ApiError::new("not_found", what)
    }

    fn refused(what: impl Into<String>) -> ApiError {
        ApiError::new("refused", what)
    }

    fn unsupported(what: impl Into<String>) -> ApiError {
        ApiError::new("unsupported", what)
    }

    pub(crate) fn to_json(&self) -> Value {
        json!({ "error": self.code, "message": self.message })
    }
}

type Answer = Result<Value, ApiError>;

/// What a plugin stores and its settings' values, kept whole in `storage.json` beside its versions.
#[derive(Debug, Default)]
pub(crate) struct Kept {
    pub settings: Map<String, Value>,
    pub storage: Map<String, Value>,
}

/// The most bytes of all a plugin stores.
pub(crate) const MOST_KEPT: usize = 1 << 20;
/// The most bytes of a file a plugin reads or writes through the API, and of a request's body.
const MOST_FILE: usize = 32 << 20;
/// The most files a folder of a plugin's lists.
const MOST_LISTED: usize = 10_000;
/// The shortest time a timer waits.
const LEAST_TIMER: Duration = Duration::from_millis(10);
/// The most of each thing a plugin puts in the app.
const MOST_COMMANDS: usize = 256;
const MOST_MENU_ITEMS: usize = 64;
const MOST_SETTINGS: usize = 32;
const MOST_FILTERS: usize = 16;
const MOST_ENGINES: usize = 4;
const MOST_ACCEPTS: usize = 8;
const MOST_KEYS: usize = 256;

fn storage_path(store: &Path, id: &str) -> PathBuf {
    store.join(id).join(package::STORAGE)
}

fn data_folder(store: &Path, id: &str) -> PathBuf {
    store.join(id).join(package::DATA)
}

impl Kept {
    /// What plugin `id` kept in `store`; nothing if there is nothing, or it doesn't read.
    pub(crate) fn read(store: Option<&Path>, id: &str) -> Kept {
        let read = store.and_then(|store| package::read_capped(&storage_path(store, id), MOST_KEPT * 2));
        let value: Value = read.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or(Value::Null);
        let part = |name: &str| value.get(name).and_then(Value::as_object).cloned().unwrap_or_default();
        Kept { settings: part("settings"), storage: part("storage") }
    }

    fn bytes(&self) -> Vec<u8> {
        serde_json::to_vec(&json!({ "settings": self.settings, "storage": self.storage })).unwrap_or_default()
    }

    /// Kept whole in `store` for `id`; false if it couldn't be.
    pub(crate) fn write(&self, store: Option<&Path>, id: &str) -> bool {
        let Some(store) = store else { return true };
        package::write_whole(&storage_path(store, id), &self.bytes())
            .map_err(|e| log::warn!("a plugin's storage couldn't be kept: {id}: {e}"))
            .is_ok()
    }
}

// ---- arguments

fn arg<'a>(args: &'a Value, name: &str) -> Option<&'a Value> {
    args.get(name).filter(|v| !v.is_null())
}

fn text<'a>(args: &'a Value, name: &str) -> Result<&'a str, ApiError> {
    arg(args, name).and_then(Value::as_str).ok_or_else(|| ApiError::bad(format!("`{name}` must be text")))
}

fn opt_text<'a>(args: &'a Value, name: &str) -> Result<Option<&'a str>, ApiError> {
    arg(args, name).map(|v| v.as_str().ok_or_else(|| ApiError::bad(format!("`{name}` must be text")))).transpose()
}

fn number(args: &Value, name: &str) -> Result<f64, ApiError> {
    opt_number(args, name)?.ok_or_else(|| ApiError::bad(format!("`{name}` must be a number")))
}

fn opt_number(args: &Value, name: &str) -> Result<Option<f64>, ApiError> {
    arg(args, name)
        .map(|v| {
            v.as_f64().filter(|n| n.is_finite()).ok_or_else(|| ApiError::bad(format!("`{name}` must be a number")))
        })
        .transpose()
}

fn whole(args: &Value, name: &str) -> Result<u64, ApiError> {
    arg(args, name).and_then(Value::as_u64).ok_or_else(|| ApiError::bad(format!("`{name}` must be a whole number")))
}

fn opt_whole(args: &Value, name: &str) -> Result<Option<u64>, ApiError> {
    arg(args, name)
        .map(|v| v.as_u64().ok_or_else(|| ApiError::bad(format!("`{name}` must be a whole number"))))
        .transpose()
}

fn flag(args: &Value, name: &str) -> Result<Option<bool>, ApiError> {
    arg(args, name)
        .map(|v| v.as_bool().ok_or_else(|| ApiError::bad(format!("`{name}` must be true or false"))))
        .transpose()
}

/// Words fit to show: some, at most `most` characters, nothing hidden or reordering.
fn plain(words: &str, most: usize) -> bool {
    !words.trim().is_empty() && shows_plainly(words, most)
}

fn labelled(args: &Value, name: &str, most: usize) -> Result<String, ApiError> {
    let words = text(args, name)?;
    plain(words, most).then(|| words.to_owned()).ok_or_else(|| ApiError::bad(format!("`{name}` isn't plain words")))
}

/// A name a plugin gives one of its own (a command, a panel, a filter, an engine): lowercase
/// letters, digits, `-` and `_`, starting with a letter, at most 40.
pub(crate) fn own_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 40
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

// ---- base64, for files and bodies

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let get = |i: usize| u32::from(chunk.get(i).copied().unwrap_or(0));
        let n = (get(0) << 16) | (get(1) << 8) | get(2);
        for i in 0..4 {
            if i <= chunk.len() {
                let digit = ALPHABET.get(((n >> (18 - 6 * i)) & 63) as usize).copied().unwrap_or(b'A');
                out.push(char::from(digit));
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub(crate) fn unbase64(text: &str) -> Option<Vec<u8>> {
    let digits: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let digits = digits.strip_suffix(b"==").or_else(|| digits.strip_suffix(b"=")).unwrap_or(&digits);
    let mut out = Vec::with_capacity(digits.len() * 3 / 4);
    let (mut acc, mut bits) = (0_u32, 0_u32);
    for &d in digits {
        let v = ALPHABET.iter().position(|&a| a == d)? as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

// ---- the methods

/// Runs `method` with `args` for the plugin `state` is.
pub(crate) fn call(state: &mut HostState, method: &str, args: Value) -> Answer {
    match method {
        "app.info" => Ok(json!({
            "version": package::APP_VERSION,
            "api": [package::API],
            "platform": std::env::consts::OS,
        })),
        "commands.list" => commands_list(state),
        "commands.run" => commands_run(state, &args),
        "commands.register" => commands_register(state, &args),
        "document.info" => document_info(state),
        "rows.list" => rows_list(state),
        "rows.add" => rows_add(state, &args),
        "rows.select" => with_row(state, &args, |e, i, _| {
            e.select_layer(i);
            true
        }),
        "rows.delete" => with_row(state, &args, |e, i, _| e.delete_layer(i)),
        "rows.set" => rows_set(state, &args),
        "drawings.list" => drawings_list(state, &args),
        "drawings.add" => {
            let added = state.change(|st| st.editor.add_drawing()).ok_or_else(ApiError::no_document)?;
            if !added {
                return Err(ApiError::refused("a drawing can't go on the selected row"));
            }
            let id = state.read(|st| st.editor.current_drawing().map(|d| d.id)).flatten();
            Ok(json!({ "id": id }))
        }
        "layers.list" => layers_list(state, &args),
        "layers.add" => layers_add(state, &args),
        "layers.select" => {
            let id = whole(&args, "id")?;
            let done = state.change(|st| st.editor.plugin_select_layer(id)).ok_or_else(ApiError::no_document)?;
            if done { Ok(json!({})) } else { Err(ApiError::not_found("no such layer")) }
        }
        "layers.delete" => with_current_layer(state, &args, |e, i| e.delete_drawing_layer(i)),
        "layers.duplicate" => {
            with_current_layer(state, &args, |e, i| e.duplicate_drawing_layer(i))?;
            let id = state
                .read(|st| {
                    st.editor
                        .current_drawing()
                        .and_then(|d| d.layers.get(st.editor.selected_drawing_layer()))
                        .map(|l| l.id)
                })
                .flatten();
            Ok(json!({ "id": id }))
        }
        "layers.set" => layers_set(state, &args),
        "selection.get" => {
            let bounds = state.read(|st| st.editor.plugin_selection_bounds()).ok_or_else(ApiError::no_document)?;
            Ok(json!({ "active": bounds.is_some(), "bounds": bounds }))
        }
        "selection.set_rect" => {
            let (x, y, w, h) = (number(&args, "x")?, number(&args, "y")?, number(&args, "w")?, number(&args, "h")?);
            if w <= 0.0 || h <= 0.0 {
                return Err(ApiError::bad("a rectangle has a width and a height"));
            }
            let ellipse = flag(&args, "ellipse")?.unwrap_or(false);
            let rect = [x as f32, y as f32, (x + w) as f32, (y + h) as f32];
            state.change(|st| st.editor.plugin_select(rect, ellipse)).ok_or_else(ApiError::no_document)?;
            Ok(json!({}))
        }
        "selection.clear" => {
            state.change(|st| st.editor.plugin_select_none()).ok_or_else(ApiError::no_document)?;
            Ok(json!({}))
        }
        "selection.invert" => {
            state.change(|st| st.editor.plugin_select_invert()).ok_or_else(ApiError::no_document)?;
            Ok(json!({}))
        }
        "brush.get" => {
            let got = state.read(|st| {
                let e = &st.editor;
                json!({ "size": e.brush_size_px(), "strength": e.brush_strength(), "tool": commands::tool_label(e.tool()) })
            });
            got.ok_or_else(ApiError::no_document)
        }
        "brush.set" => {
            let (size, strength) = (opt_number(&args, "size")?, opt_number(&args, "strength")?);
            state
                .touch(|st| {
                    if let Some(size) = size {
                        st.editor.set_brush_size_px(size.clamp(1.0, 10_000.0) as f32);
                    }
                    if let Some(strength) = strength {
                        st.editor.set_brush_strength(strength.clamp(0.0, 1.0) as f32);
                    }
                })
                .ok_or_else(ApiError::no_document)?;
            Ok(json!({}))
        }
        "colour.get" => {
            let rgb = state.read(|st| st.editor.colour().rgb_hex()).ok_or_else(ApiError::no_document)?;
            Ok(json!({ "rgb": rgb }))
        }
        "colour.set" => {
            let rgb = whole(&args, "rgb")
                .ok()
                .filter(|&rgb| rgb <= 0xFF_FFFF)
                .ok_or_else(|| ApiError::bad("`rgb` is 0xRRGGBB"))?;
            state.touch(|st| st.editor.set_colour(Rgba::from_rgb_hex(rgb as u32))).ok_or_else(ApiError::no_document)?;
            Ok(json!({}))
        }
        "tool.get" => {
            let tool = state.read(|st| commands::tool_label(st.editor.tool())).ok_or_else(ApiError::no_document)?;
            Ok(json!({ "tool": tool }))
        }
        "tool.set" => {
            let name = text(&args, "tool")?;
            let tool = commands::tool_named(name).ok_or_else(|| ApiError::bad(format!("no tool `{name}`")))?;
            let picked = state.touch(|st| st.editor.pick_tool(tool)).ok_or_else(ApiError::no_document)?;
            Ok(json!({ "done": picked }))
        }
        "ui.menu_item" => ui_menu_item(state, &args),
        "ui.remove_menu_item" => {
            let key = format!("{}.{}", state.shared.id, text(&args, "id")?);
            let removed = {
                let mut registry = state.shared.registry();
                let before = registry.menu_items.len();
                registry.menu_items.retain(|m| m.action.key != key);
                registry.menu_items.len() != before
            };
            mark(state);
            Ok(json!({ "removed": removed }))
        }
        "ui.show_panel" => ui_show_panel(state, &args),
        "ui.close_panel" => {
            state.shared.registry().panel = None;
            if let Some(plugins) = state.shared.plugins.upgrade() {
                plugins.release_panel(&state.shared);
            }
            mark(state);
            Ok(json!({}))
        }
        "ui.notice" => {
            let words = labelled(&args, "text", 200)?;
            if let Some(plugins) = state.shared.plugins.upgrade() {
                plugins.say(&words);
            }
            mark(state);
            Ok(json!({}))
        }
        "ui.settings" => ui_settings(state, &args),
        "ui.look" => ui_look(state, &args),
        "settings.get" => {
            let registry = state.shared.registry();
            let mut values = Map::new();
            for setting in &registry.settings {
                let short = setting.key().rsplit('.').next().unwrap_or_default().to_owned();
                values.insert(short, setting.value());
            }
            Ok(Value::Object(values))
        }
        "events.subscribe" | "events.unsubscribe" => {
            let names =
                arg(&args, "events").and_then(Value::as_array).ok_or_else(|| ApiError::bad("`events` is a list"))?;
            let mut bits = 0;
            for name in names {
                let event = name.as_str().and_then(PluginEvent::named);
                bits |= event.ok_or_else(|| ApiError::bad(format!("no event {name}")))?.bit();
            }
            let now = state.shared.events();
            state.shared.set_events(if method == "events.subscribe" { now | bits } else { now & !bits });
            if let Some(plugins) = state.shared.plugins.upgrade() {
                plugins.rehook();
            }
            Ok(json!({}))
        }
        "storage.get" => {
            let key = text(&args, "key")?;
            Ok(json!({ "value": state.shared.kept.lock().map(|k| k.storage.get(key).cloned()).ok().flatten() }))
        }
        "storage.set" | "storage.delete" => storage_change(state, method, &args),
        "storage.keys" => {
            let keys: Vec<String> =
                state.shared.kept.lock().map(|k| k.storage.keys().cloned().collect()).unwrap_or_default();
            Ok(json!(keys))
        }
        "files.read" => {
            let path = data_path(state, &args)?;
            let bytes = package::read_capped(&path, MOST_FILE).ok_or_else(|| ApiError::not_found("no such file"))?;
            Ok(json!({ "data": base64(&bytes) }))
        }
        "files.write" => {
            let path = data_path(state, &args)?;
            let data = unbase64(text(&args, "data")?).ok_or_else(|| ApiError::bad("`data` is base64"))?;
            if data.len() > MOST_FILE {
                return Err(ApiError::new("too_big", "the file is too big"));
            }
            package::write_whole(&path, &data)
                .map_err(|e| ApiError::refused(format!("it couldn't be written: {e}")))?;
            Ok(json!({}))
        }
        "files.delete" => {
            let path = data_path(state, &args)?;
            let gone = std::fs::remove_file(&path).or_else(|_| std::fs::remove_dir_all(&path)).is_ok();
            Ok(json!({ "deleted": gone }))
        }
        "files.list" => files_list(state, &args),
        "assets.read" => {
            let path = text(&args, "path")?;
            let store = state.shared.store.clone().ok_or_else(|| ApiError::unsupported("no plugin folder"))?;
            let bytes = package::read_asset(&store, &state.shared.id, &state.shared.version, path)
                .ok_or_else(|| ApiError::not_found("no such asset"))?;
            Ok(json!({ "data": base64(&bytes) }))
        }
        "files.pick" => {
            let accept: Vec<String> = arg(&args, "accept")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                .unwrap_or_default();
            let platform = state.shared.plugins.upgrade().and_then(|p| p.platform());
            let request = state.shared.number();
            let started = platform.is_some_and(|p| p.pick_file(state.shared.id.clone(), request, accept));
            if !started {
                return Err(ApiError::unsupported("this app can't show a file picker to plugins"));
            }
            Ok(json!({ "request": request }))
        }
        "timers.after" | "timers.every" => {
            let ms = number(&args, "ms")?;
            let wait = Duration::from_secs_f64((ms / 1000.0).clamp(0.0, 86_400.0)).max(LEAST_TIMER);
            let every = (method == "timers.every").then_some(wait);
            Ok(json!({ "timer": state.shared.set_timer(wait, every) }))
        }
        "timers.cancel" => Ok(json!({ "cancelled": state.shared.cancel_timer(whole(&args, "timer")?) })),
        "http.request" => http_request(state, &args),
        "filters.register" => filters_register(state, &args),
        "filters.unregister" => {
            let key = format!("{}.{}", state.shared.id, text(&args, "id")?);
            let removed = {
                let mut registry = state.shared.registry();
                let before = registry.filters.len();
                registry.filters.retain(|f| f.key != key);
                registry.filters.len() != before
            };
            mark(state);
            Ok(json!({ "removed": removed }))
        }
        "brushes.import" => brushes_import(state, &args),
        "brushes.engine" => brushes_engine(state, &args),
        "keys.bind" => keys_bind(state, &args),
        "keys.unbind" => {
            let keys = combo_of(&args)?;
            let removed = {
                let mut registry = state.shared.registry();
                let before = registry.keys.len();
                registry.keys.retain(|k| k.keys != keys);
                registry.keys.len() != before
            };
            mark(state);
            Ok(json!({ "removed": removed }))
        }
        "keys.list" => {
            let registry = state.shared.registry();
            let listed: Vec<Value> = registry
                .keys
                .iter()
                .map(|k| {
                    json!({ "key": k.keys.key, "ctrl": k.keys.command, "shift": k.keys.shift,
                            "alt": k.keys.alt, "command": k.command, "shows": k.keys.text() })
                })
                .collect();
            Ok(Value::Array(listed))
        }
        _ => Err(ApiError::new("unknown_method", format!("this app has no method `{method}`"))),
    }
}

/// Every method the app answers (held to the WIT by a test).
#[cfg(test)]
pub(crate) const METHODS: &[&str] = &[
    "app.info",
    "commands.list",
    "commands.run",
    "commands.register",
    "document.info",
    "rows.list",
    "rows.add",
    "rows.select",
    "rows.delete",
    "rows.set",
    "drawings.list",
    "drawings.add",
    "layers.list",
    "layers.add",
    "layers.select",
    "layers.delete",
    "layers.duplicate",
    "layers.set",
    "selection.get",
    "selection.set_rect",
    "selection.clear",
    "selection.invert",
    "brush.get",
    "brush.set",
    "colour.get",
    "colour.set",
    "tool.get",
    "tool.set",
    "ui.menu_item",
    "ui.remove_menu_item",
    "ui.show_panel",
    "ui.close_panel",
    "ui.notice",
    "ui.settings",
    "ui.look",
    "settings.get",
    "events.subscribe",
    "events.unsubscribe",
    "storage.get",
    "storage.set",
    "storage.delete",
    "storage.keys",
    "files.read",
    "files.write",
    "files.delete",
    "files.list",
    "assets.read",
    "files.pick",
    "timers.after",
    "timers.every",
    "timers.cancel",
    "http.request",
    "filters.register",
    "filters.unregister",
    "brushes.import",
    "brushes.engine",
    "keys.bind",
    "keys.unbind",
    "keys.list",
];

/// Something the interface shows changed: it is woken once the message is done.
fn mark(state: &HostState) {
    state.shared.mark_dirty();
}

fn commands_list(state: &HostState) -> Answer {
    let listed = state.shared.plugins.upgrade().map(|p| p.commands()).unwrap_or_else(commands::app_commands);
    let listed: Vec<Value> = listed
        .into_iter()
        .map(|c| json!({ "name": c.name, "label": c.label, "group": c.group, "args": c.args }))
        .collect();
    Ok(Value::Array(listed))
}

/// The app's command `name` with `args`: done now when the core does it (one step with the rest of
/// the message), queued for the interface when only it can.
pub(crate) fn run_app_command(state: &mut HostState, name: &str, args: &Value) -> Answer {
    let command = commands::resolve(name, args).map_err(|why| match why {
        CommandRefused::Unknown => ApiError::not_found(format!("no command `{name}`")),
        CommandRefused::BadArguments => ApiError::bad(format!("`{name}` was given arguments it can't take")),
    })?;
    if let AppCommand::Shortcut(s) = command
        && commands::interface_only(s)
    {
        let plugins = state.shared.plugins.upgrade().ok_or_else(|| ApiError::refused("the app is closing"))?;
        plugins.queue_command(s);
        mark(state);
        return Ok(json!({ "queued": true }));
    }
    let now = state.shared.plugins.upgrade().and_then(|p| p.session()).map_or(0.0, |s| s.now());
    let done = state.change(|st| commands::run(st, command, now)).ok_or_else(ApiError::no_document)?;
    mark(state);
    Ok(json!({ "done": done }))
}

fn commands_run(state: &mut HostState, args: &Value) -> Answer {
    let name = text(args, "name")?;
    let given = arg(args, "args").cloned().unwrap_or(Value::Null);
    if name.contains(':') {
        let plugins = state.shared.plugins.upgrade().ok_or_else(|| ApiError::refused("the app is closing"))?;
        return if plugins.run_plugin_command(name, given) {
            Ok(json!({ "queued": true }))
        } else {
            Err(ApiError::not_found(format!("no plugin that's on has the command `{name}`")))
        };
    }
    run_app_command(state, name, &given)
}

fn commands_register(state: &HostState, args: &Value) -> Answer {
    let name = text(args, "name")?;
    if !own_name(name) {
        return Err(ApiError::bad("a command's name is lowercase letters, digits, - and _"));
    }
    let label = labelled(args, "label", 60)?;
    let group = match opt_text(args, "group")? {
        Some(group) if plain(group, 40) => group.to_owned(),
        Some(_) => return Err(ApiError::bad("`group` isn't plain words")),
        None => "Plugins".to_owned(),
    };
    let full = format!("{}:{name}", state.shared.id);
    {
        let mut registry = state.shared.registry();
        registry.commands.retain(|c| c.name != full);
        if registry.commands.len() >= MOST_COMMANDS {
            return Err(ApiError::refused("a plugin has at most 256 commands"));
        }
        registry.commands.push(OwnCommand { name: full.clone(), label, group });
    }
    mark(state);
    Ok(json!({ "name": full }))
}

fn document_info(state: &HostState) -> Answer {
    let info = state.read(|st| {
        let e = &st.editor;
        let (width, height) = e.canvas_size();
        let clip = e.clip();
        json!({
            "open": true,
            "width": width,
            "height": height,
            "fps": clip.map_or(24, |c| c.fps),
            "frame": e.frame(),
            "frames": clip.map_or(1, |c| c.length()),
            "scene": e.scene_index(),
            "scenes": e.project.scenes.len(),
            "revision": e.revision(),
        })
    });
    Ok(info.unwrap_or_else(|| json!({ "open": false })))
}

fn row_kind(r: &AnimationLayer) -> &'static str {
    if r.is_group() {
        "group"
    } else if r.is_camera() {
        "camera"
    } else if r.sound {
        "sound"
    } else if r.is_video() {
        "video"
    } else if !r.holds_drawings() {
        "transform"
    } else {
        "animation"
    }
}

fn layer_kind(l: &DrawingLayer) -> &'static str {
    if l.is_group() {
        "group"
    } else if l.is_symbol() {
        "symbol"
    } else if l.is_path() {
        "path"
    } else if l.is_text() {
        "text"
    } else if l.is_vector() {
        "vector"
    } else if l.is_pixel() {
        "pixel"
    } else {
        "other"
    }
}

fn rows_list(state: &HostState) -> Answer {
    let rows = state.read(|st| {
        let e = &st.editor;
        let Some(clip) = e.clip() else { return Vec::new() };
        clip.layers
            .iter()
            .enumerate()
            .map(|(i, r)| {
                json!({
                    "id": r.id, "name": r.name, "kind": row_kind(r), "visible": r.visible, "locked": r.locked,
                    "opacity": r.opacity, "alpha_lock": r.alpha_lock, "onion_skin": r.onion_skin,
                    "depth": r.depth, "current": i == e.selected_layer(), "drawings": r.drawings.len(),
                })
            })
            .collect::<Vec<_>>()
    });
    rows.map(Value::Array).ok_or_else(ApiError::no_document)
}

fn new_name(args: &Value) -> Result<Option<String>, ApiError> {
    match opt_text(args, "name")? {
        Some(name) if plain(name, 200) => Ok(Some(name.trim().to_owned())),
        Some(_) => Err(ApiError::bad("`name` isn't plain words")),
        None => Ok(None),
    }
}

fn rows_add(state: &mut HostState, args: &Value) -> Answer {
    let name = new_name(args)?;
    let id = state
        .change(|st| {
            let e = &mut st.editor;
            if !e.add_layer() {
                return None;
            }
            let at = e.selected_layer();
            if let Some(name) = &name {
                e.rename_layer(at, name);
            }
            e.clip().and_then(|c| c.layers.get(at)).map(|r| r.id)
        })
        .ok_or_else(ApiError::no_document)?;
    id.map(|id| json!({ "id": id })).ok_or_else(|| ApiError::refused("a row can't be added here"))
}

/// `change` made to row `args.id` (the editor, its place, its id): whether it did.
fn with_row(
    state: &mut HostState,
    args: &Value,
    change: impl FnOnce(&mut crate::editor::Editor, usize, u64) -> bool,
) -> Answer {
    let id = whole(args, "id")?;
    let found = state.read(|st| st.editor.row_index(id)).ok_or_else(ApiError::no_document)?;
    if found.is_none() {
        return Err(ApiError::not_found("no such row"));
    }
    let done = state
        .change(|st| st.editor.row_index(id).is_some_and(|i| change(&mut st.editor, i, id)))
        .ok_or_else(ApiError::no_document)?;
    Ok(json!({ "done": done }))
}

fn rows_set(state: &mut HostState, args: &Value) -> Answer {
    let id = whole(args, "id")?;
    let name = new_name(args)?;
    let opacity = opt_number(args, "opacity")?.map(|o| o.clamp(0.0, 1.0) as f32);
    let (visible, locked, onion, alpha) =
        (flag(args, "visible")?, flag(args, "locked")?, flag(args, "onion_skin")?, flag(args, "alpha_lock")?);
    let done = state
        .change(|st| {
            st.editor.plugin_edit_row(id, |r| {
                let before = r.clone();
                if let Some(name) = &name {
                    r.name.clone_from(name);
                }
                if let Some(o) = opacity {
                    r.opacity = o;
                }
                if let Some(v) = visible {
                    r.visible = v;
                }
                if let Some(v) = locked {
                    r.locked = v;
                }
                if let Some(v) = onion {
                    r.onion_skin = v;
                }
                if let Some(v) = alpha {
                    r.alpha_lock = v;
                }
                *r != before
            })
        })
        .ok_or_else(ApiError::no_document)?;
    let known = state.read(|st| st.editor.row_index(id).is_some()).unwrap_or(false);
    if !known {
        return Err(ApiError::not_found("no such row"));
    }
    Ok(json!({ "done": done }))
}

fn drawings_list(state: &HostState, args: &Value) -> Answer {
    let row = opt_whole(args, "row")?;
    let listed = state.read(|st| {
        let e = &st.editor;
        let clip = e.clip()?;
        let index = match row {
            Some(id) => e.row_index(id)?,
            None => e.selected_layer(),
        };
        let r = clip.layers.get(index)?;
        Some(
            r.drawings
                .iter()
                .map(|d| json!({ "id": d.id, "start": d.start, "length": d.length.max(1), "layers": d.layers.len() }))
                .collect::<Vec<_>>(),
        )
    });
    match listed {
        None => Err(ApiError::no_document()),
        Some(None) => Err(ApiError::not_found("no such row")),
        Some(Some(list)) => Ok(Value::Array(list)),
    }
}

fn layers_list(state: &HostState, args: &Value) -> Answer {
    let (row, frame) = (opt_whole(args, "row")?, opt_whole(args, "frame")?);
    let listed = state.read(|st| {
        let e = &st.editor;
        let clip = e.clip()?;
        let index = match row {
            Some(id) => e.row_index(id)?,
            None => e.selected_layer(),
        };
        let r = clip.layers.get(index)?;
        let at = frame.map_or(e.frame(), |f| u32::try_from(f).unwrap_or(u32::MAX));
        let current = index == e.selected_layer() && at == e.frame();
        let chosen = e.selected_drawing_layer();
        let Some(d) = r.drawings.iter().find(|d| d.covers(at)) else { return Some(Vec::new()) };
        Some(
            d.layers
                .iter()
                .enumerate()
                .map(|(i, l)| {
                    json!({
                        "id": l.id, "name": l.name, "kind": layer_kind(l), "visible": l.visible,
                        "locked": l.locked, "opacity": l.opacity, "alpha_lock": l.alpha_lock,
                        "depth": l.depth, "current": current && i == chosen, "row": r.id, "drawing": d.id,
                        "width": l.pixels.width(), "height": l.pixels.height(),
                    })
                })
                .collect::<Vec<_>>(),
        )
    });
    match listed {
        None => Err(ApiError::no_document()),
        Some(None) => Err(ApiError::not_found("no such row")),
        Some(Some(list)) => Ok(Value::Array(list)),
    }
}

fn layers_add(state: &mut HostState, args: &Value) -> Answer {
    let name = new_name(args)?;
    let id = state
        .change(|st| {
            let e = &mut st.editor;
            if !e.add_drawing_layer() {
                return None;
            }
            let at = e.selected_drawing_layer();
            if let Some(name) = &name {
                e.rename_drawing_layer(at, name);
            }
            e.current_drawing().and_then(|d| d.layers.get(at)).map(|l| l.id)
        })
        .ok_or_else(ApiError::no_document)?;
    id.map(|id| json!({ "id": id })).ok_or_else(|| ApiError::refused("there's no drawing on the current frame"))
}

/// `change` made to layer `args.id` of the current drawing, by its place there.
fn with_current_layer(
    state: &mut HostState,
    args: &Value,
    change: impl FnOnce(&mut crate::editor::Editor, usize) -> bool,
) -> Answer {
    let id = whole(args, "id")?;
    let place = state
        .read(|st| st.editor.current_drawing().and_then(|d| d.layers.iter().position(|l| l.id == id)))
        .ok_or_else(ApiError::no_document)?;
    if place.is_none() {
        let anywhere = state.read(|st| st.editor.find_drawing_layer(id).is_some()).unwrap_or(false);
        return Err(if anywhere {
            ApiError::refused("only the current drawing's layers can be deleted or duplicated: select it first")
        } else {
            ApiError::not_found("no such layer")
        });
    }
    let done = state
        .change(|st| {
            let place = st.editor.current_drawing().and_then(|d| d.layers.iter().position(|l| l.id == id));
            place.is_some_and(|i| change(&mut st.editor, i))
        })
        .ok_or_else(ApiError::no_document)?;
    Ok(json!({ "done": done }))
}

fn layers_set(state: &mut HostState, args: &Value) -> Answer {
    let id = whole(args, "id")?;
    let name = new_name(args)?;
    let opacity = opt_number(args, "opacity")?.map(|o| o.clamp(0.0, 1.0) as f32);
    let (visible, locked, alpha) = (flag(args, "visible")?, flag(args, "locked")?, flag(args, "alpha_lock")?);
    let known = state.read(|st| st.editor.find_drawing_layer(id).is_some()).ok_or_else(ApiError::no_document)?;
    if !known {
        return Err(ApiError::not_found("no such layer"));
    }
    let done = state
        .change(|st| {
            st.editor.plugin_edit_layer(id, |l| {
                let before = (l.name.clone(), l.opacity, l.visible, l.locked, l.alpha_lock);
                if let Some(name) = &name {
                    l.name.clone_from(name);
                }
                if let Some(o) = opacity {
                    l.opacity = o;
                }
                if let Some(v) = visible {
                    l.visible = v;
                }
                if let Some(v) = locked {
                    l.locked = v;
                }
                if let Some(v) = alpha {
                    l.alpha_lock = v;
                }
                (l.name.clone(), l.opacity, l.visible, l.locked, l.alpha_lock) != before
            })
        })
        .ok_or_else(ApiError::no_document)?;
    Ok(json!({ "done": done }))
}

fn ui_menu_item(state: &HostState, args: &Value) -> Answer {
    let id = text(args, "id")?;
    if !valid_key(id) {
        return Err(ApiError::bad("a menu item's id is lowercase letters, digits and _"));
    }
    let label = labelled(args, "label", 40)?;
    let command = text(args, "command")?;
    if command.is_empty() || command.len() > 200 {
        return Err(ApiError::bad("`command` names a command"));
    }
    let place = match opt_text(args, "place")? {
        None => PluginPlace::Card,
        Some(name) => PluginPlace::named(name).ok_or_else(|| ApiError::bad(format!("no place `{name}`")))?,
    };
    let key = format!("{}.{id}", state.shared.id);
    // its own command by its name alone, or anyone's by its whole name
    let command = if command.contains(':') || commands::is_app_command(command) {
        command.to_owned()
    } else {
        format!("{}:{command}", state.shared.id)
    };
    {
        let mut registry = state.shared.registry();
        let item = MenuItem { action: PluginAction { key: key.clone(), label, place }, command };
        match registry.menu_items.iter().position(|m| m.action.key == key) {
            Some(at) => {
                if let Some(was) = registry.menu_items.get_mut(at) {
                    *was = item;
                }
            }
            None if registry.menu_items.len() >= MOST_MENU_ITEMS => {
                return Err(ApiError::refused("a plugin has at most 64 menu items"));
            }
            None => registry.menu_items.push(item),
        }
    }
    mark(state);
    Ok(json!({ "key": key }))
}

/// A panel's rows as described: each row's key, and the rows as the apps draw them.
pub(crate) fn read_rows(rows: &[Value]) -> Result<(Vec<Option<String>>, Vec<super::PanelRow>), ApiError> {
    if rows.len() > super::panel::MOST_ROWS {
        return Err(ApiError::bad("a panel has at most 24 rows"));
    }
    let mut keys = Vec::with_capacity(rows.len());
    let mut shown = Vec::with_capacity(rows.len());
    for row in rows {
        let key = match row.get("key") {
            None | Some(Value::Null) => None,
            Some(Value::String(key)) if own_name(key) => Some(key.clone()),
            Some(_) => return Err(ApiError::bad("a row's key is lowercase letters, digits, - and _")),
        };
        let read =
            super::panel::read_row(row).ok_or_else(|| ApiError::bad(format!("this row doesn't hold up: {row}")))?;
        keys.push(key);
        shown.push(read);
    }
    Ok((keys, shown))
}

fn ui_show_panel(state: &HostState, args: &Value) -> Answer {
    let id = text(args, "id")?;
    if !own_name(id) {
        return Err(ApiError::bad("a panel's id is lowercase letters, digits, - and _"));
    }
    let title = labelled(args, "title", 60)?;
    let rows = arg(args, "rows").and_then(Value::as_array).ok_or_else(|| ApiError::bad("`rows` is a list"))?;
    let (keys, rows) = read_rows(rows)?;
    state.shared.registry().panel =
        Some(ShownPanel { id: id.to_owned(), keys, shows: super::PluginPanel { title, rows }, filter: None });
    if let Some(plugins) = state.shared.plugins.upgrade() {
        plugins.claim_panel(&state.shared);
    }
    mark(state);
    Ok(json!({ "shown": true }))
}

/// Settings rows as described (`switch` and `slider`), their keys under `prefix`, each value
/// as `kept` has it (else as it starts).
pub(crate) fn read_settings(
    rows: &[Value],
    prefix: &str,
    kept: &Map<String, Value>,
) -> Result<Vec<PluginSetting>, ApiError> {
    if rows.len() > MOST_SETTINGS {
        return Err(ApiError::bad("at most 32 settings"));
    }
    let mut out = Vec::with_capacity(rows.len());
    let mut seen = std::collections::HashSet::new();
    for row in rows {
        let short = text(row, "key")?;
        if !valid_key(short) || !seen.insert(short.to_owned()) {
            return Err(ApiError::bad("each setting has a key of its own: lowercase letters, digits and _"));
        }
        let key = format!("{prefix}.{short}");
        let label = labelled(row, "label", 40)?;
        let was = kept.get(short);
        let setting = match text(row, "type")? {
            "switch" => {
                let starts = flag(row, "value")?.unwrap_or(false);
                let on = was.and_then(Value::as_bool).unwrap_or(starts);
                PluginSetting::Switch { key, label, on }
            }
            "slider" => {
                let (least, most) = (number(row, "least")? as f32, number(row, "most")? as f32);
                let step = opt_number(row, "step")?.unwrap_or(1.0) as f32;
                if least >= most || step <= 0.0 || (most - least) / step > 100_000.0 {
                    return Err(ApiError::bad("a slider runs from `least` to `most` in steps"));
                }
                let unit = opt_text(row, "unit")?.unwrap_or_default().to_owned();
                if !shows_plainly(&unit, 8) {
                    return Err(ApiError::bad("`unit` is a few plain characters"));
                }
                let starts = opt_number(row, "value")?.map_or(least, |v| v as f32);
                let value = was.and_then(Value::as_f64).map_or(starts, |v| v as f32);
                let value = super::stepped(value, least, most, step);
                PluginSetting::Slider { key, label, least, most, step, value, unit }
            }
            "colour" => {
                let starts = opt_whole(row, "value")?.unwrap_or(0).min(0xFF_FFFF) as u32;
                let rgb = was.and_then(Value::as_u64).map_or(starts, |v| v.min(0xFF_FFFF) as u32);
                PluginSetting::Colour { key, label, rgb }
            }
            other => return Err(ApiError::bad(format!("no kind of setting `{other}`: switch, slider or colour"))),
        };
        out.push(setting);
    }
    Ok(out)
}

fn ui_settings(state: &HostState, args: &Value) -> Answer {
    let rows = arg(args, "rows").and_then(Value::as_array).ok_or_else(|| ApiError::bad("`rows` is a list"))?;
    let kept = state.shared.kept.lock().map(|k| k.settings.clone()).unwrap_or_default();
    let settings = read_settings(rows, &state.shared.id, &kept)?;
    state.shared.registry().settings = settings;
    mark(state);
    Ok(json!({}))
}

fn ui_look(state: &HostState, args: &Value) -> Answer {
    let colour = |name: &str| -> Result<Option<u32>, ApiError> {
        match arg(args, name) {
            None => Ok(None),
            Some(v) => v
                .as_u64()
                .filter(|&c| c <= 0xFF_FFFF)
                .map(|c| Some(c as u32))
                .ok_or_else(|| ApiError::bad(format!("`{name}` is 0xRRGGBB, or null for the app's own"))),
        }
    };
    let (accent, surround) = (colour("accent")?, colour("surround")?);
    {
        let mut registry = state.shared.registry();
        registry.look = super::PluginLook { accent, surround };
    }
    if let Some(plugins) = state.shared.plugins.upgrade() {
        plugins.bump();
    }
    mark(state);
    Ok(json!({}))
}

fn filters_register(state: &HostState, args: &Value) -> Answer {
    let id = text(args, "id")?;
    if !own_name(id) {
        return Err(ApiError::bad("a filter's id is lowercase letters, digits, - and _"));
    }
    let label = labelled(args, "label", 40)?;
    let key = format!("{}.{id}", state.shared.id);
    let rows = arg(args, "rows").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let settings = read_settings(rows, &key, &Map::new())?;
    {
        let mut registry = state.shared.registry();
        let filter = Filter { id: id.to_owned(), key: key.clone(), label, settings };
        match registry.filters.iter().position(|f| f.key == key) {
            Some(at) => {
                if let Some(was) = registry.filters.get_mut(at) {
                    *was = filter;
                }
            }
            None if registry.filters.len() >= MOST_FILTERS => {
                return Err(ApiError::refused("a plugin has at most 16 filters"));
            }
            None => registry.filters.push(filter),
        }
    }
    mark(state);
    Ok(json!({ "key": key }))
}

fn brushes_import(state: &mut HostState, args: &Value) -> Answer {
    let name = labelled(args, "name", 100)?;
    let data = unbase64(text(args, "data")?).ok_or_else(|| ApiError::bad("`data` is base64"))?;
    if data.len() > MOST_FILE {
        return Err(ApiError::new("too_big", "the brush file is too big"));
    }
    let session = state.shared.session().ok_or_else(ApiError::no_document)?;
    crate::brush_api::import_brushes_into(&session, data, &name).map_err(|e| match e {
        crate::BrushImportError::OldFormat => ApiError::refused("that brush file is of a format too old to read"),
        _ => ApiError::refused("no brushes could be read from that file"),
    })?;
    mark(state);
    Ok(json!({ "imported": true }))
}

fn brushes_engine(state: &HostState, args: &Value) -> Answer {
    let id = text(args, "id")?;
    if !own_name(id) {
        return Err(ApiError::bad("an engine's id is lowercase letters, digits, - and _"));
    }
    let label = labelled(args, "label", 40)?;
    let accepts: Vec<String> = arg(args, "accepts")
        .and_then(Value::as_array)
        .ok_or_else(|| ApiError::bad("`accepts` is a list of file endings"))?
        .iter()
        .map(|e| e.as_str().map(|e| e.trim_start_matches('.').to_ascii_lowercase()))
        .collect::<Option<_>>()
        .ok_or_else(|| ApiError::bad("`accepts` is a list of file endings"))?;
    let plain_ending = |e: &String| !e.is_empty() && e.len() <= 12 && e.bytes().all(|b| b.is_ascii_alphanumeric());
    if accepts.is_empty() || accepts.len() > MOST_ACCEPTS || !accepts.iter().all(plain_ending) {
        return Err(ApiError::bad("`accepts` is one to eight file endings, letters and digits"));
    }
    {
        let mut registry = state.shared.registry();
        let engine = BrushEngine { id: id.to_owned(), label, accepts };
        match registry.engines.iter().position(|e| e.id == id) {
            Some(at) => {
                if let Some(was) = registry.engines.get_mut(at) {
                    *was = engine;
                }
            }
            None if registry.engines.len() >= MOST_ENGINES => {
                return Err(ApiError::refused("a plugin is at most four brush engines"));
            }
            None => registry.engines.push(engine),
        }
    }
    mark(state);
    Ok(json!({}))
}

/// The keys `args` names: `key` (as the keyboard's shortcuts name keys) and `ctrl`, `shift`,
/// `alt`.
fn combo_of(args: &Value) -> Result<KeyCombo, ApiError> {
    let key = crate::keys::key_name(text(args, "key")?);
    let named = key.chars().count() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric() || ",.[]-=".contains(c));
    let special = ["delete", "space", "escape", "left", "right", "up", "down"].contains(&key.as_str());
    if !named && !special {
        return Err(ApiError::bad("`key` is a letter, a digit, , . [ ] - = or delete, space, escape, an arrow"));
    }
    Ok(KeyCombo {
        key,
        command: flag(args, "ctrl")?.unwrap_or(false),
        shift: flag(args, "shift")?.unwrap_or(false),
        alt: flag(args, "alt")?.unwrap_or(false),
    })
}

fn keys_bind(state: &HostState, args: &Value) -> Answer {
    let keys = combo_of(args)?;
    let command = text(args, "command")?;
    let command = if command.contains(':') || commands::is_app_command(command) {
        command.to_owned()
    } else if own_name(command) {
        format!("{}:{command}", state.shared.id)
    } else {
        return Err(ApiError::bad("`command` names a command"));
    };
    // the app's own keys come first: keys it uses are refused
    let taken = state.read(|st| st.keymap.shortcut(&keys)).flatten();
    if let Some(s) = taken {
        return Err(ApiError::refused(format!("{} already runs {}", keys.text(), crate::keys::label(s))));
    }
    {
        let mut registry = state.shared.registry();
        registry.keys.retain(|k| k.keys != keys);
        if registry.keys.len() >= MOST_KEYS {
            return Err(ApiError::refused("a plugin binds at most 256 keys"));
        }
        registry.keys.push(KeyBinding { keys: keys.clone(), command });
    }
    mark(state);
    Ok(json!({ "shows": keys.text() }))
}

/// A setting of plugin `shared` set from its card (kept under `key`): kept, and the plugin told.
/// The value it is set to; none if it isn't one of its settings.
pub(crate) fn set_setting(shared: &HostShared, key: &str, value: &Value) -> Option<Value> {
    let set = {
        let mut registry = shared.registry();
        let setting = registry.settings.iter_mut().find(|s| s.key() == key)?;
        setting.set(value)?;
        setting.value()
    };
    let short = key.rsplit('.').next().unwrap_or_default().to_owned();
    if let Ok(mut kept) = shared.kept.lock() {
        kept.settings.insert(short.clone(), set.clone());
        kept.write(shared.store.as_deref(), &shared.id);
    }
    shared.post(json!({ "type": "setting", "key": short, "value": set }));
    Some(set)
}

fn storage_change(state: &HostState, method: &str, args: &Value) -> Answer {
    let key = text(args, "key")?;
    if key.is_empty() || key.len() > 200 {
        return Err(ApiError::bad("`key` is 1 to 200 characters"));
    }
    let Ok(mut kept) = state.shared.kept.lock() else { return Err(ApiError::refused("storage is unavailable")) };
    let before = kept.storage.get(key).cloned();
    if method == "storage.set" {
        kept.storage.insert(key.to_owned(), arg(args, "value").cloned().unwrap_or(Value::Null));
    } else {
        kept.storage.remove(key);
    }
    if kept.bytes().len() > MOST_KEPT {
        match before {
            Some(was) => kept.storage.insert(key.to_owned(), was),
            None => kept.storage.remove(key),
        };
        return Err(ApiError::new("too_big", "a plugin stores at most 1 MiB"));
    }
    if !kept.write(state.shared.store.as_deref(), &state.shared.id) {
        return Err(ApiError::refused("it couldn't be kept"));
    }
    Ok(json!({}))
}

/// Where `args.path` is in the plugin's own folder: never out of it.
fn data_path(state: &HostState, args: &Value) -> Result<PathBuf, ApiError> {
    let path = text(args, "path")?;
    if !safe_path(path) {
        return Err(ApiError::refused("a path is plain names, `/` between them, inside the plugin's own folder"));
    }
    let store = state.shared.store.as_deref().ok_or_else(|| ApiError::unsupported("no plugin folder"))?;
    Ok(data_folder(store, &state.shared.id).join(path))
}

fn files_list(state: &HostState, args: &Value) -> Answer {
    let store = state.shared.store.as_deref().ok_or_else(|| ApiError::unsupported("no plugin folder"))?;
    let folder = match opt_text(args, "path")? {
        Some(path) if safe_path(path) => data_folder(store, &state.shared.id).join(path),
        Some(_) => return Err(ApiError::refused("a path is plain names inside the plugin's own folder")),
        None => data_folder(store, &state.shared.id),
    };
    let mut listed = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&folder) {
        for entry in entries.flatten().take(MOST_LISTED) {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
            // (what is being written beside a file)
            if name.starts_with('.') || name.ends_with(".saving") {
                continue;
            }
            let meta = entry.metadata().ok();
            listed.push(json!({
                "name": name,
                "folder": meta.as_ref().is_some_and(std::fs::Metadata::is_dir),
                "size": meta.map_or(0, |m| m.len()),
            }));
        }
    }
    Ok(Value::Array(listed))
}

fn http_request(state: &HostState, args: &Value) -> Answer {
    let url = text(args, "url")?;
    if !(url.starts_with("https://") || url.starts_with("http://")) || url.len() > 8192 {
        return Err(ApiError::bad("`url` is an http or https address"));
    }
    let method = opt_text(args, "method")?.unwrap_or("GET").to_ascii_uppercase();
    if !matches!(method.as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS") {
        return Err(ApiError::bad("no such method"));
    }
    let headers: Vec<super::PluginHeader> = match arg(args, "headers") {
        None => Vec::new(),
        Some(Value::Object(headers)) => headers
            .iter()
            .map(|(name, value)| {
                value
                    .as_str()
                    .map(|v| super::PluginHeader { name: name.clone(), value: v.to_owned() })
                    .ok_or_else(|| ApiError::bad("a header's value is text"))
            })
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(ApiError::bad("`headers` is an object")),
    };
    let body = match opt_text(args, "body")? {
        Some(body) => unbase64(body).ok_or_else(|| ApiError::bad("`body` is base64"))?,
        None => Vec::new(),
    };
    if body.len() > MOST_FILE {
        return Err(ApiError::new("too_big", "the body is too big"));
    }
    let platform = state
        .shared
        .plugins
        .upgrade()
        .and_then(|p| p.platform())
        .ok_or_else(|| ApiError::unsupported("this app can't make requests for plugins"))?;
    let request = state.shared.number();
    let asked = super::PluginRequest { method, url: url.to_owned(), headers, body };
    let shared = Arc::downgrade(&state.shared);
    let spawned = std::thread::Builder::new().name("plugin request".into()).spawn(move || {
        let answer = platform.fetch(asked);
        let Some(shared) = shared.upgrade() else { return };
        let headers: Map<String, Value> =
            answer.headers.into_iter().map(|h| (h.name.to_ascii_lowercase(), Value::String(h.value))).collect();
        let mut message = json!({
            "type": "http", "request": request, "status": answer.status, "headers": headers,
            "body": base64(&answer.body),
        });
        if let (Some(error), Some(m)) = (answer.error, message.as_object_mut()) {
            m.insert("error".into(), Value::String(error));
        }
        shared.post(message);
    });
    spawned.map_err(|_| ApiError::refused("the request couldn't start"))?;
    Ok(json!({ "request": request }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_goes_there_and_back() {
        for bytes in [&b""[..], b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar", &[0, 255, 128, 7]] {
            let text = base64(bytes);
            assert_eq!(unbase64(&text).unwrap(), bytes, "{text}");
        }
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(unbase64("Zm9v YmE=").unwrap(), b"fooba");
        assert!(unbase64("Zm9v*").is_none());
    }

    /// The functions the language-neutral description (`docs/tooncraft-plugin.wit`) gives through
    /// `call`, as methods: `interface.function`, in snake_case.
    fn described() -> Vec<String> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/tooncraft-plugin.wit");
        let text = std::fs::read_to_string(path).unwrap();
        let mut methods = Vec::new();
        let mut interface = String::new();
        for line in text.lines().map(str::trim) {
            if let Some(name) = line.strip_prefix("interface ").and_then(|l| l.strip_suffix(" {")) {
                interface = name.to_owned();
            } else if let Some((name, _)) = line.split_once(": func(") {
                // its own core functions, and what the plugin exports, aren't methods
                if !matches!(interface.as_str(), "pixels" | "masks" | "guest" | "log") {
                    methods.push(format!("{interface}.{}", name.trim_start_matches('%').replace('-', "_")));
                }
            }
        }
        methods
    }

    #[test]
    fn every_method_the_interface_describes_is_one_the_app_answers_and_back() {
        let methods = described();
        let mut answered: Vec<String> = METHODS.iter().map(|m| (*m).to_owned()).collect();
        let mut listed = methods.clone();
        answered.sort();
        listed.sort();
        assert_eq!(listed, answered, "the WIT and the app's methods differ");
        let shared = HostShared::new("jane.test".into(), "1.0.0".into(), None, std::sync::Weak::new());
        let mut state = HostState::bare(shared);
        for method in &methods {
            if let Err(e) = call(&mut state, method, Value::Null) {
                assert_ne!(e.code, "unknown_method", "{method} is described but the app doesn't answer it");
            }
        }
        assert_eq!(call(&mut state, "layers.explode", Value::Null).unwrap_err().code, "unknown_method");
    }

    #[test]
    fn own_names_are_plain() {
        assert!(own_name("add-grid") && own_name("a_1"));
        assert!(!own_name("Add") && !own_name("1a") && !own_name("a.b") && !own_name("") && !own_name(&"a".repeat(41)));
    }

    #[test]
    fn what_a_plugin_stores_is_kept_whole_and_read_again() {
        let dir = std::env::temp_dir().join(format!("tooncraft-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut kept = Kept::default();
        kept.storage.insert("count".into(), json!(3));
        kept.settings.insert("spacing".into(), json!(24.0));
        assert!(kept.write(Some(&dir), "jane.grid"));
        let read = Kept::read(Some(&dir), "jane.grid");
        assert_eq!(read.storage.get("count"), Some(&json!(3)));
        assert_eq!(read.settings.get("spacing"), Some(&json!(24.0)));
        let names: Vec<String> = std::fs::read_dir(dir.join("jane.grid"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, ["storage.json"]);
        std::fs::write(dir.join("jane.grid").join("storage.json"), b"{").unwrap();
        assert!(Kept::read(Some(&dir), "jane.grid").storage.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
