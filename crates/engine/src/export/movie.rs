//! MP4 and QuickTime movies around H.264 video: written from the access units an encoder hands
//! out (in decoding order, each with its presentation time), and read back for their samples
//! (to rewrap a movie a system's writer made).
//!
//! The video is tagged with BT.709 primaries and matrix and the sRGB transfer, in the video range.
//! Units come in the byte-stream form (start codes) or already length-prefixed; parameter sets
//! go in the sample description, delimiters are left out.

use std::io::{self, Seek, SeekFrom, Write};

/// A movie's container.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Container {
    #[default]
    Mp4,
    QuickTime,
}

impl Container {
    pub fn extension(self) -> &'static str {
        match self {
            Container::Mp4 => "mp4",
            Container::QuickTime => "mov",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Container::Mp4 => "video/mp4",
            Container::QuickTime => "video/quicktime",
        }
    }
}

/// The colour tags: BT.709 primaries, the sRGB transfer, the BT.709 matrix.
const PRIMARIES: u16 = 1;
const TRANSFER: u16 = 13;
const MATRIX: u16 = 1;

struct Sample {
    offset: u64,
    size: u32,
    /// Presentation time, in the media's ticks.
    pts: i64,
    key: bool,
}

/// NAL units of length-prefixed data (four-byte lengths).
pub fn prefixed_units(data: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while let Some(len) = data.get(at..at + 4).and_then(|b| b.try_into().ok()).map(u32::from_be_bytes) {
        let Some(unit) = data.get(at + 4..at + 4 + len as usize) else { break };
        out.push(unit);
        at += 4 + len as usize;
    }
    out
}

/// NAL units of a byte stream: between start codes.
pub fn units(data: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut start: Option<usize> = None;
    while i + 3 <= data.len() {
        if data.get(i..i + 3) == Some(&[0, 0, 1]) {
            if let Some(s) = start {
                // a four-byte code's leading zero belongs to it
                let mut end = i;
                while end > s && data.get(end - 1) == Some(&0) {
                    end -= 1;
                }
                if let Some(u) = data.get(s..end) {
                    out.push(u);
                }
            }
            i += 3;
            start = Some(i);
        } else {
            i += 1;
        }
    }
    if let Some(u) = start.and_then(|s| data.get(s..)) {
        out.push(u);
    }
    out.retain(|u| !u.is_empty());
    out
}

fn unit_type(u: &[u8]) -> u8 {
    u.first().map_or(0, |b| b & 0x1F)
}

/// Writes a movie of one H.264 track.
pub struct MovieWriter<W: Write + Seek> {
    out: W,
    container: Container,
    width: u32,
    height: u32,
    /// Ticks a second, and a frame's ticks.
    timescale: u32,
    frame: u32,
    sps: Option<Vec<u8>>,
    pps: Option<Vec<u8>>,
    samples: Vec<Sample>,
    /// Where the space before the media data's box starts, and the data itself.
    mdat_at: u64,
    pos: u64,
}

fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 8);
    out.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    out
}

