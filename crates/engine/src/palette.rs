//! Colour palettes and their files: a palette is a named row of up to 30 colour slots, kept as a
//! small JSON document (`{"v", "id", "name", "capacity", "colors": [...]}`), and the palettes the
//! picker lists are named by a library document (`{"v", "currentPalette", "palettes": [...]}`).
//!
//! Reading is lenient: a colour is read from `{"rgba": {"r", "g", "b", "a"}}` (parts 0..1) or
//! `{"hex": "#RRGGBB"}` (black when it doesn't read), a gradient (which this app doesn't show) by
//! its first colour, missing keys take their defaults, and keys we don't know are kept and written
//! back, as is every entry left unchanged. Writing gives every changed colour the `rgba` form.

use serde_json::{Map, Value, json};

use crate::colour::Rgba;
use crate::projfile::json::{array_at, get, i64_at, number, str_at};

/// How many colours a palette holds, and how many go in a row of the grid.
pub const CAPACITY: usize = 30;
pub const COLUMNS: usize = 10;

/// The file versions written.
const VERSION: i64 = 1;

/// A colour in a palette's slot, and what its entry held besides (kept for writing back).
#[derive(Clone, Debug, PartialEq)]
pub struct Swatch {
    pub colour: Rgba,
    /// The entry as read, written back unchanged while the colour stays the same (it may hold
    /// what this app doesn't show, such as a gradient).
    read: Option<(Value, u32)>,
}

impl Swatch {
    pub fn new(colour: Rgba) -> Swatch {
        Swatch { colour: colour.clamped(), read: None }
    }

    /// `0xRRGGBB`.
    pub fn rgb_hex(&self) -> u32 {
        self.colour.rgb_hex()
    }
}

/// A palette: its id, name, how many slots it has, and its slots in order (`None` is empty).
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub id: String,
    pub name: String,
    pub capacity: usize,
    pub slots: Vec<Option<Swatch>>,
    /// Keys of the file this app doesn't know, written back.
    pub extra: Map<String, Value>,
}

impl Palette {
    /// An empty palette of `CAPACITY` slots.
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Palette {
        Palette { id: id.into(), name: name.into(), capacity: CAPACITY, slots: Vec::new(), extra: Map::new() }
    }

    /// A palette holding `colours` (`0xRRGGBB`) from its first slot on.
    pub fn with_colours(id: impl Into<String>, name: impl Into<String>, colours: &[u32]) -> Palette {
        let mut p = Palette::new(id, name);
        p.slots = colours.iter().take(CAPACITY).map(|&c| Some(Swatch::new(Rgba::from_rgb_hex(c)))).collect();
        p
    }

    /// The colour in slot `i`, if it holds one.
    pub fn colour(&self, i: usize) -> Option<Rgba> {
        self.slots.get(i).and_then(|s| s.as_ref()).map(|s| s.colour)
    }

    /// Every slot, `capacity` of them, `0xRRGGBB` or empty.
    pub fn slot_colours(&self) -> Vec<Option<u32>> {
        (0..self.capacity).map(|i| self.colour(i).map(Rgba::rgb_hex)).collect()
    }

    /// Puts `colour` in slot `i` (within the capacity). Returns whether anything changed.
    pub fn set(&mut self, i: usize, colour: Rgba) -> bool {
        if i >= self.capacity {
            return false;
        }
        if self.colour(i).is_some_and(|c| c.rgb_hex() == colour.rgb_hex()) {
            return false;
        }
        if self.slots.len() <= i {
            self.slots.resize(i + 1, None);
        }
        if let Some(slot) = self.slots.get_mut(i) {
            *slot = Some(Swatch::new(colour));
        }
        true
    }

    /// Empties slot `i`. Returns whether it held a colour.
    pub fn clear(&mut self, i: usize) -> bool {
        let had = self.colour(i).is_some();
        if let Some(slot) = self.slots.get_mut(i) {
            *slot = None;
        }
        while self.slots.last().is_some_and(Option::is_none) {
            self.slots.pop();
        }
        had
    }

    /// Inserts `colour` at slot `i` (within the capacity): the colours from there on move along
    /// into the first empty slot after it, and what goes past the capacity drops off the end.
    pub fn insert(&mut self, i: usize, colour: Rgba) {
        let i = i.min(self.capacity.saturating_sub(1));
        if self.slots.len() < i {
            self.slots.resize(i, None);
        }
        if let Some(gap) = self.slots.iter().skip(i).position(Option::is_none) {
            self.slots.remove(i + gap);
        }
        self.slots.insert(i, Some(Swatch::new(colour)));
        self.slots.truncate(self.capacity);
        while self.slots.last().is_some_and(Option::is_none) {
            self.slots.pop();
        }
    }

