//! The editor's frame as both interfaces draw it: the theme's colours, the bars' sizes, and the
//! timeline's geometry (where a frame's cell is, which frame a point is on, how tall it is). In
//! interface units (points on the reference, dp on Android, egui points on the desktop).

/// The dark theme's colours, `0xRRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Theme {
    /// Behind the canvas and under the timeline's cells.
    pub background0: u32,
    /// Panels docked beside the canvas.
    pub background1: u32,
    /// The bars.
    pub background2: u32,
    /// Popovers and sheets.
    pub background3: u32,
    /// Cards.
    pub background4: u32,
    pub foreground: u32,
    /// Icons and labels at rest (the foreground at 70 % over the bars).
    pub icon: u32,
    /// The accent and its shades: the current frame; a chosen option; a chosen tool or row.
    pub accent1: u32,
    pub accent2: u32,
    pub accent3: u32,
    /// A selected timeline row, and an unselected one; a row selected beside the selected one (the
    /// accent at 15 % over an unselected one's ground).
    pub row_selected: u32,
    pub row: u32,
    pub row_secondary: u32,
    /// The timeline ruler's ticks, and every fourth one.
    pub tick: u32,
    pub tick_strong: u32,
    /// A disabled button's icon.
    pub disabled: u32,
    /// A popover's edge, a menu's separators.
    pub popover_border: u32,
    pub separator: u32,
    /// Menu labels.
    pub menu_label: u32,
    /// The slider's filled and empty track.
    pub slider_fill: u32,
    pub slider_track: u32,
    /// A drawing's cell: drawn on, and its later frames' strip.
    pub cell: u32,
    pub cell_hold: u32,
    /// The Layers panel's title, and a layer's type badge.
    pub panel_title: u32,
    pub badge: u32,
    /// The checker behind a thumbnail.
    pub checker_light: u32,
    pub checker_dark: u32,
    /// The current-frame column's tint and the dark ring round the chosen drawing.
    pub column_tint: u32,
    pub retime: u32,
    /// Keyframe mode: the strip left of the property rows, their labels, a key's diamond and a
    /// picked key's fill.
    pub key_strip: u32,
    pub key_label: u32,
    pub key: u32,
    pub key_picked: u32,
}

pub const DARK: Theme = Theme {
    background0: 0x141414,
    background1: 0x191919,
    background2: 0x1E1E1E,
    background3: 0x232323,
    background4: 0x282828,
    foreground: 0xEEEEEE,
    icon: 0xB0B0B0,
    accent1: 0x7EC1D2,
    accent2: 0x57808A,
    accent3: 0x3C4F54,
    row_selected: 0x3F5257,
    row: 0x2D2D2D,
    row_secondary: 0x313B3D,
    tick: 0x696969,
    tick_strong: 0xD9D9D9,
    disabled: 0x4A4A4A,
    popover_border: 0x373737,
    separator: 0x3C3C3E,
    menu_label: 0xC5C5C5,
    slider_fill: 0xEEEEEE,
    slider_track: 0x5C5C5C,
    cell: 0xEEEEEE,
    cell_hold: 0x6B6B6B,
    panel_title: 0xD9D9D9,
    badge: 0x404040,
    checker_light: 0xFFFFFF,
    checker_dark: 0xD1D1D1,
    column_tint: 0x6F8A91,
    retime: 0x262626,
    key_strip: 0x232323,
    key_label: 0xCBCFD0,
    key: 0xEEEEEE,
    key_picked: 0x4F7279,
};