fn full(kind: &[u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(body.len() + 4);
    b.push(version);
    b.extend_from_slice(&flags.to_be_bytes()[1..]);
    b.extend_from_slice(body);
    boxed(kind, &b)
}

fn be16(v: u16) -> [u8; 2] {
    v.to_be_bytes()
}

fn be32(v: u32) -> [u8; 4] {
    v.to_be_bytes()
}

/// The identity matrix boxes carry.
fn matrix() -> Vec<u8> {
    [0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000].iter().flat_map(|v| v.to_be_bytes()).collect()
}

impl<W: Write + Seek> MovieWriter<W> {
    /// Starts a movie of `width` × `height` frames, `fps` a second.
    pub fn new(mut out: W, container: Container, width: u32, height: u32, fps: u32) -> io::Result<MovieWriter<W>> {
        let fps = fps.clamp(1, 1000);
        let ftyp = match container {
            Container::Mp4 => {
                let mut b = b"isom".to_vec();
                b.extend_from_slice(&be32(0x200));
                b.extend_from_slice(b"isomiso2avc1mp41");
                boxed(b"ftyp", &b)
            }
            Container::QuickTime => {
                let mut b = b"qt  ".to_vec();
                b.extend_from_slice(&be32(0x200));
                b.extend_from_slice(b"qt  ");
                boxed(b"ftyp", &b)
            }
        };
        out.write_all(&ftyp)?;
        let mdat_at = ftyp.len() as u64;
        // room for a 64-bit size should the data grow past 4 GB, then the data's box
        let spare: &[u8; 4] = if container == Container::QuickTime { b"wide" } else { b"free" };
        out.write_all(&be32(8))?;
        out.write_all(spare)?;
        out.write_all(&be32(0))?;
        out.write_all(b"mdat")?;
        Ok(MovieWriter {
            out,
            container,
            width,
            height,
            timescale: fps * 1000,
            frame: 1000,
            sps: None,
            pps: None,
            samples: Vec::new(),
            mdat_at,
            pos: mdat_at + 16,
        })
    }

    /// Takes the parameter sets out of `data`, a byte stream.
    pub fn config(&mut self, data: &[u8]) {
        self.config_units(&units(data));
    }

    /// Takes the parameter sets out of `units`.
    pub fn config_units(&mut self, units: &[&[u8]]) {
        for &u in units {
            match unit_type(u) {
                7 if self.sps.is_none() => self.sps = Some(u.to_vec()),
                8 if self.pps.is_none() => self.pps = Some(u.to_vec()),
                _ => {}
            }
        }
    }

    /// Adds an access unit (a byte stream) shown at `pts_us` microseconds; `key` when it can be
    /// started from (an IDR picture in it says so too).
    pub fn sample(&mut self, data: &[u8], pts_us: i64, key: bool) -> io::Result<()> {
        self.sample_units(&units(data), pts_us, key)
    }

    /// Adds an access unit of length-prefixed units, as [`MovieWriter::sample`].
    pub fn sample_prefixed(&mut self, data: &[u8], pts_us: i64, key: bool) -> io::Result<()> {
        self.sample_units(&prefixed_units(data), pts_us, key)
    }

    fn sample_units(&mut self, units: &[&[u8]], pts_us: i64, key: bool) -> io::Result<()> {
        let mut body = Vec::new();
        let mut idr = false;
        for &u in units {
            match unit_type(u) {
                7 => {
                    if self.sps.is_none() {
                        self.sps = Some(u.to_vec());
                    }
                }
                8 => {
                    if self.pps.is_none() {
                        self.pps = Some(u.to_vec());
                    }
                }
                9 => {}
                t => {
                    idr |= t == 5;
                    body.extend_from_slice(&be32(u.len() as u32));
                    body.extend_from_slice(u);
                }
            }
        }
        if body.is_empty() {
            return Ok(());
        }
        self.out.write_all(&body)?;
        let pts = (pts_us as f64 * f64::from(self.timescale) / 1e6).round() as i64;
        self.samples.push(Sample { offset: self.pos, size: body.len() as u32, pts, key: key || idr });
        self.pos += body.len() as u64;
        Ok(())
    }

    /// Writes the movie's index; the output back.
    pub fn finish(mut self) -> io::Result<W> {
        let data = self.pos - self.mdat_at - 8;
        if let Ok(small) = u32::try_from(data) {
            self.out.seek(SeekFrom::Start(self.mdat_at + 8))?;
            self.out.write_all(&be32(small))?;
        } else {
            self.out.seek(SeekFrom::Start(self.mdat_at))?;
            self.out.write_all(&be32(1))?;
            self.out.write_all(b"mdat")?;
            self.out.write_all(&(data + 8).to_be_bytes())?;
        }
        self.out.seek(SeekFrom::Start(self.pos))?;
        let moov = self.moov();
        self.out.write_all(&moov)?;
        self.out.flush()?;
        Ok(self.out)
    }

    /// Decoding times: the presentation times in order, moved back if needed so no frame is
    /// shown before it is decoded; and how far back (the edit's start).
    fn times(&self) -> (Vec<i64>, Vec<i64>, i64) {
        let pts: Vec<i64> = self.samples.iter().map(|s| s.pts).collect();
        let mut sorted = pts.clone();
        sorted.sort_unstable();
        let shift = pts.iter().zip(&sorted).map(|(p, d)| p - d).min().unwrap_or(0).min(0);
        let dts: Vec<i64> = sorted.iter().map(|d| d + shift).collect();
        let offsets = pts.iter().zip(&dts).map(|(p, d)| p - d).collect();
        let first = pts.iter().min().copied().unwrap_or(0);
        let edit = first - dts.first().copied().unwrap_or(0);
        (dts, offsets, edit)
    }

    fn moov(&self) -> Vec<u8> {
        let qt = self.container == Container::QuickTime;
        let (dts, offsets, edit) = self.times();
        let n = self.samples.len();
        let end = dts.last().map_or(0, |d| d + i64::from(self.frame));
        let first_pts = self.samples.iter().map(|s| s.pts).min().unwrap_or(0);
        let last_pts = self.samples.iter().map(|s| s.pts).max().unwrap_or(0);
        let media_duration = (end - dts.first().copied().unwrap_or(0)).max(0) as u64;
        let shown = if n == 0 { 0 } else { (last_pts + i64::from(self.frame) - first_pts).max(0) as u64 };
        let movie_ms = |ticks: u64| (ticks * 1000 / u64::from(self.timescale.max(1))) as u32;

        let mut mvhd = Vec::new();
        mvhd.extend_from_slice(&[0; 8]);
        mvhd.extend_from_slice(&be32(1000));
        mvhd.extend_from_slice(&be32(movie_ms(shown)));
        mvhd.extend_from_slice(&be32(0x0001_0000));
        mvhd.extend_from_slice(&be16(0x0100));
        mvhd.extend_from_slice(&[0; 10]);
        mvhd.extend_from_slice(&matrix());
        mvhd.extend_from_slice(&[0; 24]);
        mvhd.extend_from_slice(&be32(2));
        let mvhd = full(b"mvhd", 0, 0, &mvhd);

        let mut tkhd = Vec::new();
        tkhd.extend_from_slice(&[0; 8]);
        tkhd.extend_from_slice(&be32(1));
        tkhd.extend_from_slice(&[0; 4]);
        tkhd.extend_from_slice(&be32(movie_ms(shown)));
        tkhd.extend_from_slice(&[0; 8]);
        tkhd.extend_from_slice(&[0; 4]); // layer, alternate group
        tkhd.extend_from_slice(&[0; 4]); // volume, reserved
        tkhd.extend_from_slice(&matrix());
        tkhd.extend_from_slice(&be32(self.width << 16));
        tkhd.extend_from_slice(&be32(self.height << 16));
        let tkhd = full(b"tkhd", 0, 3, &tkhd);

        // an edit starting where the first frame shows, when decoding starts earlier
        let edts = if edit != 0 {
            let mut e = Vec::new();
            e.extend_from_slice(&be32(1));
            e.extend_from_slice(&be32(movie_ms(shown)));
            e.extend_from_slice(&be32(edit as u32));
            e.extend_from_slice(&be32(0x0001_0000));
            boxed(b"edts", &full(b"elst", 0, 0, &e))
        } else {
            Vec::new()
        };

        let mut mdhd = Vec::new();
        mdhd.extend_from_slice(&[0; 8]);
        mdhd.extend_from_slice(&be32(self.timescale));
        mdhd.extend_from_slice(&be32(media_duration.min(u64::from(u32::MAX)) as u32));
        mdhd.extend_from_slice(&be16(0x55C4)); // undetermined language
        mdhd.extend_from_slice(&[0; 2]);
        let mdhd = full(b"mdhd", 0, 0, &mdhd);

        let handler = |kind: &[u8; 4], sub: &[u8; 4], name: &str| {
            let mut h = Vec::new();
            h.extend_from_slice(if qt { kind } else { &[0; 4] });
            h.extend_from_slice(sub);
            h.extend_from_slice(&[0; 12]);
            if qt {
                h.push(name.len() as u8);
                h.extend_from_slice(name.as_bytes());
            } else {
                h.extend_from_slice(name.as_bytes());
                h.push(0);
            }
            full(b"hdlr", 0, 0, &h)
        };
        let hdlr = handler(b"mhlr", b"vide", "VideoHandler");

        let vmhd = full(b"vmhd", 0, 1, &[0; 8]);
        let dinf = {
            let entry = if qt { full(b"alis", 0, 1, &[]) } else { full(b"url ", 0, 1, &[]) };
            let mut d = be32(1).to_vec();
            d.extend_from_slice(&entry);
            boxed(b"dinf", &full(b"dref", 0, 0, &d))
        };

        let stbl = {
            let mut b = self.stsd();
            // times between decodings: runs of equal steps
            let mut runs: Vec<(u32, u32)> = Vec::new();
            for i in 0..n {
                let next = dts.get(i + 1).copied().unwrap_or(end);
                let step = (next - dts.get(i).copied().unwrap_or(0)).max(0) as u32;
                match runs.last_mut() {
                    Some((count, s)) if *s == step => *count += 1,
                    _ => runs.push((1, step)),
                }
            }
            let mut stts = be32(runs.len() as u32).to_vec();
            for (count, step) in &runs {
                stts.extend_from_slice(&be32(*count));
                stts.extend_from_slice(&be32(*step));
            }
            b.extend_from_slice(&full(b"stts", 0, 0, &stts));
            if offsets.iter().any(|o| *o != 0) {
                let mut runs: Vec<(u32, u32)> = Vec::new();
                for o in &offsets {
                    let o = (*o).max(0) as u32;
                    match runs.last_mut() {
                        Some((count, v)) if *v == o => *count += 1,
                        _ => runs.push((1, o)),
                    }
                }
                let mut ctts = be32(runs.len() as u32).to_vec();
                for (count, v) in &runs {
                    ctts.extend_from_slice(&be32(*count));
                    ctts.extend_from_slice(&be32(*v));
                }
                b.extend_from_slice(&full(b"ctts", 0, 0, &ctts));
            }
            if !self.samples.iter().all(|s| s.key) {
                let keys: Vec<u32> =
                    self.samples.iter().enumerate().filter(|(_, s)| s.key).map(|(i, _)| i as u32 + 1).collect();
                let mut stss = be32(keys.len() as u32).to_vec();
                for k in keys {
                    stss.extend_from_slice(&be32(k));
                }
                b.extend_from_slice(&full(b"stss", 0, 0, &stss));
            }
            // a chunk per sample
            let mut stsc = be32(1).to_vec();
            stsc.extend_from_slice(&be32(1));
            stsc.extend_from_slice(&be32(1));
            stsc.extend_from_slice(&be32(1));
            b.extend_from_slice(&full(b"stsc", 0, 0, &stsc));
            let mut stsz = be32(0).to_vec();
            stsz.extend_from_slice(&be32(n as u32));
            for s in &self.samples {
                stsz.extend_from_slice(&be32(s.size));
            }
            b.extend_from_slice(&full(b"stsz", 0, 0, &stsz));
            let big = self.samples.iter().any(|s| s.offset > u64::from(u32::MAX));
            let mut co = be32(n as u32).to_vec();
            for s in &self.samples {
                if big {
                    co.extend_from_slice(&s.offset.to_be_bytes());
                } else {
                    co.extend_from_slice(&be32(s.offset as u32));
                }
            }
            b.extend_from_slice(&full(if big { b"co64" } else { b"stco" }, 0, 0, &co));
            boxed(b"stbl", &b)
        };

        let mut minf = vmhd;
        if qt {
            minf.extend_from_slice(&handler(b"dhlr", b"alis", "DataHandler"));
        }
        minf.extend_from_slice(&dinf);
        minf.extend_from_slice(&stbl);
        let minf = boxed(b"minf", &minf);
        let mut mdia = mdhd;
        mdia.extend_from_slice(&hdlr);
        mdia.extend_from_slice(&minf);
        let mdia = boxed(b"mdia", &mdia);
        let mut trak = tkhd;
        trak.extend_from_slice(&edts);
        trak.extend_from_slice(&mdia);
        let trak = boxed(b"trak", &trak);
        let mut moov = mvhd;
        moov.extend_from_slice(&trak);
        boxed(b"moov", &moov)
    }

    /// The sample description: an `avc1` entry with its parameter sets and colour tags.
    fn stsd(&self) -> Vec<u8> {
        let qt = self.container == Container::QuickTime;
        let sps = self.sps.clone().unwrap_or_default();
        let pps = self.pps.clone().unwrap_or_default();
        let mut avcc = vec![1, sps.get(1).copied().unwrap_or(66), sps.get(2).copied().unwrap_or(0)];
        avcc.push(sps.get(3).copied().unwrap_or(30));
        avcc.push(0xFF); // four-byte lengths
        avcc.push(0xE1);
        avcc.extend_from_slice(&be16(sps.len() as u16));
        avcc.extend_from_slice(&sps);
        avcc.push(1);
        avcc.extend_from_slice(&be16(pps.len() as u16));
        avcc.extend_from_slice(&pps);
        let mut colr = if qt { b"nclc".to_vec() } else { b"nclx".to_vec() };
        colr.extend_from_slice(&be16(PRIMARIES));
        colr.extend_from_slice(&be16(TRANSFER));
        colr.extend_from_slice(&be16(MATRIX));
        if !qt {
            colr.push(0); // the video range
        }
        let mut e = vec![0; 6];
        e.extend_from_slice(&be16(1));
        e.extend_from_slice(&[0; 16]);
        e.extend_from_slice(&be16(self.width.min(0xFFFF) as u16));
        e.extend_from_slice(&be16(self.height.min(0xFFFF) as u16));
        e.extend_from_slice(&be32(0x0048_0000));
        e.extend_from_slice(&be32(0x0048_0000));
        e.extend_from_slice(&be32(0));
        e.extend_from_slice(&be16(1));
        let mut name = [0u8; 32];
        let label = b"H.264";
        if let Some(slot) = name.get_mut(..1 + label.len()) {
            slot.copy_from_slice(&[&[label.len() as u8][..], label].concat());
        }
        e.extend_from_slice(&name);
        e.extend_from_slice(&be16(0x18));
        e.extend_from_slice(&0xFFFFu16.to_be_bytes());
        e.extend_from_slice(&boxed(b"avcC", &avcc));
        e.extend_from_slice(&boxed(b"colr", &colr));
        e.extend_from_slice(&boxed(b"pasp", &[0, 0, 0, 1, 0, 0, 0, 1]));
        let mut stsd = be32(1).to_vec();
        stsd.extend_from_slice(&boxed(b"avc1", &e));
        full(b"stsd", 0, 0, &stsd)
    }
}

/// A movie's H.264 track as read: its size, parameter sets and samples in decoding order (each
/// length-prefixed, with its presentation time in microseconds and whether it is a key frame).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub width: u32,
    pub height: u32,
    pub sps: Vec<u8>,
    pub pps: Vec<u8>,
    pub samples: Vec<(Vec<u8>, i64, bool)>,
}

