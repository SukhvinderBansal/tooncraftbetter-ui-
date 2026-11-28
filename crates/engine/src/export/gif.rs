//! Animated GIF files.
//!
//! Each frame gets its own colour table. Its colours are cut to a number of bits shared out among
//! red, green and blue (green first, then red, then blue), starting from the export's bit depth and
//! going down a bit at a time until the colours the frame uses fit in the table beside its
//! transparent entry; with dithering on, a 4 × 4 ordered pattern is added before the cut. A pixel
//! whose alpha is under the threshold is transparent. Frames repeat forever.
//!
//! A frame like the last one makes the last one last longer. A frame without transparency, cut to
//! the same bits as the one before, writes the pixels that didn't change as transparent, so the
//! one before shows through; a frame with transparency has the one before cleared away first.

use std::io::{self, Write};

use super::frames::gif_delay;

/// The bits red, green and blue get at each bit depth (0..16).
const RED_BITS: [u32; 17] = [0, 0, 1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4, 4, 5, 5, 5];
const GREEN_BITS: [u32; 17] = [0, 1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4, 4, 5, 5, 5, 6];
const BLUE_BITS: [u32; 17] = [0, 0, 0, 1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4, 4, 5, 5];

/// The ordered dither's pattern, sixteenths of a step in 16 bits.
const DITHER: [u32; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

/// The options of a GIF export.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GifOptions {
    /// 1..16.
    pub bit_depth: u32,
    pub dithering: bool,
    /// Pixels with less alpha than this (0..255) are transparent.
    pub alpha_threshold: u8,
}

/// A frame's colours cut to its bits: one value a pixel, `transparent` for transparent ones.
struct Cooked {
    values: Vec<u32>,
    bits: (u32, u32, u32),
    transparent: u32,
}

impl Cooked {
    fn total(&self) -> u32 {
        self.bits.0 + self.bits.1 + self.bits.2
    }
}

/// `rgba` (`width` across) cut to `depth` bits.
fn cook(rgba: &[u8], width: usize, depth: usize, opts: &GifOptions) -> Cooked {
    let rb = RED_BITS.get(depth).copied().unwrap_or(5);
    let gb = GREEN_BITS.get(depth).copied().unwrap_or(6);
    let bb = BLUE_BITS.get(depth).copied().unwrap_or(5);
    let total = rb + gb + bb;
    let transparent = 1u32 << total;
    // each channel stretched to 16 bits so its top bits land evenly, with room for the dither
    let gain = |bits: u32| ((255.0 - ((1u32 << (8 - bits)) - 1) as f32) / 255.0 * 257.0) as u32;
    let (gr, gg, gbl) = (gain(rb), gain(gb), gain(bb));
    let values = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .map(|(i, &[r, g, b, a])| {
            if a < opts.alpha_threshold {
                return transparent;
            }
            let d = if opts.dithering {
                DITHER.get((i % width) & 3 | ((i / width) & 3) << 2).copied().unwrap_or(0) << 12
            } else {
                0
            };
            let level = |c: u8, gain: u32, bits: u32| {
                let v = ((d >> bits) + u32::from(c) * gain).min(0xFFFF);
                if bits == 0 { 0 } else { v >> (16 - bits) }
            };
            level(r, gr, rb) | level(g, gg, gb) << rb | level(b, gbl, bb) << (rb + gb)
        })
        .collect();
    Cooked { values, bits: (rb, gb, bb), transparent }
}

/// `rgba` (`width` across) cut from `depth` bits down a bit at a time until the colours it uses
/// fit in a table beside its transparent entry; how many colours it uses.
fn cut(rgba: &[u8], width: usize, mut depth: usize, opts: &GifOptions) -> (Cooked, usize) {
    loop {
        let cooked = cook(rgba, width, depth, opts);
        let mut used = std::collections::HashSet::new();
        for &v in &cooked.values {
            used.insert(v);
        }
        let colours = used.iter().filter(|&&v| v != cooked.transparent).count();
        if colours < 256 || depth <= 1 {
            return (cooked, colours);
        }
        depth -= 1;
    }
}

/// `rgba` (premultiplied, `width` across) as a GIF of `opts` shows it as its first frame: its
/// colours cut as the export cuts them, the pixels under the threshold clear, the rest opaque.
pub fn as_shown(rgba: &[u8], width: u32, opts: GifOptions) -> Vec<u8> {
    let opts = GifOptions { bit_depth: opts.bit_depth.clamp(1, 16), ..opts };
    let (cooked, _) = cut(rgba, width.max(1) as usize, opts.bit_depth as usize, &opts);
    let (rb, gb, bb) = cooked.bits;
    cooked
        .values
        .iter()
        .flat_map(|&v| {
            if v == cooked.transparent {
                [0, 0, 0, 0]
            } else {
                let (r, g, b) = (v & ((1 << rb) - 1), (v >> rb) & ((1 << gb) - 1), v >> (rb + gb));
                [widen(r, rb), widen(g, gb), widen(b, bb), 255]
            }
        })
        .collect()
}

