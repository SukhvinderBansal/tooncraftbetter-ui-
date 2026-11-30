//! The timeline's pictures, made one at a time away from the interface's thread.
//!
//! The interfaces keep the pictures they show, a bounded number of them ([`KEPT_PICTURES`], the
//! least recently shown let go first). A cell whose picture is missing, or older than what it
//! shows, asks for it with [`Session::want_picture`] and keeps showing what it had meanwhile. One
//! worker makes the pictures asked for one at a time, the latest asked for first, from a copy of
//! what they show (the session is held only while that is copied). It waits while the animation
//! plays, and lets go of what was asked for long ago (a cell scrolled away). [`Session::take_pictures`]
//! hands over those made.

use std::sync::{Arc, Weak};
use std::time::Duration;

use tooncraft_engine::project::{Clip, Drawing};

use crate::{Session, Shared, Thumbnail};

/// How many pictures an interface keeps of each kind (drawings', groups of rows').
pub const KEPT_PICTURES: u32 = 600;
/// [`KEPT_PICTURES`], for the interfaces.
#[uniffi::export]
pub fn kept_pictures() -> u32 {
    KEPT_PICTURES
}

/// How many asks are kept waiting at most: older ones are let go.
pub const MOST_WANTED: usize = 256;
/// How many made pictures wait to be taken at most: older ones are let go.
const MOST_MADE: usize = 256;
/// How long the worker waits before looking again (while playing, or with nothing asked).
const IDLE: Duration = Duration::from_millis(100);

/// Which picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum PictureKey {
    /// What drawing `drawing` on row `row` shows `frame` frames into it.
    Drawing { row: u32, drawing: u64, frame: u32 },
    /// What row `row`'s group of rows shows at frame `frame`.
    Group { row: u32, frame: u32 },
}

/// A picture made: which, the version it was asked for at, and the picture (none: nothing shows).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct MadePicture {
    pub key: PictureKey,
    pub version: u64,
    pub picture: Option<Thumbnail>,
}

/// The asks and the pictures made, and whether the worker runs.
#[derive(Debug, Default)]
pub(crate) struct Pictures {
    /// Asked for (the latest last), each at its version.
    wanted: Vec<(PictureKey, u64)>,
    /// Being made now.
    making: Option<(PictureKey, u64)>,
    made: Vec<MadePicture>,
    working: bool,
    /// How many have been made (tests).
    count: u64,
}

impl Pictures {
    fn ask(&mut self, key: PictureKey, version: u64) {
        if self.making == Some((key, version)) || self.made.iter().any(|m| m.key == key && m.version == version) {
            return;
        }
        self.wanted.retain(|(k, _)| *k != key);
        self.wanted.push((key, version));
        if self.wanted.len() > MOST_WANTED {
            let over = self.wanted.len() - MOST_WANTED;
            self.wanted.drain(..over);
        }
    }

    fn done(&mut self, made: MadePicture) {
        self.making = None;
        self.count += 1;
        self.made.retain(|m| m.key != made.key);
        self.made.push(made);
        if self.made.len() > MOST_MADE {
            let over = self.made.len() - MOST_MADE;
            self.made.drain(..over);
        }
    }
}

/// What a picture is made from, copied out of the session.
enum Source {
    Drawing(Drawing, u32),
    Group(Box<Clip>, usize, u32),
}

impl Source {
    fn make(&self) -> Option<Thumbnail> {
        let (width, height, pixels) = match self {
            Source::Drawing(d, frame) => tooncraft_engine::thumbnail::drawing_picture(d, *frame)?,
            Source::Group(clip, row, frame) => tooncraft_engine::thumbnail::group_picture(clip, *row, *frame)?,
        };
        Some(Thumbnail { width, height, pixels })
    }
}

/// The worker: makes the pictures asked for while the session lives.
fn work(shared: &Weak<Shared>) {
    loop {
        let Some(sh) = shared.upgrade() else { return };
        // the latest ask, unless the animation plays
        let playing = sh.state.lock().editor.playing();
        let job = {
            let mut q = sh.pictures.lock();
            match q.wanted.pop() {
                Some(ask) if !playing => {
                    q.making = Some(ask);
                    Some(ask)
                }
                ask => {
                    // (an ask held back while playing waits its turn)
                    if let Some(a) = ask {
                        q.wanted.push(a);
                    }
                    sh.pictures_wake.wait_for(&mut q, IDLE);
                    None
                }
            }
        };
        let Some((key, version)) = job else { continue };
        // a copy of what it shows (the drawings' pictures are shared, not copied)
        let source = {
            let st = sh.state.lock();
            let clip = st.editor.clip();
            match key {
                PictureKey::Drawing { row, drawing, frame } => clip
                    .and_then(|c| c.layers.get(row as usize))
                    .and_then(|r| r.drawings.get(r.drawing_index(drawing)?))
                    .map(|d| Source::Drawing(d.clone(), frame)),
                PictureKey::Group { row, frame } => {
                    clip.map(|c| Source::Group(Box::new(c.clone()), row as usize, frame))
                }
            }
        };
        drop(sh);
        let picture = source.and_then(|s| s.make());
        let Some(sh) = shared.upgrade() else { return };
        sh.pictures.lock().done(MadePicture { key, version, picture });
    }
}