    /// Moves the colour in slot `from` to slot `to`: `from` is emptied, then the colour inserted
    /// at `to`. Returns whether there was a colour to move.
    pub fn move_slot(&mut self, from: usize, to: usize) -> bool {
        let Some(colour) = self.colour(from) else { return false };
        if from == to {
            return false;
        }
        self.clear(from);
        self.insert(to, colour);
        true
    }

    /// Puts `colour` first, taking it out first if it was there (the same at 8 bits a part), and
    /// drops what goes past the capacity: the recent colours' way.
    pub fn push_front(&mut self, colour: Rgba) {
        let hex = colour.rgb_hex();
        self.slots.retain(|s| s.as_ref().is_some_and(|s| s.rgb_hex() != hex));
        self.slots.insert(0, Some(Swatch::new(colour)));
        self.slots.truncate(self.capacity);
    }

    /// The colours held, in order, empty slots left out.
    pub fn colours(&self) -> Vec<Rgba> {
        self.slots.iter().flatten().map(|s| s.colour).collect()
    }
}

/// `0xRRGGBB` from `#RRGGBB` (or `RRGGBB`, any case, spaces round it allowed; `#RGB` doubles
/// each digit). Anything else is not a colour.
pub fn parse_hex(text: &str) -> Option<u32> {
    let t = text.trim();
    let t = t.strip_prefix('#').unwrap_or(t);
    if !t.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match t.len() {
        6 => u32::from_str_radix(t, 16).ok(),
        3 => {
            let v = u32::from_str_radix(t, 16).ok()?;
            let (r, g, b) = ((v >> 8) & 0xF, (v >> 4) & 0xF, v & 0xF);
            Some(((r * 0x11) << 16) | ((g * 0x11) << 8) | (b * 0x11))
        }
        _ => None,
    }
}

/// `#RRGGBB`, upper case.
pub fn hex_text(rgb: u32) -> String {
    format!("#{:06X}", rgb & 0xFF_FFFF)
}

/// A colour entry's colour: its `rgba` parts, else its `hex`.
fn read_colour(entry: &Value) -> Option<Rgba> {
    if let Some(c) = get(entry, "rgba") {
        return parts(c);
    }
    if let Some(hex) = get(entry, "hex") {
        // a hexadecimal colour that doesn't read is black
        return Some(hex.as_str().and_then(parse_hex).map_or(Rgba::BLACK, Rgba::from_rgb_hex));
    }
    // a gradient (not shown here): its first colour stands for it
    get(entry, "gradient").and_then(first_parts)
}

/// A colour from `{"r", "g", "b", "a"}` (parts 0..1, alpha 1 when missing).
fn parts(c: &Value) -> Option<Rgba> {
    let part = |k: &str| get(c, k).and_then(number);
    let (r, g, b) = (part("r")?, part("g")?, part("b")?);
    let a = part("a").unwrap_or(1.0);
    Some(Rgba::new(r as f32, g as f32, b as f32, a as f32).clamped())
}

/// The first colour of parts anywhere in `v`, depth first.
fn first_parts(v: &Value) -> Option<Rgba> {
    match v {
        Value::Object(m) => parts(v).or_else(|| m.values().find_map(first_parts)),
        Value::Array(a) => a.iter().find_map(first_parts),
        _ => None,
    }
}

/// A palette from its file's JSON; `None` if it isn't a palette at all.
pub fn read(v: &Value) -> Option<Palette> {
    let obj = v.as_object()?;
    let colours = get(v, "colors")?.as_array()?;
    let capacity =
        i64_at(v, "capacity").and_then(|c| usize::try_from(c).ok()).filter(|c| *c > 0).unwrap_or(CAPACITY).min(1000);
    let mut slots: Vec<Option<Swatch>> = colours
        .iter()
        .take(capacity)
        .map(|entry| {
            let colour = read_colour(entry)?;
            Some(Swatch { colour, read: Some((entry.clone(), colour.rgb_hex())) })
        })
        .collect();
    while slots.last().is_some_and(Option::is_none) {
        slots.pop();
    }
    let known = |k: &str| matches!(k, "v" | "id" | "name" | "capacity" | "colors");
    Some(Palette {
        id: str_at(v, "id").unwrap_or_default().to_owned(),
        name: str_at(v, "name").unwrap_or_default().to_owned(),
        capacity,
        slots,
        extra: obj.iter().filter(|(k, _)| !known(k)).map(|(k, v)| (k.clone(), v.clone())).collect(),
    })
}

