//! What the plugin host reaches the app through: traits the app implements ([`super::artwork`] is
//! ToonCraft's side), so the host's own parts (the list, the runtime, the API's methods that touch
//! no project, panels, files, timers, requests) hold nothing of the project's. Each capability is
//! its own trait, handed to every plugin's host as an [`AppSide`]: a capability added later (a
//! panel drawn by a plugin, a job in the background, a GPU filter) comes as one more trait here
//! and one more field there.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use super::api::Answer;
use super::commands::CommandInfo;
use super::host::HostShared;
use crate::keys::KeyCombo;

/// One message's changes to the project: from its first change, one undo step, ended with the
/// message ([`ArtworkAccess::end_step`]).
#[derive(Debug, Default)]
pub(crate) struct Step {
    /// The step is open: the message's changes so far are in it.
    pub(crate) begun: bool,
    /// How long the message waited for a stroke being drawn to end: not counted against its time.
    pub(crate) waited: Duration,
}

/// An area of pixels: its top left corner and its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Area {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) w: u32,
    pub(crate) h: u32,
}

/// The project open, as plugins reach it (`docs/plugins.md`, The API): the methods it answers,
/// pixels and the selection's mask for the interface's functions, the undo step a message's
/// changes make. With no project open, a method answers `no_document` and pixels read as none.
pub(crate) trait ArtworkAccess: Send + Sync {
    /// The API methods it answers (`document.info`, `rows.list`, …).
    fn methods(&self) -> &'static [&'static str];

    /// Method `method` called by plugin `by` with `args`; what it changes goes into `step`.
    fn call(&self, by: &HostShared, step: &mut Step, method: &str, args: &Value) -> Answer;

    /// The pixels of `area` of layer `layer` (in its own picture's coordinates), RGBA, 4 bytes
    /// each; none if there is no such layer.
    fn read_pixels(&self, layer: u64, area: Area) -> Option<Vec<u8>>;

    /// Whether layer `layer` takes pixels (asked before a write waits for the pen).
    fn can_write(&self, layer: u64) -> bool;

    /// `rgba` written into `area` of layer `layer` by plugin `by`, in `step`; whether it was.
    fn write_pixels(&self, by: &HostShared, step: &mut Step, layer: u64, area: Area, rgba: &[u8]) -> bool;

    /// How selected each pixel of `area` is, a byte each; none with no project open.
    fn read_mask(&self, area: Area) -> Option<Vec<u8>>;

    /// `mask` made the selection over `area` by plugin `by`, in `step`; whether it was.
    fn write_mask(&self, by: &HostShared, step: &mut Step, area: Area, mask: &[u8]) -> bool;

    /// What is selected, told to a command a plugin's row runs (here the row, drawing, layer and
    /// frame); null with no project open.
    fn context(&self) -> Value;

    /// The layers a filter applies to: the selected one, or every one of the frame.
    fn filter_layers(&self, whole_frame: bool) -> Vec<u64>;

    /// A short notice over the canvas, as the app's own.
    fn notice(&self, words: &str);

    /// The message's changes, if it made any, one undo step named for plugin `by`.
    fn end_step(&self, by: &HostShared, step: &mut Step);
}

/// The app's commands by name (`docs/plugin-commands-1.txt`): only ever added to.
pub(crate) trait AppCommands: Send + Sync {
    /// Every command, with what it takes.
    fn list(&self) -> Vec<CommandInfo>;

    /// Whether `name` is one of its commands.
    fn has(&self, name: &str) -> bool;

    /// What the app's own key `keys` runs, in words; none if the app leaves it free for plugins.
    fn key_used(&self, keys: &KeyCombo) -> Option<String>;

    /// Command `name` run with `args`: by a plugin (`by`, its changes in its message's step) or by
    /// the app itself (none). One only the interface can do is queued for it (`{"queued": true}`);
    /// one the core does answers `{"done": …}`.
    fn run(&self, by: Option<(&HostShared, &mut Step)>, name: &str, args: &Value) -> Answer;
}

/// What kind of value one of the app's features takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ValueKind {
    /// On (1) or off (0).
    Switch,
    /// A whole number from the first to the second.
    Whole(i64, i64),
}

/// A value of one of the app's own features a plugin may hold while it runs (`app.hold`): its key,
/// its kind, the app's usual value, and what it is, in words.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AppValue {
    pub(crate) key: &'static str,
    pub(crate) kind: ValueKind,
    pub(crate) usual: i64,
    pub(crate) words: &'static str,
}

/// The app's capabilities a plugin's host is handed.
#[derive(Clone)]
pub(crate) struct AppSide {
    pub(crate) artwork: Arc<dyn ArtworkAccess>,
    pub(crate) commands: Arc<dyn AppCommands>,
    /// The values of its own features plugins may hold.
    pub(crate) values: &'static [AppValue],
}

impl std::fmt::Debug for AppSide {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppSide").finish_non_exhaustive()
    }
}

