//! What the speakers play: the scene's pieces of sound mixed from where playback is, kept in step
//! with the frames, and a frame's worth of sound while scrubbing.
//!
//! The interface's sound output pulls samples from a [`SoundOut`] on its own thread; the deck it
//! reads is set by the editor as playback starts, loops, stops and as the frame is moved by hand.
//! Its clock is the scene's time in seconds: playback from frame `f` at `fps` starts at
//! `(f − 1) / fps`, as the picture does, ahead by the output's latency (what is played now is heard
//! that much later), and wraps where the picture wraps.

use std::sync::Arc;

use parking_lot::Mutex;
use tooncraft_engine::audio::mix::{Piece, Volume, mix};
use tooncraft_engine::audio::{self, VOLUME};
use tooncraft_engine::playback::LoopMode;
use tooncraft_engine::project::{Clip, Id, Project};
use tooncraft_engine::symbol::TIME;

/// The output's channels.
pub const CHANNELS: u16 = 2;
/// The rate the output runs at unless the interface says otherwise: the sounds' own.
pub const DEFAULT_RATE: u32 = audio::RATE;

/// The pieces of sound scene `clip` of `project` plays: those of its sound rows that aren't muted,
/// whose sounds are decoded, each from its drawing's first frame for its length; and those the
/// symbols its drawings show play (see [`symbol_pieces`]).
pub fn pieces(project: &Project, clip: &Clip) -> Vec<Piece> {
    let mut out = Vec::new();
    clip_pieces(project, clip, &mut vec![clip.id], &mut out);
    out
}

/// How deep symbols inside symbols are heard.
const MOST_NESTED: usize = 8;

fn clip_pieces(project: &Project, clip: &Clip, chain: &mut Vec<Id>, out: &mut Vec<Piece>) {
    let fps = f64::from(clip.fps.max(1));
    if chain.len() <= MOST_NESTED {
        symbol_pieces(project, clip, chain, out);
    }
    for row in clip.layers.iter().filter(|r| r.sound && !r.muted) {
        for d in &row.drawings {
            for l in &d.layers {
                let Some(a) = &l.audio else { continue };
                let Some(pcm) = project.sounds.iter().find(|s| s.id == a.sound).and_then(|s| s.pcm.clone()) else {
                    continue;
                };
                // a keyed volume: its gain at each frame, run straight across the frame
                let volume = match l.keyframes.channel(VOLUME).filter(|c| !c.keys.is_empty()) {
                    Some(c) => Volume {
                        fps: clip.fps.max(1),
                        values: (0..=i64::from(d.length.max(1)))
                            .map(|f| audio::gain(c.float_at(f).unwrap_or(a.volume)))
                            .collect(),
                        skip: 0.0,
                    },
                    None => Volume::plain(audio::gain(a.volume)),
                };
                out.push(Piece {
                    pcm,
                    at: f64::from(d.start.max(1) - 1) / fps,
                    from: f64::from(a.offset) / fps,
                    length: f64::from(d.length.max(1)) / fps,
                    volume,
                });
            }
        }
    }
}

/// The sound inside the symbols `clip`'s drawings show: for each symbol layer that isn't muted
/// and plays its clip at the clip's own rate (no Time keys), what its clip plays (sound rows and
/// symbols in turn), from its Time on, over its drawing's frames, round and round while it loops
/// (once while it goes back and forth).
fn symbol_pieces(project: &Project, clip: &Clip, chain: &mut Vec<Id>, out: &mut Vec<Piece>) {
    let fps = f64::from(clip.fps.max(1));
    for row in clip.layers.iter().filter(|r| !r.sound) {
        for d in &row.drawings {
            for l in &d.layers {
                let Some(u) = &l.symbol else { continue };
                let keyed = l.keyframes.channel(TIME).is_some_and(|c| !c.keys.is_empty());
                if u.muted || !u.own_rate || keyed || chain.contains(&u.clip) {
                    continue;
                }
                let Some(s) = project.symbol(u.clip) else { continue };
                chain.push(u.clip);
                let mut inner = Vec::new();
                clip_pieces(project, &s.clip, chain, &mut inner);
                chain.pop();
                if inner.is_empty() {
                    continue;
                }
                let clip_fps = f64::from(s.clip.fps.max(1));
                let span = f64::from(s.clip.length().max(1)) / clip_fps;
                let from = f64::from(u.time.max(1) - 1) / clip_fps;
                let (start, length) = (f64::from(d.start.max(1) - 1) / fps, f64::from(d.length.max(1)) / fps);
                out.extend(placed(&inner, span, from, (start, length), u.looping && u.mode == LoopMode::Normal));
            }
        }
    }
}

