//! The picture of the clips an open symbol was entered from, made on a thread of its own.
//!
//! That picture (drawn faintly behind the symbol, see `symbols::context_picture`) is drawn whole
//! on the processor, every symbol and effect in those clips with it: for a big scene on a slow
//! device that takes seconds. Made with a frame's pictures, the canvas showed nothing new until it
//! was done (no stroke, no pinch), and each edit inside the symbol while it was made had it made
//! again. So while the session draws the canvas (see `Editor::set_symbols_drawn_ahead`) this
//! thread makes it: a frame shows the symbol over the picture made last for the same place (or
//! over nothing), and the next frame drawn once it comes takes it in. A newer one wanted calls off
//! the one being made.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use parking_lot::Mutex;
use tooncraft_engine::project::Project;
use tooncraft_engine::raster::Raster;
use tooncraft_engine::symbol::SymbolPictures;

use super::symbols::{ContextPlace, Entered, context_picture, place_of};

/// The picture to make: from a copy of the shown scene's part of the project (the clips `entered`
/// innermost last, on a canvas `canvas`), the symbols' frames kept for it so far, and what it is
/// for (the editor's numbers for the picture behind and for the symbols' frames kept, see
/// `frame_work::Kept`).
pub(crate) struct ContextJob {
    pub project: Project,
    pub entered: Vec<Entered>,
    pub canvas: (u32, u32),
    pub pictures: SymbolPictures,
    pub kept: u64,
    pub symbols: u64,
}

/// What the thread made for the picture numbered `kept` at `place`: the picture (none: it
/// couldn't be made) and the symbols' frames kept as they are after it (none after a panic), made
/// for the frames kept numbered `symbols`.
pub(crate) struct MadeContext {
    pub picture: Option<Raster>,
    pub place: ContextPlace,
    pub pictures: Option<SymbolPictures>,
    pub kept: u64,
    pub symbols: u64,
}

#[derive(Default)]
struct Work {
    next: Option<ContextJob>,
    running: bool,
    /// The number of the picture being made.
    under_way: Option<u64>,
    made: Option<MadeContext>,
    /// Calls off the picture being made.
    off: Arc<AtomicBool>,
    /// No thread could be had: the canvas makes it itself.
    failed: bool,
}

/// The thread's work, kept with the editor.
#[derive(Clone, Default)]
pub(crate) struct ContextAhead(Arc<Mutex<Work>>);

impl std::fmt::Debug for ContextAhead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ContextAhead")
    }
}

/// How many pictures the thread has made in all (the screen is drawn again when it changes).
static MADE: AtomicU64 = AtomicU64::new(0);

/// How many pictures behind an open symbol have been made on the thread in all.
pub(crate) fn made_count() -> u64 {
    MADE.load(Ordering::Acquire)
}

impl ContextAhead {
    /// Makes `job`'s picture once the one under way is made, in place of any waiting; one under
    /// way for another number is called off. False when there is no thread for it.
    pub(crate) fn want(&self, job: ContextJob) -> bool {
        let mut work = self.0.lock();
        if work.failed {
            return false;
        }
        if work.under_way.is_some_and(|k| k != job.kept) {
            work.off.store(true, Ordering::Relaxed);
        }
        work.next = Some(job);
        if !work.running {
            self.start(&mut work);
        }
        !work.failed
    }

    /// Calls off what is wanted and what is under way, and lets go of what was made.
    pub(crate) fn call_off(&self) {
        let mut work = self.0.lock();
        work.next = None;
        work.off.store(true, Ordering::Relaxed);
        work.made = None;
    }

    /// What the thread made for the picture numbered `kept`, if it is done (one made for another
    /// number is let go of).
    pub(crate) fn take(&self, kept: u64) -> Option<MadeContext> {
        let mut work = self.0.lock();
        match work.made.take() {
            Some(m) if m.kept == kept => Some(m),
            _ => None,
        }
    }

    /// Whether the picture numbered `kept` is wanted of the thread or being made (or made and not
    /// taken in yet).
    pub(crate) fn making(&self, kept: u64) -> bool {
        let work = self.0.lock();
        work.next.as_ref().is_some_and(|j| j.kept == kept)
            || work.under_way == Some(kept)
            || work.made.as_ref().is_some_and(|m| m.kept == kept)
    }

    /// Whether no thread could be had for it.
    pub(crate) fn failed(&self) -> bool {
        self.0.lock().failed
    }

    fn start(&self, work: &mut Work) {
        work.running = true;
        let shared = Arc::clone(&self.0);
        let spawned = std::thread::Builder::new().name("symbol context".into()).spawn(move || run(&shared));
        if spawned.is_err() {
            work.running = false;
            work.next = None;
            work.failed = true;
        }
    }
}

/// The thread: each picture wanted in turn, until none is. One called off part way is let go of; one
/// that panicked is handed over as none (not made again until something it shows changes).
fn run(shared: &Arc<Mutex<Work>>) {
    loop {
        let (job, off) = {
            let mut work = shared.lock();
            let Some(job) = work.next.take() else {
                work.running = false;
                work.under_way = None;
                return;
            };
            work.under_way = Some(job.kept);
            work.off = Arc::new(AtomicBool::new(false));
            (job, Arc::clone(&work.off))
        };
        let ContextJob { project, entered, canvas, mut pictures, kept, symbols } = job;
        let place = place_of(&entered, canvas);
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            tooncraft_engine::symbol::drawn_until_called_off(Arc::clone(&off), || {
                context_picture(&project, &entered, 0, canvas, &mut pictures)
            })
        }));
        // (the copy of the project let go of here, not with the editor held)
        drop(project);
        let mut work = shared.lock();
        work.under_way = None;
        if off.load(Ordering::Relaxed) {
            continue;
        }
        let (picture, pictures) = match made {
            Ok(picture) => (picture, Some(pictures)),
            Err(_) => {
                log::warn!("the picture behind the open symbol couldn't be made");
                (None, None)
            }
        };
        work.made = Some(MadeContext { picture, place, pictures, kept, symbols });
        MADE.fetch_add(1, Ordering::AcqRel);
    }
}
