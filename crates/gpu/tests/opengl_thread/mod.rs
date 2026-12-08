//! A test's OpenGL (ES) work on a thread that lasts the whole run, as the app's OpenGL device lasts
//! on its window's thread: a test thread that had NVIDIA's OpenGL driver loaded, ending while other
//! threads were in the driver, now and then never ended (the driver, told of its end, waited on a
//! thread of its own that couldn't go on until it had), and the run hung waiting on it.

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, PoisonError};

type Work = Box<dyn FnOnce() + Send>;

/// `work` done on the one thread that lasts the run (made at the first call), its panic passed on.
pub fn on_lasting_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    static THREAD: Mutex<Option<Sender<Work>>> = Mutex::new(None);
    let (done, result) = channel();
    let job: Work = Box::new(move || {
        let _ = done.send(catch_unwind(AssertUnwindSafe(work)));
    });
    {
        let mut thread = THREAD.lock().unwrap_or_else(PoisonError::into_inner);
        let work = thread.get_or_insert_with(|| {
            let (work, jobs) = channel::<Work>();
            // (the sender is kept in THREAD for good, so the thread never ends before the run does)
            std::thread::Builder::new()
                .name("lasting OpenGL thread".to_owned())
                .spawn(move || jobs.into_iter().for_each(|job| job()))
                .expect("the lasting OpenGL thread");
            work
        });
        work.send(job).expect("the lasting OpenGL thread takes work");
    }
    match result.recv().expect("the lasting OpenGL thread answers") {
        Ok(value) => value,
        Err(panic) => resume_unwind(panic),
    }
}
