//! Background jobs (`jobs.*`): a plugin's long work on a worker, a copy of its module of its own on
//! a thread of its own, so neither the interface nor the plugin's own thread waits for it.
//!
//! - `jobs.start { name, input? }` answers `{ "job" }`. The worker calls the module's
//!   `<prefix>_job(at, len)` with `{ "job", "name", "input" }` (JSON, written where its
//!   `<prefix>_alloc` said), and the job answers with `jobs.answer { result }` (or `{ error,
//!   message }`) before it returns 0. Nothing of the plugin's own start runs there, and it reaches
//!   nothing of the app's: its `call` answers only `jobs.progress { done }` (0 to 1),
//!   `jobs.cancelled` (`{ "cancelled" }`) and `jobs.answer`, anything else `unsupported`, so a job
//!   is handed what it needs as its input. `log` and the utilities work as anywhere.
//! - Within [`Limits`]: its memory, its steps and its time (two minutes). At most [`MOST_RUNNING`]
//!   of a plugin's run at once ([`MOST_RUNNING_ALL`] of every plugin's); the rest wait their turn,
//!   at most [`MOST_WAITING`] a plugin.
//! - Cancelled by the plugin (`jobs.cancel { job }`), from the interface ([`Jobs::cancel`], the
//!   app's card) or as the plugin stops ([`Jobs::cancel_all`]): the engine sees it between its
//!   slices (the interpreter) or at its clock's next tick (the compiler), within milliseconds.
//! - Told back on the plugin's own thread, through the app's [`JobSink`]: `{ "type":
//!   "job_progress", "job", "name", "done" }` (at most every [`PROGRESS_EVERY`]) and, once, `{
//!   "type": "job", "job", "name", "result" }` or `{ "type": "job", "job", "name", "error",
//!   "message" }` (`cancelled`, `too_slow`, `crashed`, `memory`, `damaged`, `unsupported`, or the
//!   job's own code, `failed` when it gave none).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::abi;
use crate::format::{FAMILIES, interface};
use crate::runtime::{Budget, Caller, Engine, Error, Extern, Linker, Module, Store, StoreLimitsBuilder, TypedFunc};
use crate::stop::{Stop, guarded};

/// The export a job runs through, under the module's prefix: `(at: i32, len: i32) -> i32`.
pub const JOB: &str = "job";
/// The most of one plugin's jobs that run at once.
pub const MOST_RUNNING: usize = 2;
/// The most jobs of every plugin's that run at once.
pub const MOST_RUNNING_ALL: usize = 4;
/// The most of one plugin's jobs waiting their turn.
pub const MOST_WAITING: usize = 16;
/// The most a job's input or answer may be, as JSON.
pub const MOST_INPUT: usize = 16 << 20;
/// How often a job's progress is told at the most.
pub const PROGRESS_EVERY: Duration = Duration::from_millis(100);
/// The steps a job's code may take to be set up (its module started, its input written).
const START_STEPS: u64 = 10_000_000;
/// The steps between the interpreter's looks at the time and the cancel flag.
const SLICE: u64 = 50_000_000;

/// What a job may have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Its memory, in bytes.
    pub memory: usize,
    pub table: usize,
    /// Its steps, in the interpreter's.
    pub steps: u64,
    /// Its time.
    pub time: Duration,
}

impl Default for Limits {
    /// 256 MiB, 10,000 table elements, a trillion steps, two minutes: the time is what stops one.
    fn default() -> Limits {
        Limits { memory: 256 << 20, table: 10_000, steps: 1 << 40, time: Duration::from_secs(120) }
    }
}

/// Where the app takes what jobs tell their plugin: onto its plugin's queue, as any message.
pub trait JobSink: Send + Sync + 'static {
    fn post(&self, plugin: &str, message: Value);
}

/// A job as listed (`jobs.list`, the app's card).
#[derive(Clone, Debug, PartialEq)]
pub struct JobInfo {
    pub job: u64,
    pub name: String,
    /// Running, or waiting its turn.
    pub running: bool,
    /// How far it said it is, 0 to 1.
    pub done: f32,
    /// Cancelled, and not ended yet.
    pub cancelling: bool,
}

impl JobInfo {
    pub fn to_json(&self) -> Value {
        json!({ "job": self.job, "name": self.name, "running": self.running, "done": self.done,
            "cancelling": self.cancelling })
    }
}