/// The bars round the canvas.
pub const TOP_BAR: f32 = 50.0;
pub const SIDE_BAR: f32 = 50.0;
/// Buttons in the bars, and the highlight of a chosen one (inset 3, corners 4).
pub const BUTTON: f32 = 50.0;
pub const HIGHLIGHT: f32 = 44.0;
pub const HIGHLIGHT_RADIUS: f32 = 4.0;
/// The right bar's undo and redo, from the bar's top.
pub const UNDO_Y: f32 = 342.0;
pub const REDO_Y: f32 = 392.0;
/// The top bar's size and strength sliders: narrow below this screen width, wide above.
pub const WIDE_SCREEN: f32 = 744.0;
pub const SLIDER_NARROW: f32 = 165.0;
pub const SLIDER_WIDE: f32 = 206.0;
pub const SLIDER_GAP: f32 = 6.0;
pub const SLIDER_THUMB: f32 = 30.0;
pub const SLIDER_TRACK: f32 = 4.0;
/// The fill tool's More button where the strength slider ends (narrow and wide screens), and its
/// gap from the Threshold slider before it.
pub const MORE_NARROW: f32 = 60.0;
pub const MORE_WIDE: f32 = 100.0;
pub const MORE_GAP: f32 = 6.0;
/// The transform tool's options in the top bar: buttons this wide and tall (centred on the bar),
/// this far apart between groups; a chosen one filled and rounded.
pub const OPTION_WIDTH: f32 = 60.0;
pub const OPTION_HEIGHT: f32 = 40.0;
pub const OPTION_GAP: f32 = 6.0;
pub const OPTION_ON: u32 = 0x57808A;
pub const OPTION_RADIUS: f32 = 8.0;

/// The lefts of the transform tool's options in a top bar whose right edge is at `bar_right`:
/// snapping, (with `scaling` the scaling mode, with `filter` the resizing filter,) flip across and
/// flip down (the flips one double button).
#[uniffi::export]
pub fn transform_option_lefts(bar_right: f32, scaling: bool, filter: bool) -> Vec<f32> {
    let right = bar_right - FULLSCREEN - FULLSCREEN_INSET - 23.0;
    let flip = right - 2.0 * OPTION_WIDTH;
    let before: u8 = 1 + u8::from(scaling) + u8::from(filter);
    let mut lefts: Vec<f32> = (1..=before).rev().map(|k| flip - f32::from(k) * (OPTION_GAP + OPTION_WIDTH)).collect();
    lefts.extend([flip, flip + OPTION_WIDTH]);
    lefts
}
/// The lefts of the selection tool's options in a top bar whose right edge is at `bar_right`:
/// Add, Subtract, the mode, Deselect and More, a gap between each.
#[uniffi::export]
pub fn selection_option_lefts(bar_right: f32) -> Vec<f32> {
    let last = bar_right - FULLSCREEN - FULLSCREEN_INSET - 23.0 - OPTION_WIDTH;
    (0..5u8).rev().map(|k| last - f32::from(k) * (OPTION_GAP + OPTION_WIDTH)).collect()
}

/// The Soft Edge popover: its size, the title's place and size, the slider's place and height
/// (inset each side by the title's left), the value's size.
pub const SOFT_EDGE_WIDTH: f32 = 300.0;
pub const SOFT_EDGE_HEIGHT: f32 = 80.0;
pub const SOFT_EDGE_INSET: f32 = 14.0;
pub const SOFT_EDGE_TITLE: f32 = 20.0;
pub const SOFT_EDGE_SLIDER_TOP: f32 = 31.0;
pub const SOFT_EDGE_SLIDER_HEIGHT: f32 = 35.0;
pub const SOFT_EDGE_VALUE: f32 = 18.0;
/// Where the Soft Edge popover points: the screen's middle, this far below its top.
pub const SOFT_EDGE_Y: f32 = 60.0;
/// The More menu under the selection tool's More: its width and rows.
pub const SELECTION_MENU_WIDTH: f32 = 200.0;
pub const SELECTION_MENU_ROW: f32 = 44.0;

/// The tab the disclosure arrow opens under the top bar: its depth, how far the sliders drop into
/// it, and where their labels' middles sit from the bar's top.
pub const LABELS_TAB: f32 = 50.0;
pub const LABELS_SLIDER_DROP: f32 = 15.0;
pub const LABELS_TEXT_Y: f32 = 67.75;
/// The fullscreen button's size, its gap from the right edge and the top bar's top.
pub const FULLSCREEN: f32 = 42.0;
pub const FULLSCREEN_INSET: f32 = 4.0;

