//! A plugin running (`docs/plugins.md`): its WebAssembly module, built against `tooncraft@1`, on a
//! thread of its own with a queue of messages. Everything that reaches it is a message (a command
//! it registered being run, an event, a touch on its panel, a filter applied, a timer, an answer
//! from the network), taken one at a time, so no plugin ever holds up the interface, the pen or
//! another plugin. Whatever it changes in the project while one message runs is one step undo takes
//! back.
//!
//! A plugin has full trust: it may call the whole API (`api.rs`). Its limits only catch mistakes: a
//! message runs for at most [`MOST_MESSAGE_TIME`] of the interpreter's steps, its memory is capped
//! at [`MOST_MEMORY`]. One that traps or runs over is switched off and says why.
//!
//! The module exports `memory`, `tooncraft_alloc(len: i32) -> i32` (where the app may write `len`
//! bytes), `tooncraft_start() -> i32` (once, as it's turned on: 0 for started) and
//! `tooncraft_message(at: i32, len: i32) -> i32` (a message, JSON text), and may export
//! `tooncraft_stop()`. It imports only from `tooncraft@1` ([`IMPORTS_1`]).

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use wasmi::errors::ErrorKind;
use wasmi::{
    Caller, Config, EnforcedLimits, Engine, Extern, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder,
    TrapCode, TypedFunc, TypedResumableCall, ValType, WasmParams, WasmResults,
};

use super::{PluginAction, PluginLook, PluginSetting, Plugins};
use crate::keys::KeyCombo;

/// The first plugin interface: the module its functions are imported from.
pub(crate) const INTERFACE_1: &str = "tooncraft@1";

const ALLOC: &str = "tooncraft_alloc";
const START: &str = "tooncraft_start";
const MESSAGE: &str = "tooncraft_message";
const STOP: &str = "tooncraft_stop";
const MEMORY: &str = "memory";

use ValType::{I32, I64};

/// Each function of `tooncraft@1`: its name, parameters and results. Never change one: add.
pub(crate) const IMPORTS_1: &[(&str, &[ValType], &[ValType])] = &[
    ("call", &[I32, I32, I32, I32], &[I32]),
    ("reply", &[I32], &[I32]),
    ("read_pixels", &[I64, I32, I32, I32, I32, I32], &[I32]),
    ("write_pixels", &[I64, I32, I32, I32, I32, I32], &[I32]),
    ("read_mask", &[I32, I32, I32, I32, I32], &[I32]),
    ("write_mask", &[I32, I32, I32, I32, I32], &[I32]),
    ("log", &[I32, I32, I32], &[]),
];

/// The most memory a plugin may have.
pub(crate) const MOST_MEMORY: usize = 512 << 20;
const MOST_TABLE: usize = 100_000;
const MOST_CALLS_DEEP: usize = 1024;
/// What starting may spend, and a message: the interpreter's steps, in slices, for at most so long.
pub(crate) const START_FUEL: u64 = 4_000_000_000;
pub(crate) const MESSAGE_FUEL: u64 = 4_000_000_000;
pub(crate) const MOST_MESSAGE_TIME: Duration = Duration::from_secs(20);
/// The longest a plugin's change waits for a stroke being drawn to end, before it goes ahead.
const MOST_PEN_WAIT: Duration = Duration::from_secs(120);
const STOP_FUEL: u64 = 20_000_000;
pub(crate) const FUEL_SLICE: u64 = 100_000_000;
/// The most bytes of a method's name, its arguments and a reply.
const MOST_METHOD: usize = 128;
const MOST_ARGS: usize = 64 << 20;
pub(crate) const MOST_REPLY: usize = 64 << 20;
/// The most messages waiting: past it, the oldest event goes (commands and answers never do).
pub(crate) const MOST_WAITING: usize = 1024;
/// The most pixels one read or write moves.
const MOST_PIXELS: u64 = 4096 * 4096;

/// Why a plugin stopped, or never ran. Each stays on its card, in plain words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    TooSlow,
    Crashed,
    Memory,
    Nonsense,
    Damaged,
    /// What it was doing was no longer wanted (it was turned off): nothing wrong with it.
    Cancelled,
}

impl Stop {
    pub(crate) fn text(self) -> &'static str {
        match self {
            Stop::TooSlow => "Switched off: it took too long.",
            Stop::Crashed => "Switched off: it crashed.",
            Stop::Memory => "Switched off: it asked for too much memory.",
            Stop::Nonsense => "Switched off: it gave an answer that makes no sense.",
            Stop::Damaged => "Can't run: its files don't hold up.",
            Stop::Cancelled => "Stopped: it was turned off.",
        }
    }
}

/// What a module is, checked without running it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModuleCheck {
    /// It imports only `tooncraft@1`'s functions with their types, and exports what it must.
    Fits,
    /// It imports another app's plugin interface.
    OtherApp,
    /// Anything else: not a module, or one that can't run here.
    Unfit,
}