/// The pieces a clip `span` seconds long plays, heard from `from` seconds into it for the
/// `(start, length)` seconds of a drawing: once, or round and round with `looping`.
fn placed(inner: &[Piece], span: f64, from: f64, (start, length): (f64, f64), looping: bool) -> Vec<Piece> {
    let mut out = Vec::new();
    if !(span > 0.0 && span.is_finite() && from.is_finite() && length.is_finite()) {
        return out;
    }
    let turns = if looping { ((from + length) / span).ceil().clamp(1.0, 10_000.0) as u32 } else { 1 };
    for k in 0..turns {
        let base = f64::from(k) * span;
        for p in inner {
            // the piece within this turn of the clip and within the drawing, in the clip's time
            let first = (base + p.at).max(base).max(from);
            let last = (base + p.at + p.length).min(base + span).min(from + length);
            if last <= first {
                continue;
            }
            let skip = first - (base + p.at);
            let mut volume = p.volume.clone();
            volume.skip += skip;
            out.push(Piece {
                pcm: p.pcm.clone(),
                at: start + first - from,
                from: p.from + skip,
                length: last - first,
                volume,
            });
        }
    }
    out
}

/// Where the deck is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Run {
    /// Nothing to play.
    Still,
    /// Playing from `at` (scene seconds) up to `hi`, then round to `lo` again, or back and forth
    /// (silent on the way back, which doesn't show the ends twice: a `frame` shorter), or
    /// stopping; `back` is what is left of the way back.
    Playing { at: f64, lo: f64, hi: f64, looping: Option<LoopMode>, back: f64, frame: f64 },
    /// A frame's worth while scrubbing: from `at` to `end`.
    Snippet { at: f64, end: f64 },
}

/// The mixer the output reads.
#[derive(Debug)]
pub struct Deck {
    rate: u32,
    latency: f64,
    pieces: Vec<Piece>,
    run: Run,
}

impl Default for Deck {
    fn default() -> Deck {
        Deck { rate: DEFAULT_RATE, latency: 0.0, pieces: Vec::new(), run: Run::Still }
    }
}

impl Deck {
    /// Plays `pieces` from scene time `at` (seconds), within `lo..hi`, looping as `looping` says,
    /// the frames `frame` seconds long.
    pub fn play(&mut self, pieces: Vec<Piece>, at: f64, lo: f64, hi: f64, looping: Option<LoopMode>, frame: f64) {
        self.pieces = pieces;
        let at = (at + self.latency).max(0.0);
        self.run = Run::Playing { at, lo, hi: hi.max(lo), looping, back: 0.0, frame: frame.max(0.0) };
        // ahead of the end by the latency: wrapped as the picture will be
        self.settle();
    }

    /// Plays one frame's worth (`seconds`) of `pieces` from scene time `at`.
    pub fn snippet(&mut self, pieces: Vec<Piece>, at: f64, seconds: f64) {
        self.pieces = pieces;
        self.run = Run::Snippet { at, end: at + seconds.max(0.0) };
    }

    /// Plays nothing.
    pub fn stop(&mut self) {
        self.run = Run::Still;
    }

    /// The pieces while playing goes on (after an edit).
    pub fn set_pieces(&mut self, pieces: Vec<Piece>) {
        self.pieces = pieces;
    }

    pub fn is_playing(&self) -> bool {
        self.run != Run::Still
    }

