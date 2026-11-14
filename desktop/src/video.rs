//! A movie's frames through the system's own H.264 encoder, into an MP4 the core then takes the
//! encoded pictures from (and puts in its own MP4 or QuickTime movie): Media Foundation's writer
//! on Windows, the system's ffmpeg elsewhere. Frames come as NV12 in BT.709's video range.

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

    pub struct Writer {
        writer: IMFSinkWriter,
        stream: u32,
        fps: u32,
        size: usize,
        written: u64,
        _started: Started,
    }

    impl Writer {
        pub fn new(out: &Path, width: u32, height: u32, fps: u32, bit_rate: u32) -> windows::core::Result<Writer> {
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
                writer.BeginWriting()?;
            }
            let size = width as usize * height as usize * 3 / 2;
            Ok(Writer { writer, stream, fps: fps.max(1), size, written: 0, _started: started })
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
            Ok(())
        }

        pub fn finish(self) -> windows::core::Result<()> {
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
    }

    impl Writer {
        pub fn new(out: &Path, width: u32, height: u32, fps: u32, bit_rate: u32) -> Result<Writer, String> {
            let child = Command::new("ffmpeg")
                .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "nv12", "-s"])
                .arg(format!("{width}x{height}"))
                .arg("-r")
                .arg(fps.max(1).to_string())
                .args(["-i", "-", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-bf", "0", "-b:v"])
                .arg(bit_rate.to_string())
                .args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "iec61966-2-1"])
                .args(["-color_range", "tv"])
                .arg(out)
                .stdin(Stdio::piped())
                .spawn()
                .map_err(|e| {
                    if e.kind() == std::io::ErrorKind::NotFound { super::NO_FFMPEG.to_owned() } else { e.to_string() }
                })?;
            Ok(Writer { child })
        }

        pub fn frame(&mut self, nv12: &[u8]) -> Result<(), String> {
            let stdin = self.child.stdin.as_mut().ok_or("ffmpeg took no frames")?;
            stdin.write_all(nv12).map_err(|e| e.to_string())
        }

        pub fn finish(mut self) -> Result<(), String> {
            drop(self.child.stdin.take());
            let status = self.child.wait().map_err(|e| e.to_string())?;
            if status.success() { Ok(()) } else { Err(format!("ffmpeg stopped with {status}")) }
        }
    }
}

/// Writes frames through the system's encoder into an MP4.
pub struct Writer(system::Writer);

impl Writer {
    pub fn new(out: &Path, width: u32, height: u32, fps: u32, bit_rate: u32) -> Result<Writer, String> {
        let _ = std::fs::remove_file(out);
        system::Writer::new(out, width, height, fps, bit_rate).map(Writer).map_err(|e| e.to_string())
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
        let mut w = match super::Writer::new(&temp, info.width, info.height, info.fps, info.bit_rate) {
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
}