/// What `bytes` is as a plugin's module. Nothing in it runs.
pub(crate) fn check_module(bytes: &[u8]) -> ModuleCheck {
    let checked = guarded(|| {
        let module = Module::new(&engine(), bytes).map_err(|_| Stop::Damaged)?;
        // another app's interface: a module named like ours but not ours
        let other = module.imports().any(|i| {
            let m = i.module();
            (m.contains('@') && !m.starts_with("tooncraft@")) || m == "procraft"
        });
        if other {
            return Ok(ModuleCheck::OtherApp);
        }
        let imports = module.imports().all(|import| {
            let found = (import.module() == INTERFACE_1)
                .then(|| IMPORTS_1.iter().find(|(name, ..)| *name == import.name()))
                .flatten();
            found.is_some_and(|(_, params, results)| {
                import.ty().func().is_some_and(|f| f.params() == *params && f.results() == *results)
            })
        });
        let exports = |name: &str, params: &[ValType], results: &[ValType]| {
            module.exports().any(|e| {
                e.name() == name && e.ty().func().is_some_and(|f| f.params() == params && f.results() == results)
            })
        };
        let memory = module.exports().any(|e| e.name() == MEMORY && e.ty().memory().is_some());
        let stop_fits = module
            .exports()
            .filter(|e| e.name() == STOP)
            .all(|e| e.ty().func().is_some_and(|f| f.params().is_empty() && f.results().is_empty()));
        let fits = imports
            && memory
            && exports(ALLOC, &[I32], &[I32])
            && exports(START, &[], &[I32])
            && exports(MESSAGE, &[I32, I32], &[I32])
            && stop_fits;
        Ok(if fits { ModuleCheck::Fits } else { ModuleCheck::Unfit })
    });
    checked.unwrap_or(ModuleCheck::Unfit)
}

/// `run`, a panic in the interpreter or in our code counting as a crash of the plugin.
fn guarded<T>(run: impl FnOnce() -> Result<T, Stop>) -> Result<T, Stop> {
    catch_unwind(AssertUnwindSafe(run)).unwrap_or(Err(Stop::Crashed))
}

fn engine() -> Engine {
    let mut config = Config::default();
    config.consume_fuel(true).enforced_limits(EnforcedLimits::strict()).set_max_recursion_depth(MOST_CALLS_DEEP);
    Engine::new(&config)
}

fn stop_of(error: &wasmi::Error) -> Stop {
    match (error.as_trap_code(), error.kind()) {
        (Some(TrapCode::OutOfFuel), _) => Stop::TooSlow,
        (Some(TrapCode::GrowthOperationLimited), _) | (_, ErrorKind::Instantiation(_)) => Stop::Memory,
        _ => Stop::Crashed,
    }
}

/// What a plugin can be told of as it happens, if it subscribed (`events.subscribe`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PluginEvent {
    StrokeEnd,
    LayerAdd,
    LayerChange,
    DocumentOpen,
    DocumentSave,
    ColourChange,
    ToolChange,
    FrameChange,
}

impl PluginEvent {
    pub(crate) const ALL: [PluginEvent; 8] = [
        PluginEvent::StrokeEnd,
        PluginEvent::LayerAdd,
        PluginEvent::LayerChange,
        PluginEvent::DocumentOpen,
        PluginEvent::DocumentSave,
        PluginEvent::ColourChange,
        PluginEvent::ToolChange,
        PluginEvent::FrameChange,
    ];

    /// Its name, as a plugin subscribes to it and is told it. Never changed.
    pub(crate) fn name(self) -> &'static str {
        match self {
            PluginEvent::StrokeEnd => "stroke.end",
            PluginEvent::LayerAdd => "layer.add",
            PluginEvent::LayerChange => "layer.change",
            PluginEvent::DocumentOpen => "document.open",
            PluginEvent::DocumentSave => "document.save",
            PluginEvent::ColourChange => "colour.change",
            PluginEvent::ToolChange => "tool.change",
            PluginEvent::FrameChange => "frame.change",
        }
    }

    pub(crate) fn named(name: &str) -> Option<PluginEvent> {
        PluginEvent::ALL.into_iter().find(|e| e.name() == name)
    }

    pub(crate) fn bit(self) -> u64 {
        1 << (self as u32)
    }

    /// Whether only the latest of it matters: one waiting is replaced, not added to.
    fn coalesces(self) -> bool {
        matches!(self, PluginEvent::LayerChange | PluginEvent::ColourChange | PluginEvent::FrameChange)
    }
}

/// A command a plugin added (`commands.register`): run by name, `<plugin id>:<name>`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OwnCommand {
    pub name: String,
    pub label: String,
    pub group: String,
}

/// A row a plugin put somewhere (`ui.menu_item`): `key` is `<plugin id>.<id>`, and tapping it runs
/// `command`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MenuItem {
    pub action: PluginAction,
    pub command: String,
}

/// The panel a plugin shows (`ui.show_panel`): its id, the key of each row (if it gave one) and the
/// panel as the apps draw it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ShownPanel {
    pub id: String,
    pub keys: Vec<Option<String>>,
    pub shows: super::PluginPanel,
    /// A filter's panel: which filter, and the layers it goes over.
    pub filter: Option<String>,
}

