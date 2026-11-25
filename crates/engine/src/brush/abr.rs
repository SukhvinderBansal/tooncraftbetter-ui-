//! Reading brush files of the common image editors' kind (`.abr`, versions 6, 7 and 10 with
//! subversion 1 or 2): their sampled brush tips (8-bit or 16-bit grey, raw or run-length packed)
//! and the brush presets' descriptor (names, tips, spacing, angle and its dynamics, flips,
//! hardness, the dual brush), turned into our brushes as measured: each sampled
//! tip a shape picture of its own at its own size, the tip's diameter and roundness left out (a
//! dual brush's diameter only sizes it against the first), the angle taken only with its dynamics.
//! Written from the format's public description; everything read is bounds-checked, and what
//! can't be read is skipped.

use std::collections::HashMap;

use super::pack::PackTexture;
use super::textures::TextureKind;
use super::{BlendMode, BrushSettings, ROUND_SHAPE, Setting};

/// The shape a computed tip softer than whole takes (ours nearest a soft round).
pub const SOFT_SHAPE: &str = "tooncraft.texture.shape.soft_round";
/// The largest size a dual brush's diameter may grow its second brush to.
const MOST_DUAL_SIZE: f32 = 5000.0;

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
    /// The angle's dynamics, when the preset has them (only then is the angle taken).
    pub angle_dynamics: Option<AngleDynamics>,
    /// The second brush, when the preset's dual brush is on.
    pub dual: Option<Box<Preset>>,
    /// The dual brush's blend mode (its four-letter or long code): how the second brush combines.
    pub blend: Option<String>,
}

