//! Large buffers (a file's pieces, a picture's pixels) asked of the system without risking the
//! process: a request the system refuses is counted and handed back as none, never an abort. Each
//! thread counts its own refusals, so whoever asked can tell "not enough memory" apart from a
//! damaged file.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

// (const already: the lint misreads the Android target's thread locals)
#[allow(clippy::missing_const_for_thread_local)]
mod per_thread {
    use std::cell::Cell;

    thread_local! {
        /// The refusals on this thread so far.
        pub(super) static REFUSED: Cell<u64> = const { Cell::new(0) };
        /// Requests over this many bytes are refused on this thread (tests standing in for a
        /// device short of memory).
        pub(super) static MOST: Cell<u64> = const { Cell::new(u64::MAX) };
    }
}

use per_thread::{MOST, REFUSED};

/// Refusals on every thread so far.
static REFUSED_ALL: AtomicU64 = AtomicU64::new(0);

fn refuse() {
    REFUSED.with(|r| r.set(r.get() + 1));
    REFUSED_ALL.fetch_add(1, Ordering::Relaxed);
}

/// An empty vector with room for `len` bytes, or none (counted) when the system refuses it.
pub fn room(len: usize) -> Option<Vec<u8>> {
    if u64::try_from(len).unwrap_or(u64::MAX) > MOST.with(Cell::get) {
        refuse();
        return None;
    }
    let mut v = Vec::new();
    if v.try_reserve_exact(len).is_err() {
        refuse();
        return None;
    }
    Some(v)
}

/// `len` zero bytes, or none (counted) when the system refuses them.
pub fn zeroed(len: usize) -> Option<Vec<u8>> {
    let mut v = room(len)?;
    v.resize(len, 0);
    Some(v)
}

/// A copy of `bytes`, or none (counted) when the system refuses the room.
pub fn copy(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut v = room(bytes.len())?;
    v.extend_from_slice(bytes);
    Some(v)
}

/// The refusals on this thread so far (compare before and after a piece of work).
pub fn refused_here() -> u64 {
    REFUSED.with(Cell::get)
}

/// The refusals on every thread so far.
pub fn refused() -> u64 {
    REFUSED_ALL.load(Ordering::Relaxed)
}

/// Requests over `bytes` are refused on this thread from now on (none: as the system decides).
/// For tests standing in for a device short of memory.
pub fn refuse_over_here(bytes: Option<u64>) {
    MOST.with(|m| m.set(bytes.unwrap_or(u64::MAX)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_request_is_none_and_counted_on_its_thread() {
        let (here, all) = (refused_here(), refused());
        assert_eq!(zeroed(1000).map(|v| v.len()), Some(1000));
        assert_eq!(copy(b"abc").as_deref(), Some(&b"abc"[..]));
        refuse_over_here(Some(999));
        assert!(zeroed(1000).is_none() && copy(&[0; 1000]).is_none() && room(1000).is_none());
        assert!(room(999).is_some());
        assert_eq!(refused_here(), here + 3);
        assert!(refused() >= all + 3);
        // another thread asks as the system decides
        assert!(std::thread::spawn(|| zeroed(1000).is_some()).join().unwrap());
        refuse_over_here(None);
        assert!(zeroed(1000).is_some());
        // more than any system gives: refused, not an abort
        assert!(room(usize::MAX / 2).is_none());
        assert_eq!(refused_here(), here + 4);
    }
}