/// A filter a plugin offers (`filters.register`): `key` is `<plugin id>.<id>`; its settings, shown
/// on its panel as it is applied.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Filter {
    pub id: String,
    pub key: String,
    pub label: String,
    pub settings: Vec<PluginSetting>,
}

/// A brush engine a plugin is (`brushes.engine`): the endings of the brush files it reads.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BrushEngine {
    pub id: String,
    pub label: String,
    pub accepts: Vec<String>,
}

/// Keys a plugin bound to a command (`keys.bind`), used only where the app's own keys have none.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct KeyBinding {
    pub keys: KeyCombo,
    pub command: String,
}

/// What a plugin has put in the app: read by the interface's thread, written by the plugin's.
#[derive(Debug, Default)]
pub(crate) struct Registry {
    pub commands: Vec<OwnCommand>,
    pub menu_items: Vec<MenuItem>,
    /// Its settings (`ui.settings`), shown on its card: their keys are `<plugin id>.<key>`.
    pub settings: Vec<PluginSetting>,
    pub panel: Option<ShownPanel>,
    pub filters: Vec<Filter>,
    pub engines: Vec<BrushEngine>,
    pub keys: Vec<KeyBinding>,
    pub look: PluginLook,
}

/// A timer a plugin set: when it is due, and how often after (none: once).
#[derive(Clone, Copy, Debug)]
struct Timer {
    id: u64,
    due: Instant,
    every: Option<Duration>,
}

#[derive(Default)]
struct Queue {
    /// Each message's text, and the event it is if only the latest of it matters.
    waiting: VecDeque<(Option<PluginEvent>, String)>,
    timers: Vec<Timer>,
}

/// What a running plugin and the app share: who it is, what it has put in the app, its queue.
pub(crate) struct HostShared {
    pub id: String,
    pub version: String,
    /// The plugin folder it is kept in.
    pub store: Option<PathBuf>,
    pub plugins: Weak<Plugins>,
    registry: Mutex<Registry>,
    /// The events it subscribed to, as bits.
    events: AtomicU64,
    queue: Mutex<Queue>,
    ready: Condvar,
    /// Asked to stop: its thread ends after the message it is on, which is cut short.
    stopping: AtomicBool,
    /// It changed something the interface reads, since the interface was last woken.
    dirty: AtomicBool,
    /// Numbers for its timers and requests.
    next: AtomicU64,
    /// What it stores (`storage.*`) and its settings' values, as kept in `storage.json`.
    pub(crate) kept: Mutex<super::api::Kept>,
    /// Messages it has been handed, and the interpreter's steps they took (for the log and tests).
    pub(crate) handled: AtomicU64,
    pub(crate) fuel_used: AtomicU64,
}

impl std::fmt::Debug for HostShared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostShared").field("id", &self.id).finish_non_exhaustive()
    }
}

