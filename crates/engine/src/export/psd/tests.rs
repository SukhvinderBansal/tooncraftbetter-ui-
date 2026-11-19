use super::*;

/// A PSD as the tests read it back.
pub(crate) struct File {
    pub width: u32,
    pub height: u32,
    pub resources: Vec<(u16, Vec<u8>)>,
    /// Bottom first, as the file keeps them.
    pub records: Vec<Rec>,
    /// R, G, B, A.
    pub composite: Vec<Vec<u8>>,
}

pub(crate) struct Rec {
    /// Left, top, right, bottom.
    pub rect: [i32; 4],
    /// Each channel's id and its pixels, unpacked.
    pub channels: Vec<(i16, Vec<u8>)>,
    pub blend: [u8; 4],
    pub opacity: u8,
    pub clipping: u8,
    pub flags: u8,
    pub name: String,
    /// Each block's key and data (with its padding).
    pub blocks: Vec<([u8; 4], Vec<u8>)>,
    pub ranges: Vec<u8>,
}

impl Rec {
    pub fn block(&self, key: &[u8; 4]) -> Option<&[u8]> {
        self.blocks.iter().find(|(k, _)| k == key).map(|(_, d)| d.as_slice())
    }

    /// Its full name from `luni`.
    pub fn unicode_name(&self) -> Option<String> {
        let d = self.block(b"luni")?;
        let n = u32::from_be_bytes(d[..4].try_into().ok()?) as usize;
        let units: Vec<u16> = (0..n).map(|i| u16::from_be_bytes([d[4 + 2 * i], d[5 + 2 * i]])).collect();
        String::from_utf16(&units).ok()
    }

    /// Its pixel at `x`, `y` on the canvas (straight RGBA; clear outside it).
    pub fn pixel(&self, x: i32, y: i32) -> [u8; 4] {
        let [l, t, r, b] = self.rect;
        if x < l || x >= r || y < t || y >= b {
            return [0; 4];
        }
        let i = ((y - t) * (r - l) + (x - l)) as usize;
        let c = |id: i16| self.channels.iter().find(|(k, _)| *k == id).map_or(0, |(_, p)| p[i]);
        [c(0), c(1), c(2), c(-1)]
    }
}

struct Cursor<'a> {
    b: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn take(&mut self, n: usize) -> &[u8] {
        let s = &self.b[self.at..self.at + n];
        self.at += n;
        s
    }
    fn u8(&mut self) -> u8 {
        self.take(1)[0]
    }
    fn u16(&mut self) -> u16 {
        u16::from_be_bytes(self.take(2).try_into().unwrap())
    }
    fn u32(&mut self) -> u32 {
        u32::from_be_bytes(self.take(4).try_into().unwrap())
    }
    fn key(&mut self) -> [u8; 4] {
        self.take(4).try_into().unwrap()
    }
}

/// PackBits undone.
pub(crate) fn unpack(mut packed: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let [n, rest @ ..] = packed {
        let n = *n as i8;
        if n >= 0 {
            let k = n as usize + 1;
            out.extend_from_slice(&rest[..k]);
            packed = &rest[k..];
        } else {
            out.extend(std::iter::repeat_n(rest[0], (1 - i16::from(n)) as usize));
            packed = &rest[1..];
        }
    }
    out
}

/// A channel: its compression, then (packed) its row sizes and rows.
fn channel(c: &mut Cursor<'_>, w: usize, h: usize) -> Vec<u8> {
    let compression = c.u16();
    if compression == 0 {
        return c.take(w * h).to_vec();
    }
    assert_eq!(compression, 1);
    let sizes: Vec<usize> = (0..h).map(|_| c.u16() as usize).collect();
    let mut out = Vec::new();
    for s in sizes {
        let row = unpack(c.take(s));
        assert_eq!(row.len(), w);
        out.extend(row);
    }
    out
}