    /// Where the deck is in the scene, seconds (none while still).
    pub fn position(&self) -> Option<f64> {
        match self.run {
            Run::Still => None,
            Run::Playing { at, .. } | Run::Snippet { at, .. } => Some(at),
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// The output's rate (frames a second) and how long what it is given takes to be heard.
    pub fn set_output(&mut self, rate: u32, latency: f64) {
        self.rate = rate.clamp(8_000, 192_000);
        self.latency = if latency.is_finite() { latency.clamp(0.0, 1.0) } else { 0.0 };
    }

    /// A start past the end wraps (or stops) as the picture would.
    fn settle(&mut self) {
        if let Run::Playing { at, lo, hi, looping: Some(LoopMode::Normal), frame, .. } = self.run
            && at >= hi
            && hi > lo
        {
            let span = hi - lo;
            let at = lo + (at - lo) % span;
            self.run = Run::Playing { at, lo, hi, looping: Some(LoopMode::Normal), back: 0.0, frame };
        }
    }

    /// The next `frames` frames, two channels interleaved.
    pub fn render(&mut self, frames: usize) -> Vec<f32> {
        let rate = f64::from(self.rate.max(1));
        let mut out = Vec::with_capacity(frames * usize::from(CHANNELS));
        let mut left = frames;
        // each turn plays up to the next place something changes
        for _ in 0..64 {
            if left == 0 {
                break;
            }
            match self.run {
                Run::Still => break,
                Run::Snippet { at, end } => {
                    let n = (((end - at) * rate).round().max(0.0) as usize).min(left);
                    out.extend(mix(&self.pieces, self.rate, CHANNELS, at, n));
                    left -= n;
                    let at = at + n as f64 / rate;
                    self.run = if n == 0 || at >= end - 0.5 / rate { Run::Still } else { Run::Snippet { at, end } };
                }
                Run::Playing { at, lo, hi, looping, back, frame } if back > 0.0 => {
                    // on the way back: silence for as long as it takes
                    let n = ((back * rate).round().max(0.0) as usize).min(left);
                    out.resize(out.len() + n * usize::from(CHANNELS), 0.0);
                    left -= n;
                    let back = (back - n as f64 / rate).max(0.0);
                    let back = if back < 0.5 / rate { 0.0 } else { back };
                    self.run = Run::Playing { at, lo, hi, looping, back, frame };
                }
                Run::Playing { at, lo, hi, looping, frame, .. } => {
                    let n = (((hi - at) * rate).ceil().max(0.0) as usize).min(left);
                    out.extend(mix(&self.pieces, self.rate, CHANNELS, at, n));
                    left -= n;
                    let at = at + n as f64 / rate;
                    if at < hi - 1e-9 {
                        self.run = Run::Playing { at, lo, hi, looping, back: 0.0, frame };
                        continue;
                    }
                    let over = at - hi;
                    self.run = match looping {
                        Some(LoopMode::Normal) => Run::Playing { at: lo + over, lo, hi, looping, back: 0.0, frame },
                        // back to the second frame, silent for as long as the way back shows
                        Some(LoopMode::Boomerang) => {
                            let back = (hi - lo - frame).max(0.0);
                            Run::Playing { at: lo + frame + over, lo, hi, looping, back, frame }
                        }
                        None => Run::Still,
                    };
                }
            }
        }
        out.resize(frames * usize::from(CHANNELS), 0.0);
        out
    }
}

/// Keeps the deck in step with the editor: after each command it compares where playback is with
/// where it was.
#[derive(Debug, Default)]
pub(crate) struct SoundSync {
    pub(crate) out: Arc<SoundOut>,
    last: Option<crate::editor::sound::Cue>,
    /// The project's revision the deck's pieces were taken at.
    revision: u64,
    /// The Audio Recording sheet, while it is open.
    pub(crate) recorder: Option<Recorder>,
}

impl SoundSync {
    /// Starts, stops or scrubs the deck as the editor has moved since last time (`scrub`: Settings'
    /// Play Audio While Scrubbing).
    pub(crate) fn sync(&mut self, editor: &crate::editor::Editor, scrub: bool) {
        let cue = editor.sound_cue();
        let Some(last) = self.last.replace(cue) else { return };
        let frame_seconds = 1.0 / f64::from(cue.fps.max(1));
        let at = f64::from(cue.frame.max(1) - 1) * frame_seconds;
        let same_place = (cue.scene, cue.open) == (last.scene, last.open);
        if cue.playing && (!last.playing || !same_place) {
            let (lo, hi) = cue.range;
            let (lo, hi) = (f64::from(lo.max(1) - 1) * frame_seconds, f64::from(hi.max(1)) * frame_seconds);
            self.out.deck.lock().play(editor.sound_pieces(), at, lo, hi, cue.looping, frame_seconds);
            self.revision = editor.revision();
        } else if cue.playing {
            // edits while playing are heard at once
            if editor.revision() != self.revision {
                self.revision = editor.revision();
                self.out.deck.lock().set_pieces(editor.sound_pieces());
            }
        } else if last.playing {
            // stopped at the end, the deck plays the last frame out; paused, it stops
            let ended = cue.looping.is_none() && cue.frame == cue.range.1 && same_place;
            if !ended {
                self.out.deck.lock().stop();
            }
        } else if scrub && same_place && cue.frame != last.frame {
            self.out.deck.lock().snippet(editor.sound_pieces(), at, frame_seconds);
        }
    }
}

/// The Audio Recording sheet's stages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum RecordingStage {
    /// Asking the system for the microphone.
    WaitingForPermission,
    /// Refused: the alert says so, the button stays off.
    Denied,
    /// Ready: the red button starts recording.
    Ready,
    Recording,
}

/// The meters' cells, and where their colours change: green below 40, yellow below 56, red on.
pub const METER_CELLS: u32 = 64;
pub const METER_YELLOW_FROM: u32 = 40;
pub const METER_RED_FROM: u32 = 56;
/// The meters' colours, and how faint an unlit cell is.
pub const METER_GREEN: u32 = 0x97D58B;
pub const METER_YELLOW: u32 = 0xE9BB72;
pub const METER_RED: u32 = 0xF46767;
pub const METER_UNLIT_ALPHA: f32 = 0.2;

/// Cell `i`'s colour (0xRRGGBB) of a meter.
#[uniffi::export]
pub fn meter_colour(i: u32) -> u32 {
    if i >= METER_RED_FROM {
        METER_RED
    } else if i >= METER_YELLOW_FROM {
        METER_YELLOW
    } else {
        METER_GREEN
    }
}

/// The cells a level (0..1 of full scale) lights.
pub fn meter_lit(level: f32) -> u32 {
    if level.is_finite() { ((level.clamp(0.0, 1.0) * METER_CELLS as f32) as u32).min(METER_CELLS) } else { 0 }
}

/// What the Audio Recording sheet shows.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct RecordingView {
    pub stage: RecordingStage,
    /// The name field: the clip's name, "Recording…" while recording (then not editable).
    pub name: String,
    pub name_editable: bool,
    /// Each meter's lit cells (left channel, right).
    pub left: u32,
    pub right: u32,
    /// The round button: on once the microphone is allowed; showing stop while recording.
    pub button_enabled: bool,
    pub recording: bool,
}

