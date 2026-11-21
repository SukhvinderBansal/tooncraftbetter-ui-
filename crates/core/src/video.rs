//! Videos on the session: the system's decoder (an object each interface gives the session), the
//! pictures it decoded kept within a memory budget, a worker that decodes what the canvas asks for
//! (and, while playing, what comes next) so drawing never waits on it, and each video's picture
//! source bound to them.
//!
//! The decoder reads movie files from a folder the interface names: each video's movie is written
//! there once, named after its UUID, the first time a picture of it is wanted.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use parking_lot::{Condvar, Mutex};
use tooncraft_engine::raster::Raster;
use tooncraft_engine::video::{FrameSource, Video};

use crate::sound_api::SoundSamples;

/// What the system read of a movie: its picture's size, its frame rate, its length (seconds), and
/// whether it has sound.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct VideoFacts {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration: f64,
    pub has_sound: bool,
}

/// A picture the system decoded: straight RGBA, row by row.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct VideoPicture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// The system's movie decoder, which each interface gives the session. Every call may come from
/// any thread, one at a time.
#[uniffi::export(with_foreign)]
pub trait VideoDecoder: Send + Sync {
    /// What the movie at `path` is (none when it isn't one the system reads).
    fn probe(&self, path: String) -> Option<VideoFacts>;
    /// The picture showing `seconds` into the movie at `path`, at its own size.
    fn picture(&self, path: String, seconds: f64) -> Option<VideoPicture>;
    /// The movie's sound, as 16-bit samples at its own rate and channels.
    fn sound(&self, path: String) -> Option<SoundSamples>;
}

/// How many bytes of decoded pictures are kept, by default.
pub const DEFAULT_BUDGET: usize = 512 << 20;
/// How many pictures past the current one are decoded ahead while playing.
pub const AHEAD: u32 = 6;

/// A picture to decode: which movie, which picture, at what time.
#[derive(Clone, Debug, PartialEq)]
struct Job {
    key: String,
    index: u32,
    seconds: f64,
    bytes: Arc<Vec<u8>>,
}

/// The pictures kept, oldest used first.
#[derive(Default)]
struct Kept {
    pictures: HashMap<(String, u32), Arc<Raster>>,
    order: VecDeque<(String, u32)>,
    bytes: usize,
}

impl Kept {
    fn get(&mut self, key: &(String, u32)) -> Option<Arc<Raster>> {
        let p = self.pictures.get(key)?.clone();
        if let Some(i) = self.order.iter().position(|k| k == key) {
            self.order.remove(i);
        }
        self.order.push_back(key.clone());
        Some(p)
    }

    fn put(&mut self, key: (String, u32), picture: Arc<Raster>, budget: usize) {
        let size = picture_bytes(&picture);
        if let Some(old) = self.pictures.insert(key.clone(), picture) {
            self.bytes = self.bytes.saturating_sub(picture_bytes(&old));
            self.order.retain(|k| *k != key);
        }
        self.bytes += size;
        self.order.push_back(key);
        while self.bytes > budget && self.order.len() > 1 {
            let Some(old) = self.order.pop_front() else { break };
            if let Some(p) = self.pictures.remove(&old) {
                self.bytes = self.bytes.saturating_sub(picture_bytes(&p));
            }
        }
    }

    /// The picture of movie `key` nearest before `index` that is kept (what shows while the one
    /// wanted is decoded).
    fn nearest(&self, key: &str, index: u32) -> Option<Arc<Raster>> {
        self.pictures
            .iter()
            .filter(|((k, i), _)| k == key && *i <= index)
            .max_by_key(|((_, i), _)| *i)
            .or_else(|| self.pictures.iter().filter(|((k, _), _)| k == key).min_by_key(|((_, i), _)| *i))
            .map(|(_, p)| p.clone())
    }
}

fn picture_bytes(r: &Raster) -> usize {
    r.width() as usize * r.height() as usize * 4
}

/// The decoder, the pictures kept and the worker's queue, shared by every video's source.
pub struct VideoDeck {
    decoder: Mutex<Option<Arc<dyn VideoDecoder>>>,
    folder: Mutex<Option<PathBuf>>,
    kept: Mutex<Kept>,
    budget: Mutex<usize>,
    queue: Mutex<VecDeque<Job>>,
    /// Movies written to the folder (by key).
    written: Mutex<HashMap<String, PathBuf>>,
    work: Condvar,
    /// Told whenever a picture the canvas waited for is ready.
    ready: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    started: Mutex<bool>,
}

