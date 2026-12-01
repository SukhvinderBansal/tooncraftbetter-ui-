//! A pixel layer's picture: premultiplied RGBA bytes in square tiles, only the painted ones kept.
//!
//! Tiles are shared between copies (an undo step, a duplicated drawing) and copied on the first
//! change. Each change stamps the tile with a new version, unique across the process, so the
//! renderer can tell which tiles to send to the GPU again without keeping them itself.
//!
//! A picture read from a file can stay packed as the file has it until its pixels are first wanted
//! (see [`Raster::packed`]): its copies share it, so it is unpacked once for all of them, and its
//! packed bytes stay with it, so nothing of it is lost however it is unpacked (or if it can't be).
//! Unpacked, its pixels count against the budget of [`crate::unpack`], which lets go of them again
//! (the least recently drawn first) when the pictures unpacked take more than it.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use crate::geom::IRect;

/// A tile's side in pixels.
pub const TILE: u32 = 64;
/// Bytes in a tile.
pub const TILE_BYTES: usize = (TILE * TILE * 4) as usize;

static NEXT_VERSION: AtomicU64 = AtomicU64::new(1);

/// A new version stamp, never 0 (0 stands for "no tile").
pub fn next_version() -> u64 {
    NEXT_VERSION.fetch_add(1, Ordering::Relaxed)
}

/// One tile: `TILE` × `TILE` premultiplied RGBA pixels, row by row.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub px: Box<[u8]>,
    /// Stamped on every change (see [`next_version`]).
    pub version: u64,
}

impl Tile {
    pub fn transparent() -> Tile {
        Tile { px: vec![0; TILE_BYTES].into_boxed_slice(), version: next_version() }
    }

    /// Whether every pixel is fully transparent.
    pub fn is_clear(&self) -> bool {
        self.px.as_chunks::<4>().0.iter().all(|p| p[3] == 0)
    }
}

type Tiles = Arc<Vec<Option<Arc<Tile>>>>;

/// A picture's tiles as read: its own, or those its packed picture holds (kept for as long as
/// they are read, however soon the picture lets go of them).
enum TilesRef<'a> {
    Own(&'a Tiles),
    Held(Tiles),
}

impl std::ops::Deref for TilesRef<'_> {
    type Target = Vec<Option<Arc<Tile>>>;

    fn deref(&self) -> &Self::Target {
        match self {
            TilesRef::Own(t) => t,
            TilesRef::Held(t) => t,
        }
    }
}

/// Where a packed picture's pixels come from: a file's picture container (`bytes`), whose top
/// left `area` lands with its top left at `at`, its colours in the file's order (blue, green, red).
#[derive(Clone, Debug)]
pub struct PackedSource {
    pub bytes: Arc<[u8]>,
    pub at: (i32, i32),
    pub area: (u32, u32),
}

/// A picture still packed: its tiles while unpacked (shared by every copy of the picture).
#[derive(Debug)]
pub struct Packed {
    tiles: Mutex<Option<Tiles>>,
    /// Whether `tiles` holds them (looked at without the lock).
    unpacked: AtomicBool,
    /// When it was last read (see [`crate::unpack::tick`]).
    used: AtomicU64,
    /// The frame it was last drawn in (see [`crate::unpack::now`]).
    drawn: AtomicU64,
    source: PackedSource,
    size: (u32, u32),
}

static UNPACKED: AtomicU64 = AtomicU64::new(0);

/// How many packed pictures have been unpacked so far in this process.
pub fn unpacked_count() -> u64 {
    UNPACKED.load(Ordering::Relaxed)
}

impl Packed {
    fn new(source: PackedSource, size: (u32, u32)) -> Packed {
        crate::unpack::packed_made(source.bytes.len() as u64);
        Packed {
            tiles: Mutex::new(None),
            unpacked: AtomicBool::new(false),
            used: AtomicU64::new(0),
            drawn: AtomicU64::new(0),
            source,
            size,
        }
    }

    /// Its tiles, unpacked now if they weren't (a damaged picture unpacks clear, its bytes kept).
    /// When the system has no memory for its pixels it reads clear this once and stays packed, to
    /// be tried again (see [`crate::unpack::short_of_memory`]).
    fn tiles(this: &Arc<Packed>) -> Tiles {
        this.mark_used();
        let mut held = this.tiles.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(t) = held.as_ref() {
            return Arc::clone(t);
        }
        let Some(tiles) = this.unpacked_tiles() else {
            drop(held);
            crate::unpack::refused();
            return Raster::new(this.size.0, this.size.1).tiles;
        };
        *held = Some(Arc::clone(&tiles));
        this.unpacked.store(true, Ordering::Release);
        drop(held);
        UNPACKED.fetch_add(1, Ordering::Relaxed);
        crate::unpack::unpacked(this);
        tiles
    }

