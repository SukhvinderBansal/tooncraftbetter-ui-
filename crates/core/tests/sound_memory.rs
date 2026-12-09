//! A long sound's memory: a project holding minutes of stereo sound (three, or `TC_SOUND_MINUTES`)
//! is saved and opened again as the app opens it, the heap counted. Every sound is kept as a
//! 16-bit WAV file, and its samples were kept again beside it, decoded (and on the way through a
//! copy of them all in floating samples): a ten-minute track took 212 MB once open, 424 MB at the
//! open's peak. Its samples are read where the file holds them now: the file's size, once. What is
//! heard of it is the same, sample for sample: played (all of it, a buffer at a time as the
//! output asks, no gap), scrubbed, exported and saved.
//!
//! Its own test binary: the heap is counted by an allocator of its own, every thread's.
//! `-- --nocapture` prints the numbers.

// The counting allocator hands each request to the system's.
#![allow(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use tooncraft_core::sound::{Deck, pieces};
use tooncraft_engine::audio::mix::{Piece, mix_pcm};
use tooncraft_engine::audio::{Pcm, RATE, Sound, SoundType, from_i16, wav};
use tooncraft_engine::project::Project;
use tooncraft_engine::projfile::{self, EditState};

/// Bytes held now, and the most held since the peak was last reset.
static HELD: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

struct Counting;

fn took(n: usize) {
    let now = HELD.fetch_add(n, Ordering::Relaxed) + n;
    PEAK.fetch_max(now, Ordering::Relaxed);
}

fn gave(n: usize) {
    HELD.fetch_sub(n, Ordering::Relaxed);
}

