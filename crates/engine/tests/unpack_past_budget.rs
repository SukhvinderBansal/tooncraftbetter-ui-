//! Pictures read while the frame's own fill the budget of memory for unpacked pictures (a phone
//! short of memory: 29 MB, less than the pictures of one frame of a 1080 × 1080 scene): one read
//! tile by tile, or pixel by pixel, is unpacked once for it, not again for every tile.
//!
//! Its own test binary: the budget and the frame's clock are the process's.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use tooncraft_engine::geom::IRect;
use tooncraft_engine::raster::{self, PackedSource, Raster, TILE};
use tooncraft_engine::texture::{Texture, encode};
use tooncraft_engine::unpack;

const MB: u64 = 1 << 20;
const SIDE: u16 = 1080;
/// The budget a phone with 0.8 GB free leaves for unpacked pictures.
const BUDGET: u64 = 29 * MB;

/// A file's picture of the canvas's size, wholly painted grey `shade`.
fn packed(shade: u8) -> Raster {
    let px = [shade, shade, shade, 255].repeat(usize::from(SIDE) * usize::from(SIDE));
    let bytes = encode(&Texture { width: SIDE, height: SIDE, pixels: px }).unwrap();
    let source = PackedSource { bytes: Arc::new(bytes), at: (0, 0), area: (SIDE.into(), SIDE.into()) };
    Raster::packed(SIDE.into(), SIDE.into(), source)
}

#[test]
fn a_picture_read_past_the_budget_is_unpacked_once_not_again_for_every_tile() {
    unpack::set_budget(BUDGET);
    // the frame shown: seven whole pictures, more than the budget holds (they stay: it shows them)
    unpack::next_frame();
    let shown: Vec<Raster> = (0..7u8).map(|k| packed(30 * k + 10)).collect();
    for r in &shown {
        r.mark_drawn();
        assert_eq!(r.pixel(1, 1)[3], 255);
        r.mark_drawn();
    }
    assert!(shown.iter().all(Raster::is_unpacked));
    let frame = unpack::held_bytes();
    assert!(frame > unpack::limit(), "{} MB of {} MB", frame / MB, unpack::limit() / MB);

    // a symbol's frame, drawn only when read (the canvas composites it on the GPU): its box asked
    // for, as the transform tool asks, reads it tile by tile
    let draws = Arc::new(AtomicU64::new(0));
    let drawn = {
        let draws = Arc::clone(&draws);
        Raster::drawn_when_read(
            SIDE.into(),
            SIDE.into(),
            false,
            Arc::new(move |w: u32, h: u32| {
                draws.fetch_add(1, Ordering::Relaxed);
                let mut r = Raster::new(w, h);
                r.paste(200, 300, 500, 400, &[90, 40, 20, 255].repeat(500 * 400));
                r
            }),
        )
    };
    let (cols, rows) = drawn.grid();
    let started = Instant::now();
    let found = drawn.painted_bounds();
    let took = started.elapsed();
    assert_eq!(found, IRect::new(200, 300, 700, 700));
    println!(
        "a picture drawn when read, its box found past the budget: drawn {} times for its {} tiles, {:.2} ms",
        draws.load(Ordering::Relaxed),
        cols * rows,
        took.as_secs_f64() * 1000.0
    );
    assert_eq!(draws.load(Ordering::Relaxed), 1, "drawn once for its box");

    // read on, tile after tile and pixel after pixel: still the one drawing
    let started = Instant::now();
    let mut inked = 0u64;
    for ty in 0..rows {
        for tx in 0..cols {
            inked += u64::from(drawn.tile(tx, ty).is_some());
        }
    }
    for y in (0..u32::from(SIDE)).step_by(7) {
        for x in (0..u32::from(SIDE)).step_by(7) {
            inked += u64::from(drawn.pixel(x, y)[3] > 0);
        }
    }
    let took = started.elapsed();
    println!(
        "read on by {} tiles and {} pixels: drawn {} times in all, {:.2} ms",
        cols * rows,
        (u32::from(SIDE).div_ceil(7)).pow(2),
        draws.load(Ordering::Relaxed),
        took.as_secs_f64() * 1000.0
    );
    assert!(inked > 0);
    assert_eq!(draws.load(Ordering::Relaxed), 1, "and not again as it is read on");

    // a file's picture off the frame alike: unpacked once however it is read
    let before = raster::unpacked_count();
    let other = packed(250);
    let started = Instant::now();
    assert_eq!(other.painted_bounds(), IRect::from_size(SIDE.into(), SIDE.into()));
    let mut sum = 0u64;
    for y in (0..u32::from(SIDE)).step_by(TILE as usize) {
        for x in (0..u32::from(SIDE)).step_by(TILE as usize) {
            sum += u64::from(other.pixel(x, y)[0]);
        }
    }
    let took = started.elapsed();
    let unpacked = raster::unpacked_count() - before;
    println!(
        "a file's picture off the frame, its box found and a pixel of each tile read: unpacked {unpacked} times, {:.2} ms",
        took.as_secs_f64() * 1000.0
    );
    assert_eq!(sum, 250 * u64::from(cols * rows));
    assert_eq!(unpacked, 1, "unpacked once");

    // the budget still holds: the frame's pictures stay, and of those off it only the one read
    // last (the other was let go of as it came)
    assert!(shown.iter().all(Raster::is_unpacked), "the frame's own pictures stay");
    assert!(other.is_unpacked() && !drawn.is_unpacked());
    let held = unpack::held_bytes();
    let one = u64::from(SIDE.div_ceil(TILE as u16)).pow(2) * u64::from(TILE * TILE * 4);
    assert!(held <= frame + one, "{} MB held, the frame's {} MB", held / MB, frame / MB);
    // and a frame on, none of them shown any more: the next picture read lets them go, the least
    // recently read first, down to half the budget, itself staying
    unpack::next_frame();
    let last = packed(1);
    assert_eq!(last.pixel(5, 5), [1, 1, 1, 255]);
    assert!(last.is_unpacked() && !shown[0].is_unpacked());
    let held = unpack::held_bytes();
    assert!(held <= unpack::limit() / 2, "{} MB held of {} MB", held / MB, unpack::limit() / MB);
}
