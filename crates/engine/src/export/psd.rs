//! Writing a layered PSD: RGB, 8 bits a channel, version 1. Each layer's pixels go R, G, B and
//! alpha, straight (not premultiplied), cropped to what is painted and packed row by row
//! (PackBits); folders are a start and an end record round what they hold; the flattened picture
//! comes last. Every layer record carries its id, its name in full and a zero reference point;
//! every block of extra information is padded with one to four zero bytes.

use crate::brush::BlendMode;
use crate::raster::Raster;

/// The resolution written, pixels an inch both ways.
pub const DPI: u32 = 72;
/// A folder's end record's name.
pub const GROUP_END_NAME: &str = "</Group Layer>";
/// The most records a file holds.
pub const MAX_RECORDS: usize = 32_766;

/// One layer as a PSD shows it.
pub struct PsdLayer<'a> {
    pub name: &'a str,
    pub kind: PsdKind<'a>,
    pub opacity: f32,
    pub visible: bool,
    /// None: Pass Through (a folder's own; written as Normal on anything else).
    pub blend: Option<BlendMode>,
    /// Clipped to the layer under it.
    pub clipped: bool,
    /// Its transparency kept (only what is painted takes colour).
    pub alpha_locked: bool,
}

pub enum PsdKind<'a> {
    /// Pixels: premultiplied, the canvas's size.
    Pixels(&'a Raster),
    /// One opaque colour over the whole canvas (the paper).
    Solid([u8; 3]),
    /// The start of a folder: the layers after it, up to its [`PsdKind::GroupEnd`], are in it.
    GroupStart {
        open: bool,
    },
    GroupEnd,
}

