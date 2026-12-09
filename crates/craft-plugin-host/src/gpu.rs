//! GPU compute (`gpu.compute`): a plugin's WGSL run on the app's GPU over buffers of its own and
//! the artwork's layers, the same on every app and backend. What is shared is here: the request
//! read and capped, the layers read and written through the app ([`Layers`]), the answer. The code
//! itself is run by the app's GPU ([`ComputeRunner`]), which checks it before anything runs:
//!
//! - The plugin writes `fn work(i: u32)`, run once for each of `items`, and may call what the
//!   app's template gives it: `load(buffer, at) -> u32`, `store(buffer, at, word)`, `items()`,
//!   `canvas_size() -> vec2<u32>`, and its values as `v.<key>`. It declares functions, constants
//!   and types, nothing else, and reaches nothing but those: a buffer read past its end is 0, a
//!   word stored past it goes nowhere.
//! - Its loops pay from a budget each item has ([`ITEM_BUDGET`] simple operations), so the most an
//!   item can cost is known; items go in pieces small enough that the slowest GPU finishes each
//!   long before its system would step in, each waited for, with the hang guard: a piece that
//!   takes far longer than any can is taken as cut and the run fails, nothing written.
//! - Caps: [`MOST_CODE`] of text, [`MOST_BUFFERS`] buffers of [`MOST_BUFFER`] bytes each and
//!   [`MOST_RUN`] in all, [`MOST_ITEMS`] items, [`MOST_VALUES`] values.
//!
//! The request: `gpu.compute { code, items, buffers: [{ name, data? (base64) | layer? | size? }],
//! outputs: [{ buffer, layer? }], values?: { key: number } }`. A buffer is words (`u32`): its
//! `data`, a layer's pixels (each a word, RGBA from its lowest byte, rows from the top, the
//! canvas's size), or `size` bytes of zeros. Each output is a buffer read back (`{ "outputs": {
//! name: base64 } }`) or written to a layer (its bytes the canvas's pixels), as one step undo takes
//! back with the rest of the plugin's message. A layer is only read or written if it is there.

use serde_json::{Map, Value, json};

use crate::text::{base64_decode, base64_encode};

/// The most a plugin's compute code may be, in bytes.
pub const MOST_CODE: usize = 64 << 10;
/// The most buffers one run has (with the app's own, four: what every GPU gives a stage).
pub const MOST_BUFFERS: usize = 3;
/// The most one buffer may be, in bytes.
pub const MOST_BUFFER: usize = 64 << 20;
/// The most every buffer of a run may be together, in bytes.
pub const MOST_RUN: usize = 128 << 20;
/// The most items one run has.
pub const MOST_ITEMS: u64 = 1 << 26;
/// The most values one run is given.
pub const MOST_VALUES: usize = 16;
/// What an item may spend in loops, in roughly simple operations.
pub const ITEM_BUDGET: u64 = 1 << 16;