pub(crate) fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl HostShared {
    pub(crate) fn new(id: String, version: String, store: Option<PathBuf>, plugins: Weak<Plugins>) -> Arc<HostShared> {
        let kept = super::api::Kept::read(store.as_deref(), &id);
        Arc::new(HostShared {
            id,
            version,
            store,
            plugins,
            registry: Mutex::new(Registry::default()),
            events: AtomicU64::new(0),
            queue: Mutex::new(Queue::default()),
            ready: Condvar::new(),
            stopping: AtomicBool::new(false),
            dirty: AtomicBool::new(false),
            next: AtomicU64::new(1),
            kept: Mutex::new(kept),
            handled: AtomicU64::new(0),
            fuel_used: AtomicU64::new(0),
        })
    }

    pub(crate) fn registry(&self) -> MutexGuard<'_, Registry> {
        locked(&self.registry)
    }

    /// A number of its own, for a timer or a request.
    pub(crate) fn number(&self) -> u64 {
        self.next.fetch_add(1, Ordering::Relaxed)
    }

    pub(crate) fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Relaxed);
    }

    pub(crate) fn events(&self) -> u64 {
        self.events.load(Ordering::Relaxed)
    }

    pub(crate) fn set_events(&self, bits: u64) {
        self.events.store(bits, Ordering::Relaxed);
    }

    pub(crate) fn stopping(&self) -> bool {
        self.stopping.load(Ordering::Relaxed)
    }

    /// Asks it to stop: it ends after the message it is on, which is cut short.
    pub(crate) fn stop(&self) {
        self.stopping.store(true, Ordering::Relaxed);
        let _queue = locked(&self.queue);
        self.ready.notify_all();
    }

    /// `message` for it to take in turn. Past [`MOST_WAITING`] waiting, the oldest event goes.
    pub(crate) fn post(&self, message: Value) {
        self.post_as(None, message);
    }

    fn post_as(&self, event: Option<PluginEvent>, message: Value) {
        if self.stopping() {
            return;
        }
        let text = message.to_string();
        let mut queue = locked(&self.queue);
        // only the latest of some matters
        if let Some(event) = event.filter(|e| e.coalesces())
            && let Some(waiting) = queue.waiting.iter_mut().find(|(e, _)| *e == Some(event))
        {
            waiting.1 = text;
            return;
        }
        if queue.waiting.len() >= MOST_WAITING {
            match queue.waiting.iter().position(|(e, _)| e.is_some()) {
                Some(oldest) => {
                    queue.waiting.remove(oldest);
                }
                None if event.is_some() => return,
                None => {}
            }
        }
        queue.waiting.push_back((event, text));
        self.ready.notify_all();
    }

    /// `event` happened, with `fields`: told if it subscribed.
    pub(crate) fn post_event(&self, event: PluginEvent, fields: &Value) {
        if self.events() & event.bit() == 0 {
            return;
        }
        let mut message = json!({ "type": "event", "event": event.name() });
        if let (Some(message), Some(fields)) = (message.as_object_mut(), fields.as_object()) {
            for (k, v) in fields {
                message.insert(k.clone(), v.clone());
            }
        }
        self.post_as(Some(event), message);
    }

    /// How many messages wait.
    #[cfg(test)]
    pub(crate) fn waiting(&self) -> usize {
        locked(&self.queue).waiting.len()
    }

    /// A timer, due in `after` and then every `every` (none: once): its number.
    pub(crate) fn set_timer(&self, after: Duration, every: Option<Duration>) -> u64 {
        let id = self.number();
        let mut queue = locked(&self.queue);
        queue.timers.push(Timer { id, due: Instant::now() + after, every });
        self.ready.notify_all();
        id
    }

    pub(crate) fn cancel_timer(&self, id: u64) -> bool {
        let mut queue = locked(&self.queue);
        let before = queue.timers.len();
        queue.timers.retain(|t| t.id != id);
        queue.timers.len() != before
    }

    /// The next message, waiting for one (a timer's, when it is due); none once it is to stop.
    pub(crate) fn next_message(&self) -> Option<String> {
        let mut queue = locked(&self.queue);
        loop {
            if self.stopping() {
                return None;
            }
            let now = Instant::now();
            // a timer due goes first
            if let Some(at) = queue.timers.iter().position(|t| t.due <= now) {
                let timer = queue.timers.remove(at);
                if let Some(every) = timer.every {
                    queue.timers.push(Timer { due: now + every, ..timer });
                }
                return Some(json!({ "type": "timer", "timer": timer.id }).to_string());
            }
            if let Some((_, text)) = queue.waiting.pop_front() {
                return Some(text);
            }
            let wait = queue.timers.iter().map(|t| t.due.saturating_duration_since(now)).min();
            queue = match wait {
                Some(wait) => self.ready.wait_timeout(queue, wait).map_or_else(|e| e.into_inner().0, |(q, _)| q),
                None => self.ready.wait(queue).unwrap_or_else(std::sync::PoisonError::into_inner),
            };
        }
    }

    /// The project open, if there is one.
    pub(crate) fn session(&self) -> Option<Arc<crate::Shared>> {
        self.plugins.upgrade()?.session()
    }

    /// The interface woken to read what it changed, if it changed anything.
    fn wake_if_dirty(&self) {
        if self.dirty.swap(false, Ordering::Relaxed)
            && let Some(plugins) = self.plugins.upgrade()
        {
            plugins.wake();
        }
    }
}

/// What a plugin's module reaches while it runs.
pub(crate) struct HostState {
    limits: StoreLimits,
    pub(crate) shared: Arc<HostShared>,
    /// The reply to its last call, until it takes it.
    reply: Vec<u8>,
    /// What it changes in the project goes into one step, from its first change in a message.
    stepping: Option<Arc<crate::Shared>>,
    /// How long this message waited for a stroke being drawn to end: not counted against its time.
    waited: Duration,
}

impl HostState {
    /// A state for calling the API with no module around it.
    #[cfg(test)]
    pub(crate) fn bare(shared: Arc<HostShared>) -> HostState {
        HostState {
            limits: StoreLimitsBuilder::new().build(),
            shared,
            reply: Vec::new(),
            stepping: None,
            waited: Duration::ZERO,
        }
    }

    /// `f` run on the project open, as a change: its changes from now on one step with the rest of
    /// this message's. A stroke being drawn ends as the pen lifts, never cut short by a plugin: the
    /// first change waits for the pen (and that wait isn't counted against its time), and the pen
    /// is looked at under the same hold of the session as the change. None with no project open.
    pub(crate) fn change<T>(&mut self, f: impl FnOnce(&mut crate::State) -> T) -> Option<T> {
        if let Some(session) = &self.stepping {
            let mut st = session.state.lock();
            return Some(f(&mut st));
        }
        let session = self.shared.session()?;
        let started = Instant::now();
        loop {
            {
                let mut st = session.state.lock();
                let waited_out = started.elapsed() >= MOST_PEN_WAIT || self.shared.stopping();
                if !st.editor.stroking() || waited_out {
                    st.editor.begin_plugin_step();
                    let out = f(&mut st);
                    drop(st);
                    self.waited += started.elapsed();
                    self.stepping = Some(session);
                    return Some(out);
                }
            }
            std::thread::sleep(Duration::from_millis(4));
        }
    }