/// The boxes in `data`: (kind, body).
fn children(data: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while let Some(head) = data.get(at..at + 8) {
        let (Some(size), Some(kind)) = (u32_at(head, 0), head.get(4..8).and_then(|k| <[u8; 4]>::try_from(k).ok()))
        else {
            break;
        };
        let size = u64::from(size);
        let (start, len) = match size {
            1 => {
                let Some(big) = data.get(at + 8..at + 16).and_then(|b| b.try_into().ok()).map(u64::from_be_bytes)
                else {
                    break;
                };
                (at + 16, big.saturating_sub(16))
            }
            0 => (at + 8, (data.len() - at - 8) as u64),
            s => (at + 8, s.saturating_sub(8)),
        };
        let Some(body) = data.get(start..start + len as usize) else { break };
        out.push((kind, body));
        at = start + len as usize;
    }
    out
}

fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    children(data).into_iter().find(|(k, _)| k == kind).map(|(_, b)| b)
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).and_then(|s| s.try_into().ok()).map(u32::from_be_bytes)
}

/// The entries of a full box's table after its version, flags and count: `width` bytes each.
fn table(body: &[u8], skip: usize, width: usize) -> Vec<&[u8]> {
    let Some(count) = u32_at(body, 4 + skip) else { return Vec::new() };
    let start = 8 + skip;
    (0..count as usize).map_while(|i| body.get(start + i * width..start + (i + 1) * width)).collect()
}