#[uniffi::export]
impl Session {
    /// The interface lacks picture `key` at `version` (or has an older one): it is made away from
    /// the interface's thread, the latest asked for first, and handed over by
    /// [`Session::take_pictures`]. Asking again for one asked for already moves it to the front.
    pub fn want_picture(&self, key: PictureKey, version: u64) {
        let start = {
            let mut q = self.shared.pictures.lock();
            q.ask(key, version);
            !std::mem::replace(&mut q.working, true)
        };
        if start {
            let weak = Arc::downgrade(&self.shared);
            let spawned = std::thread::Builder::new().name("pictures".into()).spawn(move || work(&weak));
            if spawned.is_err() {
                self.shared.pictures.lock().working = false;
            }
        }
        self.shared.pictures_wake.notify_one();
    }

    /// The pictures made since the last call, to keep.
    pub fn take_pictures(&self) -> Vec<MadePicture> {
        std::mem::take(&mut self.shared.pictures.lock().made)
    }

    /// Whether pictures are asked for or made and not yet taken (the interface looks again soon).
    pub fn pictures_pending(&self) -> bool {
        let q = self.shared.pictures.lock();
        !q.wanted.is_empty() || q.making.is_some() || !q.made.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Phase, PointerEvent, PointerKind};
    use std::time::Instant;

    fn pen(s: &Session, phase: Phase, x: f32, y: f32) {
        s.pointer(PointerEvent {
            id: 1,
            phase,
            kind: PointerKind::Pen,
            x,
            y,
            pressure: 0.5,
            radius: 0.0,
            tilt: 0.0,
            orientation: 0.0,
            time: 0.0,
        });
    }

    /// Takes pictures until `n` have come (or 10 s go by).
    fn take(s: &Session, n: usize) -> Vec<MadePicture> {
        let t = Instant::now();
        let mut got = Vec::new();
        while got.len() < n && t.elapsed() < Duration::from_secs(10) {
            got.extend(s.take_pictures());
            std::thread::sleep(Duration::from_millis(2));
        }
        got
    }

    #[test]
    fn pictures_asked_for_are_made_away_from_the_caller_latest_first() {
        let s = Session::with_canvas(1920, 1080, 24);
        s.set_viewport(300.0, 200.0, 1.0, 0.0, 0.0, 0.0, 0.0);
        pen(&s, Phase::Down, 100.0, 100.0);
        pen(&s, Phase::Move, 150.0, 120.0);
        pen(&s, Phase::Up, 200.0, 100.0);
        let tl = s.timeline();
        let cell = tl.rows[0].cells[0].clone();
        let key = |frame| PictureKey::Drawing { row: 0, drawing: cell.id, frame };
        // (the worker started by a first ask)
        s.want_picture(key(9), cell.version);
        assert_eq!(take(&s, 1).len(), 1);
        // asking returns at once, while making a picture takes a while
        let t = Instant::now();
        let direct = s.drawing_picture(0, cell.id, 0);
        let made = t.elapsed();
        let t = Instant::now();
        for f in 0..4 {
            s.want_picture(key(f), cell.version);
        }
        let asked = t.elapsed();
        assert!(s.pictures_pending());
        let got = take(&s, 4);
        println!(
            "four asks took {} µs on the caller's thread; one picture made there {} µs",
            asked.as_micros(),
            made.as_micros()
        );
        assert!(asked < made, "{asked:?} {made:?}");
        assert_eq!(got.len(), 4);
        // the same picture the interface used to make itself
        let made = got.iter().find(|m| m.key == key(0)).unwrap();
        assert_eq!(made.picture, direct);
        assert_eq!(made.version, cell.version);
        assert!(direct.is_some());
        // made one at a time, the latest asked first
        assert_eq!(got[0].key, key(3));
        assert!(!s.pictures_pending());
        // an ask already made and taken is made again only when asked again
        s.want_picture(key(0), cell.version);
        assert_eq!(take(&s, 1).len(), 1);
    }

    #[test]
    fn nothing_is_made_while_the_animation_plays() {
        let s = Session::with_canvas(400, 300, 24);
        s.set_viewport(300.0, 200.0, 1.0, 0.0, 0.0, 0.0, 0.0);
        pen(&s, Phase::Down, 100.0, 100.0);
        pen(&s, Phase::Up, 150.0, 100.0);
        s.add_drawing();
        let cell = s.timeline().rows[0].cells[0].clone();
        s.play_pause();
        s.want_picture(PictureKey::Drawing { row: 0, drawing: cell.id, frame: 0 }, cell.version);
        std::thread::sleep(Duration::from_millis(300));
        assert!(s.take_pictures().is_empty(), "held back while playing");
        assert!(s.pictures_pending());
        s.play_pause();
        assert_eq!(take(&s, 1).len(), 1, "made once playback stops");
    }

    #[test]
    fn asks_and_made_pictures_are_bounded() {
        let mut q = Pictures::default();
        for f in 0..1000 {
            q.ask(PictureKey::Group { row: 0, frame: f }, 1);
        }
        assert_eq!(q.wanted.len(), MOST_WANTED);
        // the latest kept
        assert_eq!(q.wanted.last().map(|w| w.0), Some(PictureKey::Group { row: 0, frame: 999 }));
        // asked again: one ask, moved to the front
        q.ask(PictureKey::Group { row: 0, frame: 800 }, 1);
        assert_eq!(q.wanted.len(), MOST_WANTED);
        assert_eq!(q.wanted.last().map(|w| w.0), Some(PictureKey::Group { row: 0, frame: 800 }));
        for f in 0..1000 {
            q.done(MadePicture { key: PictureKey::Group { row: 1, frame: f }, version: 1, picture: None });
        }
        assert_eq!(q.made.len(), MOST_MADE);
        assert_eq!(q.count, 1000);
    }
}