/// The Layers panel docked beside the right bar: its width, header and rows; in a row, the
/// thumbnail (inset from the row's top), the type badge, the name and the eye, from the panel's
/// left; the header's add button from the panel's left.
pub const PANEL_WIDTH: f32 = 300.0;
pub const PANEL_HEADER: f32 = 50.0;
pub const PANEL_ROW: f32 = 50.0;
/// How long a notice over the canvas shows, fading out (seconds), how far below the top bar its
/// middle sits, and its height.
pub const NOTICE_SECONDS: f32 = 2.0;
pub const NOTICE_Y: f32 = 40.0;
pub const NOTICE_HEIGHT: f32 = 36.0;
pub const LAYER_THUMB: f32 = 40.0;
pub const LAYER_THUMB_X: f32 = 14.0;
pub const LAYER_THUMB_Y: f32 = 5.0;
pub const LAYER_BADGE: f32 = 22.0;
pub const LAYER_BADGE_X: f32 = 60.0;
pub const LAYER_NAME_X: f32 = 89.0;
pub const LAYER_EYE_X: f32 = 248.0;
pub const PANEL_ADD_X: f32 = 242.0;
/// A row masked by the one under it (a Layers panel row or a timeline row): the arrow's column
/// (its left from the row's, its width and height; the arrow's 38-unit icon cut to it), its
/// colour's alpha over the foreground, and how far what follows moves right (the row's left margin
/// 5 in place of 14, the arrow, then a gap of 6).
pub const CLIP_ARROW_X: f32 = 5.0;
pub const CLIP_ARROW_WIDTH: f32 = 14.0;
pub const CLIP_ARROW_HEIGHT: f32 = 38.0;
pub const CLIP_ARROW_ALPHA: f32 = 0.7;
pub const CLIP_SHIFT: f32 = CLIP_ARROW_X + CLIP_ARROW_WIDTH + 6.0 - 14.0;
/// A group's row (a Layers panel row or a timeline row): its folding triangle's column (its left
/// from the row's and its width), and how far what follows moves right (the row's left margin 4 in
/// place of 14, the triangle, then a gap of 6). Rows in groups move right by `list_indent`.
pub const DISCLOSURE_X: f32 = 4.0;
pub const DISCLOSURE_WIDTH: f32 = 20.0;
pub const GROUP_SHIFT: f32 = DISCLOSURE_X + DISCLOSURE_WIDTH + 6.0 - 14.0;
/// The most a row moves right a level deeper in groups, and the width a list keeps clear of it.
pub const GROUP_INDENT: f32 = 12.0;
pub const GROUP_INDENT_KEEP: f32 = 190.0;
/// A group of rows' cell in the frames grid: the foreground at this alpha.
pub const GROUP_CELL_ALPHA: f32 = 0.15;

/// How far a row `depth` levels deep in groups moves right in a list `width` wide whose deepest row
/// is `deepest` levels deep: each level as much as fits, at most [`GROUP_INDENT`].
#[uniffi::export]
pub fn list_indent(depth: u32, deepest: u32, width: f32) -> f32 {
    let room = (width - GROUP_INDENT_KEEP).max(0.0);
    let each = if deepest == 0 { GROUP_INDENT } else { GROUP_INDENT.min(room / deepest as f32) };
    (each * depth as f32).min(room)
}
/// Menus: their width, rows, the gap round a group's separator, the padding at the ends, and the
/// labels' left.
pub const MENU_WIDTH: f32 = 230.0;
pub const MENU_ROW: f32 = 38.0;
pub const MENU_GAP: f32 = 4.0;
pub const MENU_PAD: f32 = 8.0;
pub const MENU_LABEL_X: f32 = 53.0;