/// A channel's `bits`-bit level stretched back to 8 bits by repeating its bits (four times over,
/// so a one-bit level of 1 is 240).
fn widen(level: u32, bits: u32) -> u8 {
    if bits == 0 {
        return 0;
    }
    let v = (level << (8 - bits)) & 0xFF;
    ((v | v >> bits | v >> (2 * bits) | v >> (3 * bits)) & 0xFF) as u8
}

/// Writes an animated GIF frame by frame.
pub struct GifWriter<W: Write> {
    out: W,
    width: u32,
    height: u32,
    opts: GifOptions,
    /// The frame waiting to be written (it may last longer yet) and how long it lasts so far.
    pending: Option<(Vec<u8>, f64)>,
    /// The last written frame's colours as cut, and how many it used.
    previous: Option<(Cooked, usize)>,
    /// Frames are written whole once the next one is known: the last one's bytes, its flags'
    /// place among them.
    held: Option<(Vec<u8>, usize)>,
}

impl<W: Write> GifWriter<W> {
    /// Starts a GIF of `width` × `height` (at least one pixel each way) that repeats forever.
    pub fn new(mut out: W, width: u32, height: u32, opts: GifOptions) -> io::Result<GifWriter<W>> {
        let (width, height) = (width.clamp(1, 0xFFFF), height.clamp(1, 0xFFFF));
        let mut head = b"GIF89a".to_vec();
        head.extend_from_slice(&(width as u16).to_le_bytes());
        head.extend_from_slice(&(height as u16).to_le_bytes());
        // no colour table for the whole file; 8 bits a channel
        head.extend_from_slice(&[0x70, 0, 0]);
        head.extend_from_slice(&[0x21, 0xFF, 11]);
        head.extend_from_slice(b"NETSCAPE2.0");
        head.extend_from_slice(&[3, 1, 0, 0, 0]);
        out.write_all(&head)?;
        let opts = GifOptions { bit_depth: opts.bit_depth.clamp(1, 16), ..opts };
        Ok(GifWriter { out, width, height, opts, pending: None, previous: None, held: None })
    }

    /// Adds a frame (premultiplied RGBA, the file's size) lasting `seconds`.
    pub fn frame(&mut self, rgba: &[u8], seconds: f64) -> io::Result<()> {
        if let Some((pixels, time)) = &mut self.pending {
            if pixels.as_slice() == rgba {
                *time += seconds;
                return Ok(());
            }
            let (pixels, time) = (std::mem::take(pixels), *time);
            self.write_frame(&pixels, time)?;
        }
        self.pending = Some((rgba.to_vec(), seconds));
        Ok(())
    }

    /// Writes the last frame and the file's end; the writer back.
    pub fn finish(mut self) -> io::Result<W> {
        if let Some((pixels, time)) = self.pending.take() {
            self.write_frame(&pixels, time)?;
        }
        if let Some((bytes, _)) = self.held.take() {
            self.out.write_all(&bytes)?;
        }
        self.out.write_all(&[0x3B])?;
        self.out.flush()?;
        Ok(self.out)
    }

