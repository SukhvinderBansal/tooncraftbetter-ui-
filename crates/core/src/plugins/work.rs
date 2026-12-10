//! Plugins' long work (`docs/plugins.md`, Background jobs and GPU compute): the shared host's
//! [`craft_plugin_host::jobs`] and [`craft_plugin_host::gpu`] on this app's plugins and project.
//!
//! - Jobs: every plugin's in one table; a job's messages go onto its plugin's queue; its card shows
//!   each job with a switch that cancels it (`<id>/jobs/<job>`); a plugin stopping cancels its own.
//! - GPU compute: the request read and capped by the shared host, the open drawing's layers read
//!   and written as `pixels.read-pixels` and `write-pixels` are (the writes one step with the rest
//!   of the plugin's message), the code run by [`runner`].

use std::sync::{Arc, OnceLock, Weak};

use craft_plugin_host::app::Area;
use craft_plugin_host::gpu::{self, ComputeRunner, Layers};
use craft_plugin_host::jobs::{JobInfo, JobSink, Jobs, Refusal};
use serde_json::{Value, json};

use super::PluginSetting;
use super::host::{HostShared, HostState};

/// Every plugin's jobs.
pub(crate) fn jobs() -> &'static Arc<Jobs> {
    static JOBS: OnceLock<Arc<Jobs>> = OnceLock::new();
    JOBS.get_or_init(|| Arc::new(Jobs::default()))
}

/// Where a plugin's jobs tell it what they did: its queue, its card shown again after.
struct ToPlugin(Weak<HostShared>);

impl JobSink for ToPlugin {
    fn post(&self, _plugin: &str, message: Value) {
        if let Some(shared) = self.0.upgrade() {
            shared.mark_dirty();
            shared.post(message);
            if let Some(plugins) = shared.plugins.upgrade() {
                // its card's rows of jobs read again
                plugins.bump();
            }
        }
    }
}

/// `jobs.start`, `jobs.cancel`, `jobs.list` for the plugin `state` is.
pub(crate) fn jobs_call(state: &HostState, method: &str, args: &Value) -> Result<Value, Refusal> {
    let shared = &state.shared;
    match method {
        "jobs.start" => {
            let name =
                args.get("name").and_then(Value::as_str).ok_or(("bad_arguments", "`name` must be text".to_owned()))?;
            let input = args.get("input").cloned().unwrap_or(Value::Null);
            let store = shared.store.as_deref().ok_or(("refused", "its code isn't kept".to_owned()))?;
            let code = super::package::read_code(store, &shared.id, &shared.version)
                .ok_or(("refused", "its code couldn't be read again".to_owned()))?;
            let sink = Arc::new(ToPlugin(Arc::downgrade(shared)));
            let job = jobs().start(&shared.id, name, input, code.into(), sink)?;
            shared.mark_dirty();
            if let Some(plugins) = shared.plugins.upgrade() {
                plugins.bump();
            }
            Ok(json!({ "job": job }))
        }
        "jobs.cancel" => {
            let job = args.get("job").and_then(Value::as_u64);
            let job = job.ok_or(("bad_arguments", "`job` must be a job's number".to_owned()))?;
            Ok(json!({ "cancelled": jobs().cancel(&shared.id, job) }))
        }
        _ => Ok(Value::Array(jobs().list(&shared.id).iter().map(JobInfo::to_json).collect())),
    }
}

/// The key a job of plugin `id`'s shows by on its card: no control's (a control's key has no `/`).
fn job_key(id: &str, job: u64) -> String {
    format!("{id}/jobs/{job}")
}

/// The plugin and job of a job's key on a card.
pub(crate) fn job_of_key(key: &str) -> Option<(&str, u64)> {
    let (id, job) = key.split_once("/jobs/")?;
    (!id.is_empty() && !id.contains('/')).then_some(())?;
    Some((id, job.parse().ok()?))
}