/// The timeline.
pub const TIMELINE_HEADER: f32 = 50.0;
pub const TIMELINE_RULER: f32 = 30.0;
pub const TIMELINE_ROW: f32 = 50.0;
pub const TIMELINE_BOTTOM: f32 = 44.0;
pub const LAYER_COLUMN: f32 = 220.0;
/// A timeline row's eye, from the row's left.
pub const ROW_EYE_X: f32 = 168.0;
pub const FRAME_WIDTH: f32 = 80.0;
pub const MIN_FRAME_WIDTH: f32 = 0.0001;
pub const MAX_FRAME_WIDTH: f32 = 160.0;
/// Below this frame width the ruler labels whole seconds, and below the next there are no
/// thumbnails.
pub const DISCRETE_FRAME_WIDTH: f32 = 20.0;
pub const THUMBNAIL_FRAME_WIDTH: f32 = 10.0;
/// The cells start this far in.
pub const CELL_INSET: f32 = 1.0;
/// The rows' area is at most this tall before it scrolls.
pub const ROWS_CAP: f32 = 200.0;
/// The cells' corners, at most.
pub const CELL_RADIUS: f32 = 4.0;
/// The header's buttons: their x on a narrow screen (previous, next, onion, loop, fast reverse,
/// play, fast forward, scene, fps, eject) and widths.
pub const HEADER_NARROW: [(f32, f32); 10] = [
    (0.0, 50.0),
    (50.0, 50.0),
    (148.0, 51.0),
    (198.0, 51.0),
    (297.0, 50.0),
    (347.0, 50.0),
    (397.0, 50.0),
    (496.0, 70.0),
    (590.0, 55.0),
    (694.0, 50.0),
];

/// The timeline's height: the header alone when collapsed; else the header, ruler and bottom bar
/// with the rows (the layers and the paper's row), up to the cap.
#[uniffi::export]
pub fn timeline_height(rows: u32, expanded: bool) -> f32 {
    timeline_height_with_keys(rows, 0, expanded)
}

/// As [`timeline_height`], with keyframe mode's `key_rows` property rows under the selected row.
#[uniffi::export]
pub fn timeline_height_with_keys(rows: u32, key_rows: u32, expanded: bool) -> f32 {
    if !expanded {
        return TIMELINE_HEADER;
    }
    let content = rows as f32 * TIMELINE_ROW + key_rows as f32 * KEY_ROW;
    TIMELINE_HEADER + TIMELINE_RULER + TIMELINE_BOTTOM + content.min(ROWS_CAP)
}

/// Keyframe mode's property rows: their height, the strip before them, the label's left, the
/// remove cross's box left, a key's diamond (its side across the corners) and the curves button's
/// left in the bottom bar.
pub const KEY_ROW: f32 = 30.0;
pub const KEY_INSET: f32 = 16.0;
pub const KEY_LABEL_X: f32 = 33.0;
pub const KEY_CROSS_X: f32 = 192.0;
pub const KEY_DIAMOND: f32 = 15.0;
pub const CURVES_X: f32 = 352.0;
/// The bottom bar's keyframe buttons' widths: Add Keyframe, Delete Keyframe.
pub const ADD_KEY_WIDTH: f32 = 115.0;
pub const DELETE_KEY_WIDTH: f32 = 132.0;

/// The left edge of frame `frame`'s cell from the cells' left, scrolled by `scroll`.
#[uniffi::export]
pub fn frame_x(frame: u32, frame_width: f32, scroll: f32) -> f32 {
    CELL_INSET + frame_width * (frame.max(1) - 1) as f32 - scroll
}

/// The frame under `x` (from the cells' left, scrolled by `scroll`), from 1.
#[uniffi::export]
pub fn frame_at(x: f32, frame_width: f32, scroll: f32) -> u32 {
    let w = if frame_width.is_finite() && frame_width > 0.0 { frame_width } else { FRAME_WIDTH };
    let f = ((x + scroll - CELL_INSET) / w).floor();
    if f.is_finite() && f >= 0.0 { (f as u32).saturating_add(1) } else { 1 }
}

/// A drawing's cell width: its frames less a point between neighbours, at least one.
#[uniffi::export]
pub fn cell_width(length: u32, frame_width: f32) -> f32 {
    (frame_width * length.max(1) as f32 - 1.0).max(1.0)
}