    fn write_frame(&mut self, rgba: &[u8], seconds: f64) -> io::Result<()> {
        let (w, h) = (self.width as usize, self.height as usize);
        let mut px = rgba.to_vec();
        px.resize(w * h * 4, 0);
        // start no higher than a little above the last frame's depth (the fewer colours it used,
        // the more above): frames tend to be alike
        let mut depth = self.opts.bit_depth as usize;
        if let Some((prev, count)) = &self.previous {
            depth = depth.min(prev.total() as usize + 160 / (*count).max(1));
        }
        let (cooked, colours) = cut(&px, w, depth, &self.opts);
        // the table: transparent first, then each colour used, in the order of its value
        let mut used: Vec<u32> = cooked.values.iter().copied().filter(|&v| v != cooked.transparent).collect();
        used.sort_unstable();
        used.dedup();
        let mut index = std::collections::HashMap::with_capacity(used.len());
        let mut table = vec![0u8, 0, 0];
        let (rb, gb, bb) = cooked.bits;
        for (i, &v) in used.iter().enumerate() {
            index.insert(v, (i + 1) as u8);
            let (r, g, b) = (v & ((1 << rb) - 1), (v >> rb) & ((1 << gb) - 1), v >> (rb + gb));
            table.extend_from_slice(&[widen(r, rb), widen(g, gb), widen(b, bb)]);
        }
        let entries = used.len() + 1;
        let table_bits = (usize::BITS - (entries - 1).leading_zeros()).max(2);
        table.resize(3usize << table_bits, 0);
        let has_transparent = cooked.values.contains(&cooked.transparent);
        let same_bits = self.previous.as_ref().is_some_and(|(p, _)| p.bits == cooked.bits);
        let unchanged = |i: usize, v: u32| {
            same_bits && !has_transparent && self.previous.as_ref().and_then(|(p, _)| p.values.get(i)) == Some(&v)
        };
        let indices: Vec<u8> = cooked
            .values
            .iter()
            .enumerate()
            .map(
                |(i, &v)| {
                    if v == cooked.transparent || unchanged(i, v) { 0 } else { index.get(&v).copied().unwrap_or(0) }
                },
            )
            .collect();
        // the frame before is cleared away under a frame with transparency
        if let Some((bytes, flags)) = self.held.take() {
            let mut bytes = bytes;
            if has_transparent && let Some(f) = bytes.get_mut(flags) {
                *f = 0x09;
            }
            self.out.write_all(&bytes)?;
        }
        let mut bytes = vec![0x21, 0xF9, 4];
        let flags = bytes.len();
        // kept in place, entry 0 transparent
        bytes.push(0x05);
        bytes.extend_from_slice(&gif_delay(seconds).to_le_bytes());
        bytes.extend_from_slice(&[0, 0]);
        bytes.push(0x2C);
        bytes.extend_from_slice(&[0, 0, 0, 0]);
        bytes.extend_from_slice(&(self.width as u16).to_le_bytes());
        bytes.extend_from_slice(&(self.height as u16).to_le_bytes());
        bytes.push(0x80 | (table_bits - 1) as u8);
        bytes.extend_from_slice(&table);
        bytes.push(table_bits as u8);
        let data = lzw(&indices, table_bits);
        for block in data.chunks(255) {
            bytes.push(block.len() as u8);
            bytes.extend_from_slice(block);
        }
        bytes.push(0);
        self.held = Some((bytes, flags));
        self.previous = Some((cooked, colours));
        Ok(())
    }
}

