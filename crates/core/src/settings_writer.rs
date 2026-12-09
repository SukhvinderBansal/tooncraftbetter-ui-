//! Settings snapshots written in order, away from the session lock. Only the latest waiting
//! snapshot is kept; a burst of slider changes makes one write after it settles. Saving or
//! dropping the session drains it, without waiting for the debounce interval.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

struct Pending<T> {
    value: Option<T>,
    due: Instant,
    requested: u64,
    completed: u64,
    flush_through: u64,
    stop: bool,
    failed: bool,
}

struct Shared<T> {
    pending: Mutex<Pending<T>>,
    wake: Condvar,
}

impl<T> Shared<T> {
    fn lock(&self) -> MutexGuard<'_, Pending<T>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(crate) struct Writer<T> {
    shared: Arc<Shared<T>>,
    thread: Option<JoinHandle<()>>,
    delay: Duration,
}

impl<T: Send + 'static> Writer<T> {
    pub(crate) fn new(delay: Duration, write: impl FnMut(T) -> bool + Send + 'static) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            pending: Mutex::new(Pending {
                value: None,
                due: Instant::now(),
                requested: 0,
                completed: 0,
                flush_through: 0,
                stop: false,
                failed: false,
            }),
            wake: Condvar::new(),
        });
        let worker = Arc::clone(&shared);
        let thread = std::thread::Builder::new().name("settings".into()).spawn(move || run(&worker, write))?;
        Ok(Self { shared, thread: Some(thread), delay })
    }

    /// No disk work here, and never waits for a write already under way.
    pub(crate) fn submit(&self, value: T) {
        let mut p = self.shared.lock();
        p.value = Some(value);
        p.requested += 1;
        p.due = Instant::now() + self.delay;
        self.shared.wake.notify_all();
    }

    /// Whether the last attempted write failed: an unchanged snapshot may then be tried again.
    pub(crate) fn failed(&self) -> bool {
        self.shared.lock().failed
    }

    /// Waits for the snapshots submitted so far. Call with the session lock released.
    pub(crate) fn flush(&self) {
        let mut p = self.shared.lock();
        let requested = p.requested;
        if p.completed >= requested {
            return;
        }
        p.flush_through = p.flush_through.max(requested);
        self.shared.wake.notify_all();
        while p.completed < requested {
            p = self.shared.wake.wait(p).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl<T> Drop for Writer<T> {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.wake.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run<T>(shared: &Shared<T>, mut write: impl FnMut(T) -> bool) {
    loop {
        let mut p = shared.lock();
        while p.value.is_none() && !p.stop {
            p = shared.wake.wait(p).unwrap_or_else(PoisonError::into_inner);
        }
        if p.stop && p.value.is_none() {
            return;
        }
        if !p.stop && p.completed >= p.flush_through && p.due > Instant::now() {
            let wait = p.due.saturating_duration_since(Instant::now());
            drop(shared.wake.wait_timeout(p, wait).unwrap_or_else(PoisonError::into_inner));
            continue;
        }
        let Some(value) = p.value.take() else { continue };
        let requested = p.requested;
        drop(p);
        let success = write(value);
        let mut p = shared.lock();
        p.completed = requested;
        p.failed = !success;
        shared.wake.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn a_burst_keeps_only_its_last_snapshot_and_drop_drains_it() {
        let (sent, got) = mpsc::channel();
        let writer = Writer::new(Duration::from_secs(60), move |n| sent.send(n).is_ok()).unwrap();
        for n in 0..100 {
            writer.submit(n);
        }
        assert!(got.try_recv().is_err());
        drop(writer);
        assert_eq!(got.recv().unwrap(), 99);
        assert!(got.try_recv().is_err());
    }

    #[test]
    fn a_settled_snapshot_is_written_without_an_explicit_flush() {
        let (sent, got) = mpsc::channel();
        let writer = Writer::new(Duration::from_millis(20), move |n| sent.send(n).is_ok()).unwrap();
        writer.submit(7);
        assert_eq!(got.recv_timeout(Duration::from_secs(5)).unwrap(), 7);
    }

    #[test]
    fn submitting_while_a_write_is_blocked_does_not_wait_and_flush_keeps_the_order() {
        let (began, writing) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let (sent, got) = mpsc::channel();
        let writer = Arc::new(
            Writer::new(Duration::ZERO, move |n| {
                if n == 1 {
                    began.send(()).unwrap();
                    wait.recv().unwrap();
                }
                sent.send(n).is_ok()
            })
            .unwrap(),
        );
        writer.submit(1);
        writing.recv_timeout(Duration::from_secs(5)).unwrap();
        writer.submit(2);
        writer.submit(3);
        assert!(got.try_recv().is_err());
        release.send(()).unwrap();
        writer.flush();
        assert_eq!(got.recv().unwrap(), 1);
        assert_eq!(got.recv().unwrap(), 3);
        assert!(got.try_recv().is_err());
    }

    #[test]
    fn failed_writes_can_be_retried_and_flush_bypasses_the_delay() {
        let writer = Writer::new(Duration::from_secs(60), |success| success).unwrap();
        writer.submit(false);
        writer.flush();
        assert!(writer.failed());
        writer.submit(true);
        writer.flush();
        assert!(!writer.failed());
    }
}
