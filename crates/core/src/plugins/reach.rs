//! What a plugin reaches beyond the app and its own folder, granted per plugin on its card
//! (`docs/plugins.md`, Folders and Network), and plugins stepping in on the app's own commands:
//!
//! - Folders a plugin asks for itself (`files.pick_folder`): the system's folder picker shown, the
//!   folder picked granted to it under a handle (`f1`, `f2`, …; the shared host's
//!   [`craft_plugin_host::folders`]) and told as a `folder_picked` message. Each shows on its card
//!   as a folder row: picked again there, the handle reaches the new folder; cleared, it is taken
//!   back.
//! - The network ([`craft_plugin_host::network`]): `http.request` is made only once the person let
//!   the plugin (its Network switch, from its first request on, or as soon as its manifest names
//!   the domains it reaches), and only to those domains; redirects are followed here, each address
//!   checked the same.
//! - The dispatcher ([`craft_plugin_host::dispatch`]): `commands.wrap` and `commands.replace`,
//!   however a person runs one of the app's commands (a key, Undo and Redo).

use std::time::Duration;

use serde_json::{Value, json};

use super::host::HostShared;
use super::{PluginSetting, Plugins, lock};
use crate::keys::Shortcut;

/// What a folder granted to a plugin (`files.pick_folder`) is labelled on its card.
pub(crate) const GRANTED_FOLDER: &str = "Folder access";

/// The key plugin `id`'s Network switch shows by on its card: no control's (a control's key has no
/// `/`).
fn network_key(id: &str) -> String {
    format!("{id}/network")
}

/// The plugin whose Network switch's key on a card `key` is.
pub(crate) fn network_of_key(key: &str) -> Option<&str> {
    key.strip_suffix("/network").filter(|id| !id.is_empty() && !id.contains('/'))
}

/// The key a folder granted to plugin `id` under `handle` shows by on its card.
fn granted_key(id: &str, handle: &str) -> String {
    format!("{id}/folders/{handle}")
}

/// The plugin and handle of a granted folder's key on a card.
pub(crate) fn granted_of(key: &str) -> Option<(&str, &str)> {
    let (id, handle) = key.split_once("/folders/")?;
    (!id.is_empty() && !id.contains('/') && !handle.is_empty() && !handle.contains('/')).then_some((id, handle))
}

/// A folder's name as a card shows it: no control characters, at most 80, "Folder" for none.
pub(crate) fn folder_label(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
    if name.trim().is_empty() { "Folder".to_owned() } else { name.trim().to_owned() }
}

impl Plugins {
    // ---- folders a plugin asked for

    /// `files.pick_folder` of plugin `shared`: the platform's folder picker shown for it.
    pub(crate) fn pick_folder_for(&self, shared: &HostShared) -> craft_plugin_host::app::Answer {
        let request = shared.number();
        let shown = self.platform().is_some_and(|p| p.pick_plugin_folder(shared.id.clone(), request));
        if !shown {
            return Err(craft_plugin_host::app::ApiError::unsupported(
                "this app can't show a folder picker to plugins yet",
            ));
        }
        Ok(json!({ "request": request }))
    }

    /// The folders granted to plugin `id` through its own asking (`files.pick_folder`), as rows of
    /// its card (its folder controls' folders aside, `controls`): each its name, cleared taking it
    /// back, picked again pointing its handle at the folder picked.
    pub(crate) fn granted_rows(&self, id: &str, controls: &[String]) -> Vec<PluginSetting> {
        let Some(store) = self.store.as_deref() else { return Vec::new() };
        let grants = craft_plugin_host::folders::Grants::read(store, id);
        let rows = grants.all().filter(|(handle, _)| !controls.iter().any(|c| c == handle));
        rows.map(|(handle, grant)| PluginSetting::Folder {
            key: granted_key(id, handle),
            label: GRANTED_FOLDER.to_owned(),
            chosen: Some(grant.label.clone()),
        })
        .collect()
    }

    /// A folder granted to a plugin, by its key on the card, taken back (with what the plugin noted
    /// of it); false if it isn't one.
    pub(crate) fn revoke_folder(&self, key: &str) -> bool {
        let (Some((id, handle)), Some(store)) = (granted_of(key), self.store.as_deref()) else { return false };
        let revoked = craft_plugin_host::folders::revoke(&super::package::ToonStorage, store, id, handle);
        if revoked {
            self.bump();
        }
        revoked
    }

