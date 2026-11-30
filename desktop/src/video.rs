//! A movie's frames through the system's own H.264 encoder (and its sound through the system's AAC
//! encoder), into an MP4 the core then takes the encoded pictures and sound from (and puts in its
//! own MP4 or QuickTime movie): Media Foundation's writer on Windows, the system's ffmpeg
//! elsewhere. Frames come as NV12 in BT.709's video range; sound as 44.1 kHz stereo 16-bit. A
//! movie whose pictures the core makes itself (ProRes) takes only its sound from here, an MP4 of
//! the sound alone.

use std::path::Path;

/// What is said where movies are made with ffmpeg and it isn't installed.
#[cfg_attr(windows, allow(dead_code))]
pub const NO_FFMPEG: &str = "Making videos needs ffmpeg: install it from your system's packages.";

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use std::path::Path;

    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    use windows::core::{GUID, HSTRING};

    /// Media Foundation, started for as long as it is held.
    struct Started;

    impl Started {
        fn new() -> windows::core::Result<Started> {
            // the thread may be in COM already, in another way: the writer works either way
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            unsafe { MFStartup((MF_SDK_VERSION << 16) | MF_API_VERSION, MFSTARTUP_FULL)? };
            Ok(Started)
        }
    }

    impl Drop for Started {
        fn drop(&mut self) {
            let _ = unsafe { MFShutdown() };
        }
    }

    /// A video type of `subtype`, tagged as BT.709 in the video range.
    fn video_type(subtype: &GUID, width: u32, height: u32, fps: u32) -> windows::core::Result<IMFMediaType> {
        let t = unsafe { MFCreateMediaType()? };
        unsafe {
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            t.SetUINT64(&MF_MT_FRAME_SIZE, (u64::from(width) << 32) | u64::from(height))?;
            t.SetUINT64(&MF_MT_FRAME_RATE, (u64::from(fps.max(1)) << 32) | 1)?;
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1 << 32) | 1)?;
            t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
            t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
            t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_sRGB.0 as u32)?;
            t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        }
        Ok(t)
    }

    /// A sound type: 16-bit stereo at 44.1 kHz, of `subtype`.
    fn audio_type(subtype: &GUID, bytes_a_second: u32) -> windows::core::Result<IMFMediaType> {
        let t = unsafe { MFCreateMediaType()? };
        unsafe {
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
            t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, super::SOUND_RATE)?;
            t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
            t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_a_second)?;
        }
        Ok(t)
    }

    /// The movie's sound: its stream, its samples (stereo) and how many frames are written.
    struct Sound {
        stream: u32,
        samples: Vec<i16>,
        written: usize,
    }

    /// A sound stream in `writer`: AAC at 128 kb/s from 16-bit samples.
    fn sound_stream(writer: &IMFSinkWriter, samples: Vec<i16>) -> windows::core::Result<Sound> {
        let aac = audio_type(&MFAudioFormat_AAC, 16_000)?;
        let stream = unsafe { writer.AddStream(&aac)? };
        let pcm = audio_type(&MFAudioFormat_PCM, super::SOUND_RATE * 4)?;
        unsafe {
            pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
            writer.SetInputMediaType(stream, &pcm, None)?;
        }
        Ok(Sound { stream, samples, written: 0 })
    }

    /// The sound up to stereo frame `until`, in pieces of a tenth of a second.
    fn sound_to(writer: &IMFSinkWriter, sound: &mut Sound, until: usize) -> windows::core::Result<()> {
        let until = until.min(sound.samples.len() / 2);
        let at = |f: usize| i64::try_from(f as u64 * 10_000_000 / u64::from(super::SOUND_RATE)).unwrap_or(0);
        while sound.written < until {
            let n = (until - sound.written).min(super::SOUND_RATE as usize / 10);
            let Some(part) = sound.samples.get(sound.written * 2..(sound.written + n) * 2) else { break };
            let len = (part.len() * 2) as u32;
            let buffer = unsafe { MFCreateMemoryBuffer(len)? };
            unsafe {
                let mut data = std::ptr::null_mut();
                buffer.Lock(&mut data, None, None)?;
                std::ptr::copy_nonoverlapping(part.as_ptr().cast::<u8>(), data, len as usize);
                buffer.Unlock()?;
                buffer.SetCurrentLength(len)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&buffer)?;
                sample.SetSampleTime(at(sound.written))?;
                sample.SetSampleDuration(at(sound.written + n) - at(sound.written))?;
                writer.WriteSample(sound.stream, &sample)?;
            }
            sound.written += n;
        }
        Ok(())
    }

    /// The sound alone (stereo samples) into an MP4 at `out`.
    pub fn sound_alone(out: &Path, samples: Vec<i16>) -> windows::core::Result<()> {
        let _started = Started::new()?;
        let url = HSTRING::from(out.as_os_str());
        let writer = unsafe { MFCreateSinkWriterFromURL(&url, None, None)? };
        let mut sound = sound_stream(&writer, samples)?;
        unsafe { writer.BeginWriting()? };
        sound_to(&writer, &mut sound, usize::MAX)?;
        unsafe { writer.Finalize() }
    }

    pub struct Writer {
        writer: IMFSinkWriter,
        stream: u32,
        fps: u32,
        size: usize,
        written: u64,
        sound: Option<Sound>,
        _started: Started,
    }

    impl Writer {
        pub fn new(
            out: &Path,
            width: u32,
            height: u32,
            fps: u32,
            bit_rate: u32,
            sound: Option<Vec<i16>>,
        ) -> windows::core::Result<Writer> {
            let started = Started::new()?;
            let mut attributes = None;
            unsafe { MFCreateAttributes(&mut attributes, 1)? };
            if let Some(a) = &attributes {
                unsafe { a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)? };
            }
            let url = HSTRING::from(out.as_os_str());
            let writer = unsafe { MFCreateSinkWriterFromURL(&url, None, attributes.as_ref())? };
            let output = video_type(&MFVideoFormat_H264, width, height, fps)?;
            unsafe { output.SetUINT32(&MF_MT_AVG_BITRATE, bit_rate)? };
            // the High profile where the encoder takes it, else its own choice
            unsafe { output.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)? };
            let stream = match unsafe { writer.AddStream(&output) } {
                Ok(s) => s,
                Err(_) => {
                    unsafe { output.DeleteItem(&MF_MT_MPEG2_PROFILE)? };
                    unsafe { writer.AddStream(&output)? }
                }
            };
            let input = video_type(&MFVideoFormat_NV12, width, height, fps)?;
            unsafe {
                input.SetUINT32(&MF_MT_DEFAULT_STRIDE, width)?;
                writer.SetInputMediaType(stream, &input, None)?;
            }
            let sound = match sound {
                Some(samples) => Some(sound_stream(&writer, samples)?),
                None => None,
            };
            unsafe { writer.BeginWriting()? };
            let size = width as usize * height as usize * 3 / 2;
            Ok(Writer { writer, stream, fps: fps.max(1), size, written: 0, sound, _started: started })
        }

        /// The sound up to stereo frame `until`.
        fn sound_to(&mut self, until: usize) -> windows::core::Result<()> {
            match self.sound.as_mut() {
                Some(sound) => sound_to(&self.writer, sound, until),
                None => Ok(()),
            }
        }

        /// The next frame: NV12, the writer's size.
        pub fn frame(&mut self, nv12: &[u8]) -> windows::core::Result<()> {
            let len = self.size as u32;
            let buffer = unsafe { MFCreateMemoryBuffer(len)? };
            unsafe {
                let mut data = std::ptr::null_mut();
                buffer.Lock(&mut data, None, None)?;
                std::ptr::copy_nonoverlapping(nv12.as_ptr(), data, nv12.len().min(self.size));
                buffer.Unlock()?;
                buffer.SetCurrentLength(len)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&buffer)?;
                // when it starts and how long it lasts, in 100 ns units
                let at = |i: u64| i64::try_from(i * 10_000_000 / u64::from(self.fps)).unwrap_or(i64::MAX);
                sample.SetSampleTime(at(self.written))?;
                sample.SetSampleDuration(at(self.written + 1) - at(self.written))?;
                self.writer.WriteSample(self.stream, &sample)?;
            }
            self.written += 1;
            // the sound alongside, up to this frame's end
            let until = self.written * u64::from(super::SOUND_RATE) / u64::from(self.fps);
            self.sound_to(usize::try_from(until).unwrap_or(usize::MAX))
        }

        pub fn finish(mut self) -> windows::core::Result<()> {
            self.sound_to(usize::MAX)?;
            unsafe { self.writer.Finalize() }
        }
    }
}