/// The Audio Recording sheet: its stage, the name typed, what has been recorded (at the
/// microphone's rate and channels, made a 44.1 kHz stereo sound at the end) and the latest levels.
#[derive(Debug)]
pub(crate) struct Recorder {
    pub stage: RecordingStage,
    pub name: String,
    pub samples: Vec<i16>,
    pub rate: u32,
    pub channels: u16,
    pub levels: [f32; 2],
}

impl Recorder {
    pub(crate) fn new() -> Recorder {
        Recorder {
            stage: RecordingStage::WaitingForPermission,
            name: crate::editor::sound::UNNAMED.to_owned(),
            samples: Vec::new(),
            rate: audio::RATE,
            channels: 2,
            levels: [0.0; 2],
        }
    }

    /// The microphone's answer.
    pub(crate) fn permission(&mut self, granted: bool) {
        if self.stage == RecordingStage::WaitingForPermission {
            self.stage = if granted { RecordingStage::Ready } else { RecordingStage::Denied };
        }
    }

    pub(crate) fn start(&mut self) -> bool {
        if self.stage != RecordingStage::Ready {
            return false;
        }
        self.samples.clear();
        self.stage = RecordingStage::Recording;
        true
    }

    /// More of the microphone (`channels` interleaved at `rate`; the first push sets them): kept,
    /// and each channel's level (the root mean square of what came; one channel on both meters)
    /// for the meters.
    pub(crate) fn push(&mut self, samples: &[i16], rate: u32, channels: u16) {
        if self.stage != RecordingStage::Recording || channels == 0 {
            return;
        }
        if self.samples.is_empty() {
            (self.rate, self.channels) = (rate.max(1), channels);
        }
        self.samples.extend_from_slice(samples);
        let n_ch = usize::from(self.channels.max(1));
        for (c, level) in self.levels.iter_mut().enumerate() {
            let (sum, n) = samples
                .iter()
                .skip(c.min(n_ch - 1))
                .step_by(n_ch)
                .fold((0f64, 0usize), |(s, n), v| (s + (f64::from(*v) / 32768.0).powi(2), n + 1));
            *level = if n == 0 { 0.0 } else { (sum / n as f64).sqrt() as f32 };
        }
    }