/// A part as the file writes it: at most six decimals, whole numbers without a fraction.
fn part(x: f32) -> Value {
    let x = f64::from(x.clamp(0.0, 1.0));
    let rounded = (x * 1_000_000.0).round() / 1_000_000.0;
    if rounded.fract() == 0.0 { json!(rounded as i64) } else { json!(rounded) }
}

/// A slot's entry: the one read if its colour is unchanged, else the colour's `rgba` form; an
/// empty slot between colours is null.
fn write_entry(slot: Option<&Swatch>) -> Value {
    match slot {
        Some(Swatch { read: Some((entry, hex)), colour }) if *hex == colour.rgb_hex() => entry.clone(),
        Some(s) => json!({
            "rgba": {"r": part(s.colour.r), "g": part(s.colour.g), "b": part(s.colour.b), "a": part(s.colour.a)},
            "gradient": Value::Null,
        }),
        None => Value::Null,
    }
}

/// A palette's file JSON.
pub fn write(p: &Palette) -> Value {
    let mut m = Map::new();
    m.insert("v".into(), json!(VERSION));
    m.insert("id".into(), json!(p.id));
    m.insert("name".into(), json!(p.name));
    m.insert("capacity".into(), json!(p.capacity));
    m.insert("colors".into(), Value::Array(p.slots.iter().map(|s| write_entry(s.as_ref())).collect()));
    for (k, v) in &p.extra {
        m.entry(k.clone()).or_insert_with(|| v.clone());
    }
    Value::Object(m)
}

/// The library document: the palettes' ids in order, the current one's, and keys kept.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LibraryFile {
    pub palettes: Vec<String>,
    pub current: Option<String>,
    pub extra: Map<String, Value>,
}

pub fn read_library(v: &Value) -> Option<LibraryFile> {
    let obj = v.as_object()?;
    let known = |k: &str| matches!(k, "v" | "currentPalette" | "palettes");
    Some(LibraryFile {
        palettes: array_at(v, "palettes").iter().filter_map(|p| p.as_str().map(str::to_owned)).collect(),
        current: str_at(v, "currentPalette").map(str::to_owned),
        extra: obj.iter().filter(|(k, _)| !known(k)).map(|(k, v)| (k.clone(), v.clone())).collect(),
    })
}