// SAFETY: each call is the system allocator's own, with the caller's arguments; only a count is
// kept beside it.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: as the caller promises for `layout`.
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            took(layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: as the caller promises for `layout`.
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            took(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` came from this allocator with `layout`, as the caller promises.
        unsafe { System.dealloc(ptr, layout) };
        gave(layout.size());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: as the caller promises for `ptr`, `layout` and `new_size`.
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            gave(layout.size());
            took(new_size);
        }
        p
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// The bytes held now, made the peak from here on.
fn peak_from_here() -> usize {
    let now = HELD.load(Ordering::Relaxed);
    PEAK.store(now, Ordering::Relaxed);
    now
}

fn mb(bytes: usize) -> f64 {
    bytes as f64 / f64::from(1 << 20)
}

/// `minutes` of stereo sound at 44.1 kHz, every sample different from its neighbours (a chord
/// with a slow sweep, and a little noise).
fn song(minutes: f64) -> Pcm {
    let frames = (minutes * 60.0 * f64::from(RATE)) as usize;
    let mut samples = Vec::with_capacity(frames * 2);
    let mut noise = 0x2545_f491u32;
    for n in 0..frames {
        let t = n as f64 / f64::from(RATE);
        noise ^= noise << 13;
        noise ^= noise >> 17;
        noise ^= noise << 5;
        let hiss = f64::from(noise % 2001) / 1000.0 - 1.0;
        let tone =
            (t * 440.0 * std::f64::consts::TAU).sin() * 0.4 + (t * (300.0 + t) * std::f64::consts::TAU).sin() * 0.3;
        samples.push((tone * 32767.0 + hiss * 600.0) as i16);
        samples.push((-tone * 30000.0 + hiss * 900.0) as i16);
    }
    Pcm::new(RATE, 2, samples)
}

/// A project of one scene playing `file` (a WAV file) from its first frame for as long as it lasts.
fn project_of(file: Vec<u8>, seconds: f64) -> Project {
    let mut p = Project::new("long sound", 320, 240, 24);
    let id = p.new_id();
    p.sounds.push(Sound::new(id, "Song", SoundType::Wav, file));
    let frames = (seconds * 24.0).ceil() as u32;
    let row = p.new_sound_row("Song", id, 1, frames);
    p.scenes[0].layers = vec![row];
    p
}

/// `pieces` with their sounds' samples held on their own (as a sound decoded to a copy of them).
fn held_apart(pieces: &[Piece]) -> Vec<Piece> {
    pieces
        .iter()
        .map(|p| {
            let own = Pcm::new(p.pcm.rate, p.pcm.channels, p.pcm.samples.to_vec());
            Piece { pcm: Arc::new(own), ..p.clone() }
        })
        .collect()
}

/// All of `pieces` played from the start, `buffer` frames at a time as the output asks for them:
/// the frames, and the slowest buffer's time and which it was (of how many).
fn played(pieces: Vec<Piece>, seconds: f64, buffer: usize) -> (Vec<f32>, (Duration, usize, usize)) {
    let mut deck = Deck::default();
    deck.set_output(RATE, 0.0);
    deck.play(pieces, 0.0, 0.0, seconds, None, 1.0 / 24.0);
    let frames = (seconds * f64::from(RATE)) as usize;
    // (room for the last buffer whole: grown there, all of it would be copied in that buffer's time)
    let mut out = Vec::with_capacity((frames + buffer) * 2);
    let (mut slowest, mut which, mut n) = (Duration::ZERO, 0, 0);
    while out.len() < frames * 2 {
        let t = Instant::now();
        out.extend(deck.render(buffer));
        let took = t.elapsed();
        if took > slowest {
            (slowest, which) = (took, n);
        }
        n += 1;
    }
    out.truncate(frames * 2);
    (out, (slowest, which, n))
}

#[test]
fn a_long_sound_takes_its_files_memory_once_and_sounds_the_same() {
    let minutes: f64 = std::env::var("TC_SOUND_MINUTES").ok().and_then(|m| m.parse().ok()).unwrap_or(3.0);
    let pcm = song(minutes);
    let seconds = pcm.seconds();
    let file = wav::encode(&pcm);
    let file_len = file.len();
    let path = std::env::temp_dir().join(format!("tc-sound-memory-{}.tsproj", std::process::id()));
    {
        let p = project_of(file.clone(), seconds);
        std::fs::write(&path, projfile::write(&p, &EditState::default(), 1_700_000_000).unwrap()).unwrap();
    }
    drop(pcm);

    // opened as the app opens a file: its heap at the open's peak and once open
    let base = peak_from_here();
    let started = Instant::now();
    let opened = projfile::read_path(&path).unwrap();
    let took = started.elapsed();
    let (peak, held) = (PEAK.load(Ordering::Relaxed) - base, HELD.load(Ordering::Relaxed) - base);
    println!(
        "{minutes} min of stereo sound, a {:.1} MB file: opened in {:.2} s at a peak of {:.1} MB ({:.2} x the file), \
         {:.1} MB held once open ({:.2} x)",
        mb(file_len),
        took.as_secs_f64(),
        mb(peak),
        peak as f64 / file_len as f64,
        mb(held),
        held as f64 / file_len as f64
    );
    let project = opened.project;
    let sound = &project.sounds[0];
    assert!(sound.pcm.is_some() && *sound.bytes == file, "the sound opened, its file as it was");

    // saved again: the sound's file as it was
    let saved = projfile::write(&project, &opened.state, 1_700_000_000).unwrap();
    let again = projfile::read(&saved).unwrap();
    assert!(*again.project.sounds[0].bytes == file, "saved as it was");
    drop((saved, again));

    // played: the same frames as from a copy of its samples, all of it with no gap
    let heard = pieces(&project, &project.scenes[0]);
    assert_eq!(heard.len(), 1);
    let apart = held_apart(&heard);
    let started = Instant::now();
    let (out, (slowest, which, buffers)) = played(heard.clone(), seconds, 512);
    let playing = started.elapsed();
    let (want, _) = played(apart.clone(), seconds, 512);
    println!(
        "played whole, 512 frames at a time: {:.2} s for {:.0} s of sound, the slowest buffer {:.3} ms (it lasts \
         {:.1} ms; buffer {which} of {buffers})",
        playing.as_secs_f64(),
        seconds,
        slowest.as_secs_f64() * 1000.0,
        512.0 / f64::from(RATE) * 1000.0
    );
    assert!(out == want, "played as a copy of its samples plays");
    let samples = &project.sounds[0].pcm.as_ref().unwrap().samples;
    let gap = out.iter().zip(samples.iter()).position(|(o, s)| (o - from_i16(*s)).abs() > 1e-3);
    assert!(gap.is_none(), "every sample heard in turn: off at {gap:?}");
    assert!(playing.as_secs_f64() < seconds / 4.0, "played in {playing:?}");

    // scrubbed: a frame's worth here and there, the same
    for frame in [1u32, 700, 2000, (seconds * 24.0) as u32 - 1] {
        let at = f64::from(frame - 1) / 24.0;
        let snippet = |pieces: Vec<Piece>| {
            let mut deck = Deck::default();
            deck.set_output(RATE, 0.0);
            deck.snippet(pieces, at, 1.0 / 24.0);
            deck.render(2048)
        };
        assert!(snippet(heard.clone()) == snippet(apart.clone()), "scrubbed at frame {frame}");
    }

    // exported: the movie's sound the same
    let n = (seconds * f64::from(RATE)) as usize;
    assert!(mix_pcm(&heard, RATE, 2, 0.0, n) == mix_pcm(&apart, RATE, 2, 0.0, n), "exported the same");

    let _ = std::fs::remove_file(&path);
    // the bounds: before, the samples kept beside the file (2 x) and a floating copy on the way (4 x)
    assert!(held as f64 <= file_len as f64 * 1.25, "held {:.1} MB for a {:.1} MB file", mb(held), mb(file_len));
    assert!(peak as f64 <= file_len as f64 * 1.6, "a peak of {:.1} MB for a {:.1} MB file", mb(peak), mb(file_len));
}