    /// `f` run on the session's state for what is no undo step (the colour, the tool, the brush's
    /// size): no wait for the pen. None with no project open.
    pub(crate) fn touch<T>(&mut self, f: impl FnOnce(&mut crate::State) -> T) -> Option<T> {
        let session = match &self.stepping {
            Some(s) => Arc::clone(s),
            None => self.shared.session()?,
        };
        let mut st = session.state.lock();
        let out = f(&mut st);
        // its own change sets off no event
        if let Some(plugins) = self.shared.plugins.upgrade() {
            plugins.seen(&st);
        }
        drop(st);
        session.wake.notify_all();
        self.shared.mark_dirty();
        Some(out)
    }

    /// `f` run on the project open, to read it. None with no project open.
    pub(crate) fn read<T>(&self, f: impl FnOnce(&crate::State) -> T) -> Option<T> {
        let session = match &self.stepping {
            Some(s) => Arc::clone(s),
            None => self.shared.session()?,
        };
        let st = session.state.lock();
        Some(f(&st))
    }

    /// The message's changes, if it made any, one undo step; the screen drawn again.
    pub(crate) fn end_step(&mut self) {
        if let Some(session) = self.stepping.take() {
            let mut st = session.state.lock();
            st.editor.end_plugin_step(&self.shared.id);
            if let Some(plugins) = self.shared.plugins.upgrade() {
                // its own change sets off no event
                plugins.seen(&st);
            }
            drop(st);
            session.wake.notify_all();
            self.shared.mark_dirty();
        }
    }
}

/// The module's exports the app calls.
struct Calls {
    alloc: TypedFunc<i32, i32>,
    message: TypedFunc<(i32, i32), i32>,
    stop: Option<TypedFunc<(), ()>>,
    memory: Memory,
}

/// A plugin's module, started.
pub(crate) struct Running {
    store: Store<HostState>,
    calls: Calls,
}

/// `func` called with `params` on `left` steps, in slices, until `until`; cut short once the plugin
/// is asked to stop.
fn long_call<P: WasmParams, R: WasmResults>(
    store: &mut Store<HostState>,
    func: &TypedFunc<P, R>,
    params: P,
    left: &mut u64,
    until: Instant,
) -> Result<R, Stop> {
    let give = (*left).min(FUEL_SLICE);
    *left -= give;
    store.set_fuel(give).map_err(|_| Stop::Damaged)?;
    let mut call = func.call_resumable(&mut *store, params).map_err(|e| stop_of(&e))?;
    loop {
        match call {
            TypedResumableCall::Finished(result) => {
                *left += store.get_fuel().unwrap_or(0);
                return Ok(result);
            }
            TypedResumableCall::HostTrap(_) => return Err(Stop::Crashed),
            TypedResumableCall::OutOfFuel(paused) => {
                if store.data().shared.stopping() {
                    return Err(Stop::Cancelled);
                }
                let need = paused.required_fuel();
                if need > *left || *left == 0 || Instant::now() >= until + store.data().waited {
                    return Err(Stop::TooSlow);
                }
                let give = (*left).min(FUEL_SLICE.max(need));
                *left -= give;
                store.set_fuel(give).map_err(|_| Stop::Damaged)?;
                call = paused.resume(&mut *store).map_err(|e| stop_of(&e))?;
            }
        }
    }
}

fn memory_of(caller: &Caller<'_, HostState>) -> Option<Memory> {
    caller.get_export(MEMORY).and_then(Extern::into_memory)
}

/// `len` bytes of the module's memory from `at`, at most `most`.
fn read_bytes(caller: &Caller<'_, HostState>, at: i32, len: i32, most: usize) -> Option<Vec<u8>> {
    let len = usize::try_from(len).ok().filter(|&n| n <= most)?;
    let at = usize::try_from(at).ok()?;
    let memory = memory_of(caller)?;
    let mut bytes = vec![0_u8; len];
    memory.read(caller, at, &mut bytes).ok()?;
    Some(bytes)
}

fn write_bytes(caller: &mut Caller<'_, HostState>, at: i32, bytes: &[u8]) -> bool {
    let (Some(memory), Ok(at)) = (memory_of(caller), usize::try_from(at)) else { return false };
    memory.write(caller, at, bytes).is_ok()
}

/// The rectangle `x`, `y`, `w` × `h` if it has pixels and isn't too many of them: its pixel count.
fn rect_count(w: i32, h: i32) -> Option<usize> {
    let (w, h) = (u64::try_from(w).ok()?, u64::try_from(h).ok()?);
    let n = w.checked_mul(h)?;
    (n > 0 && n <= MOST_PIXELS).then_some(n as usize)
}