#[cfg(not(windows))]
mod system {
    use std::io::Write;
    use std::path::Path;
    use std::process::{Child, Command, Stdio};

    pub struct Writer {
        child: Child,
        /// The sound's raw samples beside the movie, for ffmpeg to read.
        sound: Option<std::path::PathBuf>,
    }

    fn not_found(e: std::io::Error) -> String {
        if e.kind() == std::io::ErrorKind::NotFound { super::NO_FFMPEG.to_owned() } else { e.to_string() }
    }

    /// The sound alone (stereo samples) into an MP4 at `out`, AAC at 128 kb/s.
    pub fn sound_alone(out: &Path, samples: Vec<i16>) -> Result<(), String> {
        let raw = out.with_extension("pcm");
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        std::fs::write(&raw, bytes).map_err(|e| e.to_string())?;
        let status = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "s16le", "-ar", &super::SOUND_RATE.to_string(), "-ac", "2", "-i"])
            .arg(&raw)
            .args(["-c:a", "aac", "-b:a", "128k"])
            .arg(out)
            .status()
            .map_err(not_found);
        let _ = std::fs::remove_file(&raw);
        let status = status?;
        if status.success() { Ok(()) } else { Err(format!("ffmpeg stopped with {status}")) }
    }

    impl Writer {
        pub fn new(
            out: &Path,
            width: u32,
            height: u32,
            fps: u32,
            bit_rate: u32,
            sound: Option<Vec<i16>>,
        ) -> Result<Writer, String> {
            let raw = match sound {
                Some(samples) => {
                    let path = out.with_extension("pcm");
                    let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
                    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
                    Some(path)
                }
                None => None,
            };
            let mut cmd = Command::new("ffmpeg");
            cmd.args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "nv12", "-s"])
                .arg(format!("{width}x{height}"))
                .arg("-r")
                .arg(fps.max(1).to_string())
                .args(["-i", "-"]);
            if let Some(path) = &raw {
                cmd.args(["-f", "s16le", "-ar", &super::SOUND_RATE.to_string(), "-ac", "2", "-i"]).arg(path);
                cmd.args(["-map", "0:v", "-map", "1:a", "-c:a", "aac", "-b:a", "128k"]);
            }
            let child = cmd
                .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-bf", "0", "-b:v"])
                .arg(bit_rate.to_string())
                .args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "iec61966-2-1"])
                .args(["-color_range", "tv"])
                .arg(out)
                .stdin(Stdio::piped())
                .spawn()
                .map_err(not_found)?;
            Ok(Writer { child, sound: raw })
        }

        pub fn frame(&mut self, nv12: &[u8]) -> Result<(), String> {
            let stdin = self.child.stdin.as_mut().ok_or("ffmpeg took no frames")?;
            stdin.write_all(nv12).map_err(|e| e.to_string())
        }

        pub fn finish(mut self) -> Result<(), String> {
            drop(self.child.stdin.take());
            let status = self.child.wait().map_err(|e| e.to_string())?;
            if let Some(path) = &self.sound {
                let _ = std::fs::remove_file(path);
            }
            if status.success() { Ok(()) } else { Err(format!("ffmpeg stopped with {status}")) }
        }
    }
}