/// What a job is labelled on its card.
fn job_label(name: &str, running: bool, done: f32) -> String {
    if !running {
        format!("Waiting: {name}")
    } else if done > 0.0 {
        format!("Working: {name}, {}%", (done * 100.0).round() as u32)
    } else {
        format!("Working: {name}")
    }
}

/// Plugin `id`'s jobs on its card, each a switch on while it runs: turned off, it is cancelled.
pub(crate) fn job_rows(id: &str) -> Vec<PluginSetting> {
    let listed = jobs().list(id).into_iter().filter(|job| !job.cancelling);
    let row = |job: JobInfo| PluginSetting::Switch {
        key: job_key(id, job.job),
        label: job_label(&job.name, job.running, job.done),
        on: true,
    };
    listed.map(row).collect()
}

/// A job's switch on a card turned: off cancels it. Whether there was such a job.
pub(crate) fn job_switched(key: &str, on: bool) -> bool {
    let Some((id, job)) = job_of_key(key) else { return false };
    let there = jobs().list(id).iter().any(|j| j.job == job);
    if there && !on {
        jobs().cancel(id, job);
    }
    there
}

// ---- GPU compute

/// The open project's layers, as a plugin's run reaches them.
struct ProjectLayers<'a> {
    state: &'a mut HostState,
    size: (u32, u32),
}

impl ProjectLayers<'_> {
    fn whole(&self) -> Area {
        Area { x: 0, y: 0, w: self.size.0, h: self.size.1 }
    }
}

impl Layers for ProjectLayers<'_> {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn read(&mut self, layer: u64) -> Option<Vec<u8>> {
        let area = self.whole();
        self.state.shared.app.artwork.read_pixels(layer, area)
    }

    fn write(&mut self, layer: u64, rgba: &[u8]) -> bool {
        let area = self.whole();
        let artwork = Arc::clone(&self.state.shared.app.artwork);
        if !artwork.can_write(layer) {
            return false;
        }
        let (by, step) = self.state.parts();
        artwork.write_pixels(by, step, layer, area, rgba)
    }
}

/// `gpu.compute { … }` for the plugin `state` is, on the project open.
pub(crate) fn compute(state: &mut HostState, args: &Value) -> Result<Value, Refusal> {
    let artwork = Arc::clone(&state.shared.app.artwork);
    let (by, step) = state.parts();
    let info = artwork.call(by, step, "document.info", &Value::Null).map_err(|e| (e.code, e.message))?;
    let side = |name: &str| info.get(name).and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok());
    let size = side("width").zip(side("height")).ok_or(("no_document", "no project is open".to_owned()))?;
    let mut layers = ProjectLayers { state, size };
    gpu::compute(args, &mut layers, &*runner())
}

/// What runs plugins' compute code.
fn runner() -> Box<dyn ComputeRunner> {
    Box::new(NoCompute)
}

/// Where the app has no GPU to run plugins' code on.
struct NoCompute;

impl ComputeRunner for NoCompute {
    fn run(
        &self,
        _: &str,
        _: &[String],
        _: &[f32],
        _: Vec<Vec<u8>>,
        _: u32,
        _: (u32, u32),
    ) -> Result<Vec<Vec<u8>>, Refusal> {
        Err(("unsupported", "this app runs no compute code on its GPU yet".to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_s_card_key_reads_back_and_its_label_says_how_far_it_is() {
        assert_eq!(job_of_key(&job_key("jane.hello", 7)), Some(("jane.hello", 7)));
        assert_eq!(job_of_key("jane.hello/folders/1"), None);
        assert_eq!(job_of_key("/jobs/1"), None);
        assert_eq!(job_of_key("a/b/jobs/1"), None);
        assert_eq!(job_of_key("jane.hello/jobs/x"), None);
        assert_eq!(job_label("count", false, 0.0), "Waiting: count");
        assert_eq!(job_label("count", true, 0.0), "Working: count");
        assert_eq!(job_label("count", true, 0.426), "Working: count, 43%");
    }
}