    /// A folder granted to a plugin, by its key on the card, picked again at `location` (shown as
    /// `name`): the plugin's handle reaches it. False if it isn't one, or it couldn't be kept.
    pub(crate) fn regrant_folder(&self, key: &str, location: &str, name: &str) -> bool {
        let (Some((id, handle)), Some(store)) = (granted_of(key), self.store.as_deref()) else { return false };
        if location.trim().is_empty() || location.contains('\0') {
            return false;
        }
        let storage = &super::package::ToonStorage;
        let kept = craft_plugin_host::folders::regrant(storage, store, id, handle, location, &folder_label(name));
        if kept {
            self.bump();
        }
        kept
    }

    // ---- the network

    /// Plugin `id`'s name and the domains its manifest lets its requests reach (none: any); none
    /// if it isn't listed.
    pub(crate) fn network_of(&self, id: &str) -> Option<(String, Vec<String>)> {
        let list = self.listed();
        let p = list.files.iter().find(|p| p.manifest.id == id)?;
        Some((p.manifest.name.clone(), p.manifest.network.clone()))
    }

    /// Plugin `name` made its first request before the person chose whether it may use the
    /// network: said, and its card (now showing its Network switch) shown again.
    pub(crate) fn network_asked(&self, name: &str) {
        self.say(&format!("{name} asks to use the internet. To let it, turn on Network on its card in Plugins."));
        self.bump();
        self.wake();
    }

    /// The person turned the Network switch on a plugin's card (by its key) on or off: kept, and the
    /// plugin told if it runs. None if `key` isn't one, or it couldn't be kept.
    pub(crate) fn set_network(&self, key: &str, on: bool) -> Option<bool> {
        let id = network_of_key(key)?;
        let store = self.store.as_deref()?;
        self.network_of(id)?;
        let told = craft_plugin_host::network::set(&super::package::ToonStorage, store, id, on).ok()?;
        if let Some(host) = self.host(id) {
            host.post(told);
        }
        self.bump();
        Some(on)
    }

    /// Plugin `id`'s Network switch, once it asked to use the network or its manifest names
    /// `domains` for it: as its card shows it, after the folders granted to it.
    pub(crate) fn network_row(&self, id: &str, domains: &[String]) -> Option<PluginSetting> {
        let store = self.store.as_deref()?;
        let grant = craft_plugin_host::network::Grant::read(store, id);
        (grant.asked || !domains.is_empty()).then(|| PluginSetting::Switch {
            key: network_key(id),
            label: craft_plugin_host::network::label(domains),
            on: grant.allowed,
        })
    }

    /// Whether plugin `id` may use the network now (the person let it).
    pub(crate) fn network_allowed(&self, id: &str) -> bool {
        self.store.as_deref().is_some_and(|store| craft_plugin_host::network::Grant::read(store, id).allowed)
    }

    // ---- the dispatcher

    /// `commands.wrap`, `commands.replace`, `commands.unwrap`, `commands.pass` or `commands.wrapped`
    /// of plugin `id`.
    pub(crate) fn dispatch_call(&self, id: &str, method: &str, args: &Value) -> craft_plugin_host::app::Answer {
        self.dispatcher.call(id, method, args, &super::commands::is_app_command)
    }

    /// How long a plugin replacing a command has to answer.
    fn instead_budget(&self) -> Duration {
        #[cfg(test)]
        if let Some(budget) = *lock(&self.instead_budget_for_tests) {
            return budget;
        }
        craft_plugin_host::dispatch::INSTEAD_BUDGET
    }

    /// Each message to its plugin, if it runs.
    fn post_dispatched(&self, messages: Vec<(String, Value)>) {
        for (id, message) in messages {
            if let Some(host) = self.host(&id) {
                host.post(message);
            }
        }
    }

    /// The commands a person ran that plugins replaced, going ahead after all: done as plugins'
    /// commands are (the core's part now, the interface's queued for it), without asking plugins
    /// again. Never called while the session is held.
    fn go_ahead(&self, settled: Vec<craft_plugin_host::dispatch::Waiting>) {
        if settled.is_empty() {
            return;
        }
        let commands: Vec<(String, Value)> = {
            let mut waiting = lock(&self.instead);
            settled.iter().filter_map(|w| waiting.remove(&w.call)).collect()
        };
        for (name, args) in commands {
            if let Err(e) = self.side.commands.run(None, &name, &args) {
                log::warn!("a command a plugin let go ahead couldn't run: {name}: {}", e.message);
            }
        }
        self.wake();
    }

