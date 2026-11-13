//! Reading brush files of the common image editors' kind (`.abr`, versions 6, 7 and 10 with
//! subversion 1 or 2): their sampled brush tips (8-bit or 16-bit grey, raw or run-length packed)
//! and the brush presets' descriptor (names, tip size, spacing, angle, flips, hardness), turned
//! into our brushes, each sampled tip a shape picture of its own. Written from the format's
//! public description; everything read is bounds-checked, and what can't be read is skipped.

use std::collections::HashMap;

use super::{BrushSettings, ROUND_SHAPE, Setting};

/// Why a file couldn't be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AbrError {
    /// Not a brush file of this kind (or too short to be one).
    NotAbr,
    /// One of the old versions (1 and 2), or one this reader doesn't know.
    Unsupported { version: u16, subversion: u16 },
    /// A file of the right kind holding no brushes.
    NoBrushes,
}

/// A sampled tip: its id in the file and its grey values (white = paint).
#[derive(Clone, Debug, PartialEq)]
pub struct Tip {
    pub id: String,
    pub width: usize,
    pub height: usize,
    pub grey: Vec<u8>,
}

/// A brush preset as the descriptor tells it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Preset {
    pub name: String,
    /// The sampled tip's id, none for a computed (round) tip.
    pub tip: Option<String>,
    /// Pixels.
    pub diameter: Option<f64>,
    /// Percent of the tip's size.
    pub spacing: Option<f64>,
    /// Degrees.
    pub angle: Option<f64>,
    /// Percent.
    pub roundness: Option<f64>,
    pub hardness: Option<f64>,
    pub flip_x: bool,
    pub flip_y: bool,
}

/// What a file holds: its tips in file order and its presets (none when it has no descriptor:
/// then each tip is a brush).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Abr {
    pub tips: Vec<Tip>,
    pub presets: Vec<Preset>,
}

/// A big-endian reader that never reads past its end.
struct Bytes<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Bytes<'a> {
    fn new(data: &'a [u8]) -> Bytes<'a> {
        Bytes { data, at: 0 }
    }

    fn left(&self) -> usize {
        self.data.len().saturating_sub(self.at)
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let s = self.data.get(self.at..end)?;
        self.at = end;
        Some(s)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1)?.first().copied()
    }

    fn u16(&mut self) -> Option<u16> {
        let b = self.take(2)?;
        Some(u16::from_be_bytes([*b.first()?, *b.get(1)?]))
    }

    fn u32(&mut self) -> Option<u32> {
        let b = self.take(4)?;
        Some(u32::from_be_bytes([*b.first()?, *b.get(1)?, *b.get(2)?, *b.get(3)?]))
    }

    fn i32(&mut self) -> Option<i32> {
        self.u32().map(|v| v as i32)
    }

    fn f64(&mut self) -> Option<f64> {
        let b = self.take(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Some(f64::from_be_bytes(a))
    }

    fn code(&mut self) -> Option<[u8; 4]> {
        let b = self.take(4)?;
        let mut a = [0u8; 4];
        a.copy_from_slice(b);
        Some(a)
    }
}

/// The largest tip side read (larger ones are skipped).
const MAX_TIP: usize = 8192;
/// How deep descriptors may nest.
const MAX_DEPTH: u32 = 16;

/// Reads a brush file.
pub fn read(bytes: &[u8]) -> Result<Abr, AbrError> {
    let mut r = Bytes::new(bytes);
    if bytes.len() < 0x15 {
        return Err(AbrError::NotAbr);
    }
    let version = r.u16().ok_or(AbrError::NotAbr)?;
    let subversion = r.u16().ok_or(AbrError::NotAbr)?;
    if !matches!(version, 6 | 7 | 10) || !matches!(subversion, 1 | 2) {
        return Err(if version <= 10 { AbrError::Unsupported { version, subversion } } else { AbrError::NotAbr });
    }
    let mut abr = Abr::default();
    let mut saw_section = false;
    while r.left() >= 12 {
        // sections may be padded to an even length
        if r.data.get(r.at..r.at + 4) != Some(b"8BIM") {
            if r.data.get(r.at + 1..r.at + 5) == Some(b"8BIM") {
                r.at += 1;
            } else {
                break;
            }
        }
        r.at += 4;
        let (Some(key), Some(len)) = (r.code(), r.u32()) else { break };
        let Some(data) = r.take(len as usize) else { break };
        saw_section = true;
        match &key {
            b"samp" => abr.tips = tips(data, subversion),
            b"desc" => abr.presets = presets(data),
            _ => {}
        }
    }
    if !saw_section {
        return Err(AbrError::NotAbr);
    }
    if abr.tips.is_empty() && abr.presets.is_empty() {
        return Err(AbrError::NoBrushes);
    }
    Ok(abr)
}