/// A preset's angle dynamics: the jitter (percent) and what controls the angle (3: the stroke's
/// way turned back, 6: the stroke's way).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct AngleDynamics {
    pub jitter: Option<f64>,
    pub control: Option<i64>,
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
    /// A number with its unit (`#Pxl`, `#Prc`, `#Ang` ...).
    Unit([u8; 4], f64),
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
            Value::Number(v) | Value::Unit(_, v) if v.is_finite() => Some(*v),
            _ => None,
        }
    }

    /// A number given in `unit` (one in another unit, or none, isn't taken).
    fn number_in(&self, key: &str, unit: &[u8; 4]) -> Option<f64> {
        match self.get(key)? {
            Value::Unit(u, v) if u == unit && v.is_finite() => Some(*v),
            _ => None,
        }
    }

    fn whole(&self, key: &str) -> Option<i64> {
        match self.get(key)? {
            Value::Number(v) if v.is_finite() => Some(*v as i64),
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
    list.iter().filter(|p| p.get("Brsh").is_some()).map(|p| preset(p, true)).collect()
}

/// A preset's (or, not `top`, a dual brush's) settings: its name, its tip's, its angle's dynamics
/// and (a preset's) dual brush.
fn preset(p: &Value, top: bool) -> Preset {
    let none = Value::Object(Vec::new());
    let tip = p.get("Brsh").unwrap_or(&none);
    let angle_dynamics = p
        .get("angleDynamics")
        .filter(|d| matches!(d, Value::Object(_)))
        .map(|d| AngleDynamics { jitter: d.number_in("jitter", b"#Prc"), control: d.whole("bVTy") });
    // a dual brush is on unless it says it isn't
    let dual = p
        .get("dualBrush")
        .filter(|d| top && matches!(d, Value::Object(_)) && !matches!(d.get("useDualBrush"), Some(Value::Bool(false))))
        .map(|d| Box::new(Preset { blend: d.text("BlnM").map(str::to_owned), ..preset(d, false) }));
    Preset {
        name: p.text("Nm  ").unwrap_or_default().trim_end_matches(char::from(0)).to_owned(),
        tip: tip.text("sampledData").map(str::to_owned),
        diameter: tip.number_in("Dmtr", b"#Pxl"),
        spacing: tip.number_in("Spcn", b"#Prc"),
        angle: tip.number_in("Angl", b"#Ang"),
        roundness: tip.number("Rndn"),
        hardness: tip.number_in("Hrdn", b"#Prc"),
        flip_x: tip.flag("flipX"),
        flip_y: tip.flag("flipY"),
        angle_dynamics,
        dual,
        blend: None,
    }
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
            let unit = r.code()?;
            Value::Unit(unit, r.f64()?)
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
            Value::Text(key(r)?.trim_end().to_owned())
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

/// What an import makes: the collection's brushes and the pictures their tips became (shapes at
/// their own sizes, each named by a new id and with no name of its own).
#[derive(Clone, Debug, PartialEq)]
pub struct Imported {
    pub brushes: Vec<BrushSettings>,
    pub shapes: Vec<PackTexture>,
}

/// The settings an imported brush starts from before its preset's are taken: a new brush's, with
/// Pixel Perfect on.
pub fn import_base() -> BrushSettings {
    BrushSettings { pixel_perfect: true, ..BrushSettings::new_brush() }
}

/// Our blend mode for a blend mode's code in the descriptor (none for one we don't know).
pub fn blend_of(code: &str) -> Option<BlendMode> {
    Some(match code {
        "Nrml" | "Dslv" | "Bhnd" => BlendMode::Normal,
        "Mltp" => BlendMode::Multiply,
        "Drkn" => BlendMode::Darken,
        "Lghn" => BlendMode::Lighten,
        "CDdg" => BlendMode::ColorDodge,
        "Scrn" => BlendMode::Screen,
        "CBrn" => BlendMode::ColorBurn,
        "linearDodge" => BlendMode::Add,
        "linearBurn" => BlendMode::LinearBurn,
        "lighterColor" => BlendMode::LighterColor,
        "darkerColor" => BlendMode::DarkerColor,
        "SftL" => BlendMode::SoftLight,
        "HrdL" => BlendMode::HardLight,
        "vividLight" => BlendMode::VividLight,
        "linearLight" => BlendMode::LinearLight,
        "pinLight" => BlendMode::PinLight,
        "Dfrn" => BlendMode::Difference,
        "Xclu" => BlendMode::Exclusion,
        "Sbtr" => BlendMode::Subtract,
        "blendDivide" => BlendMode::Divide,
        "H" => BlendMode::Hue,
        "Strt" => BlendMode::Saturation,
        "Clr" => BlendMode::Color,
        "Lmns" => BlendMode::Luminosity,
        "Ovrl" => BlendMode::Overlay,
        "hardMix" => BlendMode::HardMix,
        "linearHeight" => BlendMode::LinearHeight,
        "Hght" => BlendMode::Height,
        _ => return None,
    })
}

/// The tips taken in so far: each file tip's id and the picture it became.
struct Tips<'a, F: FnMut() -> String> {
    abr: &'a Abr,
    new_id: F,
    made: HashMap<String, String>,
    shapes: Vec<PackTexture>,
}

impl<F: FnMut() -> String> Tips<'_, F> {
    /// The settings of preset `p` over `b`: its tip (a sampled one's picture, a computed one round,
    /// or softer than whole our soft round), spacing (narrowed for a tip taller than wide; closer
    /// for a soft computed tip), flips, and with its angle's dynamics its angle, jitter and what
    /// turns it. False for a sampled tip the file doesn't hold.
    fn settle(&mut self, b: &mut BrushSettings, p: &Preset) -> bool {
        let tip = p.tip.as_ref().and_then(|id| self.abr.tips.iter().find(|t| &t.id == id));
        // the spacing narrowed for a tip taller than wide, and closer for a soft computed tip
        let (mut ratio, mut soft) = (1.0f64, 1.0f64);
        match tip {
            Some(t) => {
                let id = match self.made.get(&t.id) {
                    Some(id) => id.clone(),
                    None => {
                        let id = (self.new_id)();
                        self.shapes.push(PackTexture {
                            id: id.clone(),
                            name: String::new(),
                            kind: TextureKind::Shape,
                            width: t.width,
                            height: t.height,
                            grey: t.grey.clone(),
                        });
                        self.made.insert(t.id.clone(), id.clone());
                        id
                    }
                };
                b.shape = id;
                ratio = (t.width as f64 / t.height.max(1) as f64).min(1.0);
            }
            None if p.tip.is_some() => return false,
            None => {
                let h = p.hardness.map_or(1.0, |h| (h / 100.0).clamp(0.0, 1.0));
                if h < 1.0 {
                    b.shape = SOFT_SHAPE.to_owned();
                    // softer tips are spaced closer: 1 − 0.6 × ((10^(1 − h) − 1) / 9)^0.7
                    let t = ((10f64.powf(1.0 - h) - 1.0) / 9.0).clamp(0.0, 1.0);
                    soft = 1.0 - 0.6 * t.powf(0.7);
                } else {
                    b.shape = ROUND_SHAPE.to_owned();
                }
            }
        }
        if let Some(s) = p.spacing {
            Setting::Spacing.set(b, (soft * (ratio * s / 100.0).clamp(0.0, 2.0)) as f32);
        }
        b.shape_flip_x = p.flip_x;
        b.shape_flip_y = p.flip_y;
        if let Some(d) = &p.angle_dynamics {
            if let Some(j) = d.jitter {
                Setting::RotationJitter.set(b, (j / 100.0).clamp(0.0, 1.0) as f32);
            }
            match d.control {
                Some(3) => Setting::RotationBehaviour.set(b, -1.0),
                Some(6) => Setting::RotationBehaviour.set(b, 1.0),
                _ => {}
            }
            if let Some(a) = p.angle {
                Setting::BaseRotation.set(b, (a as f32).to_radians().rem_euclid(std::f32::consts::TAU));
            }
        }
        true
    }
}