/// A layered PSD of a canvas `width` × `height`: `layers` top first (a folder as its start, its
/// layers, then its end) and the flattened picture `composite` (premultiplied RGBA, the canvas's
/// size); `app` names the program that wrote it.
pub fn psd(width: u32, height: u32, app: &str, layers: &[PsdLayer<'_>], composite: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"8BPS");
    put16(&mut out, 1);
    out.extend_from_slice(&[0; 6]);
    // the flattened picture's channels: RGB and alpha
    put16(&mut out, 4);
    put32(&mut out, height);
    put32(&mut out, width);
    put16(&mut out, 8);
    // RGB, no colour mode data
    put16(&mut out, 3);
    put32(&mut out, 0);

    // image resources: what wrote it, the resolution, the next layer id
    let mut resources = Vec::new();
    let mut version = Vec::new();
    put32(&mut version, 1);
    version.push(1);
    unicode(&mut version, app, true);
    unicode(&mut version, app, true);
    put32(&mut version, 1);
    resource(&mut resources, 1057, &version);
    let mut resolution = Vec::new();
    for _ in 0..2 {
        put32(&mut resolution, DPI << 16);
        put16(&mut resolution, 1);
        put16(&mut resolution, 1);
    }
    resource(&mut resources, 1005, &resolution);
    let count = layers.len().min(MAX_RECORDS);
    resource(&mut resources, 1044, &u32::try_from(count + 1).unwrap_or(u32::MAX).to_be_bytes());
    put32(&mut out, len32(&resources));
    out.extend_from_slice(&resources);

    // the layers, bottom first: a folder as its end, its layers, then its start
    let mut records = Vec::new();
    let mut channels = Vec::new();
    let mut id = 0u32;
    for layer in layers.iter().take(count).rev() {
        if !matches!(layer.kind, PsdKind::GroupEnd) {
            id += 1;
        }
        record(&mut records, &mut channels, width, height, layer, id);
    }
    let mut info = Vec::new();
    put16(&mut info, u16::try_from(count).unwrap_or(0));
    info.extend_from_slice(&records);
    info.extend_from_slice(&channels);
    if info.len() % 2 == 1 {
        info.push(0);
    }
    let mut section = Vec::new();
    put32(&mut section, len32(&info));
    section.extend_from_slice(&info);
    // no global mask
    put32(&mut section, 0);
    put32(&mut out, len32(&section));
    out.extend_from_slice(&section);

    // the flattened picture: four channels, packed, straight colour
    let straight = unpremultiplied(composite);
    put16(&mut out, 1);
    let w = width.max(1) as usize;
    let rows: Vec<Vec<Vec<u8>>> = (0..4).map(|c| plane(&straight, c).chunks(w).map(packbits).collect()).collect();
    for plane in &rows {
        for row in plane {
            put16(&mut out, u16::try_from(row.len()).unwrap_or(u16::MAX));
        }
    }
    for plane in &rows {
        for row in plane {
            out.extend_from_slice(row);
        }
    }
    out
}

/// An image resource: its id, an empty name, its size and data (padded to even).
fn resource(out: &mut Vec<u8>, id: u16, data: &[u8]) {
    out.extend_from_slice(b"8BIM");
    put16(out, id);
    put16(out, 0);
    put32(out, len32(data));
    out.extend_from_slice(data);
    if data.len() % 2 == 1 {
        out.push(0);
    }
}

/// The channels of straight RGBA `pixels` (`rect`'s size, row by row), packed, in the order
/// written: R, G, B, then alpha.
fn channel_data(pixels: &[u8], rect: [u32; 4]) -> Vec<(i16, Vec<u8>)> {
    [(0i16, 0usize), (1, 1), (2, 2), (-1, 3)].into_iter().map(|(id, c)| (id, packed(&plane(pixels, c), rect))).collect()
}

/// A layer's record (into `records`) and its channels' pixels (into `channels`); `id` its layer id.
fn record(records: &mut Vec<u8>, channels: &mut Vec<u8>, width: u32, height: u32, layer: &PsdLayer<'_>, id: u32) {
    let end = matches!(layer.kind, PsdKind::GroupEnd);
    let folder = end || matches!(layer.kind, PsdKind::GroupStart { .. });
    let (rect, data): ([u32; 4], Vec<(i16, Vec<u8>)>) = match &layer.kind {
        PsdKind::Pixels(raster) => {
            let r = raster.painted_bounds();
            if r.is_empty() {
                // nothing painted: an empty layer
                ([0; 4], channel_data(&[], [0; 4]))
            } else {
                let rect = [r.x0.max(0) as u32, r.y0.max(0) as u32, r.x1.max(0) as u32, r.y1.max(0) as u32];
                (rect, channel_data(&unpremultiplied(&raster.read_rect(r)), rect))
            }
        }
        PsdKind::Solid([r, g, b]) => {
            let rect = [0, 0, width, height];
            let pixels = [*r, *g, *b, 255].repeat(width as usize * height as usize);
            (rect, channel_data(&pixels, rect))
        }
        // folders have no channels
        _ => ([0; 4], Vec::new()),
    };
    let [left, top, right, bottom] = rect;
    for v in [top, left, bottom, right] {
        put32(records, v);
    }
    put16(records, u16::try_from(data.len()).unwrap_or(0));
    for (id, bytes) in &data {
        put16(records, *id as u16);
        put32(records, len32(bytes));
    }
    // a folder's end is plain: Normal, whole, shown
    let blend = if end {
        Some(BlendMode::Normal)
    } else if folder {
        layer.blend
    } else {
        Some(layer.blend.unwrap_or(BlendMode::Normal))
    };
    records.extend_from_slice(b"8BIM");
    records.extend_from_slice(blend_key(blend));
    // the opacity cut down to a whole step
    let opacity = if end { 1.0 } else { layer.opacity };
    records.push((opacity.clamp(0.0, 1.0) * 255.0) as u8);
    records.push(u8::from(layer.clipped && !end));
    // bit 3 always; bit 0: transparency kept; bit 1: hidden; bit 4: a folder's record, no pixels
    let mut flags = 8;
    if layer.alpha_locked && !end {
        flags |= 1;
    }
    if !layer.visible && !end {
        flags |= 2;
    }
    if folder {
        flags |= 16;
    }
    records.push(flags);
    records.push(0);
    let mut extra = Vec::new();
    // no mask
    put32(&mut extra, 0);
    // blending ranges: the grey and every channel through, black to white
    put32(&mut extra, u32::try_from((data.len() + 1) * 8).unwrap_or(0));
    for _ in 0..=data.len() {
        extra.extend_from_slice(&[0, 0, 255, 255, 0, 0, 255, 255]);
    }
    let name = if end { GROUP_END_NAME } else { layer.name };
    // the name in UTF-8, cut at 255 bytes, padded so its length byte and it make a multiple of four
    let bytes = name.as_bytes();
    let short = bytes.get(..bytes.len().min(255)).unwrap_or_default();
    extra.push(short.len() as u8);
    extra.extend_from_slice(short);
    while extra.len() % 4 != 0 {
        extra.push(0);
    }
    if end {
        tagged(&mut extra, b"lsct", &divider(3, blend));
    } else {
        tagged(&mut extra, b"lyid", &id.to_be_bytes());
        let mut luni = Vec::new();
        unicode(&mut luni, name, false);
        tagged(&mut extra, b"luni", &luni);
        // the reference point: none
        tagged(&mut extra, b"fxrp", &[0; 16]);
        if let PsdKind::GroupStart { open } = layer.kind {
            tagged(&mut extra, b"lsct", &divider(if open { 1 } else { 2 }, blend));
        }
    }
    put32(records, len32(&extra));
    records.extend_from_slice(&extra);
    for (_, bytes) in data {
        channels.extend_from_slice(&bytes);
    }
}

/// A folder divider's data: its kind (1 open, 2 closed, 3 the end) and its mode.
fn divider(kind: u32, blend: Option<BlendMode>) -> Vec<u8> {
    let mut out = kind.to_be_bytes().to_vec();
    out.extend_from_slice(b"8BIM");
    out.extend_from_slice(blend_key(blend));
    out
}

/// A block of extra information: its key, its length and data, then one to four zero bytes (the
/// length counting them).
fn tagged(out: &mut Vec<u8>, key: &[u8; 4], data: &[u8]) {
    let pad = 4 - data.len() % 4;
    out.extend_from_slice(b"8BIM");
    out.extend_from_slice(key);
    put32(out, u32::try_from(data.len() + pad).unwrap_or(u32::MAX));
    out.extend_from_slice(data);
    out.extend(std::iter::repeat_n(0, pad));
}

/// A string as UTF-16 with its count first (and a terminator when `ended`, counted).
fn unicode(out: &mut Vec<u8>, s: &str, ended: bool) {
    let mut units: Vec<u16> = s.encode_utf16().collect();
    if ended {
        units.push(0);
    }
    put32(out, u32::try_from(units.len()).unwrap_or(0));
    for u in units {
        put16(out, u);
    }
}

/// Premultiplied RGBA made straight, as PSDs keep colour.
fn unpremultiplied(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for &[r, g, b, a] in rgba.as_chunks::<4>().0 {
        let s =
            |v: u8| if a == 0 { 0 } else { ((u32::from(v) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8 };
        out.extend([s(r), s(g), s(b), a]);
    }
    out
}

/// One byte of every pixel.
fn plane(rgba: &[u8], c: usize) -> Vec<u8> {
    rgba.as_chunks::<4>().0.iter().map(|p| p.get(c).copied().unwrap_or(0)).collect()
}

/// A channel's pixels in `rect`, packed row by row with their sizes first.
fn packed(plane: &[u8], [left, top, right, bottom]: [u32; 4]) -> Vec<u8> {
    let w = right.saturating_sub(left) as usize;
    let mut out = Vec::new();
    put16(&mut out, 1);
    if w == 0 || bottom <= top {
        return out;
    }
    let rows: Vec<Vec<u8>> = plane.chunks(w).take((bottom - top) as usize).map(packbits).collect();
    for row in &rows {
        put16(&mut out, u16::try_from(row.len()).unwrap_or(u16::MAX));
    }
    for row in rows {
        out.extend_from_slice(&row);
    }
    out
}

/// PackBits: runs of three or more of a byte repeated, other bytes as they are, at most 128 a
/// packet.
fn packbits(row: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(row.len() + row.len() / 128 + 1);
    let mut i = 0;
    while i < row.len() {
        let Some(&b) = row.get(i) else { break };
        let run = row.get(i..).map_or(1, |rest| rest.iter().take(128).take_while(|&&v| v == b).count());
        if run >= 3 {
            out.push((1 - run as i16) as u8);
            out.push(b);
            i += run;
        } else {
            // up to the next run of three or the packet's limit
            let start = i;
            while i < row.len() && i - start < 128 {
                if row.get(i..i + 3).is_some_and(|w| w.iter().all(|v| Some(v) == w.first())) {
                    break;
                }
                i += 1;
            }
            out.push((i - start - 1) as u8);
            out.extend_from_slice(row.get(start..i).unwrap_or_default());
        }
    }
    out
}

/// The four letters a PSD names a mode by: Pass Through (none) as `pass`; the modes it lacks as
/// Normal.
fn blend_key(mode: Option<BlendMode>) -> &'static [u8; 4] {
    let Some(mode) = mode else { return b"pass" };
    match mode {
        BlendMode::Normal | BlendMode::Height | BlendMode::LinearHeight | BlendMode::Erase => b"norm",
        BlendMode::Darken => b"dark",
        BlendMode::Multiply => b"mul ",
        BlendMode::ColorBurn => b"idiv",
        BlendMode::LinearBurn => b"lbrn",
        BlendMode::DarkerColor => b"dkCl",
        BlendMode::Lighten => b"lite",
        BlendMode::Screen => b"scrn",
        BlendMode::ColorDodge => b"div ",
        BlendMode::Add => b"lddg",
        BlendMode::LighterColor => b"lgCl",
        BlendMode::Overlay => b"over",
        BlendMode::SoftLight => b"sLit",
        BlendMode::HardLight => b"hLit",
        BlendMode::VividLight => b"vLit",
        BlendMode::LinearLight => b"lLit",
        BlendMode::PinLight => b"pLit",
        BlendMode::HardMix => b"hMix",
        BlendMode::Difference => b"diff",
        BlendMode::Exclusion => b"smud",
        BlendMode::Subtract => b"fsub",
        BlendMode::Divide => b"fdiv",
        BlendMode::Hue => b"hue ",
        BlendMode::Saturation => b"sat ",
        BlendMode::Color => b"colr",
        BlendMode::Luminosity => b"lum ",
    }
}

fn len32(b: &[u8]) -> u32 {
    u32::try_from(b.len()).unwrap_or(u32::MAX)
}

fn put16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_be_bytes());
}

fn put32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_be_bytes());
}

#[cfg(test)]
pub(crate) mod tests;
