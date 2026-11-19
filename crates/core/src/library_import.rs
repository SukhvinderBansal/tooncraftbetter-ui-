//! What the Library's "+" › Import from Photos and Import from Files take in, from the files the
//! system's pickers hand over: pictures (PNG, JPEG, GIF, WebP, BMP, TIFF, TGA) become clips in the
//! open folder (an animated picture a clip of its frames, each lasting as long as it did), brushes
//! and palettes go where the brush library's and the colour popover's imports put them. Films,
//! sounds, layered pictures, fonts and project files aren't taken in; each is told of in a line.
//! The clips made are one undo step; the scene is left as it is.

use std::io::Cursor;

use image::{AnimationDecoder, ImageDecoder, ImageFormat};
use tooncraft_engine::project::MAX_SIDE;

use crate::Session;
use crate::library::UNNAMED;

/// One file a picker handed over: its name and what it holds.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ImportFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// What an import took in: the clips made, the brushes and palettes taken, and a line for each
/// file it couldn't take.
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct ImportReport {
    pub clips: u32,
    pub others: u32,
    pub failed: Vec<String>,
}

/// The pictures the importer reads, by the endings of their names.
pub const PICTURE_ENDINGS: [&str; 9] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "tga"];
/// The brushes and palettes it hands on.
pub const BRUSH_ENDINGS: [&str; 3] = ["tsbrush", "tsbrushes", "abr"];
pub const PALETTE_ENDINGS: [&str; 2] = ["palette", "json"];

/// The widest or tallest picture read (larger ones are refused before they are decoded); what is
/// over the canvas's own limit is shrunk to fit it.
const MOST_SIDE: u32 = 16_384;
/// The most frames an animated picture gives.
const MOST_FRAMES: usize = 1_000;

/// The kinds of file the pickers offer, as the system's media types: Import from Photos pictures
/// alone, Import from Files anything (brushes and palettes have no media type of their own; what
/// can't be taken in is told).
#[uniffi::export]
pub fn library_import_types(photos: bool) -> Vec<String> {
    vec![if photos { "image/*" } else { "*/*" }.to_owned()]
}

/// The same as the endings of the files' names, for a file dialog's filter.
#[uniffi::export]
pub fn library_import_endings(photos: bool) -> Vec<String> {
    let mut endings: Vec<&str> = PICTURE_ENDINGS.to_vec();
    if !photos {
        endings.extend(BRUSH_ENDINGS);
        endings.extend(PALETTE_ENDINGS);
    }
    endings.into_iter().map(str::to_owned).collect()
}

/// A picture read: its size and its frames (straight RGBA, and how long each shows, in
/// milliseconds; a still picture has one frame of no length).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Picture {
    pub width: u32,
    pub height: u32,
    pub frames: Vec<(Vec<u8>, u32)>,
}

/// The picture `bytes` hold, of any kind the importer reads, shrunk to the canvas's limit.
pub(crate) fn decode_picture(bytes: &[u8]) -> Result<Picture, String> {
    let format = image::guess_format(bytes).map_err(|_| "it isn't a picture".to_owned())?;
    let fail = |e: image::ImageError| e.to_string();
    let frames: Vec<(image::RgbaImage, u32)> = match format {
        ImageFormat::Gif => {
            let decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).map_err(fail)?;
            too_large(decoder.dimensions())?;
            animation(decoder.into_frames())?
        }
        ImageFormat::WebP => {
            let decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(bytes)).map_err(fail)?;
            too_large(decoder.dimensions())?;
            if decoder.has_animation() {
                animation(decoder.into_frames())?
            } else {
                vec![(image::DynamicImage::from_decoder(decoder).map_err(fail)?.to_rgba8(), 0)]
            }
        }
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Bmp | ImageFormat::Tiff | ImageFormat::Tga => {
            let reader = image::ImageReader::with_format(Cursor::new(bytes), format);
            too_large(reader.into_dimensions().map_err(fail)?)?;
            let picture = image::load_from_memory_with_format(bytes, format).map_err(fail)?;
            vec![(picture.to_rgba8(), 0)]
        }
        _ => return Err("pictures of this kind aren't read".to_owned()),
    };
    let Some((first, _)) = frames.first() else { return Err("it holds no picture".to_owned()) };
    let (w, h) = first.dimensions();
    if w == 0 || h == 0 {
        return Err("it holds no picture".to_owned());
    }
    // over the canvas's limit: shrunk to fit it, its shape kept
    let k = (MAX_SIDE as f32 / w.max(h) as f32).min(1.0);
    let (tw, th) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
    let frames = frames
        .into_iter()
        .map(|(img, ms)| {
            let img = if (tw, th) == img.dimensions() {
                img
            } else {
                image::imageops::resize(&img, tw, th, image::imageops::FilterType::Triangle)
            };
            (img.into_raw(), ms)
        })
        .collect();
    Ok(Picture { width: tw, height: th, frames })
}

