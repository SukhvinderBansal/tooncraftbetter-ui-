use std::cell::RefCell;
use std::collections::HashMap;

use super::*;

/// A canvas of 4 × 2 with layers by id.
struct Canvas {
    layers: HashMap<u64, Vec<u8>>,
    written: Vec<u64>,
}

impl Canvas {
    fn new() -> Canvas {
        let mut layers = HashMap::new();
        layers.insert(1, (0..32).collect());
        Canvas { layers, written: Vec::new() }
    }
}

impl Layers for Canvas {
    fn size(&self) -> (u32, u32) {
        (4, 2)
    }
    fn read(&mut self, layer: u64) -> Option<Vec<u8>> {
        self.layers.get(&layer).cloned()
    }
    fn write(&mut self, layer: u64, rgba: &[u8]) -> bool {
        self.written.push(layer);
        self.layers.insert(layer, rgba.to_vec()).is_some()
    }
}

/// What a run was handed: its values' keys and values, its items and the canvas's size.
type Handed = (Vec<String>, Vec<f32>, u32, (u32, u32));

/// Runs "work" as each word of every buffer plus one, recording what it was handed.
#[derive(Default)]
struct PlusOne {
    handed: RefCell<Vec<Handed>>,
}

impl ComputeRunner for PlusOne {
    fn run(
        &self,
        code: &str,
        keys: &[String],
        values: &[f32],
        buffers: Vec<Vec<u8>>,
        items: u32,
        canvas: (u32, u32),
    ) -> Result<Vec<Vec<u8>>, Refusal> {
        if code.contains("loop {}") {
            return Err(("bad_code", "it never ends".to_owned()));
        }
        self.handed.borrow_mut().push((keys.to_vec(), values.to_vec(), items, canvas));
        Ok(buffers.into_iter().map(|b| b.iter().map(|x| x.wrapping_add(1)).collect()).collect())
    }
}

#[test]
fn buffers_go_in_and_come_back_as_base64_values_in_order_of_their_names() {
    let mut canvas = Canvas::new();
    let runner = PlusOne::default();
    let args = json!({
        "code": "fn work(i: u32) {}",
        "items": 2,
        "buffers": [{ "name": "src", "data": base64_encode(&[1, 2, 3, 4]) }, { "name": "out", "size": 8 }],
        "outputs": [{ "buffer": "out" }, { "buffer": "src" }],
        "values": { "strength": 0.5, "amount": 2 },
    });
    let answer = compute(&args, &mut canvas, &runner).unwrap();
    assert_eq!(answer["outputs"]["src"], base64_encode(&[2, 3, 4, 5]));
    assert_eq!(answer["outputs"]["out"], base64_encode(&[1; 8]));
    let handed = runner.handed.borrow();
    assert_eq!(handed[0], (vec!["amount".to_owned(), "strength".to_owned()], vec![2.0, 0.5], 2, (4, 2)));
}

#[test]
fn a_layer_goes_in_as_words_and_an_output_writes_another() {
    let mut canvas = Canvas::new();
    canvas.layers.insert(2, vec![0; 32]);
    let args = json!({
        "code": "fn work(i: u32) {}",
        "items": 8,
        "buffers": [{ "name": "src", "layer": 1 }],
        "outputs": [{ "buffer": "src", "layer": 2 }],
    });
    let answer = compute(&args, &mut canvas, &PlusOne::default()).unwrap();
    assert_eq!(answer["written"], json!([2]));
    assert_eq!(canvas.layers[&2], (1..33).collect::<Vec<u8>>());
    assert_eq!(canvas.layers[&1], (0..32).collect::<Vec<u8>>(), "the layer read stays");
}

#[test]
fn what_isn_t_there_or_doesn_t_fit_is_refused_before_anything_runs() {
    let runner = PlusOne::default();
    let run = |args: Value| compute(&args, &mut Canvas::new(), &runner).map(|_| ()).unwrap_err().0;
    let one = |buffer: Value| json!({ "code": "", "items": 1, "buffers": [buffer], "outputs": [] });
    assert_eq!(run(one(json!({ "name": "a", "layer": 9 }))), "not_found");
    assert_eq!(run(one(json!({ "name": "a", "size": 6 }))), "bad_arguments");
    assert_eq!(run(one(json!({ "name": "a", "size": 0 }))), "bad_arguments");
    assert_eq!(run(one(json!({ "name": "A", "size": 4 }))), "bad_arguments");
    assert_eq!(run(one(json!({ "name": "a", "size": 4, "data": "AAAA" }))), "bad_arguments");
    assert_eq!(run(one(json!({ "name": "a", "data": "not base64!" }))), "bad_arguments");
    assert_eq!(run(one(json!({ "name": "a", "size": MOST_BUFFER + 4 }))), "too_big");
    let three = json!({ "code": "", "items": 1, "outputs": [], "buffers": [
        { "name": "a", "size": MOST_BUFFER }, { "name": "b", "size": MOST_BUFFER }, { "name": "c", "size": 4 }] });
    assert_eq!(run(three), "too_big");
    let four: Vec<Value> = (0..4).map(|i| json!({ "name": format!("b{i}"), "size": 4 })).collect();
    assert_eq!(run(json!({ "code": "", "items": 1, "buffers": four, "outputs": [] })), "bad_arguments");
    let items = |n: u64| json!({ "code": "", "items": n, "buffers": [{ "name": "a", "size": 4 }], "outputs": [] });
    assert_eq!(run(items(0)), "too_big");
    assert_eq!(run(items(MOST_ITEMS + 1)), "too_big");
    let long = json!({ "code": "x".repeat(MOST_CODE + 1), "items": 1, "buffers": [{ "name": "a", "size": 4 }], "outputs": [] });
    assert_eq!(run(long), "too_big");
    // an output to a layer must be a layer's size, and the layer there
    let wrong = json!({ "code": "", "items": 1, "buffers": [{ "name": "a", "size": 4 }],
        "outputs": [{ "buffer": "a", "layer": 1 }] });
    assert_eq!(run(wrong), "bad_arguments");
    let gone = json!({ "code": "", "items": 1, "buffers": [{ "name": "a", "size": 32 }],
        "outputs": [{ "buffer": "a", "layer": 7 }] });
    assert_eq!(run(gone), "not_found");
    let values = json!({ "code": "", "items": 1, "buffers": [{ "name": "a", "size": 4 }], "outputs": [],
        "values": { "Bad": 1 } });
    assert_eq!(run(values), "bad_arguments");
    assert!(runner.handed.borrow().is_empty(), "nothing ran");
    // the runner's own refusal comes back as it is, and nothing is written
    let mut canvas = Canvas::new();
    let looping = json!({ "code": "loop {}", "items": 1, "buffers": [{ "name": "a", "layer": 1 }],
        "outputs": [{ "buffer": "a", "layer": 1 }] });
    assert_eq!(compute(&looping, &mut canvas, &runner).unwrap_err().0, "bad_code");
    assert!(canvas.written.is_empty());
}