/// The movie's sound rate.
const SOUND_RATE: u32 = 44_100;

/// Writes frames (and the sound, 44.1 kHz stereo) through the system's encoders into an MP4.
pub struct Writer(system::Writer);

/// Writes the sound alone (44.1 kHz stereo) through the system's AAC encoder into an MP4 at `out`.
pub fn sound_alone(out: &Path, sound: Vec<i16>) -> Result<(), String> {
    let _ = std::fs::remove_file(out);
    system::sound_alone(out, sound).map_err(|e| e.to_string())
}

impl Writer {
    pub fn new(
        out: &Path,
        width: u32,
        height: u32,
        fps: u32,
        bit_rate: u32,
        sound: Option<Vec<i16>>,
    ) -> Result<Writer, String> {
        let _ = std::fs::remove_file(out);
        system::Writer::new(out, width, height, fps, bit_rate, sound).map(Writer).map_err(|e| e.to_string())
    }

    pub fn frame(&mut self, nv12: &[u8]) -> Result<(), String> {
        self.0.frame(nv12).map_err(|e| e.to_string())
    }

    pub fn finish(self) -> Result<(), String> {
        self.0.finish().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use tooncraft_core::{ExportJobKind, ExportTab, Session};

    #[test]
    fn a_movie_goes_through_the_system_encoder_and_back() {
        let s = Session::with_canvas(96, 64, 12);
        for _ in 0..23 {
            s.extend_drawing();
        }
        s.export_open();
        s.set_export_tab(ExportTab::Video);
        let dir = std::env::temp_dir().join(format!("tooncraft-video-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let info = s.export_start(dir.to_string_lossy().into_owned()).unwrap();
        assert_eq!((info.kind, info.width, info.height, info.fps), (ExportJobKind::Video, 96, 64, 12));
        let temp = dir.join("encoded.mp4");
        let mut w = match super::Writer::new(&temp, info.width, info.height, info.fps, info.bit_rate, None) {
            Ok(w) => w,
            // no encoder on this system (ffmpeg missing): nothing to check
            Err(e) if e == super::NO_FFMPEG => return,
            Err(e) => panic!("{e}"),
        };
        for i in 0..info.steps {
            w.frame(&s.export_video_frame(i, true).unwrap()).unwrap();
        }
        w.finish().unwrap();
        s.export_video_rewrap(temp.to_string_lossy().into_owned()).unwrap();
        let made = s.export_finish().unwrap();
        let bytes = std::fs::read(&made.path).unwrap();
        // EXPORT_KEEP=<file> keeps the movie, to check with other programs
        if let Some(keep) = std::env::var_os("EXPORT_KEEP") {
            std::fs::copy(&made.path, keep).unwrap();
        }
        assert_eq!(&bytes[4..8], b"ftyp");
        for tag in [&b"avc1"[..], b"avcC", b"colr", b"moov"] {
            assert!(bytes.windows(4).any(|x| x == tag), "{tag:?}");
        }
        // every frame is in the movie
        let at = bytes.windows(4).position(|x| x == b"stsz").unwrap();
        let count = u32::from_be_bytes(bytes[at + 12..at + 16].try_into().unwrap());
        assert_eq!((info.steps, count), (24, 24));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A movie of a `width` × `height` project through the system's encoder: the frames it holds.
    fn encoded_frames(width: u32, height: u32) -> Option<(u32, u32, u32)> {
        let s = Session::with_canvas(width, height, 12);
        s.export_open();
        s.set_export_tab(ExportTab::Video);
        let dir = std::env::temp_dir().join(format!("tooncraft-video-{width}x{height}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let info = s.export_start(dir.to_string_lossy().into_owned()).unwrap();
        let temp = dir.join("encoded.mp4");
        let mut w = match super::Writer::new(&temp, info.width, info.height, info.fps, info.bit_rate, None) {
            Ok(w) => w,
            Err(e) if e == super::NO_FFMPEG => return None,
            Err(e) => panic!("{width} x {height} ({} x {}): {e}", info.width, info.height),
        };
        for i in 0..info.steps {
            w.frame(&s.export_video_frame(i, true).unwrap()).unwrap();
        }
        w.finish().unwrap_or_else(|e| panic!("{width} x {height} ({} x {}): {e}", info.width, info.height));
        s.export_video_rewrap(temp.to_string_lossy().into_owned()).unwrap();
        let made = s.export_finish().unwrap();
        let bytes = std::fs::read(&made.path).unwrap();
        let at = bytes.windows(4).position(|x| x == b"stsz").unwrap();
        let count = u32::from_be_bytes(bytes[at + 12..at + 16].try_into().unwrap());
        let _ = std::fs::remove_dir_all(&dir);
        Some((info.width, info.height, count))
    }

    /// Half a second of a quiet tone at 44.1 kHz, mono, as a WAV file.
    fn tone() -> Vec<u8> {
        let samples: Vec<i16> = (0..22_050).map(|n| ((n as f32 * 0.05).sin() * 8000.0) as i16).collect();
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut wav = b"RIFF".to_vec();
        wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        for v in [16u32, 0x0001_0001, 44_100, 88_200, 0x0010_0002] {
            wav.extend_from_slice(&v.to_le_bytes());
        }
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
        wav.extend_from_slice(&data);
        wav
    }

    #[test]
    fn a_movie_keeping_transparency_takes_its_sound_from_the_system_encoder() {
        use tooncraft_core::ExportControl;
        let s = Session::with_canvas(96, 64, 12);
        assert!(s.import_sound("Tone.wav".into(), tone(), None));
        s.export_open();
        s.set_export_tab(ExportTab::Video);
        s.export_choose(ExportControl::FileType, 1);
        s.export_toggle(ExportControl::IncludeTransparency, true);
        let dir = std::env::temp_dir().join(format!("tooncraft-prores-sound-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let info = s.export_start(dir.to_string_lossy().into_owned()).unwrap();
        assert_eq!((info.kind, info.audio), (ExportJobKind::Files, true));
        for _ in 0..info.steps {
            s.export_step().unwrap();
        }
        let sound = s.export_audio().unwrap();
        let samples: Vec<i16> = sound.samples.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
        let temp = dir.join("encoded.mp4");
        match super::sound_alone(&temp, samples) {
            Ok(()) => {}
            // no encoder on this system (ffmpeg missing): nothing to check
            Err(e) if e == super::NO_FFMPEG => return,
            Err(e) => panic!("{e}"),
        }
        s.export_audio_rewrap(temp.to_string_lossy().into_owned()).unwrap();
        let made = s.export_finish().unwrap();
        let bytes = std::fs::read(&made.path).unwrap();
        // EXPORT_KEEP=<file> keeps the movie, to check with other programs
        if let Some(keep) = std::env::var_os("EXPORT_KEEP") {
            std::fs::copy(&made.path, keep).unwrap();
        }
        assert_eq!(&bytes[4..12], b"ftypqt  ");
        for tag in [&b"ap4h"[..], b"mp4a", b"esds", b"moov"] {
            assert!(bytes.windows(4).any(|x| x == tag), "{tag:?}");
        }
        // two tracks: the pictures and about half a second of sound (22 units of 1024 frames)
        let traks = bytes.windows(4).filter(|x| *x == b"trak").count();
        assert_eq!(traks, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_smallest_and_largest_projects_make_movies() {
        // the encoders refuse pictures under about 50 and over H.264's 4096 × 2304
        assert_eq!(encoded_frames(1, 1).unwrap_or((64, 64, 1)), (64, 64, 1));
        assert_eq!(encoded_frames(4096, 4096).unwrap_or((3072, 3072, 1)), (3072, 3072, 1));
        assert_eq!(encoded_frames(4096, 30).unwrap_or((4096, 64, 1)), (4096, 64, 1));
    }
}