/// Our brushes for what a file holds: each preset (or, without presets, each tip) a new brush
/// from [`import_base`] with its preset's settings (see `Tips::settle`); a dual brush that is on
/// becomes its second brush (named "Unnamed", turned at random, combined by the dual brush's
/// blend mode, sized against the first by their diameters: larger, its greatest size grown with
/// it). The tip's diameter and roundness are left out. `new_id` gives each brush and picture an
/// id.
pub fn brushes(abr: &Abr, new_id: impl FnMut() -> String) -> Imported {
    let mut tips = Tips { abr, new_id, made: HashMap::new(), shapes: Vec::new() };
    let mut brushes = Vec::new();
    let presets: Vec<Preset> = if abr.presets.is_empty() {
        abr.tips.iter().map(|t| Preset { tip: Some(t.id.clone()), ..Preset::default() }).collect()
    } else {
        abr.presets.clone()
    };
    for (k, p) in presets.iter().enumerate() {
        let name = if p.name.trim().is_empty() { format!("Brush {}", k + 1) } else { p.name.trim().to_owned() };
        let mut b = import_base();
        b.id = (tips.new_id)();
        b.name = name;
        if !tips.settle(&mut b, p) {
            continue;
        }
        if let Some(dp) = &p.dual {
            let mut d = import_base();
            d.id.clear();
            if tips.settle(&mut d, dp) {
                d.rotation_jitter = 1.0;
                b.dual_blend_mode = dp.blend.as_deref().and_then(blend_of).unwrap_or(BlendMode::Normal);
                if let (Some(dd), Some(pd)) = (dp.diameter, p.diameter)
                    && pd > 0.0
                {
                    let relative = (dd / pd) as f32;
                    b.relative_dual_size = relative;
                    if relative > 1.0 {
                        let grown = (relative * b.max_size).ceil().max(d.max_size);
                        d.max_size =
                            if grown > d.min_size + 1.0 { grown.min(MOST_DUAL_SIZE) } else { d.min_size + 1.0 };
                    }
                }
                b.dual = Some(Box::new(d));
            }
        }
        brushes.push(b);
    }
    Imported { brushes, shapes: tips.shapes }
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
        // the diameter left out, the size the new brush's; the angle not taken without its
        // dynamics
        assert_eq!((b.max_size, b.default_size), (512.0, 0.25));
        assert!((b.spacing - 0.25).abs() < 1e-6);
        assert_eq!(b.base_rotation, 0.0);
        assert!(b.pixel_perfect);
        // the tip a picture of its own size, no name, its id a new one
        assert_eq!(made.shapes.len(), 1);
        let t = &made.shapes[0];
        assert_eq!(b.shape, t.id);
        assert_eq!((t.name.as_str(), t.kind, t.width, t.height), ("", TextureKind::Shape, 6, 4));
        assert!(t.grey.iter().all(|v| *v == 200));
    }

    #[test]
    fn without_a_descriptor_each_tip_is_a_brush() {
        let bytes = file(&[section(b"samp", &tip_entry("$a", 2, 2, 9, false))]);
        let abr = read(&bytes).unwrap();
        let made = brushes(&abr, || "x".into());
        assert_eq!(made.brushes.len(), 1);
        assert_eq!(made.brushes[0].name, "Brush 1");
        assert_eq!(made.brushes[0].max_size, 512.0);
        assert_eq!((made.shapes[0].width, made.shapes[0].height), (2, 2));
    }

    fn key(k: &str) -> Vec<u8> {
        if k.len() == 4 { code_key(k) } else { long_key(k) }
    }

    fn obj(class: &str, items: Vec<(&str, Vec<u8>)>) -> Vec<u8> {
        let mut out = b"Objc".to_vec();
        out.extend(text(""));
        out.extend(key(class));
        out.extend_from_slice(&be32(items.len() as u32));
        for (k, v) in items {
            out.extend(key(k));
            out.extend(v);
        }
        out
    }

    fn boolean(on: bool) -> Vec<u8> {
        let mut out = b"bool".to_vec();
        out.push(u8::from(on));
        out
    }

    fn text_value(t: &str) -> Vec<u8> {
        let mut out = b"TEXT".to_vec();
        out.extend(text(t));
        out
    }

    fn enum_value(kind: &str, v: &str) -> Vec<u8> {
        let mut out = b"enum".to_vec();
        out.extend(key(kind));
        out.extend(key(v));
        out
    }

    fn long(v: i32) -> Vec<u8> {
        let mut out = b"long".to_vec();
        out.extend_from_slice(&v.to_be_bytes());
        out
    }

    fn sampled(tip: &str, d: f64, s: f64, a: f64, rnd: f64, fx: bool, fy: bool) -> Vec<u8> {
        obj(
            "sampledBrush",
            vec![
                ("Dmtr", unit_float("#Pxl", d)),
                ("Angl", unit_float("#Ang", a)),
                ("Rndn", unit_float("#Prc", rnd)),
                ("Spcn", unit_float("#Prc", s)),
                ("flipX", boolean(fx)),
                ("flipY", boolean(fy)),
                ("sampledData", text_value(tip)),
            ],
        )
    }

    fn computed(d: f64, h: f64, s: f64, a: f64, rnd: f64) -> Vec<u8> {
        obj(
            "computedBrush",
            vec![
                ("Dmtr", unit_float("#Pxl", d)),
                ("Hrdn", unit_float("#Prc", h)),
                ("Angl", unit_float("#Ang", a)),
                ("Rndn", unit_float("#Prc", rnd)),
                ("Spcn", unit_float("#Prc", s)),
            ],
        )
    }

    fn dual(on: bool, brsh: Vec<u8>, mode: &str) -> Vec<u8> {
        obj(
            "dualBrush",
            vec![
                ("useDualBrush", boolean(on)),
                ("Flip", boolean(false)),
                ("Brsh", brsh),
                ("BlnM", enum_value("BlnM", mode)),
                ("useScatter", boolean(false)),
                ("Spcn", unit_float("#Prc", 100.0)),
            ],
        )
    }

    fn preset_obj(name: &str, brsh: Vec<u8>, rest: Vec<(&str, Vec<u8>)>) -> Vec<u8> {
        let mut items = vec![("Nm  ", text_value(name)), ("Brsh", brsh)];
        items.extend(rest);
        obj("brushPreset", items)
    }

    fn desc_of(presets: Vec<Vec<u8>>) -> Vec<u8> {
        let mut d = be32(16).to_vec();
        d.extend(text(""));
        d.extend(code_key("null"));
        d.extend_from_slice(&be32(1));
        d.extend(code_key("Brsh"));
        d.extend_from_slice(b"VlLs");
        d.extend_from_slice(&be32(presets.len() as u32));
        for p in presets {
            d.extend(p);
        }
        d
    }

    /// The file imported on the iPad (2026-11-25), our own tips and values.
    fn measured_test_file() -> Vec<u8> {
        let (t1, t2) = ("7c000001-0000-4000-8000-0000e11195e1", "7c000002-0000-4000-8000-000000041a90");
        let mut samp = tip_entry(t1, 60, 40, 255, false);
        samp.extend(tip_entry(t2, 32, 32, 255, false));
        let presets = vec![
            preset_obj(
                "TC Dual A",
                sampled(t1, 60.0, 25.0, 30.0, 50.0, true, false),
                vec![("dualBrush", dual(true, sampled(t2, 30.0, 40.0, 45.0, 70.0, false, true), "Drkn"))],
            ),
            preset_obj(
                "TC Dual B",
                computed(40.0, 100.0, 10.0, 0.0, 40.0),
                vec![("dualBrush", dual(true, computed(120.0, 100.0, 20.0, 0.0, 100.0), "Mltp"))],
            ),
            preset_obj(
                "TC Dual Off",
                sampled(t1, 50.0, 15.0, 0.0, 100.0, false, false),
                vec![("dualBrush", dual(false, sampled(t2, 30.0, 40.0, 0.0, 100.0, false, false), "Drkn"))],
            ),
            preset_obj("TC Round 50", computed(30.0, 100.0, 12.0, 60.0, 50.0), vec![]),
        ];
        file(&[section(b"samp", &samp), section(b"patt", &[]), section(b"desc", &desc_of(presets))])
    }

    #[test]
    fn dual_brushes_and_roundness_read_as_measured() {
        // what the app made of the same file (its brushes pulled from its library): see each
        // assertion
        let abr = read(&measured_test_file()).unwrap();
        let mut n = 0;
        let made = brushes(&abr, || {
            n += 1;
            format!("id{n}")
        });
        let names: Vec<&str> = made.brushes.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["TC Dual A", "TC Dual B", "TC Dual Off", "TC Round 50"]);
        // two pictures, kept at 60 × 40 and 32 × 32, no names; Dual Off shares A's
        let sizes: Vec<(usize, usize, &str)> =
            made.shapes.iter().map(|t| (t.width, t.height, t.name.as_str())).collect();
        assert_eq!(sizes, [(60, 40, ""), (32, 32, "")]);
        let (a, b, off, round) = (&made.brushes[0], &made.brushes[1], &made.brushes[2], &made.brushes[3]);
        // A: spacing 0.25, flipped across, not turned (no angle dynamics), size pressure 0, Pixel
        // Perfect on, 512 / 0.25 as a new brush
        assert_eq!(a.shape, made.shapes[0].id);
        assert!((a.spacing - 0.25).abs() < 1e-6 && a.shape_flip_x && !a.shape_flip_y);
        assert_eq!((a.base_rotation, a.size_pressure, a.max_size, a.default_size), (0.0, 0.0, 512.0, 0.25));
        assert!(a.pixel_perfect);
        // its second brush: the ring, spacing 0.4, flipped up, turned at random, "Unnamed", Darken
        // (2), half the size (30 of 60), its greatest size left at 512
        let d = a.dual.as_deref().unwrap();
        assert_eq!(d.shape, made.shapes[1].id);
        assert!((d.spacing - 0.4).abs() < 1e-6 && d.shape_flip_y && !d.shape_flip_x);
        assert_eq!((d.rotation_jitter, d.base_rotation, d.name.as_str()), (1.0, 0.0, "Unnamed"));
        assert_eq!((a.dual_blend_mode, a.dual_blend_mode.raw()), (BlendMode::Darken, 2));
        assert!((a.relative_dual_size - 0.5).abs() < 1e-6);
        assert_eq!(d.max_size, 512.0);
        // B: computed and whole (round), spacing 0.1; its second brush three times the size (120
        // of 40), so its greatest size grows to 3 × 512 = 1536; Multiply (3)
        assert_eq!(b.shape, ROUND_SHAPE);
        assert!((b.spacing - 0.1).abs() < 1e-6);
        let d = b.dual.as_deref().unwrap();
        assert!((d.spacing - 0.2).abs() < 1e-6);
        assert!((b.relative_dual_size - 3.0).abs() < 1e-6);
        assert_eq!((d.max_size, b.dual_blend_mode.raw()), (1536.0, 3));
        // Off: its dual brush off, so none
        assert!(off.dual.is_none());
        assert_eq!(off.shape, made.shapes[0].id);
        assert!((off.spacing - 0.15).abs() < 1e-6);
        // Round 50: roundness left out (the round shape whole, nothing stretched), and its angle not
        // taken: the same brush as at roundness 100 but for its id
        assert_eq!(round.shape, ROUND_SHAPE);
        assert!((round.spacing - 0.12).abs() < 1e-6 && round.base_rotation == 0.0);
        let whole = {
            let presets = vec![preset_obj("TC Round 50", computed(30.0, 100.0, 12.0, 60.0, 100.0), vec![])];
            let f = file(&[section(b"desc", &desc_of(presets))]);
            brushes(&read(&f).unwrap(), || "id".into()).brushes.remove(0)
        };
        assert_eq!(*round, BrushSettings { id: round.id.clone(), ..whole });
    }

    #[test]
    fn the_angle_comes_with_its_dynamics_and_soft_tips_are_spaced_closer() {
        let dynamics = |control: i32| {
            obj("brVr", vec![("bVTy", long(control)), ("fStp", long(25)), ("jitter", unit_float("#Prc", 25.0))])
        };
        let presets = vec![
            preset_obj("Way", computed(30.0, 100.0, 10.0, 45.0, 100.0), vec![("angleDynamics", dynamics(6))]),
            preset_obj("Back", computed(30.0, 100.0, 10.0, 45.0, 100.0), vec![("angleDynamics", dynamics(3))]),
            preset_obj("Soft", computed(30.0, 0.0, 10.0, 0.0, 100.0), vec![]),
            preset_obj("Half", computed(30.0, 50.0, 10.0, 0.0, 100.0), vec![]),
        ];
        let f = file(&[section(b"desc", &desc_of(presets))]);
        let made = brushes(&read(&f).unwrap(), || "x".into());
        let (way, back, soft, half) = (&made.brushes[0], &made.brushes[1], &made.brushes[2], &made.brushes[3]);
        assert!((way.base_rotation - std::f32::consts::FRAC_PI_4).abs() < 1e-5);
        assert_eq!((way.rotation_jitter, way.rotation_behaviour), (0.25, 1.0));
        assert_eq!(back.rotation_behaviour, -1.0);
        // hardness 0: the soft shape at 0.4 of the spacing; 50 %: 1 − 0.6 × ((√10 − 1) / 9)^0.7
        assert_eq!(soft.shape, SOFT_SHAPE);
        assert!((soft.spacing - 0.04).abs() < 1e-5, "{}", soft.spacing);
        let t = ((10f32.sqrt() - 1.0) / 9.0).powf(0.7);
        assert!((half.spacing - 0.1 * (1.0 - 0.6 * t)).abs() < 1e-5, "{}", half.spacing);
    }

    #[test]
    fn every_blend_mode_code_maps_to_its_brush_mode() {
        // the reference's table from the descriptor's codes (in its order) to its brush modes
        let codes = [
            "Nrml",
            "Dslv",
            "Bhnd",
            "Mltp",
            "Drkn",
            "Lghn",
            "CDdg",
            "Scrn",
            "CBrn",
            "linearDodge",
            "linearBurn",
            "lighterColor",
            "darkerColor",
            "SftL",
            "HrdL",
            "vividLight",
            "linearLight",
            "pinLight",
            "Dfrn",
            "Xclu",
            "Sbtr",
            "blendDivide",
            "H",
            "Strt",
            "Clr",
            "Lmns",
            "Ovrl",
            "hardMix",
            "linearHeight",
            "Hght",
        ];
        let raw = [
            0, 0, 0, 3, 2, 7, 9, 8, 4, 10, 5, 11, 6, 13, 14, 15, 16, 17, 19, 20, 21, 22, 23, 24, 25, 26, 12, 18, 28, 27,
        ];
        for (code, r) in codes.iter().zip(raw) {
            assert_eq!(blend_of(code).map(BlendMode::raw), Some(r), "{code}");
        }
        assert_eq!(blend_of("Nope"), None);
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
                        for (k, t) in made.shapes.iter().enumerate().take(12) {
                            let png =
                                crate::projfile::png::encode_grey(t.width as u32, t.height as u32, &t.grey).unwrap();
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