/// The FX button (it shows once a layer of the scene has effects): its left on a narrow screen and
/// its width; beside it the onion skin and loop buttons move right to make room.
pub const FX_X: f32 = 123.0;
pub const FX_WIDTH: f32 = 51.0;

/// As [`header_layout`], with the FX button's left after the others when `fx` shows it.
#[uniffi::export]
pub fn header_layout_fx(width: f32, fx: bool) -> Vec<f32> {
    let mut xs = header_layout(width);
    if fx {
        // on a narrow screen the onion skin and loop buttons follow it
        if width <= WIDE_SCREEN {
            let after = FX_X + FX_WIDTH;
            if let Some(onion) = xs.get_mut(2) {
                *onion = after;
            }
            if let Some(lp) = xs.get_mut(3) {
                *lp = after + 51.0;
            }
        }
        xs.push(FX_X);
    }
    xs
}

/// Which header button positions to use for a screen `width` wide: on a wide screen the groups
/// spread out.
#[uniffi::export]
pub fn header_layout(width: f32) -> Vec<f32> {
    if width <= WIDE_SCREEN {
        return HEADER_NARROW.iter().map(|(x, _)| *x).collect();
    }
    // wide: previous/next at the left, onion/loop and the transport spread to the centre, the
    // scene and fps after, the eject at the right edge
    let mid = width / 2.0;
    vec![
        0.0,
        50.0,
        mid - 321.5,
        mid - 271.5,
        mid - 75.5,
        mid - 25.5,
        mid + 24.5,
        mid + 221.5,
        mid + 315.5,
        width - 50.0,
    ]
}

/// The size and strength sliders' width for a screen `width` wide.
#[uniffi::export]
pub fn slider_width(width: f32) -> f32 {
    if width > WIDE_SCREEN { SLIDER_WIDE } else { SLIDER_NARROW }
}

/// The fill tool's More button's width for a screen `width` wide.
#[uniffi::export]
pub fn more_width(width: f32) -> f32 {
    if width > WIDE_SCREEN { MORE_WIDE } else { MORE_NARROW }
}

#[uniffi::export]
pub fn theme() -> Theme {
    DARK
}

/// The frame's sizes, for an interface that can't read the constants above.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct ChromeSizes {
    pub top_bar: f32,
    pub side_bar: f32,
    pub button: f32,
    pub highlight: f32,
    pub highlight_radius: f32,
    pub undo_y: f32,
    pub redo_y: f32,
    pub wide_screen: f32,
    pub slider_gap: f32,
    pub slider_thumb: f32,
    pub slider_track: f32,
    pub more_gap: f32,
    pub labels_tab: f32,
    pub labels_slider_drop: f32,
    pub labels_text_y: f32,
    pub fullscreen: f32,
    pub fullscreen_inset: f32,
    pub timeline_header: f32,
    pub timeline_ruler: f32,
    pub timeline_row: f32,
    pub timeline_bottom: f32,
    pub layer_column: f32,
    pub frame_width: f32,
    pub cell_radius: f32,
    pub panel_width: f32,
    pub panel_header: f32,
    pub panel_row: f32,
    pub layer_thumb: f32,
    pub layer_thumb_x: f32,
    pub layer_thumb_y: f32,
    pub layer_badge: f32,
    pub layer_badge_x: f32,
    /// The breadcrumb's place, height, rounding, label size and arrow (see [`CRUMB_X`]).
    pub crumb_x: f32,
    pub crumb_y: f32,
    pub crumb_height: f32,
    pub crumb_radius: f32,
    pub crumb_label: f32,
    pub crumb_arrow: f32,
    /// Keyframe mode's property rows (see [`KEY_ROW`] and the rest), the curves button's left
    /// and the keyframe buttons' widths.
    pub key_row: f32,
    pub key_inset: f32,
    pub key_label_x: f32,
    pub key_cross_x: f32,
    pub key_diamond: f32,
    pub curves_x: f32,
    pub add_key_width: f32,
    pub delete_key_width: f32,
    /// A notice over the canvas: how long it shows, its middle below the top bar, its height.
    pub notice_seconds: f32,
    pub notice_y: f32,
    pub notice_height: f32,
    pub layer_name_x: f32,
    pub layer_eye_x: f32,
    /// A timeline row's eye, and a row marker's side.
    pub row_eye_x: f32,
    pub marker: f32,
    pub panel_add_x: f32,
    pub clip_arrow_x: f32,
    pub clip_arrow_width: f32,
    pub clip_arrow_height: f32,
    pub clip_arrow_alpha: f32,
    pub clip_shift: f32,
    pub disclosure_x: f32,
    pub disclosure_width: f32,
    pub group_shift: f32,
    pub group_cell_alpha: f32,
    pub menu_width: f32,
    pub menu_row: f32,
    pub menu_gap: f32,
    pub menu_pad: f32,
    pub menu_label_x: f32,
}