/// `tooncraft@1`'s functions, put in `linker`.
fn link_1(linker: &mut Linker<HostState>) -> Result<(), wasmi::Error> {
    linker.func_wrap(
        INTERFACE_1,
        "call",
        |mut caller: Caller<'_, HostState>, method: i32, method_len: i32, args: i32, args_len: i32| -> i32 {
            let name = read_bytes(&caller, method, method_len, MOST_METHOD).and_then(|b| String::from_utf8(b).ok());
            let given = read_bytes(&caller, args, args_len, MOST_ARGS);
            let parsed =
                given.map(|bytes| if bytes.is_empty() { Ok(Value::Null) } else { serde_json::from_slice(&bytes) });
            let answer = match (name, parsed) {
                (Some(name), Some(Ok(args))) => super::api::call(caller.data_mut(), &name, args),
                _ => Err(super::api::ApiError::bad("the method or its arguments couldn't be read")),
            };
            let (ok, value) = match answer {
                Ok(value) => (true, value),
                Err(error) => (false, error.to_json()),
            };
            let mut bytes = serde_json::to_vec(&value).unwrap_or_default();
            let mut ok = ok;
            if bytes.len() > MOST_REPLY {
                bytes = serde_json::to_vec(&super::api::ApiError::too_big().to_json()).unwrap_or_default();
                ok = false;
            }
            let len = i32::try_from(bytes.len()).unwrap_or(0);
            caller.data_mut().reply = bytes;
            if ok { len } else { -len - 1 }
        },
    )?;
    linker.func_wrap(INTERFACE_1, "reply", |mut caller: Caller<'_, HostState>, to: i32| -> i32 {
        let reply = std::mem::take(&mut caller.data_mut().reply);
        i32::from(write_bytes(&mut caller, to, &reply))
    })?;
    linker.func_wrap(
        INTERFACE_1,
        "read_pixels",
        |mut caller: Caller<'_, HostState>, layer: i64, x: i32, y: i32, w: i32, h: i32, to: i32| -> i32 {
            if rect_count(w, h).is_none() {
                return 0;
            }
            let id = layer as u64;
            let pixels = caller.data().read(|st| st.editor.plugin_read_pixels(id, x, y, w as u32, h as u32)).flatten();
            match pixels {
                Some(pixels) => i32::from(write_bytes(&mut caller, to, &pixels)),
                None => 0,
            }
        },
    )?;
    linker.func_wrap(
        INTERFACE_1,
        "write_pixels",
        |mut caller: Caller<'_, HostState>, layer: i64, x: i32, y: i32, w: i32, h: i32, from: i32| -> i32 {
            let Some(count) = rect_count(w, h) else { return 0 };
            let Some(part) = read_bytes(&caller, from, i32::try_from(count * 4).unwrap_or(-1), MOST_ARGS) else {
                return 0;
            };
            let id = layer as u64;
            let state = caller.data_mut();
            // a layer that can't take it is refused before the pen is waited for
            if !state.read(|st| st.editor.plugin_can_write(id)).unwrap_or(false) {
                return 0;
            }
            let done = state.change(|st| st.editor.plugin_write_pixels(id, x, y, w as u32, h as u32, &part));
            i32::from(done.unwrap_or(false))
        },
    )?;
    linker.func_wrap(
        INTERFACE_1,
        "read_mask",
        |mut caller: Caller<'_, HostState>, x: i32, y: i32, w: i32, h: i32, to: i32| -> i32 {
            if rect_count(w, h).is_none() {
                return 0;
            }
            let mask = caller.data().read(|st| st.editor.plugin_read_mask(x, y, w as u32, h as u32)).flatten();
            match mask {
                Some(mask) => i32::from(write_bytes(&mut caller, to, &mask)),
                None => 0,
            }
        },
    )?;
    linker.func_wrap(
        INTERFACE_1,
        "write_mask",
        |mut caller: Caller<'_, HostState>, x: i32, y: i32, w: i32, h: i32, from: i32| -> i32 {
            let Some(count) = rect_count(w, h) else { return 0 };
            let Some(part) = read_bytes(&caller, from, i32::try_from(count).unwrap_or(-1), MOST_ARGS) else {
                return 0;
            };
            let done = caller.data_mut().change(|st| st.editor.plugin_write_mask(x, y, w as u32, h as u32, &part));
            i32::from(done.unwrap_or(false))
        },
    )?;
    linker.func_wrap(INTERFACE_1, "log", |caller: Caller<'_, HostState>, level: i32, at: i32, len: i32| {
        let Some(text) = read_bytes(&caller, at, len, 4096).map(|b| String::from_utf8_lossy(&b).into_owned()) else {
            return;
        };
        let id = &caller.data().shared.id;
        match level {
            2 => log::error!("plugin {id}: {text}"),
            1 => log::warn!("plugin {id}: {text}"),
            _ => log::info!("plugin {id}: {text}"),
        }
    })?;
    Ok(())
}