/// The sampled tips of a `samp` section.
fn tips(data: &[u8], subversion: u16) -> Vec<Tip> {
    let mut out = Vec::new();
    let mut r = Bytes::new(data);
    while r.left() >= 4 {
        let Some(size) = r.u32() else { break };
        let start = r.at;
        // each entry is padded to four bytes
        let next = start.saturating_add((size as usize).div_ceil(4) * 4);
        if let Some(tip) = r.data.get(start..start.saturating_add(size as usize)).and_then(|e| tip(e, subversion)) {
            out.push(tip);
        }
        if next <= r.at || next > data.len() {
            break;
        }
        r.at = next;
    }
    out
}

/// One sampled tip's entry: its id (a short string), a header we pass over, the tip's bounds,
/// depth and packing, then its values.
fn tip(entry: &[u8], subversion: u16) -> Option<Tip> {
    let mut r = Bytes::new(entry);
    let n = usize::from(r.u8()?);
    let id = String::from_utf8_lossy(r.take(n)?).into_owned();
    let skip = if subversion == 1 { 10 } else { 264 };
    r.take(skip)?;
    let (top, left, bottom, right) = (r.i32()?, r.i32()?, r.i32()?, r.i32()?);
    let depth = r.u16()?;
    let packed = r.u8()? == 1;
    let width = usize::try_from(right.checked_sub(left)?).ok()?;
    let height = usize::try_from(bottom.checked_sub(top)?).ok()?;
    if width == 0 || height == 0 || width > MAX_TIP || height > MAX_TIP || !matches!(depth, 8 | 16) {
        return None;
    }
    let bytes_per = usize::from(depth / 8);
    let row = width * bytes_per;
    let raw = if packed {
        let mut counts = Vec::with_capacity(height);
        for _ in 0..height {
            counts.push(usize::from(r.u16()?));
        }
        let mut out = Vec::with_capacity(row * height);
        for c in counts {
            let line = unpack_bits(r.take(c)?, row);
            out.extend_from_slice(&line);
        }
        out
    } else {
        r.take(row * height)?.to_vec()
    };
    if raw.len() < row * height {
        return None;
    }
    let grey = if bytes_per == 2 { raw.as_chunks::<2>().0.iter().map(|p| p[0]).collect() } else { raw };
    Some(Tip { id, width, height, grey })
}

/// A run-length packed line (a count byte: n < 128 copies the next n + 1 bytes, n > 128 repeats
/// the next byte 257 - n times, 128 is nothing), made exactly `len` long.
fn unpack_bits(data: &[u8], len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let mut r = Bytes::new(data);
    while out.len() < len {
        let Some(n) = r.u8() else { break };
        match n {
            0..=127 => match r.take(usize::from(n) + 1) {
                Some(run) => out.extend_from_slice(run),
                None => break,
            },
            128 => {}
            _ => match r.u8() {
                Some(v) => out.extend(std::iter::repeat_n(v, 257 - usize::from(n))),
                None => break,
            },
        }
    }
    out.resize(len, 0);
    out
}

/// A value of the descriptor.
#[derive(Clone, Debug, PartialEq)]
enum Value {
    Object(Vec<(String, Value)>),
    List(Vec<Value>),
    Number(f64),
    Text(String),
    Bool(bool),
    Other,
}

impl Value {
    fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Object(items) => items.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn number(&self, key: &str) -> Option<f64> {
        match self.get(key)? {
            Value::Number(v) if v.is_finite() => Some(*v),
            _ => None,
        }
    }