/// The breadcrumb shown while a symbol is open: its top left in the editor, its height,
/// rounding and widest, its labels' size and the room round them, and its arrow's width.
pub const CRUMB_X: f32 = 60.0;
pub const CRUMB_Y: f32 = 60.0;
pub const CRUMB_HEIGHT: f32 = 38.0;
pub const CRUMB_RADIUS: f32 = 8.0;
pub const CRUMB_MAX_WIDTH: f32 = 200.0;
pub const CRUMB_LABEL: f32 = 17.0;
pub const CRUMB_SPACING: f32 = 12.0;
pub const CRUMB_ARROW: f32 = 10.0;

/// Where the breadcrumb's parts go for labels `parent` and `current` wide (as they would be
/// laid out unbounded): each label's width (cut to fit), the arrow's left, the current label's
/// left and the whole width, from its left edge. A press left of the arrow's middle goes back.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct CrumbLayout {
    pub parent_width: f32,
    pub current_width: f32,
    pub arrow_x: f32,
    pub current_x: f32,
    pub width: f32,
}

#[uniffi::export]
pub fn crumb_layout(parent: f32, current: f32) -> CrumbLayout {
    let (parent, current) = (parent.max(0.0), current.max(0.0));
    let room = CRUMB_MAX_WIDTH - 4.0 * CRUMB_SPACING - CRUMB_ARROW;
    let half = room / 2.0;
    let (p, c) = if parent + current <= room {
        (parent, current)
    } else if parent <= half {
        (parent, room - parent)
    } else if current <= half {
        (room - current, current)
    } else {
        (half, half)
    };
    let arrow_x = CRUMB_SPACING + p + CRUMB_SPACING;
    let current_x = arrow_x + CRUMB_ARROW + CRUMB_SPACING;
    CrumbLayout { parent_width: p, current_width: c, arrow_x, current_x, width: current_x + c + CRUMB_SPACING }
}