    /// Its pixels unpacked into tiles: clear when damaged, none when the system refused the memory.
    fn unpacked_tiles(&self) -> Option<Tiles> {
        let mut r = Raster::new(self.size.0, self.size.1);
        let (x, y) = self.source.at;
        let t = match crate::texture::decode_checked(&self.source.bytes) {
            Ok(t) => t,
            Err(crate::texture::Undecoded::NoMemory) => return None,
            // (damaged: it unpacks clear, its bytes kept)
            Err(crate::texture::Undecoded::Damaged) => return Some(r.tiles),
        };
        let (w, h) = (u32::from(t.width), u32::from(t.height));
        let (aw, ah) = (self.source.area.0.min(w), self.source.area.1.min(h));
        let mut px = t.pixels;
        for p in px.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        if (aw, ah) != (w, h) {
            px = px
                .chunks_exact(w as usize * 4)
                .take(ah as usize)
                .flat_map(|row| row.get(..aw as usize * 4).unwrap_or_default().iter().copied())
                .collect();
        }
        r.paste(x, y, aw, ah, &px);
        Some(r.tiles)
    }

    /// Unpacks it now (a worker getting it ready before it is wanted).
    pub fn unpack(this: &Arc<Packed>) {
        Packed::tiles(this);
    }

    /// Whether it is unpacked.
    pub fn is_unpacked(&self) -> bool {
        self.unpacked.load(Ordering::Acquire)
    }

    /// Lets go of its pixels (they are unpacked again when next wanted); whether it held them.
    /// Never waits: one being unpacked or read this moment is left as it is.
    pub(crate) fn let_go(&self) -> bool {
        let Ok(mut held) = self.tiles.try_lock() else { return false };
        let had = held.take().is_some();
        self.unpacked.store(false, Ordering::Release);
        had
    }

    /// Read now (see [`crate::unpack::tick`]).
    pub(crate) fn mark_used(&self) {
        self.used.store(crate::unpack::tick(), Ordering::Relaxed);
    }

    /// Drawn in the frame shown now (see [`crate::unpack::now`]): kept until another is drawn.
    pub(crate) fn mark_drawn(&self) {
        self.drawn.store(crate::unpack::now(), Ordering::Relaxed);
        self.mark_used();
    }

    /// When it was last read (see [`crate::unpack::tick`]).
    pub(crate) fn used(&self) -> u64 {
        self.used.load(Ordering::Relaxed)
    }

    /// The frame it was last drawn in (see [`crate::unpack::now`]).
    pub(crate) fn drawn(&self) -> u64 {
        self.drawn.load(Ordering::Relaxed)
    }

    /// The bytes it takes unpacked, about: its area's.
    pub fn unpacked_bytes(&self) -> u64 {
        u64::from(self.source.area.0) * u64::from(self.source.area.1) * 4
    }

    /// The bytes it takes packed.
    pub fn packed_bytes(&self) -> u64 {
        self.source.bytes.len() as u64
    }
}

impl Drop for Packed {
    fn drop(&mut self) {
        crate::unpack::packed_gone(self.packed_bytes());
    }
}

/// A picture of `width` × `height` pixels in tiles.
#[derive(Clone, Debug)]
pub struct Raster {
    width: u32,
    height: u32,
    cols: u32,
    rows: u32,
    tiles: Tiles,
    /// While the picture is still packed as read: it, whose tiles stand for `tiles`.
    packed: Option<Arc<Packed>>,
    /// Stamped on every change of its tiles (see [`next_version`]; 0 while it was never painted),
    /// and kept by copies: two pictures with one stamp hold the same pixels.
    stamp: u64,
    /// Whether nothing is painted, once looked at: shared by copies until one changes (the
    /// timeline asks it of every drawing on each frame played, and a tile is looked at pixel by
    /// pixel).
    clear: Arc<OnceLock<bool>>,
}

impl PartialEq for Raster {
    fn eq(&self, other: &Raster) -> bool {
        // the same packed picture is the same picture, unpacked or not
        if let (Some(a), Some(b)) = (&self.packed, &other.packed)
            && Arc::ptr_eq(a, b)
        {
            return self.width == other.width && self.height == other.height;
        }
        self.width == other.width
            && self.height == other.height
            && self.tiles().iter().zip(other.tiles().iter()).all(|(a, b)| match (a, b) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a.px == b.px,
                (Some(t), None) | (None, Some(t)) => t.is_clear(),
            })
    }
}

