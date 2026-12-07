use super::*;
use tooncraft_engine::audio::{Pcm, from_i16, to_i16};

/// A ten-second sound at 48 kHz whose every sample says its own time: t / 10.
fn clock() -> Arc<Pcm> {
    Arc::new(Pcm::new(48_000, 1, (0..480_000).map(|n| to_i16(n as f32 / 480_000.0)).collect()))
}

fn clock_piece() -> Piece {
    Piece { pcm: clock(), at: 0.0, from: 0.0, length: 10.0, volume: Volume::plain(1.0) }
}

/// The time (seconds) a rendered sample of the clock says.
fn said(v: f32) -> f64 {
    f64::from(v) * 10.0
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.001
}

#[test]
fn playing_starts_where_the_frame_is_and_runs_with_the_clock() {
    let mut deck = Deck::default();
    deck.set_output(48_000, 0.0);
    // frame 13 at 24 a second: half a second in
    deck.play(vec![clock_piece()], 12.0 / 24.0, 0.0, 10.0, None, 1.0 / 24.0);
    let out = deck.render(48_000);
    assert_eq!(out.len(), 96_000);
    assert!(near(said(out[0]), 0.5), "{}", said(out[0]));
    assert!(near(said(out[1]), 0.5));
    assert!(near(said(out[2 * 24_000]), 1.0));
    // a second later the deck is at 1.5 s: frame 37's start, where the picture is then
    assert!(near(deck.position().unwrap(), 1.5));
    assert!(near(said(deck.render(1)[0]), 1.5));
}

#[test]
fn the_latency_starts_the_sound_that_much_ahead() {
    let mut deck = Deck::default();
    deck.set_output(44_100, 0.1);
    deck.play(vec![clock_piece()], 0.5, 0.0, 10.0, None, 1.0 / 24.0);
    // heard 0.1 s from now, when the picture is at 0.6 s
    assert!(near(said(deck.render(1)[0]), 0.6));
    assert_eq!(deck.rate(), 44_100);
}

#[test]
fn a_loop_wraps_on_the_sample_the_picture_wraps() {
    let mut deck = Deck::default();
    deck.set_output(48_000, 0.0);
    // frames 1 to 24 round and round
    deck.play(vec![clock_piece()], 0.0, 0.0, 1.0, Some(LoopMode::Normal), 1.0 / 24.0);
    let out = deck.render(72_000);
    // the last frame of the first pass, then the first of the next
    assert!(near(said(out[2 * 47_999]), 47_999.0 / 48_000.0));
    assert!(near(said(out[2 * 48_000]), 0.0));
    assert!(near(said(out[2 * 60_000]), 0.25));
    assert!(near(deck.position().unwrap(), 0.5));
    // started past the loop's end: in it, as the picture is
    deck.play(vec![clock_piece()], 2.25, 0.0, 1.0, Some(LoopMode::Normal), 1.0 / 24.0);
    assert!(near(said(deck.render(1)[0]), 0.25));
}

#[test]
fn back_and_forth_is_silent_on_the_way_back() {
    // ten frames a second over the first second: 1 to 10, back 9 to 1 (0.9 s), 2 to 10
    let mut deck = Deck::default();
    deck.set_output(8000, 0.0);
    deck.play(vec![clock_piece()], 0.0, 0.0, 1.0, Some(LoopMode::Boomerang), 0.1);
    let out = deck.render(20_000);
    assert!(near(said(out[2 * 7999]), 0.999_875));
    assert!(out[2 * 8000..2 * 15_200].iter().all(|v| *v == 0.0));
    assert!(near(said(out[2 * 15_200]), 0.1));
    assert!(near(said(out[2 * 19_999]), 0.699_875));
}

#[test]
fn without_a_loop_it_stops_at_the_end() {
    let mut deck = Deck::default();
    deck.set_output(8000, 0.0);
    deck.play(vec![clock_piece()], 0.75, 0.0, 1.0, None, 1.0 / 24.0);
    let out = deck.render(4000);
    assert!(near(said(out[2 * 1999]), 0.999_875));
    assert!(out[2 * 2000..].iter().all(|v| *v == 0.0));
    assert!(!deck.is_playing());
    assert!(deck.render(10).iter().all(|v| *v == 0.0));
}

#[test]
fn scrubbing_plays_one_frame_then_nothing() {
    let mut deck = Deck::default();
    deck.set_output(48_000, 0.0);
    deck.snippet(vec![clock_piece()], 2.0, 1.0 / 24.0);
    let out = deck.render(4000);
    assert!(near(said(out[0]), 2.0));
    assert!(near(said(out[2 * 1999]), 2.0 + 1999.0 / 48_000.0));
    assert!(out[2 * 2000..].iter().all(|v| *v == 0.0));
    assert!(!deck.is_playing());
    deck.play(vec![clock_piece()], 1.0, 0.0, 10.0, None, 1.0 / 24.0);
    deck.stop();
    assert!(deck.render(4).iter().all(|v| *v == 0.0));
}