impl std::fmt::Debug for VideoDeck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoDeck").finish_non_exhaustive()
    }
}

impl Default for VideoDeck {
    fn default() -> VideoDeck {
        VideoDeck {
            decoder: Mutex::new(None),
            folder: Mutex::new(None),
            kept: Mutex::new(Kept::default()),
            budget: Mutex::new(DEFAULT_BUDGET),
            queue: Mutex::new(VecDeque::new()),
            written: Mutex::new(HashMap::new()),
            work: Condvar::new(),
            ready: Mutex::new(None),
            started: Mutex::new(false),
        }
    }
}

impl VideoDeck {
    pub fn new() -> Arc<VideoDeck> {
        Arc::new(VideoDeck::default())
    }

    /// The system's decoder, and the folder its movies are written to.
    pub fn set_decoder(&self, decoder: Arc<dyn VideoDecoder>, folder: PathBuf) {
        *self.decoder.lock() = Some(decoder);
        *self.folder.lock() = Some(folder);
    }

    pub fn has_decoder(&self) -> bool {
        self.decoder.lock().is_some()
    }

    pub fn decoder(&self) -> Option<Arc<dyn VideoDecoder>> {
        self.decoder.lock().clone()
    }

    /// What is told when a picture is ready.
    pub fn on_ready(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.ready.lock() = Some(Box::new(f));
    }

    /// How many bytes of pictures are kept at most.
    pub fn set_budget(&self, bytes: usize) {
        *self.budget.lock() = bytes.max(1);
    }

    /// Whether pictures are waiting to be decoded.
    pub fn busy(&self) -> bool {
        !self.queue.lock().is_empty()
    }

    /// The movie's file in the folder, written now if it isn't there yet.
    fn movie_path(&self, key: &str, bytes: &[u8]) -> Option<PathBuf> {
        if let Some(p) = self.written.lock().get(key) {
            return Some(p.clone());
        }
        let folder = self.folder.lock().clone()?;
        let path = folder.join(format!("{key}.mov"));
        let same = std::fs::metadata(&path).is_ok_and(|m| m.len() == bytes.len() as u64);
        if !same {
            std::fs::create_dir_all(&folder).ok()?;
            let part = folder.join(format!("{key}.part"));
            std::fs::write(&part, bytes).ok()?;
            std::fs::rename(&part, &path).ok()?;
        }
        self.written.lock().insert(key.to_owned(), path.clone());
        Some(path)
    }

    /// Decodes a picture now (on this thread) and keeps it.
    fn decode(&self, job: &Job) -> Option<Arc<Raster>> {
        let decoder = self.decoder()?;
        let path = self.movie_path(&job.key, &job.bytes)?;
        let picture = decoder.picture(path_text(&path), job.seconds)?;
        let raster = Arc::new(raster_of(&picture)?);
        let budget = *self.budget.lock();
        self.kept.lock().put((job.key.clone(), job.index), raster.clone(), budget);
        Some(raster)
    }

    /// The movie's sound, decoded now (on this thread).
    pub fn sound_of(&self, key: &str, bytes: &[u8]) -> Option<SoundSamples> {
        let decoder = self.decoder()?;
        let path = self.movie_path(key, bytes)?;
        decoder.sound(path_text(&path))
    }

    /// Asks for picture `index` of a movie to be decoded first, then the [`AHEAD`] after it (up
    /// to `last`); what was asked of that movie behind it or further on is dropped.
    fn ask(self: &Arc<Self>, source: &Source, index: u32) {
        {
            let mut q = self.queue.lock();
            q.retain(|j| j.key != source.key || (index..=index + AHEAD).contains(&j.index));
            let kept = self.kept.lock();
            let wanted: Vec<Job> = (index..=index.saturating_add(AHEAD).min(source.last.max(index)))
                .filter(|&i| !kept.pictures.contains_key(&(source.key.clone(), i)))
                .filter(|&i| !q.iter().any(|j| j.key == source.key && j.index == i))
                .map(|i| source.job(i))
                .collect();
            drop(kept);
            for job in wanted.into_iter().rev() {
                q.push_front(job);
            }
        }
        self.start();
        self.work.notify_one();
    }