    /// What was recorded, as the sound taken in: 44.1 kHz, two channels.
    pub(crate) fn sound(&self) -> audio::Pcm {
        let n = usize::from(self.channels.max(1));
        let floats: Vec<f32> = self.samples.iter().map(|v| audio::from_i16(*v)).collect();
        let pcm = audio::Pcm::from_f32(self.rate, self.channels, &floats);
        let stereo = if n == 1 {
            audio::Pcm::new(pcm.rate, 2, pcm.samples.iter().flat_map(|v| [*v, *v]).collect())
        } else {
            pcm
        };
        stereo.resampled(audio::RATE)
    }

    pub(crate) fn view(&self) -> RecordingView {
        let recording = self.stage == RecordingStage::Recording;
        let [left, right] = self.levels;
        RecordingView {
            stage: self.stage,
            name: if recording { "Recording\u{2026}".to_owned() } else { self.name.clone() },
            name_editable: !recording,
            left: if recording { meter_lit(left) } else { 0 },
            right: if recording { meter_lit(right) } else { 0 },
            button_enabled: matches!(self.stage, RecordingStage::Ready | RecordingStage::Recording),
            recording,
        }
    }
}

/// The sound output's side of the deck: the interface's audio thread pulls samples from it,
/// without waiting on the editor.
#[derive(Debug, Default, uniffi::Object)]
pub struct SoundOut {
    pub(crate) deck: Arc<Mutex<Deck>>,
}

#[uniffi::export]
impl SoundOut {
    /// The output's rate (frames a second) and its latency (seconds from being given a sample to
    /// it being heard).
    pub fn set_output(&self, rate: u32, latency: f64) {
        self.deck.lock().set_output(rate, latency);
    }

    /// The next `frames` frames to play: two channels interleaved, 16-bit little-endian (silence
    /// when there is nothing to play).
    pub fn render(&self, frames: u32) -> Vec<u8> {
        let out = self.render_f32(frames);
        out.iter().flat_map(|v| audio::to_i16(*v).to_le_bytes()).collect()
    }

    /// Whether anything is playing (the output may rest while nothing is).
    pub fn active(&self) -> bool {
        self.deck.lock().is_playing()
    }

    pub fn rate(&self) -> u32 {
        self.deck.lock().rate()
    }
}

impl SoundOut {
    /// The next `frames` frames to play, two channels interleaved, −1..1.
    pub fn render_f32(&self, frames: u32) -> Vec<f32> {
        self.deck.lock().render(frames.min(1 << 16) as usize)
    }
}

#[cfg(test)]
mod tests;