#[test]
fn a_scenes_pieces_are_its_sound_rows_unmuted() {
    use tooncraft_engine::audio::{Sound, SoundType, wav};
    let mut p = Project::new("P", 64, 48, 24);
    let id = p.new_id();
    let level = Pcm::new(48_000, 1, vec![to_i16(0.5); 48_000]);
    p.sounds.push(Sound::new(id, "Level", SoundType::Wav, wav::encode(&level)));
    let mut row = p.new_sound_row("Level", id, 13, 12);
    row.drawings[0].layers[0].audio.as_mut().unwrap().offset = 6;
    p.scenes[0].layers.insert(0, row);
    let clip = p.scenes[0].clone();
    let got = pieces(&p, &clip);
    assert_eq!(got.len(), 1);
    assert_eq!((got[0].at, got[0].from, got[0].length), (0.5, 0.25, 0.5));
    assert_eq!(from_i16(got[0].pcm.samples[0]), 0.5);
    // muted: nothing; a sound not decoded: nothing
    let mut muted = clip.clone();
    muted.layers[0].muted = true;
    assert!(pieces(&p, &muted).is_empty());
    p.sounds[0].pcm = None;
    assert!(pieces(&p, &clip).is_empty());
}

#[test]
fn a_clip_at_a_rate_that_isnt_whole_keeps_its_sound_with_its_frames() {
    // a 29.97 scene (a video's rate) counted in frames of 30: frame 301 starts 300 / 29.97 s in,
    // 10.01 s, and its sound is heard from there, not from 10 s (a drift of 10 ms a 10 s)
    use tooncraft_engine::audio::{Sound, SoundType, wav};
    let rate = 30_000.0 / 1001.0;
    let mut p = Project::new("P", 64, 48, 30);
    p.scenes[0].exact_fps = tooncraft_engine::project::exact_rate(rate);
    let id = p.new_id();
    let level = Pcm::new(48_000, 1, vec![to_i16(0.5); 48_000 * 12]);
    p.sounds.push(Sound::new(id, "Level", SoundType::Wav, wav::encode(&level)));
    let row = p.new_sound_row("Level", id, 1, 360);
    p.scenes[0].layers.insert(0, row);
    let clip = p.scenes[0].clone();
    assert_eq!((clip.fps, clip.rate()), (30, rate));
    let got = pieces_in(&p, &clip, 301, 301);
    assert_eq!(got.len(), 1);
    let t = 300.0 / rate;
    assert!((got[0].at - t).abs() < 1e-9 && (got[0].from - t).abs() < 1e-9, "{} {}", got[0].at, got[0].from);
    assert!((got[0].length - 1.0 / rate).abs() < 1e-9);
    assert!((t - 10.01).abs() < 1e-9);
    // the whole piece runs 360 frames' time at that rate
    let whole = pieces(&p, &clip);
    assert!((whole[0].length - 360.0 / rate).abs() < 1e-9, "{}", whole[0].length);
    // set to a whole rate again, it goes by that
    let mut whole_rate = clip.clone();
    whole_rate.fps = 24;
    assert_eq!(whole_rate.rate(), 24.0);
}

/// A three-minute scene at 24 frames a second (4,320 frames): a song under a row of mouths drawn
/// on twos.
fn song_scene() -> Project {
    use tooncraft_engine::audio::{Sound, SoundType, wav};
    let mut p = Project::new("Song", 64, 48, 24);
    let id = p.new_id();
    let song = Pcm::new(8_000, 1, vec![to_i16(0.5); 8_000 * 180]);
    p.sounds.push(Sound::new(id, "Song", SoundType::Wav, wav::encode(&song)));
    let mut mouths = p.new_animation_layer("Mouth");
    mouths.drawings = (0..2160u32).map(|k| p.new_drawing(2 * k + 1, 2)).collect();
    let song = p.new_sound_row("Song", id, 1, 4320);
    p.scenes[0].layers = vec![song, mouths];
    p
}

/// Gathering a scene's sound walks all its frames, and playback did it again on every frame it
/// stepped to (each step moving the revision on), on the app's thread with the deck held, so the
/// output waited too: 4,320 frames gathered 24 times a second. It is gathered when playback
/// starts and again only when something but the frame and the view changes.
#[test]
fn a_scene_playing_gathers_its_sound_once_not_on_every_frame() {
    use std::time::Instant;
    use tooncraft_engine::projfile::EditState;
    let s = crate::Session::new();
    s.with(|st| st.editor.open(song_scene(), &EditState::default()));
    let t = Instant::now();
    let pieces = s.with(|st| st.editor.sound_pieces());
    let one = t.elapsed();
    assert_eq!(pieces.len(), 1);
    let t = Instant::now();
    s.with(|st| st.editor.play_pause(0.0));
    let start = t.elapsed();
    let before = s.with(|st| st.editor.revision());
    let mut steps = Vec::new();
    for f in 1..=240u32 {
        let t = Instant::now();
        s.with(|st| st.editor.tick((f64::from(f) + 0.5) / 24.0));
        steps.push(t.elapsed());
    }
    let (stepped, gathered) = s.with(|st| (st.editor.revision() - before, st.sound.gathered));
    steps.sort();
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
    let (middle, high, most) = (steps[120], steps[237], steps[239]);
    eprintln!(
        "sound while playing: one gathering {:.3} ms, play pressed {:.3} ms, a played frame {:.3} ms (99th \
         {:.3}, most {:.3}), gathered {gathered} times over {stepped} frames",
        ms(one),
        ms(start),
        ms(middle),
        ms(high),
        ms(most)
    );
    assert!(s.is_playing() && stepped >= 240, "{stepped} frames stepped");
    assert_eq!(gathered, 1, "gathered on the frames played");
    // a frame played costs a small share of a gathering
    assert!(middle * 4 < one, "a played frame {middle:?}, a gathering {one:?}");
    // an edit while playing is heard at once
    s.with(|st| st.editor.changed());
    assert_eq!(s.with(|st| st.sound.gathered), 2);
}