fn too_large((w, h): (u32, u32)) -> Result<(), String> {
    if w > MOST_SIDE || h > MOST_SIDE { Err(format!("it is too large ({w} x {h})")) } else { Ok(()) }
}

fn animation(frames: image::Frames<'_>) -> Result<Vec<(image::RgbaImage, u32)>, String> {
    let mut out = Vec::new();
    for frame in frames.take(MOST_FRAMES) {
        let frame = frame.map_err(|e| e.to_string())?;
        let (n, d) = frame.delay().numer_denom_ms();
        let ms = n.checked_div(d).unwrap_or(0);
        out.push((frame.into_buffer(), ms));
    }
    Ok(out)
}

/// How many frames at `fps` a frame shown `ms` milliseconds lasts: at least one.
pub(crate) fn frames_for(ms: u32, fps: u32) -> u32 {
    ((f64::from(ms) * f64::from(fps) / 1000.0).round() as u32).max(1)
}

/// A file's name without its ending, for the clip made of it ("Unnamed" when nothing is left).
pub(crate) fn clip_name(file_name: &str) -> String {
    let base = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    let stem = match base.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => base,
    };
    let stem = stem.trim();
    if stem.is_empty() { UNNAMED.to_owned() } else { stem.to_owned() }
}

fn ending(file_name: &str) -> String {
    file_name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

#[uniffi::export]
impl Session {
    /// The files a Library picker handed over taken in: pictures as clips in the open folder (one
    /// undo step), brushes and palettes where theirs go; a line for each file that couldn't be.
    pub fn import_into_library(&self, files: Vec<ImportFile>) -> ImportReport {
        let mut report = ImportReport::default();
        let mut pictures = Vec::new();
        for file in files {
            let end = ending(&file.name);
            let name = file.name.rsplit(['/', '\\']).next().unwrap_or(&file.name).to_owned();
            let result: Result<(), String> = if BRUSH_ENDINGS.contains(&end.as_str()) {
                self.import_brushes(file.bytes, name.clone()).map(|_| report.others += 1).map_err(|e| e.to_string())
            } else if PALETTE_ENDINGS.contains(&end.as_str()) {
                self.import_palette(file.bytes).map(|_| report.others += 1).map_err(|e| e.to_string())
            } else {
                match decode_picture(&file.bytes) {
                    Ok(picture) => {
                        pictures.push((name.clone(), picture));
                        Ok(())
                    }
                    Err(why) => Err(match end.as_str() {
                        "mp4" | "mov" | "m4v" | "avi" | "mkv" | "webm" => {
                            "films can't be taken into the Library".to_owned()
                        }
                        "mp3" | "wav" | "m4a" | "aac" | "aif" | "aiff" | "caf" | "ogg" | "flac" => {
                            "sounds can't be taken into the Library".to_owned()
                        }
                        "psd" => "layered pictures can't be taken into the Library".to_owned(),
                        "ttf" | "otf" => "fonts can't be taken into the Library".to_owned(),
                        "tsproj" => "projects open from the projects screen".to_owned(),
                        _ => why,
                    }),
                }
            };
            if let Err(why) = result {
                report.failed.push(format!("{name}: {why}"));
            }
        }
        report.clips = self.edit(|e| e.import_pictures(&pictures));
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Editor;
    use tooncraft_engine::project::Project;

    fn png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
        tooncraft_engine::projfile::png::encode(w, h, rgba).unwrap()
    }

    fn gif(frames: &[([u8; 4], u16)]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = image::codecs::gif::GifEncoder::new(&mut out);
            for (colour, centis) in frames {
                let img = image::RgbaImage::from_pixel(4, 2, image::Rgba(*colour));
                let delay = image::Delay::from_numer_denom_ms(u32::from(*centis) * 10, 1);
                enc.encode_frame(image::Frame::from_parts(img, 0, 0, delay)).unwrap();
            }
        }
        out
    }

    #[test]
    fn pictures_of_every_kind_read_and_the_others_are_refused() {
        let p = decode_picture(&png(3, 2, &[10, 20, 30, 255].repeat(6))).unwrap();
        assert_eq!((p.width, p.height, p.frames.len()), (3, 2, 1));
        assert_eq!(&p.frames[0].0[..4], &[10, 20, 30, 255]);
        let mut jpeg = Vec::new();
        image::RgbImage::from_pixel(8, 8, image::Rgb([200, 0, 0]))
            .write_to(&mut Cursor::new(&mut jpeg), ImageFormat::Jpeg)
            .unwrap();
        let j = decode_picture(&jpeg).unwrap();
        assert_eq!((j.width, j.height), (8, 8));
        assert!(j.frames[0].0[0] > 180);
        let g = decode_picture(&gif(&[([255, 0, 0, 255], 10), ([0, 0, 255, 255], 25)])).unwrap();
        let delays: Vec<u32> = g.frames.iter().map(|f| f.1).collect();
        assert_eq!(delays, [100, 250]);
        assert!(decode_picture(b"not a picture").is_err());
        assert!(decode_picture(&[]).is_err());
        // at 24 fps, a tenth of a second is two frames; no length is one
        assert_eq!((frames_for(100, 24), frames_for(250, 24), frames_for(0, 24)), (2, 6, 1));
        assert_eq!(clip_name("C:\\pics\\Walk cycle.png"), "Walk cycle");
        assert_eq!(clip_name(".png"), ".png");
        assert_eq!(clip_name("  .gif"), "Unnamed");
    }

    #[test]
    fn a_picture_larger_than_a_canvas_is_shrunk_to_fit_and_a_huge_one_refused() {
        let wide = image::RgbaImage::from_pixel(MAX_SIDE * 2, 4, image::Rgba([0, 255, 0, 255]));
        let mut bytes = Vec::new();
        wide.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png).unwrap();
        let p = decode_picture(&bytes).unwrap();
        assert_eq!((p.width, p.height), (MAX_SIDE, 2));
        // the size is read first: a picture saying it is huge is never decoded
        let mut huge = png(1, 1, &[0, 0, 0, 255]);
        huge[16..20].copy_from_slice(&(MOST_SIDE + 1).to_be_bytes());
        let crc = tooncraft_engine::projfile::zip::crc32(&huge[12..29]);
        huge[29..33].copy_from_slice(&crc.to_be_bytes());
        assert!(decode_picture(&huge).unwrap_err().contains("too large"));
    }

    #[test]
    fn imported_files_become_clips_in_the_open_folder_in_one_undo_step() {
        let s = Session::new();
        s.edit(|e| *e = Editor::new(Project::new("t", 40, 20, 24)));
        let folder = s.add_library_folder().unwrap();
        assert!(!s.library_tap(folder));
        let files = vec![
            ImportFile { name: "Rock.png".into(), bytes: png(2, 2, &[255, 0, 0, 255].repeat(4)) },
            ImportFile { name: "Blink.gif".into(), bytes: gif(&[([255, 0, 0, 255], 10), ([0, 0, 255, 255], 5)]) },
            ImportFile { name: "Theme.mp3".into(), bytes: b"ID3 sound".to_vec() },
            ImportFile { name: "notes.txt".into(), bytes: b"words".to_vec() },
        ];
        let report = s.import_into_library(files);
        assert_eq!((report.clips, report.others), (2, 0));
        assert_eq!(report.failed.len(), 2);
        assert_eq!(report.failed[0], "Theme.mp3: sounds can't be taken into the Library");
        let view = s.clip_library();
        let names: Vec<&str> = view.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["Blink", "Rock"]);
        assert_eq!(view.items[1].detail, "2 x 2px 24fps");
        s.edit(|e| {
            let blink = e.project.symbols.iter().find(|s| s.clip.name == "Blink").unwrap();
            let spans: Vec<(u32, u32)> = blink.clip.layers[0].drawings.iter().map(|d| (d.start, d.length)).collect();
            // a tenth of a second at 24 fps is two frames; a twentieth, one
            assert_eq!(spans, [(1, 2), (3, 1)]);
            assert_eq!(e.project.folder_items(Some(folder)).len(), 2);
            // one undo step takes both away
            assert!(e.undo());
            assert!(e.project.symbols.is_empty());
        });
    }
}