/// Why a request isn't run: an error code of the API's and words.
pub type Refusal = (&'static str, String);

/// Where a buffer's words come from.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Data(Vec<u8>),
    Layer(u64),
    Zeros(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Buffer {
    pub name: String,
    pub source: Source,
}

/// What comes of a buffer after the run.
#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    /// Read back, by its place among the buffers.
    Read(usize),
    /// Written to a layer.
    Layer { buffer: usize, layer: u64 },
}

/// A request read.
#[derive(Clone, Debug, PartialEq)]
pub struct Compute {
    pub code: String,
    pub items: u32,
    pub buffers: Vec<Buffer>,
    pub outputs: Vec<Output>,
    /// The values by key (plain names), in order of key.
    pub values: Vec<(String, f32)>,
}

/// A name a plugin gives a buffer or a value: lowercase letters, digits and `_`, starting with a
/// letter, at most 32.
fn plain_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 32
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn bad(why: impl Into<String>) -> Refusal {
    ("bad_arguments", why.into())
}

/// Reads `gpu.compute`'s arguments, `canvas` the artwork's size (for the layers' buffers), or says
/// why not. Nothing runs.
pub fn read_compute(args: &Value, canvas: (u32, u32)) -> Result<Compute, Refusal> {
    let code = args.get("code").and_then(Value::as_str).ok_or_else(|| bad("`code` must be text"))?;
    if code.len() > MOST_CODE {
        return Err(("too_big", format!("`code` is at most {} KiB", MOST_CODE >> 10)));
    }
    let items = args.get("items").and_then(Value::as_u64).ok_or_else(|| bad("`items` must be a whole number"))?;
    if items == 0 || items > MOST_ITEMS {
        return Err(("too_big", format!("`items` is 1 to {MOST_ITEMS}")));
    }
    let listed = args.get("buffers").and_then(Value::as_array).ok_or_else(|| bad("`buffers` must be a list"))?;
    if listed.is_empty() || listed.len() > MOST_BUFFERS {
        return Err(bad(format!("a run has 1 to {MOST_BUFFERS} buffers")));
    }
    let layer_bytes = u64::from(canvas.0) * u64::from(canvas.1) * 4;
    let mut buffers = Vec::with_capacity(listed.len());
    let mut total = 0_u64;
    for buffer in listed {
        let name = buffer.get("name").and_then(Value::as_str).filter(|n| plain_name(n));
        let name = name.ok_or_else(|| bad("each buffer's `name` is lowercase letters, digits and _"))?;
        if buffers.iter().any(|b: &Buffer| b.name == name) {
            return Err(bad(format!("two buffers are called {name}")));
        }
        let (source, bytes) = match (buffer.get("data"), buffer.get("layer"), buffer.get("size")) {
            (Some(data), None, None) => {
                let data = data.as_str().and_then(base64_decode).ok_or_else(|| bad("`data` must be base64"))?;
                let n = data.len() as u64;
                (Source::Data(data), n)
            }
            (None, Some(layer), None) => {
                let layer = layer.as_u64().ok_or_else(|| bad("`layer` must be a layer's id"))?;
                (Source::Layer(layer), layer_bytes)
            }
            (None, None, Some(size)) => {
                let size = size.as_u64().ok_or_else(|| bad("`size` must be a whole number of bytes"))?;
                (Source::Zeros(usize::try_from(size).unwrap_or(usize::MAX)), size)
            }
            _ => return Err(bad(format!("buffer {name} needs one of `data`, `layer` or `size`"))),
        };
        if bytes == 0 || !bytes.is_multiple_of(4) {
            return Err(bad(format!("buffer {name} must be whole words: a multiple of 4 bytes, not 0")));
        }
        if bytes > MOST_BUFFER as u64 {
            return Err(("too_big", format!("a buffer is at most {} MiB", MOST_BUFFER >> 20)));
        }
        total += bytes;
        buffers.push(Buffer { name: name.to_owned(), source });
    }
    if total > MOST_RUN as u64 {
        return Err(("too_big", format!("a run's buffers are at most {} MiB together", MOST_RUN >> 20)));
    }
    let wanted = args.get("outputs").and_then(Value::as_array).ok_or_else(|| bad("`outputs` must be a list"))?;
    let mut outputs = Vec::with_capacity(wanted.len());
    for output in wanted {
        let name = output.get("buffer").and_then(Value::as_str).ok_or_else(|| bad("each output names its `buffer`"))?;
        let at = buffers.iter().position(|b| b.name == name).ok_or_else(|| bad(format!("no buffer {name}")))?;
        match output.get("layer") {
            None => outputs.push(Output::Read(at)),
            Some(layer) => {
                let layer = layer.as_u64().ok_or_else(|| bad("`layer` must be a layer's id"))?;
                let Some(buffer) = buffers.get(at) else { return Err(bad(format!("no buffer {name}"))) };
                let size = match &buffer.source {
                    Source::Data(data) => data.len() as u64,
                    Source::Layer(_) => layer_bytes,
                    Source::Zeros(n) => *n as u64,
                };
                if size != layer_bytes {
                    return Err(bad(format!("buffer {name} isn't a layer's size ({layer_bytes} bytes)")));
                }
                outputs.push(Output::Layer { buffer: at, layer });
            }
        }
    }
    let mut values = Vec::new();
    match args.get("values") {
        None | Some(Value::Null) => {}
        Some(Value::Object(given)) => {
            if given.len() > MOST_VALUES {
                return Err(bad(format!("at most {MOST_VALUES} values")));
            }
            for (key, value) in given {
                let value = value.as_f64().filter(|v| v.is_finite() && plain_name(key));
                let value = value.ok_or_else(|| bad("each value is a number under a plain name"))?;
                values.push((key.clone(), value as f32));
            }
            values.sort_by(|a, b| a.0.cmp(&b.0));
        }
        Some(_) => return Err(bad("`values` must be an object of numbers")),
    }
    Ok(Compute { code: code.to_owned(), items: items as u32, buffers, outputs, values })
}

/// The artwork's layers as a run reaches them, the app's.
pub trait Layers {
    /// The canvas's size in pixels.
    fn size(&self) -> (u32, u32);
    /// A layer's pixels, RGBA rows from the top; none if there is no such layer.
    fn read(&mut self, layer: u64) -> Option<Vec<u8>>;
    /// A layer's pixels set, as one step with the rest of the message's changes: whether it was.
    fn write(&mut self, layer: u64, rgba: &[u8]) -> bool;
}

/// The app's GPU, running a plugin's compute code.
pub trait ComputeRunner {
    /// Checks `code` against the template (given `keys`, the values' names) and runs `work` for
    /// each of `items` over `buffers`, `values` in the order of `keys`, banded and guarded: the
    /// buffers' bytes after, or why not (`bad_code` with the checker's words, `unsupported` on a
    /// GPU without compute, `too_slow` for a run cut or past its time, `spent` when an item's
    /// loops ran out of their budget, `failed`).
    fn run(
        &self,
        code: &str,
        keys: &[String],
        values: &[f32],
        buffers: Vec<Vec<u8>>,
        items: u32,
        canvas: (u32, u32),
    ) -> Result<Vec<Vec<u8>>, Refusal>;
}

/// `gpu.compute { … }` on `layers` with `runner`: the answer, or why not.
pub fn compute(args: &Value, layers: &mut dyn Layers, runner: &dyn ComputeRunner) -> Result<Value, Refusal> {
    let canvas = layers.size();
    let compute = read_compute(args, canvas)?;
    let mut buffers = Vec::with_capacity(compute.buffers.len());
    for buffer in &compute.buffers {
        buffers.push(match &buffer.source {
            Source::Data(data) => data.clone(),
            Source::Zeros(n) => vec![0; *n],
            Source::Layer(layer) => layers.read(*layer).ok_or_else(|| ("not_found", format!("no layer {layer}")))?,
        });
    }
    for output in &compute.outputs {
        if let Output::Layer { layer, .. } = output
            && layers.read(*layer).is_none()
        {
            return Err(("not_found", format!("no layer {layer}")));
        }
    }
    let keys: Vec<String> = compute.values.iter().map(|(key, _)| key.clone()).collect();
    let values: Vec<f32> = compute.values.iter().map(|(_, value)| *value).collect();
    let made = runner.run(&compute.code, &keys, &values, buffers, compute.items, canvas)?;
    if made.len() != compute.buffers.len() {
        return Err(("failed", "the GPU gave back other buffers than it was given".to_owned()));
    }
    let mut read = Map::new();
    let mut written = Vec::new();
    for output in &compute.outputs {
        match *output {
            Output::Read(at) => {
                let (Some(buffer), Some(bytes)) = (compute.buffers.get(at), made.get(at)) else {
                    return Err(("failed", "the GPU gave back other buffers than it was given".to_owned()));
                };
                read.insert(buffer.name.clone(), Value::String(base64_encode(bytes)));
            }
            Output::Layer { buffer, layer } => {
                let Some(bytes) = made.get(buffer) else {
                    return Err(("failed", "the GPU gave back other buffers than it was given".to_owned()));
                };
                if !layers.write(layer, bytes) {
                    return Err(("failed", format!("layer {layer} couldn't be written")));
                }
                written.push(layer);
            }
        }
    }
    Ok(json!({ "outputs": read, "written": written }))
}

#[cfg(test)]
mod tests;