    fn text(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Value::Text(t) => Some(t),
            _ => None,
        }
    }

    fn flag(&self, key: &str) -> bool {
        matches!(self.get(key), Some(Value::Bool(true)))
    }
}

/// The presets of a `desc` section: the descriptor's `Brsh` list, each with its name and tip.
fn presets(data: &[u8]) -> Vec<Preset> {
    let mut r = Bytes::new(data);
    // the descriptor's version
    if r.u32().is_none() {
        return Vec::new();
    }
    let Some(root) = object(&mut r, 0) else { return Vec::new() };
    let Some(Value::List(list)) = root.get("Brsh") else { return Vec::new() };
    list.iter()
        .filter_map(|p| {
            let tip = p.get("Brsh")?;
            Some(Preset {
                name: p.text("Nm  ").unwrap_or_default().trim_end_matches('\0').to_owned(),
                tip: tip.text("sampledData").map(str::to_owned),
                diameter: tip.number("Dmtr"),
                spacing: tip.number("Spcn"),
                angle: tip.number("Angl"),
                roundness: tip.number("Rndn"),
                hardness: tip.number("Hrdn"),
                flip_x: tip.flag("flipX"),
                flip_y: tip.flag("flipY"),
            })
        })
        .collect()
}

/// A text of 16-bit code units: a count, then the units.
fn unicode(r: &mut Bytes) -> Option<String> {
    let n = r.u32()? as usize;
    if n > r.left() / 2 {
        return None;
    }
    let units: Vec<u16> = (0..n).map(|_| r.u16()).collect::<Option<_>>()?;
    // texts often end with a nul
    Some(String::from_utf16_lossy(&units).trim_end_matches(' ').to_owned())
}

/// A key: a length and its letters, or (length 0) four letters.
fn key(r: &mut Bytes) -> Option<String> {
    let n = r.u32()? as usize;
    let b = r.take(if n == 0 { 4 } else { n })?;
    Some(String::from_utf8_lossy(b).into_owned())
}

fn object(r: &mut Bytes, depth: u32) -> Option<Value> {
    if depth > MAX_DEPTH {
        return None;
    }
    unicode(r)?;
    key(r)?;
    let n = r.u32()? as usize;
    let mut items = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        let k = key(r)?;
        let v = value(r, depth)?;
        items.push((k, v));
    }
    Some(Value::Object(items))
}

fn value(r: &mut Bytes, depth: u32) -> Option<Value> {
    let kind = r.code()?;
    Some(match &kind {
        b"Objc" | b"GlbO" => object(r, depth + 1)?,
        b"VlLs" => {
            let n = r.u32()? as usize;
            let mut items = Vec::with_capacity(n.min(256));
            for _ in 0..n {
                items.push(value(r, depth + 1)?);
            }
            Value::List(items)
        }
        b"doub" => Value::Number(r.f64()?),
        b"UntF" => {
            r.code()?;
            Value::Number(r.f64()?)
        }
        b"UnFl" => {
            r.code()?;
            let n = r.u32()? as usize;
            let first = if n > 0 { Some(r.f64()?) } else { None };
            r.take(n.saturating_sub(1).checked_mul(8)?)?;
            first.map_or(Value::Other, Value::Number)
        }
        b"TEXT" => Value::Text(unicode(r)?),
        b"enum" => {
            key(r)?;
            Value::Text(key(r)?)
        }
        b"long" => Value::Number(f64::from(r.i32()?)),
        b"comp" => {
            let hi = r.u32()?;
            let lo = r.u32()?;
            Value::Number(((u64::from(hi) << 32) | u64::from(lo)) as f64)
        }
        b"bool" => Value::Bool(r.u8()? != 0),
        b"type" | b"GlbC" => {
            unicode(r)?;
            key(r)?;
            Value::Other
        }
        b"alis" | b"tdta" => {
            let n = r.u32()? as usize;
            r.take(n)?;
            Value::Other
        }
        // anything else can't be passed over safely: the descriptor stops here
        _ => return None,
    })
}

/// What an import makes: the collection's brushes and the shape pictures their tips became (an
/// id, a name, the grey values of a square picture and its side).
#[derive(Clone, Debug, PartialEq)]
pub struct Imported {
    pub brushes: Vec<BrushSettings>,
    pub shapes: Vec<(String, String, usize, Vec<u8>)>,
}