#[uniffi::export]
pub fn chrome_sizes() -> ChromeSizes {
    ChromeSizes {
        top_bar: TOP_BAR,
        side_bar: SIDE_BAR,
        button: BUTTON,
        highlight: HIGHLIGHT,
        highlight_radius: HIGHLIGHT_RADIUS,
        undo_y: UNDO_Y,
        redo_y: REDO_Y,
        wide_screen: WIDE_SCREEN,
        slider_gap: SLIDER_GAP,
        slider_thumb: SLIDER_THUMB,
        slider_track: SLIDER_TRACK,
        more_gap: MORE_GAP,
        labels_tab: LABELS_TAB,
        labels_slider_drop: LABELS_SLIDER_DROP,
        labels_text_y: LABELS_TEXT_Y,
        fullscreen: FULLSCREEN,
        fullscreen_inset: FULLSCREEN_INSET,
        timeline_header: TIMELINE_HEADER,
        timeline_ruler: TIMELINE_RULER,
        timeline_row: TIMELINE_ROW,
        timeline_bottom: TIMELINE_BOTTOM,
        layer_column: LAYER_COLUMN,
        frame_width: FRAME_WIDTH,
        cell_radius: CELL_RADIUS,
        panel_width: PANEL_WIDTH,
        panel_header: PANEL_HEADER,
        panel_row: PANEL_ROW,
        layer_thumb: LAYER_THUMB,
        layer_thumb_x: LAYER_THUMB_X,
        layer_thumb_y: LAYER_THUMB_Y,
        layer_badge: LAYER_BADGE,
        layer_badge_x: LAYER_BADGE_X,
        crumb_x: CRUMB_X,
        crumb_y: CRUMB_Y,
        crumb_height: CRUMB_HEIGHT,
        crumb_radius: CRUMB_RADIUS,
        crumb_label: CRUMB_LABEL,
        crumb_arrow: CRUMB_ARROW,
        key_row: KEY_ROW,
        key_inset: KEY_INSET,
        key_label_x: KEY_LABEL_X,
        key_cross_x: KEY_CROSS_X,
        key_diamond: KEY_DIAMOND,
        curves_x: CURVES_X,
        add_key_width: ADD_KEY_WIDTH,
        delete_key_width: DELETE_KEY_WIDTH,
        notice_seconds: NOTICE_SECONDS,
        notice_y: NOTICE_Y,
        notice_height: NOTICE_HEIGHT,
        layer_name_x: LAYER_NAME_X,
        layer_eye_x: LAYER_EYE_X,
        row_eye_x: ROW_EYE_X,
        marker: MARKER,
        panel_add_x: PANEL_ADD_X,
        clip_arrow_x: CLIP_ARROW_X,
        clip_arrow_width: CLIP_ARROW_WIDTH,
        clip_arrow_height: CLIP_ARROW_HEIGHT,
        clip_arrow_alpha: CLIP_ARROW_ALPHA,
        clip_shift: CLIP_SHIFT,
        disclosure_x: DISCLOSURE_X,
        disclosure_width: DISCLOSURE_WIDTH,
        group_shift: GROUP_SHIFT,
        group_cell_alpha: GROUP_CELL_ALPHA,
        menu_width: MENU_WIDTH,
        menu_row: MENU_ROW,
        menu_gap: MENU_GAP,
        menu_pad: MENU_PAD,
        menu_label_x: MENU_LABEL_X,
    }
}

/// A row's quick-look marker (a locked row's padlock, a locked transparency's checkered padlock, a
/// fill reference's bucket): its icon and its left, from the row's left; [`MARKER`] square,
/// centred on the row.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct RowMarker {
    pub icon: crate::icons::Icon,
    pub x: f32,
}

/// The markers' side and the gap between them and before the eye.
pub const MARKER: f32 = 22.0;
pub const MARKER_GAP: f32 = 14.0;