    /// The worker, started on the first picture asked for.
    fn start(self: &Arc<Self>) {
        let mut started = self.started.lock();
        if *started {
            return;
        }
        *started = true;
        let deck: Weak<VideoDeck> = Arc::downgrade(self);
        let spawned = std::thread::Builder::new().name("video".into()).spawn(move || {
            loop {
                let Some(d) = deck.upgrade() else { return };
                let job = {
                    let mut q = d.queue.lock();
                    while q.is_empty() {
                        d.work.wait_for(&mut q, std::time::Duration::from_secs(1));
                        if q.is_empty() && Arc::strong_count(&d) <= 1 {
                            return;
                        }
                    }
                    q.front().cloned()
                };
                let Some(job) = job else { continue };
                let had = d.kept.lock().pictures.contains_key(&(job.key.clone(), job.index));
                let got = had || d.decode(&job).is_some();
                d.queue.lock().retain(|j| !(j.key == job.key && j.index == job.index));
                if got
                    && !had
                    && let Some(f) = d.ready.lock().as_ref()
                {
                    f();
                }
            }
        });
        if spawned.is_err() {
            *started = false;
        }
    }

    /// The source of a video's pictures, bound to this deck.
    pub fn source(self: &Arc<Self>, key: &str, video: &Video) -> Arc<dyn FrameSource> {
        Arc::new(Source {
            deck: self.clone(),
            key: key.to_owned(),
            fps: f64::from(video.fps),
            last: video.frames().saturating_sub(1),
            bytes: video.bytes.clone(),
        })
    }

    /// Drops what was asked for but not decoded yet (the frame moved on).
    pub fn forget_asked(&self) {
        self.queue.lock().clear();
    }
}

fn path_text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// A decoded picture as a layer's picture (premultiplied); none when its size and its pixels
/// don't agree.
pub fn raster_of(p: &VideoPicture) -> Option<Raster> {
    let (w, h) = (p.width, p.height);
    if w == 0 || h == 0 || p.pixels.len() != w as usize * h as usize * 4 {
        return None;
    }
    let mut px = p.pixels.clone();
    for c in px.as_chunks_mut::<4>().0 {
        let a = u16::from(c[3]);
        if a < 255 {
            for v in &mut c[..3] {
                *v = ((u16::from(*v) * a + 127) / 255) as u8;
            }
        }
    }
    let mut r = Raster::new(w, h);
    r.paste(0, 0, w, h, &px);
    Some(r)
}

/// One video's pictures, through the deck.
struct Source {
    deck: Arc<VideoDeck>,
    key: String,
    fps: f64,
    /// Its last picture.
    last: u32,
    bytes: Arc<Vec<u8>>,
}

impl Source {
    /// Picture `index` to decode: at the time it starts (the decoders take the one showing there).
    fn job(&self, index: u32) -> Job {
        Job { key: self.key.clone(), index, seconds: f64::from(index) / self.fps.max(1e-3), bytes: self.bytes.clone() }
    }
}

impl FrameSource for Source {
    fn picture(&self, index: u32, wait: bool) -> Option<(Arc<Raster>, bool)> {
        let k = (self.key.clone(), index);
        if let Some(p) = self.deck.kept.lock().get(&k) {
            return Some((p, true));
        }
        if wait {
            return self.deck.decode(&self.job(index)).map(|p| (p, true));
        }
        self.deck.ask(self, index);
        self.deck.kept.lock().nearest(&self.key, index).map(|p| (p, false))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// Pictures of one colour each (red = the hundredths of a second they show at), counting the
    /// pictures decoded.
    #[derive(Default)]
    struct Counting {
        decoded: AtomicU32,
    }

    impl VideoDecoder for Counting {
        fn probe(&self, _path: String) -> Option<VideoFacts> {
            Some(VideoFacts { width: 4, height: 2, fps: 25.0, duration: 2.0, has_sound: false })
        }

        fn picture(&self, _path: String, seconds: f64) -> Option<VideoPicture> {
            self.decoded.fetch_add(1, Ordering::SeqCst);
            let red = (seconds * 100.0).round().min(255.0) as u8;
            Some(VideoPicture { width: 4, height: 2, pixels: [red, 0, 0, 255].repeat(8) })
        }

        fn sound(&self, _path: String) -> Option<SoundSamples> {
            None
        }
    }

    fn deck(dir: &str) -> (Arc<VideoDeck>, Arc<Counting>) {
        let d = VideoDeck::new();
        let c = Arc::new(Counting::default());
        let folder = std::env::temp_dir().join(format!("tooncraft-deck-{dir}-{}", std::process::id()));
        d.set_decoder(c.clone(), folder);
        (d, c)
    }

    fn video() -> Video {
        Video::new(1, "v", Arc::new(b"movie".to_vec()), (4, 2), 25.0, 2.0)
    }

    #[test]
    fn a_picture_waited_for_is_decoded_at_its_time_and_kept() {
        let (d, c) = deck("wait");
        let v = video();
        let source = d.source("VID", &v);
        // picture 10 starts 0.4 s in
        let (p, exact) = source.picture(10, true).unwrap();
        assert!(exact);
        assert_eq!(p.pixel(0, 0), [40, 0, 0, 255]);
        // kept: asked again, not decoded again
        assert_eq!(source.picture(10, false).unwrap().0.pixel(3, 1)[0], 40);
        assert_eq!(c.decoded.load(Ordering::SeqCst), 1);
        // the movie written once where the decoder reads it
        let path = d.written.lock().get("VID").cloned().unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"movie");
    }