impl Running {
    /// `bytes` started for `shared`: instantiated, then `tooncraft_start` called.
    pub(crate) fn start(bytes: &[u8], shared: Arc<HostShared>) -> Result<Running, Stop> {
        let engine = engine();
        let module = Module::new(&engine, bytes).map_err(|_| Stop::Damaged)?;
        let limits = StoreLimitsBuilder::new()
            .memory_size(MOST_MEMORY)
            .table_elements(MOST_TABLE)
            .instances(1)
            .memories(1)
            .tables(1)
            .trap_on_grow_failure(true)
            .build();
        let mut store = Store::new(
            &engine,
            HostState { limits, shared, reply: Vec::new(), stepping: None, waited: Duration::ZERO },
        );
        store.limiter(|state| &mut state.limits);
        store.set_fuel(START_FUEL).map_err(|_| Stop::Damaged)?;
        let mut linker = Linker::new(&engine);
        link_1(&mut linker).map_err(|_| Stop::Damaged)?;
        let instance = linker.instantiate_and_start(&mut store, &module).map_err(|e| stop_of(&e))?;
        let calls = Calls {
            alloc: instance.get_typed_func(&store, ALLOC).map_err(|_| Stop::Damaged)?,
            message: instance.get_typed_func(&store, MESSAGE).map_err(|_| Stop::Damaged)?,
            stop: instance.get_typed_func(&store, STOP).ok(),
            memory: instance.get_memory(&store, MEMORY).ok_or(Stop::Damaged)?,
        };
        let start: TypedFunc<(), i32> = instance.get_typed_func(&store, START).map_err(|_| Stop::Damaged)?;
        let mut running = Running { store, calls };
        let mut left = START_FUEL;
        let started = long_call(&mut running.store, &start, (), &mut left, Instant::now() + MOST_MESSAGE_TIME);
        running.store.data_mut().end_step();
        if started? != 0 {
            return Err(Stop::Nonsense);
        }
        Ok(running)
    }

    /// `text` told to it, as a message: the steps it took.
    pub(crate) fn deliver(&mut self, text: &str) -> Result<u64, Stop> {
        let len = i32::try_from(text.len()).map_err(|_| Stop::Nonsense)?;
        let mut left = MESSAGE_FUEL;
        let until = Instant::now() + MOST_MESSAGE_TIME;
        self.store.data_mut().waited = Duration::ZERO;
        let answer = (|| {
            let at = long_call(&mut self.store, &self.calls.alloc, len, &mut left, until)?;
            let at = usize::try_from(at).map_err(|_| Stop::Nonsense)?;
            self.calls.memory.write(&mut self.store, at, text.as_bytes()).map_err(|_| Stop::Nonsense)?;
            long_call(&mut self.store, &self.calls.message, (at as i32, len), &mut left, until)
        })();
        // what it changed in the project is one step, however it ended
        self.store.data_mut().end_step();
        answer.map(|_| MESSAGE_FUEL.saturating_sub(left))
    }

    /// Told it is being turned off, briefly.
    fn stop(&mut self) {
        if let Some(stop) = &self.calls.stop {
            let mut left = STOP_FUEL;
            let _ = long_call(&mut self.store, stop, (), &mut left, Instant::now() + Duration::from_secs(1));
            self.store.data_mut().end_step();
        }
    }
}

