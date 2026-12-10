//! A check, before a device's first frame reaches the window, that the canvas shows on it at all.
//!
//! A phone's GPU can make its device, take the window's surface and draw frame after frame with
//! no error while nothing of the canvas reaches the screen (a PowerVR's Vulkan driver did so for a
//! sibling app: the surround alone showed). So a renderer draws a stand-in canvas of one colour
//! through the passes every frame takes (the composite, then its display over the surround) into
//! a small picture of the window's format, and reads its middle back. Where nothing of it shows on
//! the usual way, the core makes the device with OpenGL ES instead (`canvas_trouble`); either way
//! the log says what the check found.

use std::time::{Duration, Instant};

use crate::{Frame, Gpu, Renderer, extent, read_texture};

/// What the check of a renderer's display found (see [`Renderer::check_display`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayCheck {
    /// The stand-in canvas showed in its own colour.
    Shows,
    /// Nothing of it showed: the picture's middle stayed the surround's colour (or was never
    /// drawn into at all).
    Blank,
    /// Something else showed there (that colour, straight RGBA).
    Other([u8; 4]),
    /// The picture couldn't be read back, or its format isn't one the check reads (the reason).
    Unread,
}

/// The stand-in canvas's paper (straight RGBA, opaque): far from the surround in every channel
/// but alpha.
const STAND_IN: [u8; 4] = [64, 200, 128, 255];

/// The surround the stand-in is shown on, as the target encodes it.
const SURROUND: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// The picture's side in pixels; the stand-in canvas fills its middle half each way, at its own
/// size.
const SIDE: u32 = 32;

/// How far a channel read back may be from the stand-in's and still count as it.
const NEAR: u8 = 8;

/// The revision the stand-in frame is composited as (no frame of a project takes it: the
/// composite is made again for the first real frame all the same, see [`Renderer::invalidate`]).
const STAND_IN_REVISION: u64 = u64::MAX;

/// What the middle pixel `pixel`, read back from a picture of `format`, says of the stand-in drawn
/// on it; none for a format the check doesn't read (not 8 bits a channel in RGBA or BGRA order).
fn found(format: wgpu::TextureFormat, pixel: [u8; 4]) -> Option<DisplayCheck> {
    use wgpu::TextureFormat as F;
    let rgba = match format {
        F::Rgba8Unorm | F::Rgba8UnormSrgb => pixel,
        F::Bgra8Unorm | F::Bgra8UnormSrgb => [pixel[2], pixel[1], pixel[0], pixel[3]],
        _ => return None,
    };
    let near = |a: [u8; 4], b: [u8; 4], by: u8| a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= by);
    // (a picture never drawn into reads clear: nothing showed there either)
    Some(if near(rgba, STAND_IN, NEAR) {
        DisplayCheck::Shows
    } else if near(rgba, [0, 0, 0, 255], 2) || rgba == [0; 4] {
        DisplayCheck::Blank
    } else {
        DisplayCheck::Other(rgba)
    })
}

impl Renderer {
    /// Checks that what this renderer draws shows on its device (see the module's note): a
    /// stand-in canvas of one colour drawn as a frame is, onto a small picture of its format, its
    /// middle read back. Meant for a renderer that has drawn nothing yet: what it keeps of earlier
    /// frames' pictures is let go of, and the next frame is composited afresh. What it found, and
    /// how long it took.
    pub fn check_display(&mut self, gpu: &Gpu) -> (DisplayCheck, Duration) {
        let started = Instant::now();
        let check = match self.display_draws(gpu) {
            Ok(check) => check,
            Err(e) => {
                log::warn!("the canvas's display couldn't be checked: {e}");
                DisplayCheck::Unread
            }
        };
        (check, started.elapsed())
    }

    /// Makes the display check (see [`Renderer::check_display`]) find nothing drawn, as a GPU
    /// whose display draws nothing would, or draw again (`false`): for tests. Frames draw as
    /// before.
    #[doc(hidden)]
    pub fn emulate_blank_display(&mut self, on: bool) {
        self.blank_display = on;
    }

    /// The stand-in frame drawn onto a [`SIDE`]-pixel picture of the renderer's format, and what
    /// the picture's middle says.
    fn display_draws(&mut self, gpu: &Gpu) -> Result<DisplayCheck, String> {
        let format = self.format;
        if found(format, [0; 4]).is_none() {
            return Err(format!("the check doesn't read {format:?}"));
        }
        let (device, queue) = (&gpu.device, &gpu.queue);
        let picture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("display check"),
            size: extent(SIDE, SIDE),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = picture.create_view(&wgpu::TextureViewDescriptor::default());
        let commands = if self.blank_display {
            // (the surround alone, as a display that draws nothing leaves it)
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("check") });
            let [r, g, b, a] = SURROUND.map(f64::from);
            drop(crate::begin(&mut encoder, "display check", &view, wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a })));
            encoder.finish()
        } else {
            let side = SIDE / 2;
            let frame = Frame {
                canvas: (side, side),
                paper: Some([STAND_IN[0], STAND_IN[1], STAND_IN[2]].map(|c| f32::from(c) / 255.0)),
                paper_infinite: false,
                layers: Vec::new(),
                selection: None,
                revision: STAND_IN_REVISION,
            };
            // the plain surround (the grid set back after), no sharp pictures: the stand-in at its
            // own size in the picture's middle
            let grid = self.grid.take();
            let at = (SIDE - side) as f32 / 2.0;
            let shown = [1.0, 0.0, 0.0, 1.0, at, at];
            let commands = self.render_in(device, queue, &frame, &view, (SIDE, SIDE), shown, SURROUND, None);
            self.grid = grid;
            commands
        };
        queue.submit([commands]);
        // the first real frame composited afresh, never taken for the stand-in's
        self.invalidate();
        let pixels = read_texture(gpu, &picture, SIDE, SIDE)?;
        let at = ((SIDE / 2) * SIDE + SIDE / 2) as usize * 4;
        let pixel = pixels
            .get(at..at + 4)
            .and_then(|p| <[u8; 4]>::try_from(p).ok())
            .ok_or_else(|| "the picture read back is short".to_owned())?;
        found(format, pixel).ok_or_else(|| format!("the check doesn't read {format:?}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pixel read back says what showed, whatever order the picture keeps its channels in;
    /// formats of other sizes aren't read.
    #[test]
    fn a_pixel_read_back_says_what_showed() {
        use wgpu::TextureFormat::{Bgra8Unorm, Rgba8Unorm, Rgba8UnormSrgb, Rgba16Float};
        assert_eq!(found(Rgba8Unorm, STAND_IN), Some(DisplayCheck::Shows));
        assert_eq!(found(Rgba8Unorm, [66, 195, 130, 255]), Some(DisplayCheck::Shows));
        assert_eq!(found(Bgra8Unorm, [128, 200, 64, 255]), Some(DisplayCheck::Shows));
        assert_eq!(found(Bgra8Unorm, STAND_IN), Some(DisplayCheck::Other([128, 200, 64, 255])));
        assert_eq!(found(Rgba8Unorm, [0, 0, 0, 255]), Some(DisplayCheck::Blank));
        assert_eq!(found(Rgba8UnormSrgb, [1, 2, 0, 255]), Some(DisplayCheck::Blank));
        assert_eq!(found(Bgra8Unorm, [0; 4]), Some(DisplayCheck::Blank), "never drawn into");
        assert_eq!(found(Rgba8Unorm, [255; 4]), Some(DisplayCheck::Other([255; 4])));
        assert_eq!(found(Rgba16Float, STAND_IN), None);
    }
}