/// The markers of a row (a timeline row, or a Layers panel row) whose eye is at `eye_x`: the
/// padlock when it is locked, then the checkered padlock when its transparency is locked, then the
/// bucket when it is the fill reference, side by side before the eye.
#[uniffi::export]
pub fn row_markers(locked: bool, alpha_lock: bool, fill_reference: bool, eye_x: f32) -> Vec<RowMarker> {
    use crate::icons::Icon;
    let icons: Vec<Icon> = [(locked, Icon::LockClosed), (alpha_lock, Icon::AlphaLock), (fill_reference, Icon::Fill)]
        .into_iter()
        .filter_map(|(on, icon)| on.then_some(icon))
        .collect();
    let n = icons.len() as f32;
    icons
        .into_iter()
        .enumerate()
        .map(|(k, icon)| RowMarker { icon, x: eye_x - (n - k as f32) * (MARKER + MARKER_GAP) })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_crumb_shares_its_room_between_its_names() {
        use super::crumb_layout;
        // both fit: as wide as they are, 12 round each and the arrow between
        let l = crumb_layout(60.0, 50.0);
        assert_eq!(
            (l.parent_width, l.current_width, l.arrow_x, l.current_x, l.width),
            (60.0, 50.0, 84.0, 106.0, 168.0)
        );
        // too wide: the shorter keeps its width, or each gets half of the 142
        let l = crumb_layout(40.0, 300.0);
        assert_eq!((l.parent_width, l.current_width, l.width), (40.0, 102.0, 200.0));
        let l = crumb_layout(100.0, 100.0);
        assert_eq!((l.parent_width, l.current_width), (71.0, 71.0));
    }

    use super::*;

    #[test]
    fn the_timeline_grows_with_its_rows_to_a_cap() {
        assert_eq!(timeline_height(2, false), 50.0);
        // one layer and the paper: 124 + 100, as measured (889 to 1113)
        assert_eq!(timeline_height(2, true), 224.0);
        assert_eq!(timeline_height(9, true), 324.0);
    }

    #[test]
    fn frames_and_their_cells_line_up() {
        assert_eq!(frame_x(1, 80.0, 0.0), 1.0);
        assert_eq!(frame_x(3, 80.0, 40.0), 121.0);
        assert_eq!(frame_at(0.0, 80.0, 0.0), 1);
        assert_eq!(frame_at(81.5, 80.0, 0.0), 2);
        assert_eq!(frame_at(10.0, 80.0, 160.0), 3);
        assert_eq!(frame_at(-500.0, 80.0, 0.0), 1);
        assert_eq!(frame_at(5.0, f32::NAN, 0.0), 1);
        assert_eq!(cell_width(1, 80.0), 79.0);
        assert_eq!(cell_width(3, 80.0), 239.0);
    }

    #[test]
    fn the_fx_button_pushes_the_onion_skin_and_loop_along_on_a_narrow_screen() {
        let xs = header_layout_fx(744.0, true);
        assert_eq!((xs[2], xs[3], xs[10]), (174.0, 225.0, 123.0));
        assert_eq!(header_layout_fx(744.0, false), header_layout(744.0));
        let wide = header_layout_fx(1133.0, true);
        assert_eq!(wide[2], header_layout(1133.0)[2]);
    }

    #[test]
    fn the_header_spreads_on_a_wide_screen() {
        assert_eq!(header_layout(744.0)[9], 694.0);
        // landscape, as measured: onion 245, play 541, scene 788, fps 882, eject 1083
        let wide = header_layout(1133.0);
        for (i, x) in [(2, 245.0), (5, 541.0), (7, 788.0), (8, 882.0), (9, 1083.0)] {
            assert!((wide[i] - x).abs() < 1.0, "{i}: {} vs {x}", wide[i]);
        }
        assert_eq!((slider_width(744.0), slider_width(1133.0)), (165.0, 206.0));
    }

    #[test]
    fn markers_sit_before_the_eye_padlock_first() {
        use crate::icons::Icon;
        assert!(row_markers(false, false, false, ROW_EYE_X).is_empty());
        let one = row_markers(true, false, false, ROW_EYE_X);
        assert_eq!(one, vec![RowMarker { icon: Icon::LockClosed, x: 132.0 }]);
        // rows in groups: 12 a level while it fits, less when the tree is deep
        assert_eq!(list_indent(2, 2, PANEL_WIDTH), 24.0);
        assert_eq!(list_indent(1, 20, PANEL_WIDTH), 5.5);
        assert_eq!(list_indent(3, 3, LAYER_COLUMN), (LAYER_COLUMN - 190.0).min(36.0));
        let both = row_markers(true, false, true, LAYER_EYE_X);
        assert_eq!(
            both,
            vec![RowMarker { icon: Icon::LockClosed, x: 176.0 }, RowMarker { icon: Icon::Fill, x: 212.0 }]
        );
        assert_eq!(row_markers(false, false, true, ROW_EYE_X)[0].x, 132.0);
        // the transparency's lock between the padlock and the bucket
        let all = row_markers(true, true, true, LAYER_EYE_X);
        assert_eq!(all.iter().map(|m| m.icon).collect::<Vec<_>>(), [Icon::LockClosed, Icon::AlphaLock, Icon::Fill]);
        assert_eq!(all.iter().map(|m| m.x).collect::<Vec<_>>(), [140.0, 176.0, 212.0]);
        assert_eq!(row_markers(false, true, false, ROW_EYE_X), vec![RowMarker { icon: Icon::AlphaLock, x: 132.0 }]);
    }
}