pub fn write_library(l: &LibraryFile) -> Value {
    let mut m = Map::new();
    m.insert("v".into(), json!(VERSION));
    m.insert("currentPalette".into(), l.current.as_ref().map_or(Value::Null, |c| json!(c)));
    m.insert("palettes".into(), json!(l.palettes));
    for (k, v) in &l.extra {
        m.entry(k.clone()).or_insert_with(|| v.clone());
    }
    Value::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_read_from_either_form_and_written_as_parts() {
        let v = json!({
            "v": 1, "id": "p", "name": "Mine", "capacity": 30,
            "colors": [
                {"hex": "#FF8000"},
                {"rgba": {"r": 0, "g": 0.5, "b": 1, "a": 1}, "gradient": null},
                {"rgba": null, "gradient": null},
                {"rgba": {"r": 1, "g": 1, "b": 1}}
            ]
        });
        let p = read(&v).unwrap();
        assert_eq!((p.id.as_str(), p.name.as_str(), p.capacity), ("p", "Mine", 30));
        assert_eq!(p.slot_colours()[..4], [Some(0xFF8000), Some(0x0080FF), None, Some(0xFFFFFF)]);
        assert_eq!(p.slot_colours().len(), 30);
        // unchanged entries go back as read; a changed one in the rgba form
        let mut q = p.clone();
        q.set(0, Rgba::from_rgb_hex(0x000000));
        let w = write(&q);
        assert_eq!(w["colors"][0], json!({"rgba": {"r": 0, "g": 0, "b": 0, "a": 1}, "gradient": null}));
        assert_eq!(w["colors"][1], v["colors"][1]);
        assert_eq!(w["colors"][2], Value::Null);
        assert_eq!(read(&w).unwrap().slot_colours(), q.slot_colours());
    }

    #[test]
    fn reading_is_lenient_and_keeps_unknown_keys() {
        assert!(read(&json!([1, 2])).is_none());
        assert!(read(&json!({"name": "x"})).is_none());
        let p = read(&json!({"colors": [{"hex": "nope"}, {"hex": "abc"}, 7], "tag": {"a": 1}})).unwrap();
        assert_eq!((p.capacity, p.name.as_str()), (CAPACITY, ""));
        assert_eq!(p.slot_colours()[..3], [Some(0x000000), Some(0xAABBCC), None]);
        let w = write(&p);
        assert_eq!(w["tag"], json!({"a": 1}));
        assert_eq!(w["v"], json!(1));
        // more colours than room: the first ones kept
        let many: Vec<Value> = (0..40).map(|i| json!({"hex": format!("#0000{i:02X}")})).collect();
        let p = read(&json!({"capacity": 30, "colors": many})).unwrap();
        assert_eq!(p.slots.len(), 30);
        // a gradient entry goes back untouched while unchanged, shown by its first colour
        let g = json!({"rgba": null, "gradient": {"stops": [{"c": {"r": 0, "g": 0, "b": 1}, "l": 0}]}});
        let p = read(&json!({"colors": [g.clone(), {"rgba": null, "gradient": null}]})).unwrap();
        assert_eq!(p.slot_colours()[..2], [Some(0x0000FF), None]);
        assert_eq!(write(&p)["colors"][0], g);
    }

    #[test]
    fn slots_set_clear_and_take_recent_colours_to_the_front() {
        let mut p = Palette::new("r", "Recent");
        assert!(p.set(4, Rgba::WHITE));
        assert!(!p.set(4, Rgba::WHITE));
        assert!(!p.set(30, Rgba::WHITE));
        assert_eq!(p.slots.len(), 5);
        assert!(p.clear(4));
        assert!(p.slots.is_empty());
        for c in [0xFF0000, 0x00FF00, 0x0000FF, 0xFF0000] {
            p.push_front(Rgba::from_rgb_hex(c));
        }
        assert_eq!(p.colours().iter().map(|c| c.rgb_hex()).collect::<Vec<_>>(), [0xFF0000, 0x0000FF, 0x00FF00]);
        for i in 0..40 {
            p.push_front(Rgba::from_rgb_hex(i));
        }
        assert_eq!(p.slots.len(), CAPACITY);
        assert_eq!(p.colour(0).map(Rgba::rgb_hex), Some(39));
    }

    #[test]
    fn inserting_moves_colours_along_to_the_next_gap_and_moving_reorders() {
        let hex = |p: &Palette| p.slot_colours().into_iter().take(6).collect::<Vec<_>>();
        let mut p = Palette::with_colours("p", "P", &[1, 2, 3]);
        p.clear(1);
        p.slots.push(Some(Swatch::new(Rgba::from_rgb_hex(4))));
        // 1, _, 3, 4: inserting at 0 fills the gap after it
        p.insert(0, Rgba::from_rgb_hex(9));
        assert_eq!(hex(&p), [Some(9), Some(1), Some(3), Some(4), None, None]);
        // past the end: padded with empty slots
        p.insert(5, Rgba::from_rgb_hex(7));
        assert_eq!(hex(&p), [Some(9), Some(1), Some(3), Some(4), None, Some(7)]);
        // a full palette drops its last colour
        let mut full = Palette::with_colours("f", "F", &(0..30).collect::<Vec<_>>());
        full.insert(0, Rgba::from_rgb_hex(0xFF));
        assert_eq!((full.colour(0).map(Rgba::rgb_hex), full.colour(29).map(Rgba::rgb_hex)), (Some(0xFF), Some(28)));
        // moving: 9 to slot 3
        assert!(p.move_slot(0, 3));
        assert_eq!(hex(&p), [None, Some(1), Some(3), Some(9), Some(4), Some(7)]);
        assert!(!p.move_slot(0, 2));
    }

    #[test]
    fn hex_text_parses_leniently() {
        assert_eq!(parse_hex("#00ff7F"), Some(0x00FF7F));
        assert_eq!(parse_hex(" 123456 "), Some(0x123456));
        assert_eq!(parse_hex("#fff"), Some(0xFFFFFF));
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("#12345G"), None);
        assert_eq!(parse_hex("+12345"), None);
        assert_eq!(parse_hex(""), None);
        assert_eq!(hex_text(0x0A0B0C), "#0A0B0C");
    }

    #[test]
    fn the_library_keeps_order_current_and_unknown_keys() {
        let v = json!({"v": 1, "currentPalette": "b", "palettes": ["a", "b", 3], "more": true});
        let l = read_library(&v).unwrap();
        assert_eq!(l.palettes, ["a", "b"]);
        assert_eq!(l.current.as_deref(), Some("b"));
        let w = write_library(&l);
        assert_eq!(w["more"], json!(true));
        assert_eq!(read_library(&w).unwrap(), l);
        assert!(read_library(&json!("x")).is_none());
    }
}