impl AppSide {
    /// Method `method` answered by the capability that has it; none if no capability has it.
    pub(crate) fn call(&self, by: &HostShared, step: &mut Step, method: &str, args: &Value) -> Option<Answer> {
        if self.artwork.methods().contains(&method) {
            return Some(self.artwork.call(by, step, method, args));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, Weak};

    use serde_json::json;

    use super::super::api::{self, ApiError};
    use super::super::host::HostState;
    use super::*;

    /// An app of nothing but a counter: what the host reaches, it reaches through these traits.
    #[derive(Default)]
    struct Counter {
        count: Mutex<u64>,
        steps: Mutex<u64>,
    }

    impl ArtworkAccess for Counter {
        fn methods(&self) -> &'static [&'static str] {
            &["count.add"]
        }

        fn call(&self, _: &HostShared, step: &mut Step, _: &str, _: &Value) -> Answer {
            step.begun = true;
            let mut count = self.count.lock().unwrap();
            *count += 1;
            Ok(json!({ "count": *count }))
        }

        fn read_pixels(&self, _: u64, _: Area) -> Option<Vec<u8>> {
            None
        }

        fn can_write(&self, _: u64) -> bool {
            false
        }

        fn write_pixels(&self, _: &HostShared, _: &mut Step, _: u64, _: Area, _: &[u8]) -> bool {
            false
        }

        fn read_mask(&self, _: Area) -> Option<Vec<u8>> {
            None
        }

        fn write_mask(&self, _: &HostShared, _: &mut Step, _: Area, _: &[u8]) -> bool {
            false
        }

        fn context(&self) -> Value {
            Value::Null
        }

        fn filter_layers(&self, _: bool) -> Vec<u64> {
            Vec::new()
        }

        fn notice(&self, _: &str) {}

        fn end_step(&self, _: &HostShared, step: &mut Step) {
            if std::mem::take(&mut step.begun) {
                *self.steps.lock().unwrap() += 1;
            }
        }
    }

    impl AppCommands for Counter {
        fn list(&self) -> Vec<CommandInfo> {
            Vec::new()
        }

        fn has(&self, _: &str) -> bool {
            false
        }

        fn key_used(&self, _: &KeyCombo) -> Option<String> {
            None
        }

        fn run(&self, _: Option<(&HostShared, &mut Step)>, name: &str, _: &Value) -> Answer {
            Err(ApiError::not_found(format!("no command `{name}`")))
        }
    }

    #[test]
    fn the_host_reaches_the_project_and_the_commands_only_through_the_apps_side() {
        let app = Arc::new(Counter::default());
        const MOST: AppValue =
            AppValue { key: "count.most", kind: ValueKind::Whole(1, 8), usual: 4, words: "The most." };
        let side = AppSide { artwork: app.clone(), commands: app.clone(), values: &[MOST] };
        let shared = HostShared::new("jane.count".into(), "1.0.0".into(), None, Weak::new(), side);
        let mut state = HostState::bare(shared);
        assert_eq!(api::call(&mut state, "count.add", Value::Null).unwrap()["count"], 1);
        assert_eq!(api::call(&mut state, "count.add", Value::Null).unwrap()["count"], 2);
        // a message's changes, one step
        state.end_step();
        state.end_step();
        assert_eq!(*app.steps.lock().unwrap(), 1);
        // the project's methods are the app side's: ToonCraft's aren't here; the host's own still are
        assert_eq!(api::call(&mut state, "rows.list", Value::Null).unwrap_err().code, "unknown_method");
        assert_eq!(api::call(&mut state, "app.info", Value::Null).unwrap()["app"], "tooncraft");
        assert!(api::call(&mut state, "storage.keys", Value::Null).is_ok());
        let ran = api::call(&mut state, "commands.run", json!({ "name": "edit.undo" }));
        assert_eq!(ran.unwrap_err().code, "not_found");
        let bound = api::call(&mut state, "keys.bind", json!({ "key": "z", "ctrl": true, "command": "hello" }));
        assert!(bound.is_ok(), "{bound:?}");
        // the app's own values: its table, held in their range and kind
        let values = api::call(&mut state, "app.values", Value::Null).unwrap();
        assert_eq!(
            values,
            json!([{ "key": "count.most", "words": "The most.", "kind": "whole", "least": 1, "most": 8, "usual": 4, "held": false }])
        );
        let hold = |state: &mut HostState, value: Value| {
            api::call(state, "app.hold", json!({ "key": "count.most", "value": value }))
        };
        assert_eq!(hold(&mut state, json!(9)).unwrap_err().code, "bad_arguments");
        assert_eq!(hold(&mut state, json!(true)).unwrap_err().code, "bad_arguments");
        assert_eq!(
            api::call(&mut state, "app.hold", json!({ "key": "count.least", "value": 1 })).unwrap_err().code,
            "not_found"
        );
        assert!(hold(&mut state, json!(6)).is_ok());
        assert_eq!(state.shared.registry().holds, [("count.most".to_owned(), 6)]);
        assert_eq!(api::call(&mut state, "app.values", Value::Null).unwrap()[0]["held"], true);
        assert_eq!(api::call(&mut state, "app.release", json!({ "key": "count.most" })).unwrap()["released"], true);
        assert!(state.shared.registry().holds.is_empty());
    }
}