/// Reads a PSD back, checking its lengths as it goes.
pub(crate) fn read(b: &[u8]) -> File {
    let mut c = Cursor { b, at: 0 };
    assert_eq!(&c.key(), b"8BPS");
    assert_eq!(c.u16(), 1);
    c.take(6);
    assert_eq!(c.u16(), 4);
    let height = c.u32();
    let width = c.u32();
    assert_eq!((c.u16(), c.u16()), (8, 3));
    let colour = c.u32() as usize;
    c.take(colour);
    let end = c.u32() as usize + c.at;
    let mut resources = Vec::new();
    while c.at < end {
        assert_eq!(&c.key(), b"8BIM");
        let id = c.u16();
        let name = c.u8() as usize;
        c.take(name + (name + 1) % 2);
        let size = c.u32() as usize;
        resources.push((id, c.take(size).to_vec()));
        c.take(size % 2);
    }
    assert_eq!(c.at, end);
    let section_end = c.u32() as usize + c.at;
    let info_end = c.u32() as usize + c.at;
    let count = c.u16() as i16;
    assert!(count >= 0, "the count is written positive");
    let mut records = Vec::new();
    let mut lengths = Vec::new();
    for _ in 0..count {
        let (top, left, bottom, right) = (c.u32() as i32, c.u32() as i32, c.u32() as i32, c.u32() as i32);
        let n = c.u16();
        let ids: Vec<(i16, usize)> = (0..n).map(|_| (c.u16() as i16, c.u32() as usize)).collect();
        assert_eq!(&c.key(), b"8BIM");
        let blend = c.key();
        let (opacity, clipping, flags) = (c.u8(), c.u8(), c.u8());
        assert_eq!(c.u8(), 0);
        let extra_end = c.u32() as usize + c.at;
        let mask = c.u32() as usize;
        c.take(mask);
        let ranges_len = c.u32() as usize;
        let ranges = c.take(ranges_len).to_vec();
        let name_len = c.u8() as usize;
        let name = String::from_utf8_lossy(c.take(name_len)).into_owned();
        c.take((4 - (1 + name_len) % 4) % 4);
        let mut blocks = Vec::new();
        while c.at < extra_end {
            assert_eq!(&c.key(), b"8BIM");
            let key = c.key();
            let size = c.u32() as usize;
            blocks.push((key, c.take(size).to_vec()));
        }
        assert_eq!(c.at, extra_end);
        lengths.push(ids.clone());
        records.push(Rec {
            rect: [left, top, right, bottom],
            channels: ids.iter().map(|(id, _)| (*id, Vec::new())).collect(),
            blend,
            opacity,
            clipping,
            flags,
            name,
            blocks,
            ranges,
        });
    }
    for (r, ids) in records.iter_mut().zip(&lengths) {
        let [l, t, rt, bt] = r.rect;
        let (w, h) = ((rt - l).max(0) as usize, (bt - t).max(0) as usize);
        for (k, (_, len)) in ids.iter().enumerate() {
            let start = c.at;
            r.channels[k].1 = channel(&mut c, w, h);
            assert_eq!(c.at - start, *len, "a channel's length as recorded");
        }
    }
    assert!(info_end - c.at <= 1);
    c.at = info_end;
    assert_eq!(c.u32(), 0);
    assert_eq!(c.at, section_end);
    assert_eq!(c.u16(), 1);
    let (w, h) = (width as usize, height as usize);
    let sizes: Vec<usize> = (0..4 * h).map(|_| c.u16() as usize).collect();
    let composite = sizes
        .chunks(h.max(1))
        .map(|rows| rows.iter().flat_map(|s| unpack(c.take(*s))).collect::<Vec<u8>>())
        .collect::<Vec<_>>();
    assert!(composite.iter().all(|p| p.len() == w * h));
    assert_eq!(c.at, b.len());
    File { width, height, resources, records, composite }
}

fn layer<'a>(name: &'a str, kind: PsdKind<'a>) -> PsdLayer<'a> {
    PsdLayer {
        name,
        kind,
        opacity: 1.0,
        visible: true,
        blend: Some(BlendMode::Normal),
        clipped: false,
        alpha_locked: false,
        timing: None,
    }
}

#[test]
fn packbits_repeats_runs_of_three_or_more_and_comes_back_the_same() {
    for row in [vec![], vec![7], vec![1, 1, 1, 1, 2, 3, 4, 4, 4, 9], vec![5; 300], (0..=255).collect::<Vec<u8>>()] {
        assert_eq!(unpack(&packbits(&row)), row);
    }
    // a run of 300: runs of at most 128
    assert_eq!(packbits(&[5; 300]), [0x81, 5, 0x81, 5, 0xD5, 5]);
    // two alike stay as they are
    assert_eq!(packbits(&[1, 1, 2]), [2, 1, 1, 2]);
    assert_eq!(packbits(&[1, 1, 1, 2]), [0xFE, 1, 0, 2]);
}