/// Our brushes for what a file holds: each preset (or, without presets, each tip) a new brush
/// with the tip as its shape (a computed tip keeps the round shape), its size, spacing, angle,
/// flips and (a computed tip's) hardness. `new_id` gives each brush and picture an id.
pub fn brushes(abr: &Abr, mut new_id: impl FnMut() -> String) -> Imported {
    let mut shapes: Vec<(String, String, usize, Vec<u8>)> = Vec::new();
    let mut shape_of: HashMap<String, String> = HashMap::new();
    let mut brushes = Vec::new();
    let presets: Vec<Preset> = if abr.presets.is_empty() {
        abr.tips.iter().map(|t| Preset { tip: Some(t.id.clone()), ..Preset::default() }).collect()
    } else {
        abr.presets.clone()
    };
    for (k, p) in presets.iter().enumerate() {
        let name = if p.name.trim().is_empty() { format!("Brush {}", k + 1) } else { p.name.trim().to_owned() };
        let mut b = BrushSettings::new_brush();
        b.id = new_id();
        b.name = name.clone();
        let tip = p.tip.as_ref().and_then(|id| abr.tips.iter().find(|t| &t.id == id));
        match tip {
            Some(t) => {
                let known = shape_of.get(&t.id).cloned();
                let id = known.or_else(|| {
                    let (side, grey) = super::textures::squared(t.width, t.height, &t.grey)?;
                    let id = format!("tooncraft.texture.shape.imported.{}", new_id());
                    shapes.push((id.clone(), name.clone(), side, grey));
                    shape_of.insert(t.id.clone(), id.clone());
                    Some(id)
                });
                if let Some(id) = id {
                    b.shape = id;
                }
            }
            None => {
                // a sampled tip the file doesn't hold: leave it out
                if p.tip.is_some() {
                    continue;
                }
                b.shape = ROUND_SHAPE.to_owned();
                if let Some(h) = p.hardness {
                    Setting::FallOff.set(&mut b, (1.0 - h / 100.0) as f32);
                }
            }
        }
        let diameter = p.diameter.or_else(|| tip.map(|t| t.width.max(t.height) as f64));
        if let Some(d) = diameter.filter(|d| *d > 0.0) {
            Setting::MaxSize.set(&mut b, d as f32);
            Setting::DefaultSize.set(&mut b, 1.0);
        }
        if let Some(s) = p.spacing {
            Setting::Spacing.set(&mut b, (s / 100.0) as f32);
        }
        if let Some(a) = p.angle {
            Setting::BaseRotation.set(&mut b, (a as f32).to_radians().rem_euclid(std::f32::consts::TAU));
        }
        b.shape_flip_x = p.flip_x;
        b.shape_flip_y = p.flip_y;
        brushes.push(b);
    }
    Imported { brushes, shapes }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn be16(v: u16) -> [u8; 2] {
        v.to_be_bytes()
    }

    fn be32(v: u32) -> [u8; 4] {
        v.to_be_bytes()
    }

    /// One sampled tip's entry, subversion 2, its values run-length packed when `packed`.
    fn tip_entry(id: &str, w: u32, h: u32, value: u8, packed: bool) -> Vec<u8> {
        let mut e = vec![id.len() as u8];
        e.extend_from_slice(id.as_bytes());
        e.extend(std::iter::repeat_n(0u8, 264));
        for v in [0u32, 0, h, w] {
            e.extend_from_slice(&be32(v));
        }
        e.extend_from_slice(&be16(8));
        e.push(u8::from(packed));
        if packed {
            // each row: one repeat run of `w` values
            let run = [(257 - w) as u8, value];
            for _ in 0..h {
                e.extend_from_slice(&be16(2));
            }
            for _ in 0..h {
                e.extend_from_slice(&run);
            }
        } else {
            e.extend(std::iter::repeat_n(value, (w * h) as usize));
        }
        let mut out = be32(e.len() as u32).to_vec();
        out.extend_from_slice(&e);
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
        out
    }

    fn section(key: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut s = b"8BIM".to_vec();
        s.extend_from_slice(key);
        s.extend_from_slice(&be32(data.len() as u32));
        s.extend_from_slice(data);
        s
    }

    fn text(t: &str) -> Vec<u8> {
        let units: Vec<u16> = t.encode_utf16().collect();
        let mut out = be32(units.len() as u32).to_vec();
        for u in units {
            out.extend_from_slice(&be16(u));
        }
        out
    }

    fn code_key(k: &str) -> Vec<u8> {
        let mut out = be32(0).to_vec();
        out.extend_from_slice(k.as_bytes());
        out
    }

    fn long_key(k: &str) -> Vec<u8> {
        let mut out = be32(k.len() as u32).to_vec();
        out.extend_from_slice(k.as_bytes());
        out
    }

    fn unit_float(unit: &str, v: f64) -> Vec<u8> {
        let mut out = b"UntF".to_vec();
        out.extend_from_slice(unit.as_bytes());
        out.extend_from_slice(&v.to_be_bytes());
        out
    }

    /// A descriptor with one preset named `name` over tip `tip`.
    fn desc(name: &str, tip: &str) -> Vec<u8> {
        let mut tipobj = b"Objc".to_vec();
        tipobj.extend(text(""));
        tipobj.extend(long_key("sampledBrush"));
        tipobj.extend_from_slice(&be32(5));
        tipobj.extend(code_key("Dmtr"));
        tipobj.extend(unit_float("#Pxl", 120.0));
        tipobj.extend(code_key("Spcn"));
        tipobj.extend(unit_float("#Prc", 25.0));
        tipobj.extend(code_key("Angl"));
        tipobj.extend(unit_float("#Ang", 90.0));
        tipobj.extend(long_key("flipX"));
        tipobj.extend_from_slice(b"bool");
        tipobj.push(0);
        tipobj.extend(long_key("sampledData"));
        tipobj.extend_from_slice(b"TEXT");
        tipobj.extend(text(tip));
        let mut preset = b"Objc".to_vec();
        preset.extend(text(""));
        preset.extend(code_key("brsP"));
        preset.extend_from_slice(&be32(2));
        preset.extend(code_key("Nm  "));
        preset.extend_from_slice(b"TEXT");
        preset.extend(text(name));
        preset.extend(code_key("Brsh"));
        preset.extend(tipobj);
        let mut d = be32(16).to_vec();
        d.extend(text(""));
        d.extend(code_key("null"));
        d.extend_from_slice(&be32(1));
        d.extend(code_key("Brsh"));
        d.extend_from_slice(b"VlLs");
        d.extend_from_slice(&be32(1));
        d.extend(preset);
        d
    }

    fn file(sections: &[Vec<u8>]) -> Vec<u8> {
        let mut f = be16(6).to_vec();
        f.extend_from_slice(&be16(2));
        for s in sections {
            f.extend_from_slice(s);
        }
        f
    }

    #[test]
    fn sampled_tips_and_presets_become_brushes_with_shapes() {
        let id = "$1234";
        let mut samp = tip_entry(id, 6, 4, 200, true);
        samp.extend(tip_entry("$raw", 3, 3, 255, false));
        let bytes = file(&[section(b"samp", &samp), section(b"desc", &desc("Chunky", id))]);
        let abr = read(&bytes).unwrap();
        assert_eq!(abr.tips.len(), 2);
        assert_eq!((abr.tips[0].width, abr.tips[0].height), (6, 4));
        assert!(abr.tips[0].grey.iter().all(|v| *v == 200));
        assert!(abr.tips[1].grey.iter().all(|v| *v == 255));
        assert_eq!(abr.presets.len(), 1);
        let p = &abr.presets[0];
        assert_eq!((p.name.as_str(), p.tip.as_deref()), ("Chunky", Some(id)));
        assert_eq!((p.diameter, p.spacing, p.angle), (Some(120.0), Some(25.0), Some(90.0)));
        let mut n = 0;
        let made = brushes(&abr, || {
            n += 1;
            format!("id{n}")
        });
        assert_eq!(made.brushes.len(), 1);
        let b = &made.brushes[0];
        assert_eq!(b.name, "Chunky");
        assert_eq!(b.max_size, 120.0);
        assert!((b.spacing - 0.25).abs() < 1e-6);
        assert!((b.base_rotation - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        assert_eq!(made.shapes.len(), 1);
        let (sid, _, side, grey) = &made.shapes[0];
        assert_eq!(&b.shape, sid);
        // 6 × 4 made square: rows above and below are clear
        assert_eq!(*side, 6);
        assert_eq!(grey[0], 0);
        assert_eq!(grey[6 + 2], 200);
    }

    #[test]
    fn without_a_descriptor_each_tip_is_a_brush() {
        let bytes = file(&[section(b"samp", &tip_entry("$a", 2, 2, 9, false))]);
        let abr = read(&bytes).unwrap();
        let made = brushes(&abr, || "x".into());
        assert_eq!(made.brushes.len(), 1);
        assert_eq!(made.brushes[0].name, "Brush 1");
        assert_eq!(made.brushes[0].max_size, 2.0);
    }

    #[test]
    fn old_odd_and_damaged_files_are_refused_or_cut_short() {
        assert_eq!(read(b"short"), Err(AbrError::NotAbr));
        let mut old = be16(2).to_vec();
        old.extend(std::iter::repeat_n(0u8, 30));
        assert_eq!(read(&old), Err(AbrError::Unsupported { version: 2, subversion: 0 }));
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend(std::iter::repeat_n(0u8, 30));
        assert_eq!(read(&png), Err(AbrError::NotAbr));
        let empty = file(&[section(b"patt", &[0; 8])]);
        assert_eq!(read(&empty), Err(AbrError::NoBrushes));
        // a tip cut off part way through is skipped; the file still reads
        let mut samp = tip_entry("$a", 4, 4, 1, false);
        let cut = samp.len() - 10;
        samp.truncate(cut);
        let bytes = file(&[section(b"samp", &samp), section(b"desc", &desc("A", "$missing"))]);
        let abr = read(&bytes).unwrap();
        assert!(abr.tips.is_empty());
        // a preset whose tip isn't there is left out
        assert!(brushes(&abr, || "x".into()).brushes.is_empty());
        // every prefix of a good file reads or is refused without a panic
        let good = file(&[section(b"samp", &tip_entry("$1", 5, 5, 3, true)), section(b"desc", &desc("B", "$1"))]);
        for n in 0..good.len() {
            let _ = read(&good[..n]);
        }
    }

    /// Real files, when `ABR_CORPUS` names a folder of them (kept outside the repo).
    #[test]
    fn a_corpus_of_real_files_reads() {
        let Some(dir) = std::env::var_os("ABR_CORPUS") else { return };
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| !e.eq_ignore_ascii_case("abr")) {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            match read(&bytes) {
                Ok(abr) => {
                    let made = brushes(&abr, || "id".into());
                    let named: Vec<&str> = made.brushes.iter().take(5).map(|b| b.name.as_str()).collect();
                    // ABR_DUMP names where to write the first shapes' pictures, to look at
                    if let Some(out) = std::env::var_os("ABR_DUMP") {
                        for (k, (_, _, side, grey)) in made.shapes.iter().enumerate().take(12) {
                            let rgba: Vec<u8> = grey.iter().flat_map(|&v| [v, v, v, 255]).collect();
                            let png = crate::projfile::png::encode(*side as u32, *side as u32, &rgba).unwrap();
                            let mut name = out.clone();
                            name.push(format!("-{k}.png"));
                            std::fs::write(name, png).unwrap();
                        }
                    }
                    println!(
                        "{}: {} tips, {} presets, {} brushes, {} shapes; first {named:?}",
                        path.display(),
                        abr.tips.len(),
                        abr.presets.len(),
                        made.brushes.len(),
                        made.shapes.len()
                    );
                    assert!(!made.brushes.is_empty());
                }
                Err(e) => println!("{}: {e:?}", path.display()),
            }
        }
    }

    #[test]
    fn packed_lines_unpack_to_their_length() {
        assert_eq!(unpack_bits(&[2, 1, 2, 3, 254, 7], 6), vec![1, 2, 3, 7, 7, 7]);
        assert_eq!(unpack_bits(&[128, 0, 5], 3), vec![5, 0, 0]);
        assert_eq!(unpack_bits(&[200], 4), vec![0, 0, 0, 0]);
    }
}