/// Reads the first H.264 track of the movie in `file`.
pub fn read_track(file: &[u8]) -> Option<Track> {
    let moov = child(file, b"moov")?;
    for (kind, trak) in children(moov) {
        if &kind != b"trak" {
            continue;
        }
        let mdia = child(trak, b"mdia")?;
        let timescale = u32_at(child(mdia, b"mdhd")?, 12)?.max(1);
        let stbl = child(child(mdia, b"minf")?, b"stbl")?;
        let stsd = child(stbl, b"stsd")?;
        let entry = stsd.get(8..)?;
        let (k, avc1) = children(entry).into_iter().next()?;
        if &k != b"avc1" {
            continue;
        }
        let width = u32::from(u16::from_be_bytes([*avc1.get(24)?, *avc1.get(25)?]));
        let height = u32::from(u16::from_be_bytes([*avc1.get(26)?, *avc1.get(27)?]));
        let avcc = child(avc1.get(78..)?, b"avcC")?;
        let sps_len = usize::from(u16::from_be_bytes([*avcc.get(6)?, *avcc.get(7)?]));
        let sps = avcc.get(8..8 + sps_len)?.to_vec();
        let pps_at = 8 + sps_len + 1;
        let pps_len = usize::from(u16::from_be_bytes([*avcc.get(pps_at)?, *avcc.get(pps_at + 1)?]));
        let pps = avcc.get(pps_at + 2..pps_at + 2 + pps_len)?.to_vec();
        let stsz = child(stbl, b"stsz")?;
        let fixed = u32_at(stsz, 4)?;
        let count = u32_at(stsz, 8)? as usize;
        let sizes: Vec<u32> =
            if fixed != 0 { vec![fixed; count] } else { (0..count).filter_map(|i| u32_at(stsz, 12 + i * 4)).collect() };
        let offsets: Vec<u64> = if let Some(co) = child(stbl, b"stco") {
            table(co, 0, 4).iter().filter_map(|b| u32_at(b, 0)).map(u64::from).collect()
        } else {
            table(child(stbl, b"co64")?, 0, 8)
                .iter()
                .filter_map(|b| <[u8; 8]>::try_from(*b).ok().map(u64::from_be_bytes))
                .collect()
        };
        let stsc: Vec<(u32, u32)> =
            table(child(stbl, b"stsc")?, 0, 12).iter().filter_map(|b| Some((u32_at(b, 0)?, u32_at(b, 4)?))).collect();
        let steps: Vec<(u32, u32)> =
            table(child(stbl, b"stts")?, 0, 8).iter().filter_map(|b| Some((u32_at(b, 0)?, u32_at(b, 4)?))).collect();
        let shifts: Vec<(u32, i32)> = child(stbl, b"ctts")
            .map(|c| table(c, 0, 8).iter().filter_map(|b| Some((u32_at(b, 0)?, u32_at(b, 4)? as i32))).collect())
            .unwrap_or_default();
        let keys: Option<Vec<u32>> =
            child(stbl, b"stss").map(|s| table(s, 0, 4).iter().filter_map(|b| u32_at(b, 0)).collect());
        // each sample's place: through the chunks, as many as each run of chunks holds
        let mut places = Vec::with_capacity(count);
        for (c, &offset) in offsets.iter().enumerate() {
            let chunk = c as u32 + 1;
            let per = stsc.iter().rev().find(|(first, _)| *first <= chunk).map_or(1, |(_, n)| *n);
            let mut at = offset;
            for _ in 0..per {
                let Some(&size) = sizes.get(places.len()) else { break };
                places.push((at, size));
                at += u64::from(size);
            }
        }
        let mut dts = Vec::with_capacity(count);
        let mut t = 0i64;
        for (n, step) in &steps {
            for _ in 0..*n {
                dts.push(t);
                t += i64::from(*step);
            }
        }
        let mut shift = Vec::with_capacity(count);
        for (n, s) in &shifts {
            shift.extend(std::iter::repeat_n(i64::from(*s), *n as usize));
        }
        // an edit starting later in the media shows from there
        let start = child(trak, b"edts")
            .and_then(|e| child(e, b"elst"))
            .and_then(|l| table(l, 0, 12).first().and_then(|b| u32_at(b, 4)))
            .map_or(0, |t| i64::from(t as i32).max(0));
        let mut samples = Vec::with_capacity(count);
        for (i, (at, size)) in places.iter().enumerate() {
            let data = file.get(*at as usize..*at as usize + *size as usize)?.to_vec();
            let pts = dts.get(i).copied().unwrap_or(0) + shift.get(i).copied().unwrap_or(0) - start;
            let us = (pts as f64 * 1e6 / f64::from(timescale)).round() as i64;
            let key = keys.as_ref().is_none_or(|k| k.contains(&(i as u32 + 1)));
            samples.push((data, us, key));
        }
        return Some(Track { width, height, sps, pps, samples });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const SPS: [u8; 6] = [0x67, 0x64, 0x00, 0x28, 0xAC, 0xD9];
    const PPS: [u8; 4] = [0x68, 0xEB, 0xE3, 0xCB];

    fn stream(units: &[&[u8]]) -> Vec<u8> {
        units.iter().flat_map(|u| [&[0u8, 0, 0, 1][..], u].concat()).collect()
    }

    #[test]
    fn byte_streams_and_prefixed_data_split_into_units() {
        let s = stream(&[&SPS, &PPS, &[0x65, 1, 2, 0, 0]]);
        let u = units(&s);
        assert_eq!(u.len(), 3);
        assert_eq!(u[0], &SPS);
        // a trailing zero before a three-byte code is the code's
        let s = [&[0, 0, 1, 0x09, 0xF0, 0][..], &[0, 0, 1, 0x41, 7]].concat();
        assert_eq!(units(&s), vec![&[0x09, 0xF0][..], &[0x41, 7]]);
        let prefixed = [&[0, 0, 0, 2, 0x41, 9][..], &[0, 0, 0, 1, 0x01]].concat();
        assert_eq!(prefixed_units(&prefixed), vec![&[0x41, 9][..], &[0x01]]);
        // a length of 256 or more starts like a start code: still lengths
        let long = [&[0, 0, 1, 2][..], &[0x41; 258]].concat();
        assert_eq!(prefixed_units(&long).len(), 1);
    }

    fn movie(container: Container, order: &[(i64, bool)]) -> Vec<u8> {
        let mut w = MovieWriter::new(Cursor::new(Vec::new()), container, 320, 240, 24).unwrap();
        w.config(&stream(&[&SPS, &PPS]));
        for (i, &(frame, key)) in order.iter().enumerate() {
            let t = if key { 0x65 } else { 0x41 };
            let au = stream(&[&[0x09, 0xF0], &[t, i as u8, 0xAA, 0xBB]]);
            w.sample(&au, frame * 1_000_000 / 24, false).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn a_movie_reads_back_its_samples_and_times() {
        for container in [Container::Mp4, Container::QuickTime] {
            let file = movie(container, &[(0, true), (1, false), (2, false), (3, true)]);
            let brand: &[u8] = if container == Container::Mp4 { b"isom" } else { b"qt  " };
            assert_eq!(&file[8..12], brand);
            let track = read_track(&file).unwrap();
            assert_eq!((track.width, track.height), (320, 240));
            assert_eq!((track.sps.as_slice(), track.pps.as_slice()), (&SPS[..], &PPS[..]));
            assert_eq!(track.samples.len(), 4);
            let times: Vec<i64> = track.samples.iter().map(|s| s.1).collect();
            assert_eq!(times, vec![0, 41_667, 83_333, 125_000]);
            let keys: Vec<bool> = track.samples.iter().map(|s| s.2).collect();
            assert_eq!(keys, vec![true, false, false, true]);
            // delimiters left out, the units length-prefixed
            assert_eq!(track.samples[1].0, vec![0, 0, 0, 4, 0x41, 1, 0xAA, 0xBB]);
            assert!(child(child(&file, b"moov").unwrap(), b"trak").is_some());
            let mdat = children(&file).into_iter().find(|(k, _)| k == b"mdat").unwrap().1;
            assert_eq!(mdat.len(), 4 * 8);
        }
    }

    #[test]
    fn reordered_frames_get_composition_offsets_and_an_edit() {
        // decoding order I0 P3 B1 B2: shown in order after a frame's delay
        let file = movie(Container::Mp4, &[(0, true), (3, false), (1, false), (2, false)]);
        let track = read_track(&file).unwrap();
        let times: Vec<i64> = track.samples.iter().map(|s| s.1).collect();
        assert_eq!(times, vec![0, 125_000, 41_667, 83_333]);
        let trak = child(child(&file, b"moov").unwrap(), b"trak").unwrap();
        assert!(child(trak, b"edts").is_some());
    }

    #[test]
    fn the_colour_tags_and_parameter_sets_are_in_the_description() {
        let file = movie(Container::Mp4, &[(0, true)]);
        let at = file.windows(4).position(|w| w == b"colr").unwrap();
        assert_eq!(&file[at + 4..at + 15], &[b'n', b'c', b'l', b'x', 0, 1, 0, 13, 0, 1, 0]);
        let at = file.windows(4).position(|w| w == b"avcC").unwrap();
        assert_eq!(&file[at + 4..at + 8], &[1, 0x64, 0x00, 0x28]);
        let qt = movie(Container::QuickTime, &[(0, true)]);
        assert!(qt.windows(4).any(|w| w == b"nclc"));
        assert!(qt.windows(4).any(|w| w == b"mhlr"));
    }
}