#[test]
fn a_psd_has_its_header_resources_layers_folders_and_picture() {
    let (w, h) = (4u32, 3u32);
    // a half-covering red pixel at (1, 0), premultiplied; a blue layer all over
    let mut red = Raster::new(w, h);
    red.paste(1, 0, 1, 1, &[128, 0, 0, 128]);
    let mut blue = Raster::new(w, h);
    blue.paste(0, 0, w, h, &[0, 0, 255, 255].repeat((w * h) as usize));
    let layers = [
        PsdLayer { blend: None, ..layer("Group", PsdKind::GroupStart { open: false, scene: false }) },
        PsdLayer {
            opacity: 0.5,
            visible: false,
            blend: Some(BlendMode::Multiply),
            clipped: true,
            alpha_locked: true,
            ..layer("Rouge é", PsdKind::Pixels(&red))
        },
        layer("", PsdKind::GroupEnd),
        layer("Blue", PsdKind::Pixels(&blue)),
        layer("Background", PsdKind::Solid([255, 255, 255])),
    ];
    let composite = [100, 50, 0, 200].repeat((w * h) as usize);
    let f = read(&psd(w, h, "Test", &layers, &composite, PsdTimeline::Still));
    assert_eq!((f.width, f.height), (w, h));
    // what wrote it, 72 an inch, the next id after the records
    assert_eq!(f.resources.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [1057, 1005, 1044]);
    let version = &f.resources[0].1;
    assert_eq!((&version[..5], &version[5..9]), (&[0, 0, 0, 1, 1][..], &[0, 0, 0, 5][..]));
    assert_eq!(&f.resources[1].1[..8], &[0, 72, 0, 0, 0, 1, 0, 1]);
    assert_eq!(f.resources[2].1, 6u32.to_be_bytes());
    // bottom first: the paper, Blue, the folder's end, Rouge, the folder's start
    let names: Vec<&str> = f.records.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Background", "Blue", "</Group Layer>", "Rouge é", "Group"]);
    let [paper, blue, end, red, start] = &f.records[..] else { panic!() };
    // the paper: the whole canvas, opaque white
    assert_eq!((paper.rect, paper.pixel(3, 2)), ([0, 0, 4, 3], [255, 255, 255, 255]));
    // channels R, G, B, alpha; blending ranges for them and the grey
    assert_eq!(blue.channels.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [0, 1, 2, -1]);
    assert_eq!(blue.ranges, [0, 0, 255, 255, 0, 0, 255, 255].repeat(5));
    assert_eq!((&blue.blend, blue.opacity, blue.clipping, blue.flags), (b"norm", 255, 0, 8));
    // ids from 1, bottom first, the folder's end taking none; each block padded with 1 to 4
    let id = |r: &Rec| r.block(b"lyid").map(|d| u32::from_be_bytes(d[..4].try_into().unwrap()));
    assert_eq!([id(paper), id(blue), id(end), id(red), id(start)], [Some(1), Some(2), None, Some(3), Some(4)]);
    assert_eq!(blue.block(b"lyid").unwrap().len(), 8);
    assert_eq!(blue.block(b"fxrp").unwrap(), [0; 20]);
    // the folder's end: plain, its divider kind 3
    assert_eq!((&end.blend, end.opacity, end.channels.len(), end.rect), (b"norm", 255, 0, [0; 4]));
    assert_eq!(end.blocks.len(), 1);
    assert_eq!(&end.block(b"lsct").unwrap()[..12], b"\0\0\0\x038BIMnorm");
    // the red layer: its one pixel, straight, multiply, opacity cut to 127, clipped, hidden, locked
    assert_eq!(red.rect, [1, 0, 2, 1]);
    assert_eq!(red.pixel(1, 0), [255, 0, 0, 128]);
    assert_eq!((&red.blend, red.opacity, red.clipping, red.flags), (b"mul ", 127, 1, 8 | 2 | 1));
    assert_eq!(red.unicode_name().as_deref(), Some("Rouge é"));
    // the folder: closed, Pass Through, no channels
    assert_eq!((&start.blend, start.flags & 16, start.channels.len()), (b"pass", 16, 0));
    assert_eq!(&start.block(b"lsct").unwrap()[..12], b"\0\0\0\x028BIMpass");
    // the flattened picture, straight
    assert_eq!(f.composite[0], vec![128; 12]);
    assert_eq!(f.composite[3], vec![200; 12]);
}

#[test]
fn an_empty_layer_has_no_pixels_and_a_long_name_is_cut_in_the_pascal_name_only() {
    let empty = Raster::new(8, 8);
    let long = "é".repeat(200);
    let f = read(&psd(8, 8, "Test", &[layer(&long, PsdKind::Pixels(&empty))], &[0; 256], PsdTimeline::Still));
    let r = &f.records[0];
    assert_eq!(r.rect, [0; 4]);
    assert!(r.channels.iter().all(|(_, p)| p.is_empty()));
    assert_eq!(r.unicode_name().as_deref(), Some(long.as_str()));
    // 255 bytes: 127 of the two-byte letter and half of one
    assert_eq!(r.name.chars().filter(|c| *c == 'é').count(), 127);
    assert!(r.name.ends_with(char::REPLACEMENT_CHARACTER));
}

#[test]
fn colour_is_written_straight() {
    assert_eq!(unpremultiplied(&[64, 32, 0, 128, 9, 9, 9, 0]), [128, 64, 0, 128, 0, 0, 0, 0]);
}