/// Why a job wasn't started: an error code of the API's and words.
pub type Refusal = (&'static str, String);

struct Entry {
    job: u64,
    name: String,
    input: Value,
    code: Arc<[u8]>,
    sink: Arc<dyn JobSink>,
    cancel: Arc<AtomicBool>,
    /// How far it is: an `f32`'s bits.
    done: Arc<AtomicU32>,
    running: bool,
}

#[derive(Default)]
struct Table {
    /// Each plugin's jobs, in the order they were started.
    plugins: HashMap<String, Vec<Entry>>,
    running: usize,
}

/// Every plugin's jobs, for the app to keep one of.
pub struct Jobs {
    engine: Engine,
    limits: Limits,
    table: Mutex<Table>,
    ended: Condvar,
    next: AtomicU64,
}

/// What a worker is handed.
struct Work {
    plugin: String,
    job: u64,
    name: String,
    input: Value,
    code: Arc<[u8]>,
    sink: Arc<dyn JobSink>,
    cancel: Arc<AtomicBool>,
    done: Arc<AtomicU32>,
}

impl Default for Jobs {
    fn default() -> Jobs {
        Jobs::new(abi::engine(), Limits::default())
    }
}

/// A name a plugin gives a job: lowercase letters, digits, `-` and `_`, starting with a letter, at
/// most 40.
pub fn job_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 40
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

impl Jobs {
    /// Jobs run on `engine` within `limits`.
    pub fn new(engine: Engine, limits: Limits) -> Jobs {
        Jobs { engine, limits, table: Mutex::new(Table::default()), ended: Condvar::new(), next: AtomicU64::new(0) }
    }

    fn table(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// `jobs.start { name, input }` for `plugin`, whose module is `code`, telling `sink`: its job's
    /// number, or why not.
    pub fn start(
        self: &Arc<Self>,
        plugin: &str,
        name: &str,
        input: Value,
        code: Arc<[u8]>,
        sink: Arc<dyn JobSink>,
    ) -> Result<u64, Refusal> {
        if !job_name(name) {
            let why = "`name` must be lowercase letters, digits, - and _, starting with a letter, at most 40";
            return Err(("bad_arguments", why.to_owned()));
        }
        if serde_json::to_vec(&input).map_or(usize::MAX, |b| b.len()) > MOST_INPUT {
            return Err(("too_big", format!("a job's input is at most {} MiB", MOST_INPUT >> 20)));
        }
        let mut table = self.table();
        let mine = table.plugins.entry(plugin.to_owned()).or_default();
        if mine.iter().filter(|e| !e.running).count() >= MOST_WAITING {
            return Err(("busy", format!("at most {MOST_WAITING} jobs wait their turn")));
        }
        let job = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        mine.push(Entry {
            job,
            name: name.to_owned(),
            input,
            code,
            sink,
            cancel: Arc::new(AtomicBool::new(false)),
            done: Arc::new(AtomicU32::new(0)),
            running: false,
        });
        self.go_on(&mut table);
        Ok(job)
    }

    /// Starts what waits, oldest first, while there is room.
    fn go_on(self: &Arc<Self>, table: &mut Table) {
        while table.running < MOST_RUNNING_ALL {
            let next = table
                .plugins
                .iter()
                .filter(|(_, jobs)| jobs.iter().filter(|e| e.running).count() < MOST_RUNNING)
                .filter_map(|(plugin, jobs)| jobs.iter().find(|e| !e.running).map(|e| (e.job, plugin.clone())))
                .min();
            let Some((job, plugin)) = next else { return };
            let Some(entry) = table.plugins.get_mut(&plugin).and_then(|jobs| jobs.iter_mut().find(|e| e.job == job))
            else {
                return;
            };
            entry.running = true;
            let work = Work {
                plugin: plugin.clone(),
                job,
                name: entry.name.clone(),
                input: std::mem::take(&mut entry.input),
                code: Arc::clone(&entry.code),
                sink: Arc::clone(&entry.sink),
                cancel: Arc::clone(&entry.cancel),
                done: Arc::clone(&entry.done),
            };
            let (name, sink) = (work.name.clone(), Arc::clone(&work.sink));
            table.running += 1;
            let jobs = Arc::clone(self);
            let spawned =
                std::thread::Builder::new().name("plugin job".into()).stack_size(8 << 20).spawn(move || jobs.run(work));
            if let Err(e) = spawned {
                table.running -= 1;
                remove(table, &plugin, job);
                let message = ended(job, &name, Err(("failed".to_owned(), format!("no thread for it: {e}"))));
                sink.post(&plugin, message);
                self.ended.notify_all();
            }
        }
    }

    fn run(self: Arc<Self>, work: Work) {
        let outcome = run_job(&self.engine, self.limits, &work);
        // gone from the list before its plugin hears it ended
        {
            let mut table = self.table();
            table.running -= 1;
            remove(&mut table, &work.plugin, work.job);
        }
        work.sink.post(&work.plugin, ended(work.job, &work.name, outcome));
        let mut table = self.table();
        self.go_on(&mut table);
        drop(table);
        self.ended.notify_all();
    }

    /// Cancels `plugin`'s job `job`: one waiting ends at once, one running as its engine next
    /// looks. Whether it had one.
    pub fn cancel(self: &Arc<Self>, plugin: &str, job: u64) -> bool {
        let mut table = self.table();
        let Some(entry) = table.plugins.get(plugin).and_then(|jobs| jobs.iter().find(|e| e.job == job)) else {
            return false;
        };
        entry.cancel.store(true, Ordering::Relaxed);
        if !entry.running {
            let (name, sink) = (entry.name.clone(), Arc::clone(&entry.sink));
            remove(&mut table, plugin, job);
            drop(table);
            sink.post(plugin, ended(job, &name, Err(cancelled())));
            self.ended.notify_all();
        }
        true
    }

    /// Cancels all of `plugin`'s, as it stops: those waiting go without a word.
    pub fn cancel_all(&self, plugin: &str) {
        let mut table = self.table();
        if let Some(jobs) = table.plugins.get_mut(plugin) {
            jobs.retain(|e| {
                e.cancel.store(true, Ordering::Relaxed);
                e.running
            });
        }
        drop(table);
        self.ended.notify_all();
    }

    /// `plugin`'s jobs, in the order they were started.
    pub fn list(&self, plugin: &str) -> Vec<JobInfo> {
        let table = self.table();
        let jobs = table.plugins.get(plugin).map(Vec::as_slice).unwrap_or_default();
        jobs.iter()
            .map(|e| JobInfo {
                job: e.job,
                name: e.name.clone(),
                running: e.running,
                done: f32::from_bits(e.done.load(Ordering::Relaxed)),
                cancelling: e.cancel.load(Ordering::Relaxed),
            })
            .collect()
    }

    /// Waits until `plugin` has no jobs, at most `most`: whether it has none.
    pub fn settled(&self, plugin: &str, most: Duration) -> bool {
        let until = Instant::now() + most;
        let mut table = self.table();
        loop {
            if table.plugins.get(plugin).is_none_or(Vec::is_empty) {
                return true;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            table = self.ended.wait_timeout(table, left).unwrap_or_else(std::sync::PoisonError::into_inner).0;
        }
    }
}

fn remove(table: &mut Table, plugin: &str, job: u64) {
    if let Some(jobs) = table.plugins.get_mut(plugin) {
        jobs.retain(|e| e.job != job);
        if jobs.is_empty() {
            table.plugins.remove(plugin);
        }
    }
}

fn cancelled() -> (String, String) {
    ("cancelled".to_owned(), "the job was cancelled".to_owned())
}

/// The `job` message a job's end makes.
fn ended(job: u64, name: &str, outcome: Result<Value, (String, String)>) -> Value {
    match outcome {
        Ok(result) => json!({ "type": "job", "job": job, "name": name, "result": result }),
        Err((error, message)) => {
            json!({ "type": "job", "job": job, "name": name, "error": error, "message": message })
        }
    }
}

/// A worker's store data.
struct Worker {
    owner: String,
    job: u64,
    name: String,
    sink: Arc<dyn JobSink>,
    cancel: Arc<AtomicBool>,
    done: Arc<AtomicU32>,
    told: Option<Instant>,
    /// The reply to its last call, until it takes it.
    reply: Vec<u8>,
    /// What its last utility made.
    answer: Vec<u8>,
    answered: Option<Result<Value, (String, String)>>,
}

impl crate::utilities::UtilityData for Worker {
    fn answer(&mut self) -> &mut Vec<u8> {
        &mut self.answer
    }
}

/// An error code a job gave, if it is one: lowercase letters, digits and `_`, at most 40.
fn code_of(text: &str) -> Option<String> {
    let fits = !text.is_empty()
        && text.len() <= 40
        && text.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    fits.then(|| text.to_owned())
}

fn run_job(engine: &Engine, limits: Limits, work: &Work) -> Result<Value, (String, String)> {
    if work.cancel.load(Ordering::Relaxed) {
        return Err(cancelled());
    }
    let data = Worker {
        owner: work.plugin.clone(),
        job: work.job,
        name: work.name.clone(),
        sink: Arc::clone(&work.sink),
        cancel: Arc::clone(&work.cancel),
        done: Arc::clone(&work.done),
        told: None,
        reply: Vec::new(),
        answer: Vec::new(),
        answered: None,
    };
    let text = serde_json::to_vec(&json!({ "job": work.job, "name": work.name, "input": work.input }))
        .map_err(|e| ("failed".to_owned(), e.to_string()))?;
    let ran = guarded(|| {
        let names = abi::can_load(&work.code).ok_or(Stop::Damaged)?;
        let module = Module::new(engine, &work.code).map_err(|_| Stop::Damaged)?;
        let caps = StoreLimitsBuilder::new()
            .memory_size(limits.memory)
            .table_elements(limits.table)
            .instances(1)
            .memories(1)
            .tables(1)
            .trap_on_grow_failure(true)
            .build();
        let mut store = Store::new(module.engine(), data, caps);
        store.set_fuel(START_STEPS).map_err(|_| Stop::Damaged)?;
        let mut linker = Linker::new(module.engine());
        link(&mut linker).map_err(|_| Stop::Damaged)?;
        let instance = linker.instantiate_and_start(&mut store, &module).map_err(|e| Stop::of(&e))?;
        let alloc: TypedFunc<i32, i32> =
            instance.get_typed_func(&mut store, &names.export(abi::ALLOC)).map_err(|_| Stop::Damaged)?;
        let Ok(run) = instance.get_typed_func::<(i32, i32), i32>(&mut store, &names.export(JOB)) else {
            return Ok(None);
        };
        let memory = instance.get_memory(&mut store, abi::MEMORY).ok_or(Stop::Damaged)?;
        let len = i32::try_from(text.len()).map_err(|_| Stop::Nonsense)?;
        let at = alloc.call(&mut store, len).map_err(|e| Stop::of(&e))?;
        let at_index = usize::try_from(at).map_err(|_| Stop::Nonsense)?;
        memory.write(&mut store, at_index, &text).map_err(|_| Stop::Nonsense)?;
        let mut left = limits.steps;
        let budget = Budget {
            left: &mut left,
            slice: SLICE,
            until: Instant::now() + limits.time,
            later: crate::runtime::not_later,
            cancelled: |w: &Worker| w.cancel.load(Ordering::Relaxed),
        };
        let code = run.call_sliced(&mut store, (at, len), budget).map_err(|e| Stop::of(&e))?;
        Ok(Some((code, store.data_mut().answered.take())))
    });
    match ran {
        Ok(None) => {
            Err(("unsupported".to_owned(), "its code has no job export: build it with an SDK that has jobs".to_owned()))
        }
        Ok(Some((0, answered))) => answered.unwrap_or(Ok(Value::Null)),
        Ok(Some((code, answered))) => match answered {
            Some(Err(said)) => Err(said),
            _ => Err(("failed".to_owned(), format!("the job ended with {code}"))),
        },
        Err(Stop::Cancelled) => Err(cancelled()),
        Err(stop) => {
            let code = match stop {
                Stop::TooSlow => "too_slow",
                Stop::Memory => "memory",
                Stop::Damaged => "damaged",
                Stop::Nonsense => "nonsense",
                Stop::Crashed | Stop::Cancelled => "crashed",
            };
            Err((code.to_owned(), stop.text().to_owned()))
        }
    }
}

/// `len` bytes of the caller's memory from `at`, at most `most`.
fn handed(caller: &Caller<'_, Worker>, at: i32, len: i32, most: usize) -> Option<Vec<u8>> {
    let (at, len) = (usize::try_from(at).ok()?, usize::try_from(len).ok()?);
    if len > most {
        return None;
    }
    let memory = caller.get_export(abi::MEMORY).and_then(Extern::into_memory)?;
    let mut bytes = vec![0_u8; len];
    memory.read(caller, at, &mut bytes).ok()?;
    Some(bytes)
}

/// What a job's `call` answers.
fn answer(worker: &mut Worker, method: &str, args: &Value) -> Result<Value, Refusal> {
    match method {
        "jobs.progress" => {
            let done = args.get("done").and_then(Value::as_f64).filter(|d| d.is_finite());
            let done = done.ok_or(("bad_arguments", "`done` must be a number from 0 to 1".to_owned()))?;
            let done = done.clamp(0.0, 1.0) as f32;
            worker.done.store(done.to_bits(), Ordering::Relaxed);
            if worker.told.is_none_or(|t| t.elapsed() >= PROGRESS_EVERY) {
                worker.told = Some(Instant::now());
                let told = json!({ "type": "job_progress", "job": worker.job, "name": worker.name, "done": done });
                worker.sink.post(&worker.owner, told);
            }
            Ok(json!({}))
        }
        "jobs.cancelled" => Ok(json!({ "cancelled": worker.cancel.load(Ordering::Relaxed) })),
        "jobs.answer" => {
            worker.answered = Some(match args.get("error") {
                Some(error) => {
                    let code = error.as_str().and_then(code_of).unwrap_or_else(|| "failed".to_owned());
                    let message = args.get("message").and_then(Value::as_str).unwrap_or_default();
                    Err((code, message.chars().take(1000).collect()))
                }
                None => Ok(args.get("result").cloned().unwrap_or(Value::Null)),
            });
            Ok(json!({}))
        }
        _ => Err((
            "unsupported",
            format!(
                "`{method}` isn't open to a job: a job reaches nothing of the app's, so hand it what it needs as its input"
            ),
        )),
    }
}

/// The interface's functions as a job has them, under each of its names.
fn link(linker: &mut Linker<Worker>) -> Result<(), Error> {
    for family in FAMILIES {
        let module = interface(family, abi::API);
        let module = module.as_str();
        linker.func_wrap(
            module,
            "call",
            |mut caller: Caller<'_, Worker>, at: i32, len: i32, from: i32, n: i32| -> i32 {
                let method = handed(&caller, at, len, 256).map(|b| String::from_utf8_lossy(&b).into_owned());
                let args = handed(&caller, from, n, MOST_INPUT).map(|b| {
                    if b.is_empty() { Value::Null } else { serde_json::from_slice(&b).unwrap_or(Value::Null) }
                });
                let answered = match (method, args) {
                    (Some(method), Some(args)) => answer(caller.data_mut(), &method, &args),
                    _ => Err(("bad_arguments", "the method or its arguments couldn't be read".to_owned())),
                };
                let (ok, value) = match answered {
                    Ok(value) => (true, value),
                    Err((code, message)) => (false, json!({ "error": code, "message": message })),
                };
                let bytes = serde_json::to_vec(&value).unwrap_or_default();
                let n = i32::try_from(bytes.len()).unwrap_or(0);
                caller.data_mut().reply = bytes;
                if ok { n } else { -(n + 1) }
            },
        )?;
        linker.func_wrap(module, "reply", |mut caller: Caller<'_, Worker>, to: i32| -> i32 {
            let reply = std::mem::take(&mut caller.data_mut().reply);
            let memory = caller.get_export(abi::MEMORY).and_then(Extern::into_memory);
            match (memory, usize::try_from(to)) {
                (Some(memory), Ok(to)) => i32::from(memory.write(&mut caller, to, &reply).is_ok()),
                _ => 0,
            }
        })?;
        linker.func_wrap(
            module,
            "read_pixels",
            |_: Caller<'_, Worker>, _: i64, _: i32, _: i32, _: i32, _: i32, _: i32| -> i32 { 0 },
        )?;
        linker.func_wrap(
            module,
            "write_pixels",
            |_: Caller<'_, Worker>, _: i64, _: i32, _: i32, _: i32, _: i32, _: i32| -> i32 { 0 },
        )?;
        linker.func_wrap(
            module,
            "read_mask",
            |_: Caller<'_, Worker>, _: i32, _: i32, _: i32, _: i32, _: i32| -> i32 { 0 },
        )?;
        linker.func_wrap(
            module,
            "write_mask",
            |_: Caller<'_, Worker>, _: i32, _: i32, _: i32, _: i32, _: i32| -> i32 { 0 },
        )?;
        linker.func_wrap(module, "log", |caller: Caller<'_, Worker>, level: i32, at: i32, len: i32| {
            let Some(bytes) = handed(&caller, at, len.min(4096), 4096) else { return };
            let text = String::from_utf8_lossy(&bytes);
            let id = &caller.data().owner;
            match level {
                2 => log::error!("plugin {id} (a job): {text}"),
                1 => log::warn!("plugin {id} (a job): {text}"),
                _ => log::info!("plugin {id} (a job): {text}"),
            }
        })?;
        crate::utilities::link(linker, module)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