/// Runs plugin `shared`'s module `bytes` on a thread of its own until it is asked to stop or stops
/// itself; `ended` is told how it ended (none: asked to). False if the thread couldn't start.
pub(crate) fn run(shared: Arc<HostShared>, bytes: Vec<u8>, ended: Box<dyn FnOnce(Option<Stop>) + Send>) -> bool {
    let name = format!("plugin {}", shared.id);
    let spawned = std::thread::Builder::new().name(name).stack_size(8 << 20).spawn(move || {
        let outcome = (|| {
            let started = Instant::now();
            let mut running = guarded(|| Running::start(&bytes, Arc::clone(&shared)))?;
            log::info!("plugin {} started in {} ms", shared.id, started.elapsed().as_millis());
            shared.wake_if_dirty();
            while let Some(text) = shared.next_message() {
                let used = guarded(|| running.deliver(&text))?;
                shared.handled.fetch_add(1, Ordering::Relaxed);
                shared.fuel_used.fetch_add(used, Ordering::Relaxed);
                shared.wake_if_dirty();
            }
            running.stop();
            Ok(())
        })();
        shared.wake_if_dirty();
        match outcome {
            Ok(()) | Err(Stop::Cancelled) => ended(None),
            Err(stop) => {
                log::warn!("a plugin stopped: {}: {stop:?}", shared.id);
                ended(Some(stop));
            }
        }
    });
    spawned.map_err(|e| log::warn!("a plugin's thread couldn't start: {e}")).is_ok()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A module of `tooncraft@1` in the text format: `body` inside it, after what every plugin
    /// needs (its memory, a bump allocator).
    pub(crate) fn module(body: &str) -> Vec<u8> {
        wat::parse_str(format!(
            r#"(module
                (import "tooncraft@1" "call" (func $call (param i32 i32 i32 i32) (result i32)))
                (import "tooncraft@1" "reply" (func $reply (param i32) (result i32)))
                (memory (export "memory") 2)
                (global $next (mut i32) (i32.const 4096))
                (func (export "tooncraft_alloc") (param $n i32) (result i32)
                    (local $at i32)
                    global.get $next
                    local.set $at
                    global.get $next
                    local.get $n
                    i32.add
                    global.set $next
                    local.get $at)
                {body})"#
        ))
        .unwrap()
    }

    pub(crate) const START_AND_MESSAGE: &str = r#"(func (export "tooncraft_start") (result i32) i32.const 0)
        (func (export "tooncraft_message") (param i32 i32) (result i32) i32.const 0)"#;

    #[test]
    fn a_module_must_import_only_the_interface_and_export_what_it_is_called_by() {
        let start = START_AND_MESSAGE;
        assert_eq!(check_module(&module(start)), ModuleCheck::Fits);
        // with a stop of the right type, and not of the wrong one
        assert_eq!(check_module(&module(&format!(r#"{start} (func (export "tooncraft_stop"))"#))), ModuleCheck::Fits);
        let wrong_stop = format!(r#"{start} (func (export "tooncraft_stop") (param i32))"#);
        assert_eq!(check_module(&module(&wrong_stop)), ModuleCheck::Unfit);
        // missing what it is called by
        assert_eq!(
            check_module(&module(r#"(func (export "tooncraft_start") (result i32) i32.const 0)"#)),
            ModuleCheck::Unfit
        );
        // anything else from outside
        let other = wat::parse_str(format!(
            r#"(module (import "env" "notice" (func (param i32 i32)))
                (memory (export "memory") 1)
                (func (export "tooncraft_alloc") (param i32) (result i32) i32.const 0) {start})"#
        ))
        .unwrap();
        assert_eq!(check_module(&other), ModuleCheck::Unfit);
        let wrong_type = wat::parse_str(format!(
            r#"(module (import "tooncraft@1" "call" (func (param i32) (result i32)))
                (memory (export "memory") 1)
                (func (export "tooncraft_alloc") (param i32) (result i32) i32.const 0) {start})"#
        ))
        .unwrap();
        assert_eq!(check_module(&wrong_type), ModuleCheck::Unfit);
        let newer = wat::parse_str(format!(
            r#"(module (import "tooncraft@2" "call" (func (param i32 i32 i32 i32) (result i32)))
                (memory (export "memory") 1)
                (func (export "tooncraft_alloc") (param i32) (result i32) i32.const 0) {start})"#
        ))
        .unwrap();
        assert_eq!(check_module(&newer), ModuleCheck::Unfit);
        // another app's interface
        let theirs = wat::parse_str(
            r#"(module (import "procraft@1" "call" (func (param i32 i32 i32 i32) (result i32)))
                (memory (export "memory") 1)
                (func (export "procraft_alloc") (param i32) (result i32) i32.const 0))"#,
        )
        .unwrap();
        assert_eq!(check_module(&theirs), ModuleCheck::OtherApp);
        assert_eq!(check_module(b"\0asm not a module"), ModuleCheck::Unfit);
    }

    #[test]
    fn events_have_names_of_their_own_and_bits_of_their_own() {
        let mut bits = 0;
        for event in PluginEvent::ALL {
            assert_eq!(PluginEvent::named(event.name()), Some(event));
            assert_eq!(bits & event.bit(), 0);
            bits |= event.bit();
        }
        assert_eq!(PluginEvent::named("stroke.begin"), None);
    }

    #[test]
    fn only_the_latest_of_a_coalescing_event_waits_and_the_queue_has_an_end() {
        let shared = HostShared::new("jane.test".into(), "1.0.0".into(), None, Weak::new());
        shared.set_events(PluginEvent::ColourChange.bit() | PluginEvent::StrokeEnd.bit());
        shared.post_event(PluginEvent::ColourChange, &json!({ "rgb": 1 }));
        shared.post_event(PluginEvent::ColourChange, &json!({ "rgb": 2 }));
        shared.post_event(PluginEvent::StrokeEnd, &json!({}));
        shared.post_event(PluginEvent::ToolChange, &json!({ "tool": "brush" }));
        let first: Value = serde_json::from_str(&shared.next_message().unwrap()).unwrap();
        assert_eq!(first, json!({ "type": "event", "event": "colour.change", "rgb": 2 }));
        let second: Value = serde_json::from_str(&shared.next_message().unwrap()).unwrap();
        assert_eq!(second["event"], "stroke.end");
        // events past the most waiting push the oldest event out, never a command
        shared.post(json!({ "type": "command", "command": "jane.test:a" }));
        for _ in 0..MOST_WAITING + 10 {
            shared.post_event(PluginEvent::StrokeEnd, &json!({}));
        }
        assert_eq!(shared.waiting(), MOST_WAITING);
        let first: Value = serde_json::from_str(&shared.next_message().unwrap()).unwrap();
        assert_eq!(first["type"], "command");
        shared.stop();
        assert!(shared.next_message().is_none());
    }

    #[test]
    fn a_timer_comes_when_it_is_due_and_again_if_it_repeats() {
        let shared = HostShared::new("jane.test".into(), "1.0.0".into(), None, Weak::new());
        let once = shared.set_timer(Duration::from_millis(30), None);
        let every = shared.set_timer(Duration::from_millis(10), Some(Duration::from_millis(15)));
        let started = Instant::now();
        let timers: Vec<u64> = (0..3)
            .map(|_| serde_json::from_str::<Value>(&shared.next_message().unwrap()).unwrap()["timer"].as_u64().unwrap())
            .collect();
        assert!(started.elapsed() >= Duration::from_millis(25), "{:?}", started.elapsed());
        assert_eq!(timers.iter().filter(|t| **t == once).count(), 1);
        assert_eq!(timers.iter().filter(|t| **t == every).count(), 2);
        assert!(shared.cancel_timer(every) && !shared.cancel_timer(once));
    }
}