impl Raster {
    /// A clear picture (at least one pixel each way).
    pub fn new(width: u32, height: u32) -> Raster {
        let (width, height) = (width.max(1), height.max(1));
        let (cols, rows) = (width.div_ceil(TILE), height.div_ceil(TILE));
        Raster {
            width,
            height,
            cols,
            rows,
            tiles: Arc::new(vec![None; (cols * rows) as usize]),
            packed: None,
            stamp: 0,
            clear: Arc::new(OnceLock::from(true)),
        }
    }

    /// A picture of `width` × `height` holding `source`'s pixels, left packed until they are first
    /// wanted (then unpacked once for it and all its copies). A file's picture is cropped to what
    /// is painted, so it counts as painted without being unpacked.
    pub fn packed(width: u32, height: u32, source: PackedSource) -> Raster {
        let mut r = Raster::new(width, height);
        r.packed = Some(Arc::new(Packed::new(source, (r.width, r.height))));
        r.stamp = next_version();
        r.clear = Arc::new(OnceLock::from(false));
        r
    }

    /// Its tiles (unpacked now when it was still packed).
    fn tiles(&self) -> TilesRef<'_> {
        match &self.packed {
            Some(p) => TilesRef::Held(Packed::tiles(p)),
            None => TilesRef::Own(&self.tiles),
        }
    }

    /// About to change: unpacked first if it was still packed, and its own from then on.
    fn own(&mut self) {
        if let Some(p) = self.packed.take() {
            self.tiles = Packed::tiles(&p);
        }
    }

    /// Whether its pixels are there to read without unpacking it first.
    pub fn is_unpacked(&self) -> bool {
        self.packed.as_ref().is_none_or(|p| p.is_unpacked())
    }

    /// The packed picture it still is, to unpack ahead of need (none once it is its own).
    pub fn packed_part(&self) -> Option<Arc<Packed>> {
        self.packed.clone()
    }

    /// It is drawn in the frame shown now: kept unpacked until another frame is drawn (see
    /// [`crate::unpack::next_frame`]).
    pub fn mark_drawn(&self) {
        if let Some(p) = &self.packed {
            p.mark_drawn();
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Tiles across and down.
    pub fn grid(&self) -> (u32, u32) {
        (self.cols, self.rows)
    }

    fn slot(&self, tx: u32, ty: u32) -> Option<usize> {
        (tx < self.cols && ty < self.rows).then_some((ty * self.cols + tx) as usize)
    }

    /// The tile at column `tx`, row `ty`, if it was ever painted.
    pub fn tile(&self, tx: u32, ty: u32) -> Option<Arc<Tile>> {
        let i = self.slot(tx, ty)?;
        match &self.packed {
            None => self.tiles.get(i).and_then(Clone::clone),
            Some(_) => self.tiles().get(i).and_then(Clone::clone),
        }
    }

    /// Each tile (none where nothing was ever painted), row by row: for reading all of them, the
    /// picture unpacked (if it was packed) once for the lot.
    pub fn all_tiles(&self) -> Vec<Option<Arc<Tile>>> {
        self.tiles().to_vec()
    }

    /// Changes with every change of its pixels and is kept by copies (0 for a picture never
    /// painted): what tells whether a picture changed without looking at each of its tiles.
    pub fn stamp(&self) -> u64 {
        self.stamp
    }

    /// The tile's version, 0 for none.
    pub fn tile_version(&self, tx: u32, ty: u32) -> u64 {
        self.tile(tx, ty).map_or(0, |t| t.version)
    }

    /// The tile at `tx`, `ty` to change: made clear if there was none, copied if shared, and
    /// stamped with a new version. None outside the picture.
    pub fn tile_mut(&mut self, tx: u32, ty: u32) -> Option<&mut Tile> {
        let i = self.slot(tx, ty)?;
        self.changing();
        self.own();
        let slot = Arc::make_mut(&mut self.tiles).get_mut(i)?;
        let tile = Arc::make_mut(slot.get_or_insert_with(|| Arc::new(Tile::transparent())));
        tile.version = next_version();
        self.stamp = tile.version;
        Some(tile)
    }

    /// Puts `tile` (or none) at `tx`, `ty`, as another picture of the same size had it.
    pub fn set_tile(&mut self, tx: u32, ty: u32, tile: Option<Arc<Tile>>) {
        self.own();
        if let Some(i) = self.slot(tx, ty)
            && let Some(slot) = Arc::make_mut(&mut self.tiles).get_mut(i)
        {
            *slot = tile;
            self.stamp = next_version();
            self.changing();
        }
    }

    /// Its pixels are changing: whether it is clear is to be looked at again (by it alone, if
    /// copies shared the answer so far).
    fn changing(&mut self) {
        if self.clear.get().is_some() || Arc::strong_count(&self.clear) > 1 {
            self.clear = Arc::new(OnceLock::new());
        }
    }

    /// Whether `other` shares every tile with it as it is (a copy neither has changed since).
    pub fn shares_all(&self, other: &Raster) -> bool {
        match (&self.packed, &other.packed) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => Arc::ptr_eq(&self.tiles, &other.tiles),
            _ => false,
        }
    }

    /// The bytes of the tiles it holds that `later` (a later state of the same picture) doesn't:
    /// what keeping it beside `later` costs. Tiles are told apart by where they live, not by what
    /// they hold: a tile copied to be changed counts, one shared doesn't.
    pub fn bytes_beyond(&self, later: &Raster) -> u64 {
        if self.shares_all(later) {
            return 0;
        }
        let mut held = 0;
        if (self.cols, self.rows) == (later.cols, later.rows) {
            for (mine, theirs) in self.tiles().iter().zip(later.tiles().iter()) {
                if let Some(t) = mine
                    && !theirs.as_ref().is_some_and(|u| Arc::ptr_eq(t, u))
                {
                    held += TILE_BYTES as u64;
                }
            }
        } else {
            // a picture cropped or grown: its tiles may sit elsewhere in the later one
            let kept: std::collections::HashSet<*const Tile> =
                later.tiles().iter().flatten().map(Arc::as_ptr).collect();
            held = self.tiles().iter().flatten().filter(|t| !kept.contains(&Arc::as_ptr(t))).count() as u64
                * TILE_BYTES as u64;
        }
        held
    }

    /// The bytes its painted tiles take (none while it is still packed).
    pub fn painted_bytes(&self) -> u64 {
        if !self.is_unpacked() {
            return 0;
        }
        self.tiles().iter().flatten().count() as u64 * TILE_BYTES as u64
    }

    /// The pixel at `x`, `y` (premultiplied), clear outside the picture.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let Some(tile) = self.tile(x / TILE, y / TILE) else { return [0; 4] };
        let at = (((y % TILE) * TILE + x % TILE) * 4) as usize;
        match tile.px.get(at..at + 4) {
            Some(&[r, g, b, a]) => [r, g, b, a],
            _ => [0; 4],
        }
    }

    /// Whether nothing is painted.
    pub fn is_clear(&self) -> bool {
        *self.clear.get_or_init(|| self.tiles().iter().flatten().all(|t| t.is_clear()))
    }

    /// Clears everything.
    pub fn clear(&mut self) {
        *self = Raster::new(self.width, self.height);
    }

    /// Lets go of tiles that are fully transparent.
    pub fn drop_clear_tiles(&mut self) {
        if self.tiles().iter().flatten().any(|t| t.is_clear()) {
            self.own();
            for slot in Arc::make_mut(&mut self.tiles).iter_mut() {
                if slot.as_ref().is_some_and(|t| t.is_clear()) {
                    *slot = None;
                }
            }
        }
    }

    /// The whole picture.
    pub fn bounds(&self) -> IRect {
        IRect::from_size(self.width, self.height)
    }

    /// The tiles `rect` touches, as (column, row), clipped to the picture.
    pub fn tiles_in(&self, rect: IRect) -> impl Iterator<Item = (u32, u32)> + use<> {
        let r = rect.intersect(self.bounds());
        let (t0x, t0y) = ((r.x0.max(0) as u32) / TILE, (r.y0.max(0) as u32) / TILE);
        let (t1x, t1y) =
            if r.is_empty() { (t0x, t0y) } else { ((r.x1 as u32).div_ceil(TILE), (r.y1 as u32).div_ceil(TILE)) };
        (t0y..t1y).flat_map(move |ty| (t0x..t1x).map(move |tx| (tx, ty)))
    }

    /// The pixels inside `rect` (clipped to the picture), row by row, premultiplied.
    pub fn read_rect(&self, rect: IRect) -> Vec<u8> {
        let r = rect.intersect(self.bounds());
        let w = r.width() as usize;
        let mut out = vec![0u8; w * r.height() as usize * 4];
        // each tile's part copied a row at a time; where there is no tile it stays clear
        for (tx, ty) in self.tiles_in(r) {
            let Some(tile) = self.tile(tx, ty) else { continue };
            let (ox, oy) = ((tx * TILE) as i32, (ty * TILE) as i32);
            let part = r.intersect(IRect::new(ox, oy, ox + TILE as i32, oy + TILE as i32));
            let len = part.width() as usize * 4;
            for py in part.y0..part.y1 {
                let from = (((py - oy) as u32 * TILE + (part.x0 - ox) as u32) * 4) as usize;
                let to = (((py - r.y0) as usize) * w + (part.x0 - r.x0) as usize) * 4;
                if let (Some(src), Some(dst)) = (tile.px.get(from..from + len), out.get_mut(to..to + len)) {
                    dst.copy_from_slice(src);
                }
            }
        }
        out
    }

    /// Paints `upper` (a picture of the same size) over this one at `opacity`: what merging a
    /// layer down does.
    pub fn composite_over(&mut self, upper: &Raster, opacity: f32) {
        let o = if opacity.is_finite() { opacity.clamp(0.0, 1.0) } else { return };
        let (cols, rows) = self.grid();
        if upper.grid() != (cols, rows) || o <= 0.0 {
            return;
        }
        for ty in 0..rows {
            for tx in 0..cols {
                let Some(top) = upper.tile(tx, ty) else { continue };
                let Some(tile) = self.tile_mut(tx, ty) else { continue };
                for (d, s) in tile.px.as_chunks_mut::<4>().0.iter_mut().zip(top.px.as_chunks::<4>().0) {
                    let sa = f32::from(s[3]) / 255.0 * o;
                    for (d, s) in d.iter_mut().zip(s) {
                        let v = f32::from(*s) * o + f32::from(*d) * (1.0 - sa);
                        *d = v.round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
    }

    /// The painted part: its rectangle and its pixels (premultiplied, row by row); none when
    /// nothing is painted.
    pub fn cropped(&self) -> Option<(IRect, Vec<u8>)> {
        let r = self.painted_bounds();
        (!r.is_empty()).then(|| (r, self.read_rect(r)))
    }

    /// Writes `pixels` (premultiplied, `width` x `height`, row by row) with their top-left corner
    /// at `x`, `y`, over what is there; the part off the picture is left out.
    pub fn paste(&mut self, x: i32, y: i32, width: u32, height: u32, pixels: &[u8]) {
        if pixels.len() < (width as usize) * (height as usize) * 4 {
            return;
        }
        let target =
            IRect::new(x, y, x.saturating_add(width as i32), y.saturating_add(height as i32)).intersect(self.bounds());
        for (tx, ty) in self.tiles_in(target) {
            let (ox, oy) = ((tx * TILE) as i32, (ty * TILE) as i32);
            let part = target.intersect(IRect::new(ox, oy, ox + TILE as i32, oy + TILE as i32));
            // a part of only clear pixels makes no tile
            let has_ink = (part.y0..part.y1).any(|py| {
                let from = (((py - y) as usize) * width as usize + (part.x0 - x) as usize) * 4;
                let to = from + part.width() as usize * 4;
                pixels.get(from..to).is_some_and(|row| row.iter().skip(3).step_by(4).any(|a| *a > 0))
            });
            if !has_ink && self.tile(tx, ty).is_none() {
                continue;
            }
            let Some(tile) = self.tile_mut(tx, ty) else { continue };
            for py in part.y0..part.y1 {
                let from = (((py - y) as usize) * width as usize + (part.x0 - x) as usize) * 4;
                let to = from + part.width() as usize * 4;
                let at = (((py - oy) as u32 * TILE + (part.x0 - ox) as u32) * 4) as usize;
                if let (Some(src), Some(dst)) = (pixels.get(from..to), tile.px.get_mut(at..at + (to - from))) {
                    dst.copy_from_slice(src);
                }
            }
        }
    }

    /// The tiles ever painted, as one rectangle (cut to the picture): quick, and holding every
    /// painted pixel.
    pub fn tile_bounds(&self) -> IRect {
        let mut out = IRect::EMPTY;
        for ty in 0..self.rows {
            for tx in 0..self.cols {
                if self.tile(tx, ty).is_some() {
                    let (x, y) = ((tx * TILE) as i32, (ty * TILE) as i32);
                    out = out.union(IRect::new(x, y, x + TILE as i32, y + TILE as i32));
                }
            }
        }
        out.intersect(self.bounds())
    }

    /// The smallest rectangle holding every painted pixel, empty when nothing is.
    pub fn painted_bounds(&self) -> IRect {
        let mut out = IRect::EMPTY;
        for ty in 0..self.rows {
            for tx in 0..self.cols {
                let Some(tile) = self.tile(tx, ty) else { continue };
                // the box round the tile's pixels with any alpha, a row at a time
                let mut b: Option<(usize, usize, usize, usize)> = None;
                for (y, row) in tile.px.as_chunks::<{ (TILE * 4) as usize }>().0.iter().enumerate() {
                    let row = row.as_chunks::<4>().0;
                    let (Some(first), Some(last)) =
                        (row.iter().position(|p| p[3] > 0), row.iter().rposition(|p| p[3] > 0))
                    else {
                        continue;
                    };
                    b = Some(match b {
                        None => (first, y, last, y),
                        Some((x0, y0, x1, _)) => (x0.min(first), y0, x1.max(last), y),
                    });
                }
                if let Some((x0, y0, x1, y1)) = b {
                    let (ox, oy) = ((tx * TILE) as i32, (ty * TILE) as i32);
                    out = out.union(IRect::new(ox + x0 as i32, oy + y0 as i32, ox + x1 as i32 + 1, oy + y1 as i32 + 1));
                }
            }
        }
        out.intersect(self.bounds())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rect_read_and_the_painted_bounds_are_as_pixel_by_pixel() {
        // a picture of part tiles, painted in places, one pixel past its edge in a tile of its own
        let mut r = Raster::new(150, 100);
        r.paste(3, 5, 2, 1, &[9, 8, 7, 6].repeat(2));
        r.paste(140, 70, 10, 30, &(0..300u32).flat_map(|k| [k as u8, 0, 0, (k % 3) as u8]).collect::<Vec<_>>());
        r.paste(64, 0, 64, 64, &[0; 64 * 64 * 4]);
        if let Some(t) = r.tile_mut(2, 0) {
            t.px[(10 * TILE as usize + 30) * 4 + 3] = 200;
        }
        let pixels = |rect: IRect| -> Vec<u8> {
            let r = &r;
            let rect = rect.intersect(r.bounds());
            (rect.y0..rect.y1).flat_map(|y| (rect.x0..rect.x1).flat_map(move |x| r.pixel(x as u32, y as u32))).collect()
        };
        for rect in [
            r.bounds(),
            IRect::new(-5, -5, 70, 66),
            IRect::new(63, 1, 65, 99),
            IRect::new(130, 60, 400, 400),
            IRect::EMPTY,
        ] {
            assert_eq!(r.read_rect(rect), pixels(rect), "{rect:?}");
        }
        // every pixel with any alpha, the one past the edge too (then cut to the picture)
        let mut want = IRect::EMPTY;
        for ty in 0..r.rows {
            for tx in 0..r.cols {
                let tile = r.tile(tx, ty);
                for (i, p) in tile.as_ref().map_or(&[][..], |t| t.px.as_chunks::<4>().0).iter().enumerate() {
                    if p[3] > 0 {
                        let (x, y) = ((tx * TILE + i as u32 % TILE) as i32, (ty * TILE + i as u32 / TILE) as i32);
                        want = want.union(IRect::new(x, y, x + 1, y + 1));
                    }
                }
            }
        }
        assert_eq!(r.painted_bounds(), want.intersect(r.bounds()));
        assert_eq!(r.painted_bounds(), IRect::new(3, 5, 150, 100));
    }

    #[test]
    fn tiles_are_shared_until_changed_and_stamped_on_change() {
        let mut a = Raster::new(100, 70);
        assert_eq!(a.grid(), (2, 2));
        assert!(a.is_clear());
        a.tile_mut(1, 1).unwrap().px[0..4].copy_from_slice(&[10, 20, 30, 255]);
        assert_eq!(a.pixel(64, 64), [10, 20, 30, 255]);
        let v = a.tile_version(1, 1);
        let mut b = a.clone();
        assert!(Arc::ptr_eq(&a.tile(1, 1).unwrap(), &b.tile(1, 1).unwrap()));
        b.tile_mut(1, 1).unwrap().px[0] = 99;
        // the copy changed alone, with a new stamp
        assert_eq!(a.pixel(64, 64)[0], 10);
        assert_eq!(b.pixel(64, 64)[0], 99);
        assert!(b.tile_version(1, 1) > v);
        assert_eq!(a.tile_version(0, 0), 0);
        assert!(a.tile_mut(2, 0).is_none());
    }

    #[test]
    fn a_pictures_stamp_moves_with_each_change_and_stays_with_its_copies() {
        let mut a = Raster::new(200, 100);
        assert_eq!(a.stamp(), 0);
        // painting stamps it anew, and a copy keeps the stamp until it changes on its own
        a.paste(10, 10, 4, 4, &[1, 2, 3, 255].repeat(16));
        let painted = a.stamp();
        assert_ne!(painted, 0);
        let mut b = a.clone();
        assert_eq!(b.stamp(), painted);
        b.tile_mut(1, 1).unwrap().px[0] = 7;
        assert!(b.stamp() != painted && a.stamp() == painted);
        // a tile put in, a merge, a clear: each a change; letting go of clear tiles isn't one
        let before = b.stamp();
        b.set_tile(0, 0, a.tile(0, 0));
        assert_ne!(b.stamp(), before);
        let before = b.stamp();
        b.composite_over(&a, 0.5);
        assert_ne!(b.stamp(), before);
        b.tile_mut(2, 1).unwrap();
        let before = b.stamp();
        b.drop_clear_tiles();
        assert_eq!(b.stamp(), before);
        b.clear();
        assert_eq!(b.stamp(), 0);
        // whether it is clear, told once and kept until it changes, by each copy for itself
        let mut d = Raster::new(200, 100);
        assert!(d.is_clear());
        d.tile_mut(0, 0).unwrap();
        assert!(d.is_clear(), "a clear tile made is still clear");
        let e = d.clone();
        d.tile_mut(0, 0).unwrap().px[3] = 255;
        assert!(!d.is_clear() && e.is_clear());
        let f = d.clone();
        d.tile_mut(0, 0).unwrap().px[3] = 0;
        assert!(d.is_clear() && !f.is_clear());
        d.set_tile(0, 0, f.tile(0, 0));
        assert!(!d.is_clear());
        // an earlier copy put back (an undo) brings its stamp back
        let mut c = a.clone();
        c.paste(0, 0, 1, 1, &[9, 9, 9, 255]);
        c = a.clone();
        assert_eq!(c.stamp(), painted);
    }

    #[test]
    fn tiles_in_a_rect_and_reading_it_back() {
        let r = Raster::new(200, 100);
        let tiles: Vec<_> = r.tiles_in(IRect::new(60, 10, 130, 70)).collect();
        assert_eq!(tiles, vec![(0, 0), (1, 0), (2, 0), (0, 1), (1, 1), (2, 1)]);
        assert_eq!(r.tiles_in(IRect::new(-50, -50, -1, -1)).count(), 0);
        assert_eq!(r.tiles_in(IRect::new(190, 90, 400, 400)).collect::<Vec<_>>(), vec![(2, 1), (3, 1)]);
        assert_eq!(r.read_rect(IRect::new(195, 95, 300, 300)).len(), 5 * 5 * 4);
    }

    #[test]
    fn the_painted_part_crops_out_and_pastes_back() {
        let mut r = Raster::new(200, 150);
        assert!(r.cropped().is_none());
        r.tile_mut(1, 1).unwrap().px[(5 * TILE as usize + 3) * 4..][..4].copy_from_slice(&[1, 2, 3, 255]);
        r.tile_mut(2, 2).unwrap().px[..4].copy_from_slice(&[9, 9, 9, 128]);
        let (rect, px) = r.cropped().unwrap();
        assert_eq!(rect, IRect::new(67, 69, 129, 129));
        let mut back = Raster::new(200, 150);
        back.paste(rect.x0, rect.y0, rect.width(), rect.height(), &px);
        assert_eq!(back, r);
        // only tiles with paint are made, and what falls off the picture is left out
        assert!(back.tile(1, 2).is_none());
        let mut edge = Raster::new(50, 50);
        edge.paste(40, 40, 20, 20, &vec![255; 20 * 20 * 4]);
        assert_eq!(edge.pixel(49, 49), [255; 4]);
        assert_eq!(edge.painted_bounds(), IRect::new(40, 40, 50, 50));
        edge.paste(0, 0, 10, 10, &[0; 3]);
    }

    #[test]
    fn a_picture_composites_over_another() {
        let mut lower = Raster::new(70, 10);
        lower.tile_mut(0, 0).unwrap().px[0..4].copy_from_slice(&[0, 0, 255, 255]);
        let mut upper = Raster::new(70, 10);
        upper.tile_mut(0, 0).unwrap().px[0..4].copy_from_slice(&[255, 0, 0, 255]);
        upper.tile_mut(1, 0).unwrap().px[0..4].copy_from_slice(&[0, 128, 0, 128]);
        lower.composite_over(&upper, 0.5);
        assert_eq!(lower.pixel(0, 0), [128, 0, 128, 255]);
        assert_eq!(lower.pixel(64, 0), [0, 64, 0, 64]);
        lower.composite_over(&Raster::new(5, 5), 1.0);
        assert_eq!(lower.pixel(0, 0), [128, 0, 128, 255]);
    }

    #[test]
    fn clear_tiles_are_dropped_and_painted_bounds_found() {
        let mut r = Raster::new(130, 130);
        r.tile_mut(0, 0);
        r.tile_mut(1, 1).unwrap().px[((3 * TILE + 5) * 4 + 3) as usize] = 255;
        assert_eq!(r.painted_bounds(), IRect::new(69, 67, 70, 68));
        r.drop_clear_tiles();
        assert!(r.tile(0, 0).is_none() && r.tile(1, 1).is_some());
        assert!(Raster::new(10, 10).painted_bounds().is_empty());
    }

    #[test]
    fn a_packed_picture_unpacks_once_for_all_its_copies_and_holds_the_files_pixels() {
        // a picture as a file packs it (blue, green, red), its top left 30 x 20 landing at (5, 7)
        let (w, h) = (40u16, 30u16);
        let rgba: Vec<u8> =
            (0..usize::from(w) * usize::from(h)).flat_map(|i| [(i % 251) as u8, 10, 200, 255]).collect();
        let bgr: Vec<u8> = rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
        let bytes = crate::texture::encode(&crate::texture::Texture { width: w, height: h, pixels: bgr }).unwrap();
        let source = PackedSource { bytes: Arc::from(bytes.as_slice()), at: (5, 7), area: (30, 20) };
        let packed = Raster::packed(100, 80, source);
        let copy = packed.clone();
        // counted as painted, the same as its copies, nothing taken: all without unpacking
        assert!(!packed.is_unpacked() && !packed.is_clear());
        assert!(packed == copy && packed.shares_all(&copy));
        assert_eq!(packed.painted_bytes(), 0);
        assert!(!packed.is_unpacked());
        assert!(packed.stamp() != 0);
        // read: unpacked once, for the copy too, the area where it belongs
        let mut eager = Raster::new(100, 80);
        let area: Vec<u8> =
            rgba.chunks_exact(usize::from(w) * 4).take(20).flat_map(|r| r[..30 * 4].iter().copied()).collect();
        eager.paste(5, 7, 30, 20, &area);
        assert_eq!(packed.read_rect(packed.bounds()), eager.read_rect(eager.bounds()));
        assert!(packed.is_unpacked() && copy.is_unpacked());
        assert_eq!(packed.painted_bounds(), IRect::new(5, 7, 35, 27));
        // changed, a copy is its own picture; the packed one stays as it was
        let mut changed = copy.clone();
        changed.paste(0, 0, 1, 1, &[1, 2, 3, 255]);
        assert!(changed.packed_part().is_none() && packed.packed_part().is_some());
        assert_ne!(changed, packed);
        assert_ne!(changed.stamp(), packed.stamp());
        assert_eq!(packed.pixel(0, 0), [0; 4]);
        assert_eq!(changed.pixel(6, 8), packed.pixel(6, 8));
        // damaged: it unpacks clear (its bytes stay with it, to be written back as they came)
        let bad = Raster::packed(10, 10, PackedSource { bytes: Arc::from(&bytes[..12]), at: (0, 0), area: (5, 5) });
        assert_eq!(bad.pixel(1, 1), [0; 4]);
        assert!(bad.is_unpacked() && bad.packed_part().is_some());
    }

    /// A packed picture let go of reads the same when it is unpacked again; one the system had no
    /// memory for reads clear and stays packed, to be tried again, nothing of it lost.
    #[test]
    fn a_packed_picture_let_go_or_refused_unpacks_again_whole() {
        let (w, h) = (90u16, 70u16);
        let px: Vec<u8> = (0..usize::from(w) * usize::from(h)).flat_map(|i| [(i % 13) as u8 * 9, 0, 50, 255]).collect();
        let bytes = crate::texture::encode(&crate::texture::Texture { width: w, height: h, pixels: px }).unwrap();
        let packed =
            Raster::packed(100, 80, PackedSource { bytes: Arc::from(bytes.as_slice()), at: (3, 4), area: (90, 70) });
        let p = packed.packed_part().unwrap();
        let whole = packed.read_rect(packed.bounds());
        let version = packed.tile_version(0, 0);
        assert!(p.let_go() && !packed.is_unpacked());
        assert!(!p.let_go());
        assert_eq!(packed.read_rect(packed.bounds()), whole);
        assert!(packed.is_unpacked());
        // (its tiles are new ones: the GPU sends them again)
        assert_ne!(packed.tile_version(0, 0), version);
        // tiles read before it let go stay readable
        let held = packed.all_tiles();
        p.let_go();
        assert_eq!(held.iter().flatten().count(), 4);
        // no memory: clear this once, still packed, whole the next time
        crate::memory::refuse_over_here(Some(1000));
        let refusals = crate::unpack::short_of_memory();
        assert_eq!(packed.pixel(10, 10), [0; 4]);
        assert!(!packed.is_unpacked() && crate::unpack::short_of_memory() > refusals);
        crate::memory::refuse_over_here(None);
        assert_eq!(packed.read_rect(packed.bounds()), whole);
    }
}
