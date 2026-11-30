//! Unpacking the pictures a file left packed (see [`crate::raster::Raster::packed`]) on worker
//! threads: ahead of need, as the project opens, or at once when one is wanted on the screen and
//! isn't ready (a clear picture of its size shows in its place meanwhile).

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use crate::raster::{Packed, Raster};

/// The most workers unpacking at once.
pub const MOST_WORKERS: usize = 8;

/// The pictures waiting, how many are being unpacked, and how many workers there are.
#[derive(Default)]
struct Queue {
    waiting: VecDeque<Arc<Packed>>,
    busy: usize,
    workers: usize,
}

struct Pool {
    queue: Mutex<Queue>,
    wake: Condvar,
}

fn pool() -> &'static Pool {
    static POOL: OnceLock<Pool> = OnceLock::new();
    POOL.get_or_init(|| Pool { queue: Mutex::new(Queue::default()), wake: Condvar::new() })
}

/// Unpacks `pictures` on the workers, in order (`urgent`: before those already waiting); those
/// unpacked already are left out.
pub fn unpack_soon(pictures: Vec<Arc<Packed>>, urgent: bool) {
    let p = pool();
    let Ok(mut q) = p.queue.lock() else { return };
    let fresh = pictures.into_iter().filter(|x| !x.is_unpacked());
    if urgent {
        for x in fresh.collect::<Vec<_>>().into_iter().rev() {
            q.waiting.push_front(x);
        }
    } else {
        q.waiting.extend(fresh);
    }
    let wanted =
        std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, MOST_WORKERS).min(q.waiting.len());
    while q.workers < wanted {
        let spawned = std::thread::Builder::new().name("unpack".into()).spawn(work);
        if spawned.is_err() {
            break;
        }
        q.workers += 1;
    }
    drop(q);
    p.wake.notify_all();
}

fn work() {
    let p = pool();
    loop {
        let next = {
            let Ok(mut q) = p.queue.lock() else { return };
            loop {
                if let Some(x) = q.waiting.pop_front() {
                    q.busy += 1;
                    break x;
                }
                q = match p.wake.wait(q) {
                    Ok(q) => q,
                    Err(_) => return,
                };
            }
        };
        next.unpack();
        if let Ok(mut q) = p.queue.lock() {
            q.busy -= 1;
        }
    }
}

/// Whether pictures wait to be unpacked or are being unpacked now (the screen is drawn again as
/// they come).
pub fn unpacking() -> bool {
    pool().queue.lock().is_ok_and(|q| !q.waiting.is_empty() || q.busy > 0)
}

/// `pixels` when its pixels are there; else a clear picture of its size in its place, and it
/// unpacked as soon as a worker is free (drawing it can't wait).
pub fn ready_or_placeholder(pixels: &Raster) -> &Raster {
    if pixels.is_unpacked() {
        return pixels;
    }
    if let Some(p) = pixels.packed_part() {
        unpack_soon(vec![p], true);
    }
    placeholder(pixels.width(), pixels.height())
}

/// A clear picture of `width` × `height`, made once a size and kept.
fn placeholder(width: u32, height: u32) -> &'static Raster {
    static MADE: OnceLock<Mutex<HashMap<(u32, u32), &'static Raster>>> = OnceLock::new();
    let made = MADE.get_or_init(Mutex::default);
    let Ok(mut m) = made.lock() else {
        static ONE: OnceLock<Raster> = OnceLock::new();
        return ONE.get_or_init(|| Raster::new(1, 1));
    };
    m.entry((width, height)).or_insert_with(|| Box::leak(Box::new(Raster::new(width, height))))
}
