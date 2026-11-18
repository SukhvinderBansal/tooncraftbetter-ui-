//! The pictures along a group of rows' cell in the timeline: one every N frames (N the frames that
//! fit in 108 units, at least one), each N frames wide, edge to edge from the cell's left, the last
//! cut at the cell's end; each what the group shows on its first frame (a looping group's repeats
//! the same as the frames they repeat), cropped to the box round it and fitted into its place,
//! centred, over the cell's own grey. None while the cell is narrower than 10 units.

use tooncraft_engine::project::Clip;

use super::Editor;
use crate::Thumbnail;

/// The units one picture of a group's cell spans at most (its frames: as many as fit, at least one).
pub const STRIP_SPACING: f32 = 108.0;
/// A group's cell narrower than this shows no pictures.
pub const STRIP_MIN_CELL: f32 = 10.0;

/// One picture along a group of rows' cell: its left from the cell's left and its width (interface
/// units), and the frame whose picture it shows.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct StripPicture {
    pub x: f32,
    pub width: f32,
    pub frame: u32,
}

/// Where a picture `width` × `height` goes in a place `box_width` × `box_height` (from its top
/// left): as large as fits, its shape kept, centred (`[x, y, width, height]`).
pub fn fit_in(width: f32, height: f32, box_width: f32, box_height: f32) -> [f32; 4] {
    if !(width > 0.0 && height > 0.0 && box_width > 0.0 && box_height > 0.0) {
        return [0.0; 4];
    }
    let scale = (box_width / width).min(box_height / height);
    let (w, h) = (width * scale, height * scale);
    [(box_width - w) / 2.0, (box_height - h) / 2.0, w, h]
}

/// The pictures along the cell of group of rows `g` of `clip`, its frames `frame_width` wide.
pub fn strip(clip: &Clip, g: usize, frame_width: f32) -> Vec<StripPicture> {
    let Some(row) = clip.layers.get(g).filter(|r| r.is_group()) else { return Vec::new() };
    let fw = if frame_width.is_finite() && frame_width > 0.0 { frame_width } else { crate::chrome::FRAME_WIDTH };
    let (start, end) = tooncraft_engine::moves::group_span(clip, row);
    let cell = fw * (end - start + 1) as f32 - 1.0;
    if cell < STRIP_MIN_CELL {
        return Vec::new();
    }
    let n = ((STRIP_SPACING / fw).floor() as u32).max(1);
    let width = n as f32 * fw;
    let count = (cell / width).ceil() as u32;
    // a looping group whose own keys don't change its look: each repeat shows the picture of the
    // frame it repeats
    let still = row.keyframes.is_empty() && row.effects.iter().all(|e| e.keyframes.is_empty());
    (0..count)
        .map(|k| {
            let at = start.saturating_add(k * n);
            let frame =
                if row.group.is_some_and(|gr| gr.looping.is_some()) && still { clip.looped_frame(g, at) } else { at };
            StripPicture { x: k as f32 * width, width, frame }
        })
        .collect()
}

impl Editor {
    /// The pictures along the cell of group of rows `row`, its frames `frame_width` wide.
    pub fn group_strip(&self, row: usize, frame_width: f32) -> Vec<StripPicture> {
        self.clip().map_or_else(Vec::new, |c| strip(c, row, frame_width))
    }

    /// What group of rows `row` shows on frame `frame`, cropped to the box round it and fitted into
    /// 180 × 100 pixels (premultiplied RGBA); none when nothing of it shows there.
    pub fn group_picture(&self, row: usize, frame: u32) -> Option<Thumbnail> {
        let (width, height, pixels) = tooncraft_engine::thumbnail::group_picture(self.clip()?, row, frame)?;
        Some(Thumbnail { width, height, pixels })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tooncraft_engine::groups::Group;
    use tooncraft_engine::playback::LoopMode;
    use tooncraft_engine::project::Project;

    /// A scene whose group of rows spans frames 1 to `end` (looping or not) over one row with a
    /// drawing on frames 1 and 2.
    fn scene(end: u32, looping: bool) -> Clip {
        let mut p = Project::new("t", 100, 100, 24);
        let mut clip = p.scenes[0].clone();
        let mut g = p.new_row_group("G");
        g.group = Some(Group { end: Some(end), looping: looping.then_some(LoopMode::Normal), ..Group::default() });
        let mut row = p.new_animation_layer("R");
        row.depth = 1;
        row.drawings[0].length = 2;
        clip.layers.insert(0, g);
        clip.layers.insert(1, row);
        clip.settle_groups();
        clip
    }

    #[test]
    fn a_picture_every_frames_that_fit_in_108_edge_to_edge_the_last_cut() {
        let clip = scene(6, false);
        // 80 wide frames: one a frame, six over the cell (479 wide)
        let s = strip(&clip, 0, 80.0);
        assert_eq!(s.len(), 6);
        assert_eq!((s[1].x, s[1].width, s[1].frame), (80.0, 80.0, 2));
        // 40 wide: two frames a picture (80 wide), three pictures (the cell 239 wide)
        let s = strip(&clip, 0, 40.0);
        assert_eq!(s.iter().map(|p| (p.x, p.frame)).collect::<Vec<_>>(), [(0.0, 1), (80.0, 3), (160.0, 5)]);
        // 20 wide: five frames a picture (100 wide), two pictures, the last cut at 119
        let s = strip(&clip, 0, 20.0);
        assert_eq!(s.iter().map(|p| (p.x, p.width, p.frame)).collect::<Vec<_>>(), [(0.0, 100.0, 1), (100.0, 100.0, 6)]);
        // a cell under 10 wide: none (6 frames of 1.5 make 8)
        assert!(strip(&clip, 0, 1.5).is_empty());
        // not a group: none
        assert!(strip(&clip, 1, 80.0).is_empty());
    }

    #[test]
    fn a_looping_groups_repeats_show_the_frames_they_repeat() {
        let clip = scene(6, true);
        let frames: Vec<u32> = strip(&clip, 0, 80.0).iter().map(|p| p.frame).collect();
        assert_eq!(frames, [1, 2, 1, 2, 1, 2]);
    }

    #[test]
    fn pictures_fit_their_place_centred() {
        assert_eq!(fit_in(180.0, 90.0, 80.0, 50.0), [0.0, 5.0, 80.0, 40.0]);
        assert_eq!(fit_in(100.0, 100.0, 80.0, 50.0), [15.0, 0.0, 50.0, 50.0]);
        assert_eq!(fit_in(0.0, 10.0, 80.0, 50.0), [0.0; 4]);
    }
}