    /// Plugin `id` finished message `text` (`ok`: to its end): a command it replaced, if that was
    /// its `instead`, taken (done with) or going ahead.
    pub(crate) fn settle_instead(&self, id: &str, text: &str, ok: bool) {
        if !self.dispatcher.waits_on(id) {
            return;
        }
        if let Some((waiting, ahead)) = self.dispatcher.settled(id, text, ok) {
            if ahead {
                self.go_ahead(vec![waiting]);
            } else {
                lock(&self.instead).remove(&waiting.call);
            }
        }
    }

    /// Plugin `id` stopped: the commands it stepped in on the app's again, and those waiting on it
    /// going ahead.
    pub(crate) fn dispatcher_gone(&self, id: &str) {
        let left = self.dispatcher.gone(id);
        self.go_ahead(left);
    }

    /// Shortcut `s` a person ran (a key, Undo or Redo), before the app does it: the plugins stepping
    /// in on it told (`commands.wrap`, `commands.replace`). True: the app does its own now, and
    /// tells [`Plugins::command_done`] after; false: a plugin replaced it, and the app's own runs
    /// later if the plugin lets it go ahead, fails on it or takes too long.
    pub(crate) fn dispatch(&self, s: Shortcut) -> bool {
        if !self.dispatcher.any() {
            return true;
        }
        let (name, _) = super::commands::shortcut_name(s);
        let args = json!({});
        let dispatch = self.dispatcher.dispatch(&name, &args);
        if let Some(call) = dispatch.call {
            lock(&self.instead).insert(call, (name, args));
            // one that doesn't answer in time lets the app's own go ahead
            let (me, budget) = (self.me.clone(), self.instead_budget());
            let waits = std::thread::Builder::new().name("plugin command".into()).spawn(move || {
                std::thread::sleep(budget);
                if let Some(plugins) = me.upgrade() {
                    let late = plugins.dispatcher.overdue(budget);
                    plugins.go_ahead(late);
                }
            });
            if waits.is_err() {
                // (no thread to wait with: the app's own goes ahead at once, here)
                let late = self.dispatcher.overdue(Duration::ZERO);
                let mut waiting = lock(&self.instead);
                for w in late {
                    waiting.remove(&w.call);
                }
                drop(waiting);
                self.post_dispatched(dispatch.messages);
                return true;
            }
        }
        self.post_dispatched(dispatch.messages);
        dispatch.run_own
    }

    /// The app did its own of shortcut `s`, one a person ran ([`Plugins::dispatch`]): the plugins
    /// wrapping it told.
    pub(crate) fn command_done(&self, s: Shortcut) {
        if !self.dispatcher.any() {
            return;
        }
        let (name, _) = super::commands::shortcut_name(s);
        let after = self.dispatcher.done(&name, &json!({}));
        self.post_dispatched(after);
    }
}

#[uniffi::export]
impl Plugins {
    /// The folder picked for plugin `plugin`'s request `request` (`files.pick_folder`) at
    /// `location` (what the platform's folder access reads: a document tree's address, a path),
    /// shown as `name`, or none if the picker was cancelled: granted to the plugin and kept with it
    /// (a row on its card takes it back), and the plugin told its handle, as a `folder_picked`
    /// message. Nothing for a plugin that stopped meanwhile. Always answer a picker shown for a
    /// plugin's request, once.
    pub fn plugin_folder_picked(&self, plugin: String, request: u64, location: Option<String>, name: String) {
        let Some(host) = self.host(&plugin) else { return };
        let location = location.filter(|l| !l.trim().is_empty() && !l.contains('\0'));
        let label = folder_label(&name);
        let told = match self.store.as_deref() {
            Some(store) => {
                let picked = location.as_deref().map(|l| (l, label.as_str()));
                craft_plugin_host::folders::picked(&super::package::ToonStorage, store, &plugin, request, picked)
            }
            None => json!({ "type": "folder_picked", "request": request, "folder": null }),
        };
        host.post(told);
        self.bump();
        self.wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_keys_of_the_network_and_granted_folders_read_back() {
        assert_eq!(network_of_key(&network_key("jane.hello")), Some("jane.hello"));
        assert_eq!(network_of_key("/network"), None);
        assert_eq!(network_of_key("a/b/network"), None);
        assert_eq!(granted_of(&granted_key("jane.hello", "f2")), Some(("jane.hello", "f2")));
        assert_eq!(granted_of("jane.hello/folders/"), None);
        assert_eq!(granted_of("jane.hello/folders/a/b"), None);
        assert_eq!(granted_of("jane.hello.sync"), None);
        assert_eq!(folder_label("  Sync\u{7}  "), "Sync");
        assert_eq!(folder_label(""), "Folder");
    }
}