    #[test]
    fn a_picture_not_ready_is_asked_for_first_then_the_next_six() {
        let (d, _) = deck("ask");
        let v = video();
        let source = d.source("VID", &v);
        assert!(source.picture(0, true).is_some());
        // picture 20 not ready: picture 0 shows meanwhile, marked as not the one wanted
        let (p, exact) = source.picture(20, false).unwrap();
        assert!(!exact);
        assert_eq!(p.pixel(0, 0)[0], 0);
        // the worker decodes them; picture 20 and those after it are kept
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while d.busy() && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(!d.busy());
        for i in 20..=26 {
            assert!(d.kept.lock().pictures.contains_key(&("VID".to_owned(), i)), "{i}");
        }
        assert!(!d.kept.lock().pictures.contains_key(&("VID".to_owned(), 27)));
        assert_eq!(source.picture(20, false).unwrap(), (source.picture(20, true).unwrap().0, true));
    }

    #[test]
    fn asking_further_on_drops_what_was_asked_behind() {
        let d = VideoDeck::new();
        let v = video();
        let source = Source { deck: d.clone(), key: "VID".into(), fps: 25.0, last: 49, bytes: v.bytes.clone() };
        // no worker: the queue is only filled
        *d.started.lock() = true;
        d.ask(&source, 5);
        let asked: Vec<u32> = d.queue.lock().iter().map(|j| j.index).collect();
        assert_eq!(asked, [5, 6, 7, 8, 9, 10, 11]);
        d.ask(&source, 30);
        let asked: Vec<u32> = d.queue.lock().iter().map(|j| j.index).collect();
        assert_eq!(asked, [30, 31, 32, 33, 34, 35, 36]);
        // near the end: up to the last picture
        d.ask(&source, 47);
        let asked: Vec<u32> = d.queue.lock().iter().map(|j| j.index).collect();
        assert_eq!(asked, [47, 48, 49]);
        assert!((d.queue.lock().front().unwrap().seconds - 1.88).abs() < 1e-9);
    }

    #[test]
    fn pictures_past_the_budget_go_oldest_used_first() {
        let mut kept = Kept::default();
        let one = || Arc::new(Raster::new(10, 10));
        // 400 bytes each, 1000 kept at most
        kept.put(("A".into(), 1), one(), 1000);
        kept.put(("A".into(), 2), one(), 1000);
        assert!(kept.get(&("A".into(), 1)).is_some());
        kept.put(("A".into(), 3), one(), 1000);
        assert_eq!(kept.bytes, 800);
        assert!(kept.pictures.contains_key(&("A".into(), 1)) && !kept.pictures.contains_key(&("A".into(), 2)));
        // the nearest before a picture, else the first after it
        assert!(kept.nearest("A", 2).is_some_and(|p| Arc::ptr_eq(&p, &kept.pictures[&("A".into(), 1)])));
        assert!(kept.nearest("A", 0).is_some_and(|p| Arc::ptr_eq(&p, &kept.pictures[&("A".into(), 1)])));
        assert!(kept.nearest("B", 0).is_none());
    }

    #[test]
    fn a_decoded_picture_is_premultiplied_and_must_fit_its_size() {
        let p = VideoPicture { width: 1, height: 1, pixels: vec![200, 100, 50, 128] };
        assert_eq!(raster_of(&p).unwrap().pixel(0, 0), [100, 50, 25, 128]);
        let short = VideoPicture { width: 2, height: 1, pixels: vec![0; 4] };
        assert!(raster_of(&short).is_none());
    }
}