/// `indices` packed by GIF's LZW with codes starting at `min_bits` + 1 bits.
fn lzw(indices: &[u8], min_bits: u32) -> Vec<u8> {
    let clear = 1u32 << min_bits;
    let end = clear + 1;
    let mut out = Vec::new();
    let (mut acc, mut n) = (0u64, 0u32);
    let mut put = |code: u32, bits: u32, out: &mut Vec<u8>| {
        acc |= u64::from(code) << n;
        n += bits;
        while n >= 8 {
            out.push((acc & 0xFF) as u8);
            acc >>= 8;
            n -= 8;
        }
    };
    // each code's follower by byte: (prefix code << 8 | byte) to its code
    let mut dict: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    let mut next = end + 1;
    let mut bits = min_bits + 1;
    put(clear, bits, &mut out);
    let mut iter = indices.iter();
    let Some(&first) = iter.next() else {
        put(end, bits, &mut out);
        if n > 0 {
            out.push((acc & 0xFF) as u8);
        }
        return out;
    };
    let mut prefix = u32::from(first);
    for &b in iter {
        let key = prefix << 8 | u32::from(b);
        if let Some(&code) = dict.get(&key) {
            prefix = code;
            continue;
        }
        put(prefix, bits, &mut out);
        if next < 4096 {
            dict.insert(key, next);
            if next == 1 << bits && bits < 12 {
                bits += 1;
            }
            next += 1;
        } else {
            put(clear, bits, &mut out);
            dict.clear();
            next = end + 1;
            bits = min_bits + 1;
        }
        prefix = u32::from(b);
    }
    put(prefix, bits, &mut out);
    put(end, bits, &mut out);
    if n > 0 {
        out.push((acc & 0xFF) as u8);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GIF's LZW unpacked, for checking.
    fn unlzw(data: &[u8], min_bits: u32) -> Vec<u8> {
        let clear = 1u32 << min_bits;
        let end = clear + 1;
        let mut table: Vec<Vec<u8>> = (0..clear).map(|i| vec![i as u8]).collect();
        table.push(vec![]);
        table.push(vec![]);
        let mut bits = min_bits + 1;
        let (mut acc, mut n, mut pos) = (0u64, 0u32, 0usize);
        let mut out = Vec::new();
        let mut prev: Option<Vec<u8>> = None;
        loop {
            while n < bits {
                acc |= u64::from(data[pos]) << n;
                pos += 1;
                n += 8;
            }
            let code = (acc & ((1 << bits) - 1)) as u32;
            acc >>= bits;
            n -= bits;
            if code == clear {
                table.truncate(end as usize + 1);
                bits = min_bits + 1;
                prev = None;
                continue;
            }
            if code == end {
                return out;
            }
            let entry = if (code as usize) < table.len() {
                table[code as usize].clone()
            } else {
                let p = prev.clone().unwrap();
                let mut e = p.clone();
                e.push(p[0]);
                e
            };
            out.extend_from_slice(&entry);
            if let Some(p) = prev {
                let mut e = p.clone();
                e.push(entry[0]);
                table.push(e);
                if table.len() == (1 << bits) as usize && bits < 12 {
                    bits += 1;
                }
            }
            prev = Some(entry);
        }
    }

    #[test]
    fn lzw_packs_what_it_unpacks_to() {
        let data: Vec<u8> = (0..20_000u32).map(|i| ((i * 7 + i / 13) % 5) as u8).collect();
        assert_eq!(unlzw(&lzw(&data, 3), 3), data);
        let noise: Vec<u8> = (0..30_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        assert_eq!(unlzw(&lzw(&noise, 8), 8), noise);
        assert_eq!(unlzw(&lzw(&[1], 2), 2), vec![1]);
        assert!(unlzw(&lzw(&[], 2), 2).is_empty());
    }

    #[test]
    fn colours_are_cut_to_their_bits_and_widened_back() {
        let opts = GifOptions { bit_depth: 16, dithering: false, alpha_threshold: 128 };
        let c = cook(&[255, 0, 128, 255, 10, 20, 30, 100], 2, 16, &opts);
        assert_eq!(c.bits, (5, 6, 5));
        assert_eq!(c.values[1], c.transparent);
        let v = c.values[0];
        assert_eq!((v & 31, (v >> 5) & 63, v >> 11), (31, 0, 15));
        assert_eq!((widen(31, 5), widen(0, 6), widen(15, 5)), (255, 0, 123));
        assert_eq!((widen(1, 1), widen(2, 2), widen(5, 3)), (240, 170, 182));
        // dithering moves some pixels of a flat colour to the next level
        let flat = [[100u8, 100, 100, 255]; 16].concat();
        let d = cook(&flat, 4, 6, &GifOptions { dithering: true, ..opts });
        let mut levels: Vec<u32> = d.values.clone();
        levels.sort_unstable();
        levels.dedup();
        assert!(levels.len() > 1);
        let plain = cook(&flat, 4, 6, &opts);
        assert!(plain.values.iter().all(|&v| v == plain.values[0]));
    }

    /// The frames of a GIF file: each one's delay, transparent flag and disposal, and its pixels'
    /// colours (none for transparent).
    type Frame = (u16, u8, Vec<Option<[u8; 3]>>);

    fn read(file: &[u8]) -> Vec<Frame> {
        assert_eq!(&file[..6], b"GIF89a");
        let mut at = 13;
        let mut frames = Vec::new();
        let mut gce = (0u16, 0u8, 0u8);
        loop {
            match file[at] {
                0x21 => {
                    let label = file[at + 1];
                    if label == 0xF9 {
                        gce = (u16::from_le_bytes([file[at + 4], file[at + 5]]), file[at + 3], file[at + 6]);
                    }
                    at += 2;
                    while file[at] != 0 {
                        at += file[at] as usize + 1;
                    }
                    at += 1;
                }
                0x2C => {
                    let packed = file[at + 9];
                    let size = 3usize << ((packed & 7) + 1);
                    let table = &file[at + 10..at + 10 + size];
                    at += 10 + size;
                    let min = file[at] as u32;
                    at += 1;
                    let mut data = Vec::new();
                    while file[at] != 0 {
                        let n = file[at] as usize;
                        data.extend_from_slice(&file[at + 1..at + 1 + n]);
                        at += n + 1;
                    }
                    at += 1;
                    let px = unlzw(&data, min)
                        .iter()
                        .map(|&i| {
                            let i = i as usize;
                            (gce.1 & 1 == 0 || i != gce.2 as usize)
                                .then(|| [table[i * 3], table[i * 3 + 1], table[i * 3 + 2]])
                        })
                        .collect();
                    frames.push((gce.0, gce.1, px));
                }
                0x3B => return frames,
                b => panic!("unexpected block {b:#x}"),
            }
        }
    }

    #[test]
    fn a_frame_as_shown_is_the_first_frame_the_gif_shows() {
        // a gradient over 64 × 4 with a clear corner, cut to 4 bits, dithered or not
        let (w, h) = (64u32, 4u32);
        let mut px = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let a = if x < 2 && y < 2 { 0 } else { 255 };
                px.extend_from_slice(&[(x * 4) as u8, (255 - x * 3) as u8, (y * 60) as u8, a]);
            }
        }
        for dithering in [false, true] {
            let opts = GifOptions { bit_depth: 4, dithering, alpha_threshold: 128 };
            let shown = as_shown(&px, w, opts);
            let mut gif = GifWriter::new(Vec::new(), w, h, opts).unwrap();
            gif.frame(&px, 0.1).unwrap();
            let frames = read(&gif.finish().unwrap());
            let want: Vec<u8> =
                frames[0].2.iter().flat_map(|c| c.map_or([0, 0, 0, 0], |[r, g, b]| [r, g, b, 255])).collect();
            assert_eq!(shown, want, "dithering {dithering}");
            let mut colours: Vec<&[u8]> = shown.chunks(4).filter(|p| p[3] == 255).collect();
            colours.sort_unstable();
            colours.dedup();
            assert!(colours.len() <= 16, "{}", colours.len());
            assert_eq!(&shown[..4], &[0, 0, 0, 0]);
        }
        // many colours at 16 bits come down until they fit the table
        let noise: Vec<u8> =
            (0..64u32 * 64).flat_map(|i| [(i * 7) as u8, (i * 13) as u8, (i * 29) as u8, 255]).collect();
        let shown = as_shown(&noise, 64, GifOptions { bit_depth: 16, dithering: false, alpha_threshold: 1 });
        let mut colours: Vec<&[u8]> = shown.chunks(4).collect();
        colours.sort_unstable();
        colours.dedup();
        assert!(colours.len() < 256, "{}", colours.len());
    }

    #[test]
    fn frames_repeat_merge_and_show_through() {
        let opts = GifOptions { bit_depth: 16, dithering: false, alpha_threshold: 128 };
        let red = [255u8, 0, 0, 255].repeat(4);
        let mut half = red.clone();
        half[4..8].copy_from_slice(&[0, 0, 255, 255]);
        let mut clear = red.clone();
        clear[0..4].copy_from_slice(&[0, 0, 0, 0]);
        let mut gif = GifWriter::new(Vec::new(), 2, 2, opts).unwrap();
        gif.frame(&red, 1.0 / 24.0).unwrap();
        gif.frame(&red, 1.0 / 24.0).unwrap();
        gif.frame(&half, 1.0 / 24.0).unwrap();
        gif.frame(&clear, 1.0 / 24.0).unwrap();
        let file = gif.finish().unwrap();
        assert!(file.windows(11).any(|w| w == b"NETSCAPE2.0"));
        let frames = read(&file);
        assert_eq!(frames.len(), 3);
        // the two alike frames made one of 8 hundredths
        assert_eq!(frames[0].0, 8);
        assert_eq!(frames[0].2, vec![Some([255, 0, 0]); 4]);
        // the next one writes only its changed pixel; the rest show through
        assert_eq!(frames[1].0, 4);
        assert_eq!(frames[1].2, vec![None, Some([0, 0, 255]), None, None]);
        // under a frame with transparency the one before is cleared away (disposal 2)
        assert_eq!(frames[1].1, 0x09);
        assert_eq!(frames[2].1, 0x05);
        assert_eq!(frames[2].2, vec![None, Some([255, 0, 0]), Some([255, 0, 0]), Some([255, 0, 0])]);
    }

    #[test]
    fn many_colours_go_down_in_bits_until_they_fit() {
        let opts = GifOptions { bit_depth: 16, dithering: false, alpha_threshold: 0 };
        let (w, h) = (64u32, 64u32);
        let px: Vec<u8> = (0..w * h).flat_map(|i| [(i % w * 4) as u8, (i / w * 4) as u8, 128, 255]).collect();
        let mut gif = GifWriter::new(Vec::new(), w, h, opts).unwrap();
        gif.frame(&px, 0.1).unwrap();
        let file = gif.finish().unwrap();
        let frames = read(&file);
        let mut colours: Vec<[u8; 3]> = frames[0].2.iter().flatten().copied().collect();
        colours.sort_unstable();
        colours.dedup();
        assert!(colours.len() < 256 && colours.len() > 64, "{}", colours.len());
        assert_eq!(frames[0].0, 10);
    }
}
