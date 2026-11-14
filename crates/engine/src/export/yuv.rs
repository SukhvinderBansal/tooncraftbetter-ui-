//! Frames as video encoders take them: BT.709 YCbCr in the video range (16..235 for luma), the
//! colour halved each way (4:2:0), as three planes (I420) or luma and interleaved colour (NV12).
//! Frames come premultiplied; a video has no transparency, so a frame is laid over black.

/// Luma and the two colour differences of one pixel, as 0..255 colours in, in the video range.
fn ycc(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let (r, g, b) = (r / 255.0, g / 255.0, b / 255.0);
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let cb = (b - y) / 1.8556;
    let cr = (r - y) / 1.5748;
    (16.0 + 219.0 * y, 128.0 + 224.0 * cb, 128.0 + 224.0 * cr)
}

fn byte(v: f32) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

/// The planes of `rgba` (`width` × `height`, both even): luma, then each colour difference's
/// quarter-size plane, or with `interleaved` the two of them side by side in one plane.
fn planes(rgba: &[u8], width: u32, height: u32, interleaved: bool) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let mut out = vec![0u8; w * h + 2 * cw * ch];
    let px = |x: usize, y: usize| -> (f32, f32, f32) {
        let i = (y.min(h.saturating_sub(1)) * w + x.min(w.saturating_sub(1))) * 4;
        match rgba.get(i..i + 3) {
            Some(&[r, g, b]) => (f32::from(r), f32::from(g), f32::from(b)),
            _ => (0.0, 0.0, 0.0),
        }
    };
    let (luma, chroma) = out.split_at_mut(w * h);
    for (y, row) in luma.chunks_exact_mut(w.max(1)).enumerate().take(h) {
        for (x, v) in row.iter_mut().enumerate() {
            let (r, g, b) = px(x, y);
            *v = byte(ycc(r, g, b).0);
        }
    }
    let (us, vs) = chroma.split_at_mut(cw * ch);
    for cy in 0..ch {
        for cx in 0..cw {
            let (mut r, mut g, mut b) = (0.0, 0.0, 0.0);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = px(cx * 2 + dx, cy * 2 + dy);
                r += p.0;
                g += p.1;
                b += p.2;
            }
            let (_, u, v) = ycc(r / 4.0, g / 4.0, b / 4.0);
            let i = cy * cw + cx;
            if interleaved {
                // both differences, in turn, through the second and third quarters
                let j = i * 2;
                let (first, second) = (j, j + 1);
                for (k, value) in [(first, u), (second, v)] {
                    let slot = if k < cw * ch { us.get_mut(k) } else { vs.get_mut(k - cw * ch) };
                    if let Some(s) = slot {
                        *s = byte(value);
                    }
                }
            } else {
                if let Some(s) = us.get_mut(i) {
                    *s = byte(u);
                }
                if let Some(s) = vs.get_mut(i) {
                    *s = byte(v);
                }
            }
        }
    }
    out
}

/// `rgba` as I420: luma, then Cb's and Cr's quarter-size planes.
pub fn i420(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    planes(rgba, width, height, false)
}

/// `rgba` as NV12: luma, then Cb and Cr interleaved at quarter size.
pub fn nv12(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    planes(rgba, width, height, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_land_in_the_video_range() {
        assert_eq!(ycc(0.0, 0.0, 0.0), (16.0, 128.0, 128.0));
        let (y, u, v) = ycc(255.0, 255.0, 255.0);
        assert_eq!((byte(y), byte(u), byte(v)), (235, 128, 128));
        // pure red: BT.709's values
        let (y, u, v) = ycc(255.0, 0.0, 0.0);
        assert_eq!((byte(y), byte(u), byte(v)), (63, 102, 240));
    }

    #[test]
    fn planes_are_laid_out_as_each_layout_wants() {
        // 2 x 2: red, green over blue, white
        let px = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255];
        let a = i420(&px, 2, 2);
        let b = nv12(&px, 2, 2);
        assert_eq!(a.len(), 6);
        assert_eq!(&a[..4], &b[..4]);
        assert_eq!((a[4], a[5]), (b[4], b[5]));
        assert_eq!(a[3], 235);
        // a half-covered pixel counts as its colour over black
        let grey = i420(&[128, 128, 128, 128].repeat(4), 2, 2);
        assert_eq!(grey[0], byte(16.0 + 219.0 * 128.0 / 255.0));
    }
}
