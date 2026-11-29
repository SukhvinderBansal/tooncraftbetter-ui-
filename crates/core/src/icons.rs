//! The interface's icons as shapes in a 50-unit box (our own drawings), so both interfaces paint
//! the same ones: each scales the box to its button and fills or strokes the shapes in the icon's
//! colour.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

/// Every icon the editor shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Icon {
    Burger,
    Pointer,
    Selection,
    Brush,
    Eraser,
    Smudge,
    Fill,
    Pipette,
    Text,
    Path,
    Layers,
    Properties,
    Trash,
    Undo,
    Redo,
    PreviousFrame,
    NextFrame,
    Onion,
    /// The onion skin's out-of-peg buttons: a neighbour moved off its pegs, and on them.
    PegsOff,
    PegsOn,
    Loop,
    FastReverse,
    Play,
    Pause,
    FastForward,
    Eject,
    UnEject,
    Add,
    Magnet,
    Hierarchy,
    Keyframe,
    Eye,
    EyeClosed,
    Fullscreen,
    Disclosure,
    /// The projects screen: the view mode's grid and list, add folder, the search field's glass,
    /// the back chevron, a tick, a folder's back and front, a file that can't be read.
    Grid,
    List,
    AddFolder,
    Search,
    Back,
    Tick,
    FolderBack,
    FolderFront,
    Damaged,
    /// The brush library's collections: a pencil, a pen nib, a paintbrush, a squiggle, dots.
    CollectionPencil,
    CollectionNib,
    CollectionBrush,
    CollectionVector,
    CollectionTexture,
    /// The brush editor's tabs.
    TabStroke,
    TabShape,
    TabGrain,
    TabScatter,
    TabSize,
    TabOpacity,
    TabRotation,
    TabDualBrush,
    TabWetMix,
    TabColour,
    TabGeneral,
    /// A row that opens a list, pointing right.
    Chevron,
    /// The colour picker's tabs: a filled square, a ring round a triangle, a number sign, a grid
    /// of six squares.
    ColourClassic,
    ColourWheel,
    ColourValues,
    ColourPalettes,
    /// A palette's menu: make it the current one, rename (a pencil), share (an arrow up out of an
    /// open box), import (an arrow down into a tray).
    ActionSelect,
    ActionRename,
    ActionShare,
    ActionImport,
    /// A tool option opening more settings: three small rings in a row.
    More,
    /// The brush library's menus: duplicate (two overlapping squares), a new collection (a
    /// folder).
    ActionDuplicate,
    ActionGroup,
    /// Settings' tabs: a wrench, a tray with an arrow down into it, a paint roller, a pointing
    /// hand, a keyboard, a clock with an arrow round it, a folder.
    SettingsGeneral,
    SettingsImport,
    SettingsAppearance,
    SettingsGestures,
    SettingsKeyboard,
    SettingsBackup,
    SettingsInfo,
    /// Info's Crop button: two corners.
    Crop,
    /// A shortcut's clear button: a cross cut out of a disc.
    ClearKeys,
    /// A locked row's marker: a closed padlock.
    LockClosed,
    /// A row or layer whose transparency is locked: a padlock whose body is a checkerboard.
    AlphaLock,
    /// A vector layer's badge: a curve between two square points.
    BadgeVector,
    /// A symbol layer's badge: two links of a chain.
    BadgeSymbol,
    /// The camera's row, in every frame of its cell: a film camera (a body, two reels on top, a
    /// lens to the right). The glyph spans 12.5..39 across and 13.5..38 down.
    Camera,
    /// A vector group's badge: a folder holding a curve.
    BadgeVectorGroup,
    /// A pixel layer's badge: a rounded square holding a grid of four by four pixels.
    BadgePixel,
    /// The easing popover's button: an S-curve over a grid; and a thin cross (a property row's
    /// remove button).
    Curves,
    Cross,
    /// The export types: a film frame with a play mark, two stacked pictures, a picture (a hill
    /// and a sun in a frame), three pictures fanned out, a page with stacked layers, a folder.
    ExportVideo,
    ExportGif,
    ExportImage,
    ExportSequence,
    ExportPsd,
    ExportProject,
    ScaleUniform,
    ScaleFreeform,
    ScalePerspective,
    ScaleWarp,
    FlipAcross,
    FlipDown,
    Pivot,
    ResetTransform,
    /// The transform menu's Enter Group: an arrow down into an open folder; Merge Down: an arrow
    /// down onto a bar.
    EnterGroup,
    MergeDown,
    /// The right bar's button letting the selection go: a dashed square crossed out.
    ClearSelection,
    /// The resizing filters: a stair of pixels, a smooth slope.
    FilterNearest,
    FilterBilinear,
    /// The selection tool's options: take away (a minus); the modes: a lasso loop, a dashed
    /// square, a dashed circle.
    Subtract,
    SelectFreehand,
    SelectRectangle,
    SelectEllipse,
    /// The selection's More menu: copy (two sheets), cut (scissors), paste (a clipboard), invert (a
    /// half-filled disc), soft edge (a disc fading out).
    ActionCopy,
    ActionCut,
    ActionPaste,
    Invert,
    SoftEdge,
    /// A layer masked by the one under it: a narrow arrow running down and hooking to the left;
    /// Create Mask: a faint sheet in a frame with a disc on it.
    ClippingMask,
    Mask,
    /// A group's folding triangle: pointing right while folded, down while open.
    DisclosureClosed,
    DisclosureOpen,
    /// A motion path key's menu: a sharp turn through a point; a curve through a point with its
    /// handles on one line, equally long, of two lengths, or bent apart.
    PointCorner,
    PointSymmetric,
    PointAsymmetric,
    PointDisconnected,
    /// The path tool's modes: an ellipse, a square and a rounded square, drawn in outline.
    ShapeEllipse,
    ShapeRectangle,
    ShapeRounded,
    /// The point menu's Open Path (a curve broken at a point) and Close Path (a closed loop
    /// through a point).
    OpenPath,
    ClosePath,
    /// The bone bar: back (an arrow pointing left), add (a bone and a plus), transform (a bone and
    /// a pointer).
    ToolBack,
    AddBone,
    TransformBone,
    /// The bone menu: position editing (a bone under a cross of arrows), scale editing (a bone
    /// under a slanting arrow).
    BonePosition,
    BoneScale,
    /// The bone menu's and the binding menu's binding rows: a bone under two links of a chain.
    BoneBinding,
    /// The Bone Hierarchy page's rows: an arrow going down and turning right.
    HierarchyArrow,
    /// The mesh bar: add (a mesh of two triangles and a plus), cut (the mesh and a cross),
    /// transform (the mesh and a pointer).
    MeshAdd,
    MeshCut,
    MeshTransform,
    /// The smudge tool's Liquify button: a square grid bulging out in the middle.
    Liquify,
    /// Liquify's modes: an arrow pushing on with smears behind it; a spiral winding out
    /// clockwise, and the other way; four arrows pointing in to a dot, and out from it; an arrow
    /// curling back round a straight grid.
    LiquifyPush,
    LiquifyTwirlRight,
    LiquifyTwirlLeft,
    LiquifyPinch,
    LiquifyExpand,
    LiquifyReconstruct,
    /// A sound row's speaker, in place of the eye: a speaker cone with two arcs of sound, or with
    /// a cross beside it (muted).
    SoundOn,
    SoundOff,
    /// Audio in the Add menu: five upright bars of a waveform.
    Audio,
    /// The Audio Recording sheet's button: a microphone on its stand; while recording, a square.
    Microphone,
    Stop,
    /// The editor menu's Help (a question mark in a rounded square), Enable Guides (a square grid)
    /// and Enable Ruler (a ruler turned up to the right, its marks along one side).
    Help,
    Guides,
    Ruler,
    /// A path's stroke list rows: a square outline (the path, thin, its corner a dot where it has
    /// one) with the stroke's band (faint) lying inside it, across it or outside it; a line ending
    /// at a point with its stroke stopping there, rounded past it or squared past it; a corner
    /// whose stroke's outside meets in a point, round or cut off.
    AlignInside,
    AlignCenter,
    AlignOutside,
    CapButt,
    CapRound,
    CapSquare,
    JoinMiter,
    JoinRound,
    JoinBevel,
}

/// One shape of an icon. Points are `[x0, y0, x1, y1, ...]` in the 50-unit box. `alpha` scales the
/// icon's colour; a `cut` shape is painted in the bar's colour, as a gap in what is under it.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum IconShape {
    /// A filled convex polygon.
    Fill { points: Vec<f32>, alpha: f32 },
    /// A line through the points, `width` wide, round at its joins.
    Line { points: Vec<f32>, width: f32, cut: bool },
    /// A filled disc.
    Disc { x: f32, y: f32, radius: f32, cut: bool },
}

fn fill(points: &[(f32, f32)]) -> IconShape {
    IconShape::Fill { points: flat(points), alpha: 1.0 }
}

fn faded(points: &[(f32, f32)], alpha: f32) -> IconShape {
    IconShape::Fill { points: flat(points), alpha }
}

fn line(points: &[(f32, f32)], width: f32) -> IconShape {
    IconShape::Line { points: flat(points), width, cut: false }
}

fn disc(x: f32, y: f32, radius: f32) -> IconShape {
    IconShape::Disc { x, y, radius, cut: false }
}

fn cut_line(points: &[(f32, f32)], width: f32) -> IconShape {
    IconShape::Line { points: flat(points), width, cut: true }
}

fn bar(x0: f32, y0: f32, x1: f32, y1: f32) -> IconShape {
    fill(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)])
}

fn flat(points: &[(f32, f32)]) -> Vec<f32> {
    points.iter().flat_map(|&(x, y)| [x, y]).collect()
}

/// The eye (a row's visibility button), in the box's units: its lids' tips' left, the span between
/// the tips, how far each lid bows from the middle line, the lids' width and the pupil's radius.
pub const EYE_LEFT: f32 = 11.5;
pub const EYE_SPAN: f32 = 27.0;
pub const EYE_LID: f32 = 9.21;
pub const EYE_LINE: f32 = 2.63;
pub const EYE_PUPIL: f32 = 6.58;

/// Points round an ellipse centred at (`cx`, `cy`) from angle `from` to `to` (radians).
fn arc(cx: f32, cy: f32, rx: f32, ry: f32, from: f32, to: f32, steps: u32) -> Vec<(f32, f32)> {
    (0..=steps)
        .map(|i| {
            let a = from + (to - from) * i as f32 / steps as f32;
            (cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

/// The points round a rectangle with rounded corners, clockwise from its top left (convex).
fn rounded(x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    out.extend(arc(x0 + r, y0 + r, r, r, PI, PI * 1.5, 4));
    out.extend(arc(x1 - r, y0 + r, r, r, PI * 1.5, PI * 2.0, 4));
    out.extend(arc(x1 - r, y1 - r, r, r, 0.0, FRAC_PI_2, 4));
    out.extend(arc(x0 + r, y1 - r, r, r, FRAC_PI_2, PI, 4));
    out
}

/// The same, closed, to stroke.
/// The closed outline of a bar with round ends, `len` between its ends' middles and `r` round,
/// about `(cx, cy)`, turned `angle` radians.
fn stadium(cx: f32, cy: f32, len: f32, r: f32, angle: f32) -> Vec<(f32, f32)> {
    let (s, c) = angle.sin_cos();
    let half = len / 2.0;
    let mut out = Vec::new();
    for (end, from) in [(half, -FRAC_PI_2), (-half, FRAC_PI_2)] {
        for i in 0..=8 {
            let a = from + PI * i as f32 / 8.0;
            let (x, y) = (end + r * a.cos(), r * a.sin());
            out.push((cx + x * c - y * s, cy + x * s + y * c));
        }
    }
    if let Some(&first) = out.first() {
        out.push(first);
    }
    out
}

fn rounded_ring(x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> Vec<(f32, f32)> {
    let mut out = rounded(x0, y0, x1, y1, r);
    if let Some(&first) = out.first() {
        out.push(first);
    }
    out
}

/// The shapes of `icon`, back to front.
#[uniffi::export]
pub fn icon_shapes(icon: Icon) -> Vec<IconShape> {
    match icon {
        Icon::Burger => [16.0, 23.5, 31.0].iter().map(|&y| bar(12.5, y, 37.5, y + 3.0)).collect(),
        Icon::Pointer => {
            vec![fill(&[
                (18.0, 13.0),
                (33.0, 28.0),
                (26.5, 28.5),
                (30.5, 36.0),
                (27.5, 37.5),
                (23.5, 30.0),
                (18.0, 35.0),
            ])]
        }
        Icon::Selection => {
            // a dashed square
            let (a, b) = (14.0f32, 36.0f32);
            let mut out = Vec::new();
            let mut t = a;
            while t < b {
                let u = (t + 3.0).min(b);
                for seg in [[(t, a), (u, a)], [(t, b), (u, b)], [(a, t), (a, u)], [(b, t), (b, u)]] {
                    out.push(line(&seg, 2.0));
                }
                t += 5.5;
            }
            out
        }
        Icon::Brush => vec![
            line(&[(36.0, 14.0), (24.5, 25.5)], 2.5),
            fill(&[(22.0, 26.0), (26.0, 30.0), (20.0, 36.5), (14.0, 37.0), (14.5, 32.0)]),
        ],
        Icon::Eraser => vec![
            fill(&[(27.0, 13.0), (37.5, 23.5), (24.0, 37.0), (13.5, 26.5)]),
            IconShape::Line { points: flat(&[(17.5, 22.5), (28.0, 33.0)]), width: 1.5, cut: true },
        ],
        Icon::Smudge => vec![
            // a fingertip pressing down, a smear behind it
            disc(28.0, 21.0, 4.5),
            fill(&[(23.5, 21.0), (32.5, 21.0), (33.0, 33.0), (23.0, 33.0)]),
            line(&[(13.0, 36.0), (21.0, 36.0)], 2.0),
            line(&[(15.0, 31.0), (20.0, 31.0)], 2.0),
        ],
        Icon::Fill => vec![
            fill(&[(14.0, 23.0), (26.0, 13.0), (35.0, 24.0), (23.0, 34.0)]),
            disc(35.5, 32.5, 2.8),
            fill(&[(33.0, 31.5), (35.5, 26.5), (38.0, 31.5)]),
        ],
        Icon::Pipette => {
            vec![
                line(&[(15.0, 35.0), (29.0, 21.0)], 2.0),
                disc(31.5, 18.5, 4.0),
                line(&[(26.0, 18.0), (32.0, 24.0)], 2.5),
            ]
        }
        Icon::Text => vec![
            bar(16.0, 14.5, 34.0, 17.5),
            bar(23.5, 14.5, 26.5, 35.5),
            bar(21.0, 33.0, 29.0, 35.5),
            bar(16.0, 14.5, 18.0, 19.5),
            bar(32.0, 14.5, 34.0, 19.5),
        ],
        Icon::Path => vec![
            fill(&[(25.0, 13.0), (34.0, 26.0), (29.0, 37.0), (21.0, 37.0), (16.0, 26.0)]),
            IconShape::Disc { x: 25.0, y: 27.0, radius: 2.2, cut: true },
        ],
        Icon::Layers => {
            let mut out = Vec::new();
            for (i, dy) in [12.0f32, 6.0, 0.0].iter().enumerate() {
                let rhombus = [(25.0, 13.0 + dy), (38.0, 19.0 + dy), (25.0, 25.0 + dy), (12.0, 19.0 + dy)];
                out.push(faded(&rhombus, if i == 2 { 1.0 } else { 0.75 }));
                let mut edge = rhombus.to_vec();
                edge.push(rhombus[0]);
                out.push(IconShape::Line { points: flat(&edge), width: 1.0, cut: true });
            }
            out
        }
        Icon::Properties => vec![
            line(&[(13.0, 20.0), (37.0, 20.0)], 2.0),
            line(&[(13.0, 30.0), (37.0, 30.0)], 2.0),
            disc(30.0, 20.0, 4.0),
            disc(20.0, 30.0, 4.0),
        ],
        Icon::Trash => vec![
            line(&[(16.0, 18.0), (34.0, 18.0)], 2.0),
            line(&[(21.5, 18.0), (22.5, 14.0), (27.5, 14.0), (28.5, 18.0)], 1.8),
            line(&[(18.0, 18.0), (19.5, 36.0), (30.5, 36.0), (32.0, 18.0)], 1.8),
            line(&[(23.0, 22.0), (23.0, 32.0)], 1.5),
            line(&[(27.0, 22.0), (27.0, 32.0)], 1.5),
        ],
        Icon::Undo | Icon::Redo => {
            let flip = |x: f32| if icon == Icon::Redo { 50.0 - x } else { x };
            let mut pts = vec![(flip(19.0), 18.0)];
            pts.extend(arc(27.0, 25.0, 7.0, 7.0, -FRAC_PI_2, FRAC_PI_2, 12).into_iter().map(|(x, y)| (flip(x), y)));
            pts.push((flip(22.0), 32.0));
            vec![line(&pts, 2.2), fill(&[(flip(14.0), 18.0), (flip(20.5), 12.5), (flip(20.5), 23.5)])]
        }
        Icon::PreviousFrame => vec![bar(13.5, 14.0, 16.5, 36.0), fill(&[(36.5, 14.0), (36.5, 36.0), (18.5, 25.0)])],
        Icon::NextFrame => vec![bar(33.5, 14.0, 36.5, 36.0), fill(&[(13.5, 14.0), (31.5, 25.0), (13.5, 36.0)])],
        Icon::Onion => vec![
            disc(25.0, 28.0, 9.5),
            fill(&[(19.0, 22.0), (25.0, 12.5), (31.0, 22.0)]),
            line(&[(25.0, 13.0), (27.5, 10.0)], 1.5),
        ],
        // a sheet under its two pegs; moved off them, turned a little
        Icon::PegsOn => vec![
            disc(20.0, 14.0, 2.5),
            disc(30.0, 14.0, 2.5),
            line(&[(20.0, 21.0), (36.0, 18.5), (38.5, 35.0), (22.5, 37.5), (20.0, 21.0)], 1.8),
        ],
        Icon::PegsOff => vec![
            disc(20.0, 14.0, 2.5),
            disc(30.0, 14.0, 2.5),
            line(&[(15.0, 19.0), (35.0, 19.0), (35.0, 36.0), (15.0, 36.0), (15.0, 19.0)], 1.8),
        ],
        Icon::Loop => vec![
            line(&arc(25.0, 25.0, 10.0, 8.0, PI * 0.15, PI * 0.95, 10), 2.2),
            line(&arc(25.0, 25.0, 10.0, 8.0, PI * 1.15, PI * 1.95, 10), 2.2),
            fill(&[(13.0, 22.0), (19.0, 25.0), (12.0, 28.5)]),
            fill(&[(37.0, 28.0), (31.0, 25.0), (38.0, 21.5)]),
        ],
        Icon::FastReverse => {
            vec![fill(&[(24.5, 16.5), (24.5, 33.5), (11.5, 25.0)]), fill(&[(38.0, 16.5), (38.0, 33.5), (25.0, 25.0)])]
        }
        Icon::FastForward => {
            vec![fill(&[(12.0, 16.5), (25.0, 25.0), (12.0, 33.5)]), fill(&[(25.5, 16.5), (38.5, 25.0), (25.5, 33.5)])]
        }
        Icon::Play => vec![fill(&[(17.0, 13.5), (35.5, 25.0), (17.0, 36.5)])],
        Icon::Pause => vec![bar(17.0, 14.0, 22.0, 36.0), bar(28.0, 14.0, 33.0, 36.0)],
        Icon::Eject => vec![fill(&[(14.0, 28.5), (25.0, 14.0), (36.0, 28.5)]), bar(14.0, 32.5, 36.0, 36.0)],
        Icon::UnEject => vec![fill(&[(14.0, 14.0), (36.0, 14.0), (25.0, 28.5)]), bar(14.0, 32.5, 36.0, 36.0)],
        Icon::Add => vec![line(&[(25.0, 17.0), (25.0, 33.0)], 1.6), line(&[(17.0, 25.0), (33.0, 25.0)], 1.6)],
        Icon::Magnet => {
            // a horseshoe opening to the right, its ends capped
            let mut pts = vec![(31.0, 33.0), (24.0, 33.0)];
            pts.extend(arc(24.0, 25.0, 8.0, 8.0, FRAC_PI_2, FRAC_PI_2 + PI, 12));
            pts.push((31.0, 17.0));
            vec![line(&pts, 3.5), bar(31.0, 14.5, 36.0, 19.5), bar(31.0, 30.5, 36.0, 35.5)]
        }
        Icon::Hierarchy => vec![
            line(&[(25.0, 17.0), (25.0, 25.0), (17.0, 25.0), (17.0, 33.0)], 1.5),
            line(&[(25.0, 25.0), (33.0, 25.0), (33.0, 33.0)], 1.5),
            disc(25.0, 16.5, 3.5),
            disc(17.0, 33.5, 3.5),
            disc(33.0, 33.5, 3.5),
        ],
        Icon::Keyframe => vec![fill(&[(25.0, 18.5), (31.5, 25.0), (25.0, 31.5), (18.5, 25.0)])],
        Icon::Eye | Icon::EyeClosed => {
            // in a row's 38-point button: 22 × 16 points of ink with lids 2 thick, the pupil 10
            // across, a point inside them
            let lid_y = |x: f32, sign: f32| 25.0 + sign * EYE_LID * (PI * (x - EYE_LEFT) / EYE_SPAN).sin();
            let lid = |sign: f32| -> Vec<(f32, f32)> {
                (0..=16)
                    .map(|i| {
                        let x = EYE_LEFT + EYE_SPAN * i as f32 / 16.0;
                        (x, lid_y(x, sign))
                    })
                    .collect()
            };
            let mut out = vec![line(&lid(1.0), EYE_LINE)];
            if icon == Icon::Eye {
                out.push(line(&lid(-1.0), EYE_LINE));
                out.push(disc(25.0, 25.0, EYE_PUPIL));
            } else {
                // closed: the lower lid with three lashes under it
                for x in [17.0, 25.0, 33.0] {
                    let y = lid_y(x, 1.0) + 2.6;
                    out.push(line(&[(x, y), (x + (x - 25.0) * 0.3, y + 4.0)], 2.2));
                }
            }
            out
        }
        Icon::Fullscreen => vec![
            line(&[(27.0, 23.0), (36.0, 14.0)], 1.5),
            line(&[(30.0, 14.0), (36.0, 14.0), (36.0, 20.0)], 1.5),
            line(&[(23.0, 27.0), (14.0, 36.0)], 1.5),
            line(&[(14.0, 30.0), (14.0, 36.0), (20.0, 36.0)], 1.5),
        ],
        Icon::Disclosure => vec![fill(&[(20.0, 19.5), (30.0, 25.0), (20.0, 30.5)])],
        Icon::Grid => [(15.75, 15.75), (28.25, 15.75), (15.75, 28.25), (28.25, 28.25)]
            .iter()
            .map(|&(x, y)| line(&rounded_ring(x, y, x + 6.0, y + 6.0, 1.75), 1.5))
            .collect(),
        Icon::List => {
            let mut out = Vec::new();
            for y in [18.0, 25.0, 32.0] {
                out.push(disc(16.25, y, 1.25));
                out.push(line(&[(20.5, y), (35.0, y)], 1.5));
            }
            out
        }
        Icon::AddFolder => {
            let dy = 1.4;
            let outline = [
                (12.75, 18.5 + dy),
                (19.5, 18.5 + dy),
                (21.5, 21.0 + dy),
                (36.0, 21.0 + dy),
                (36.0, 33.0 + dy),
                (12.75, 33.0 + dy),
                (12.75, 18.5 + dy),
            ];
            vec![
                line(&outline, 1.5),
                line(&[(12.75, 23.5 + dy), (28.0, 23.5 + dy)], 1.5),
                IconShape::Disc { x: 33.5, y: 18.0 + dy, radius: 5.75, cut: true },
                disc(33.5, 18.0 + dy, 4.5),
                IconShape::Line { points: flat(&[(31.3, 18.0 + dy), (35.7, 18.0 + dy)]), width: 1.3, cut: true },
                IconShape::Line { points: flat(&[(33.5, 15.8 + dy), (33.5, 20.2 + dy)]), width: 1.3, cut: true },
            ]
        }
        Icon::Search => {
            vec![line(&arc(23.25, 23.25, 5.75, 5.75, 0.0, PI * 2.0, 24), 1.6), line(&[(27.5, 27.5), (32.5, 32.5)], 1.8)]
        }
        Icon::Back => vec![line(&[(29.0, 19.0), (23.0, 25.0), (29.0, 31.0)], 3.2)],
        Icon::Tick => vec![line(&[(18.5, 25.5), (22.75, 29.5), (31.5, 19.5)], 2.4)],
        Icon::FolderBack => vec![
            fill(&[(5.0, 13.0), (5.6, 10.2), (7.2, 9.25), (16.5, 9.25), (18.3, 10.2), (21.0, 13.0)]),
            fill(&rounded(5.0, 12.5, 45.0, 40.75, 1.6)),
        ],
        Icon::FolderFront => vec![fill(&rounded(5.0, 16.5, 45.0, 40.75, 1.6))],
        Icon::Damaged => vec![
            line(&rounded_ring(16.0, 13.0, 34.0, 37.0, 2.0), 1.5),
            line(&[(16.0, 26.0), (21.0, 23.0), (25.0, 27.0), (29.0, 23.5), (34.0, 26.5)], 1.5),
        ],
        Icon::CollectionPencil => vec![
            line(&[(33.5, 16.5), (19.0, 31.0)], 4.0),
            fill(&[(17.0, 29.0), (21.0, 33.0), (15.0, 35.0)]),
            line(&[(31.0, 14.0), (36.0, 19.0)], 1.2),
        ],
        Icon::CollectionNib => vec![
            fill(&[(25.0, 13.5), (32.0, 24.0), (28.0, 34.0), (22.0, 34.0), (18.0, 24.0)]),
            IconShape::Line { points: flat(&[(25.0, 15.0), (25.0, 26.0)]), width: 1.2, cut: true },
            IconShape::Disc { x: 25.0, y: 27.0, radius: 1.8, cut: true },
            bar(21.5, 35.5, 28.5, 37.5),
        ],
        Icon::CollectionBrush => vec![
            line(&[(35.5, 14.5), (25.0, 25.0)], 2.2),
            fill(&[(23.0, 25.5), (26.5, 29.0), (21.0, 35.0), (15.0, 36.0), (16.5, 31.0)]),
        ],
        Icon::CollectionVector => vec![line(
            &[
                (15.0, 22.0),
                (20.0, 15.5),
                (24.0, 18.0),
                (17.0, 29.0),
                (20.0, 32.0),
                (30.0, 20.0),
                (33.0, 23.0),
                (26.0, 34.0),
                (30.0, 36.0),
                (35.0, 30.0),
            ],
            1.8,
        )],
        Icon::CollectionTexture => {
            let mut out = vec![line(&rounded_ring(14.0, 14.0, 36.0, 36.0, 3.0), 1.4)];
            for j in 0..3 {
                for i in 0..3 {
                    out.push(disc(19.0 + i as f32 * 6.0, 19.0 + j as f32 * 6.0, 1.4));
                }
            }
            out
        }
        Icon::TabStroke => vec![line(
            &[
                (15.0, 31.0),
                (22.0, 18.0),
                (25.0, 17.0),
                (24.0, 23.0),
                (19.0, 33.0),
                (21.0, 34.0),
                (28.0, 22.0),
                (30.0, 22.0),
                (28.0, 30.0),
                (30.0, 32.0),
                (35.5, 27.0),
            ],
            1.6,
        )],
        Icon::TabShape => {
            // a ring behind a square, its hidden quarter left out
            vec![
                line(&arc(22.0, 22.0, 7.5, 7.5, PI * 0.5, PI * 2.0, 24), 1.6),
                line(&rounded_ring(24.0, 24.0, 34.5, 34.5, 1.5), 1.6),
            ]
        }
        Icon::TabGrain => {
            let mut out = Vec::new();
            for j in 0..3 {
                for i in 0..4 {
                    out.push(disc(17.0 + i as f32 * 5.3, 19.5 + j as f32 * 5.5, 1.6));
                }
            }
            out
        }
        Icon::TabScatter => {
            let mut out = Vec::new();
            let r = 3.0;
            for (x, y) in
                [(25.0, 25.0), (31.0, 25.0), (19.0, 25.0), (22.0, 19.8), (28.0, 19.8), (22.0, 30.2), (28.0, 30.2)]
            {
                out.push(line(&arc(x, y, r, r, 0.0, PI * 2.0, 16), 1.3));
            }
            out
        }
        Icon::TabSize => vec![
            line(&[(16.0, 16.0), (34.0, 34.0)], 1.6),
            line(&[(16.0, 22.5), (16.0, 16.0), (22.5, 16.0)], 1.6),
            line(&[(27.5, 34.0), (34.0, 34.0), (34.0, 27.5)], 1.6),
        ],
        Icon::TabOpacity => {
            vec![line(&arc(25.0, 25.0, 9.5, 9.5, 0.0, PI * 2.0, 32), 1.6), line(&[(16.2, 28.5), (33.8, 28.5)], 1.6)]
        }
        Icon::TabRotation => vec![
            line(&rounded_ring(16.0, 21.0, 29.0, 34.0, 1.5), 1.6),
            line(&arc(27.0, 21.0, 6.0, 6.0, -PI * 0.95, -PI * 0.15, 10), 1.6),
            fill(&[(31.5, 15.5), (34.5, 19.5), (29.5, 20.0)]),
        ],
        Icon::TabDualBrush => vec![disc(20.0, 25.0, 4.5), line(&arc(31.0, 25.0, 4.0, 4.0, 0.0, PI * 2.0, 20), 1.4)],
        Icon::TabWetMix => vec![
            line(&[(35.0, 15.0), (26.0, 24.0)], 2.0),
            line(&[(26.0, 18.0), (32.0, 24.0)], 1.4),
            fill(&[(23.5, 23.5), (26.5, 26.5), (20.0, 34.0), (15.0, 35.0), (16.0, 30.0)]),
        ],
        Icon::TabColour => {
            let mut half = arc(25.0, 25.0, 9.5, 9.5, PI * 0.5, PI * 1.5, 16);
            half.push((25.0, 15.5));
            vec![line(&arc(25.0, 25.0, 9.5, 9.5, 0.0, PI * 2.0, 32), 1.6), fill(&half)]
        }
        Icon::TabGeneral => {
            let mut out = vec![
                line(&arc(25.0, 25.0, 8.0, 8.0, 0.0, PI * 2.0, 32), 1.6),
                line(&arc(25.0, 25.0, 3.0, 3.0, 0.0, PI * 2.0, 16), 1.4),
            ];
            for k in 0..8 {
                let a = k as f32 * PI / 4.0;
                out.push(line(
                    &[(25.0 + 8.0 * a.cos(), 25.0 + 8.0 * a.sin()), (25.0 + 10.5 * a.cos(), 25.0 + 10.5 * a.sin())],
                    2.4,
                ));
            }
            out
        }
        Icon::Chevron => vec![line(&[(22.0, 18.0), (28.5, 25.0), (22.0, 32.0)], 2.0)],
        Icon::ColourClassic => vec![fill(&rounded(8.5, 8.5, 41.5, 41.5, 5.0))],
        Icon::ColourWheel => {
            let corner = |deg: f32| {
                let a = deg.to_radians();
                (25.0 + 9.5 * a.cos(), 25.0 + 9.5 * a.sin())
            };
            vec![
                line(&arc(25.0, 25.0, 15.0, 15.0, 0.0, PI * 2.0, 40), 3.0),
                fill(&[corner(0.0), corner(120.0), corner(240.0)]),
            ]
        }
        Icon::ColourValues => vec![
            line(&[(22.0, 9.0), (18.0, 41.0)], 3.0),
            line(&[(33.0, 9.0), (29.0, 41.0)], 3.0),
            line(&[(11.5, 19.5), (39.0, 19.5)], 3.0),
            line(&[(10.5, 30.5), (38.0, 30.5)], 3.0),
        ],
        Icon::ColourPalettes => {
            let mut out = Vec::new();
            for row in 0..2 {
                for col in 0..3 {
                    let (x, y) = (8.0 + col as f32 * 12.0, 14.0 + row as f32 * 12.0);
                    out.push(fill(&rounded(x, y, x + 10.0, y + 10.0, 2.0)));
                }
            }
            out
        }
        Icon::ActionSelect => vec![
            line(&arc(25.0, 25.0, 11.0, 11.0, 0.0, PI * 2.0, 32), 1.8),
            line(&[(19.5, 25.5), (23.5, 29.5), (31.0, 21.0)], 2.2),
        ],
        Icon::ActionRename => {
            // a pencil leaning right: its body, the point, a band near the top
            let (a, b, hw) = ((19.5f32, 30.5f32), (33.0f32, 17.0f32), 3.2f32);
            let n = (hw * std::f32::consts::FRAC_1_SQRT_2, hw * std::f32::consts::FRAC_1_SQRT_2);
            vec![
                fill(&[(a.0 + n.0, a.1 + n.1), (b.0 + n.0, b.1 + n.1), (b.0 - n.0, b.1 - n.1), (a.0 - n.0, a.1 - n.1)]),
                fill(&[(a.0 + n.0, a.1 + n.1), (a.0 - n.0, a.1 - n.1), (14.5, 35.5)]),
                IconShape::Line {
                    points: flat(&[(29.5 - n.0 - 0.5, 20.5 - n.1 - 0.5), (29.5 + n.0 + 0.5, 20.5 + n.1 + 0.5)]),
                    width: 1.4,
                    cut: true,
                },
            ]
        }
        Icon::ActionShare => vec![
            line(&[(20.0, 23.0), (15.5, 23.0), (15.5, 37.0), (34.5, 37.0), (34.5, 23.0), (30.0, 23.0)], 2.0),
            line(&[(25.0, 30.0), (25.0, 12.0)], 2.2),
            line(&[(20.0, 17.0), (25.0, 12.0), (30.0, 17.0)], 2.2),
        ],
        Icon::ActionImport => vec![
            line(&[(15.5, 26.0), (15.5, 37.0), (34.5, 37.0), (34.5, 26.0)], 2.0),
            line(&[(25.0, 12.0), (25.0, 30.0)], 2.2),
            line(&[(20.0, 25.0), (25.0, 30.0), (30.0, 25.0)], 2.2),
        ],
        Icon::More => {
            (-1..=1).map(|k| line(&arc(25.0 + 8.25 * k as f32, 25.0, 1.75, 1.75, 0.0, PI * 2.0, 16), 1.0)).collect()
        }
        Icon::ActionDuplicate => {
            // the square behind shows only where the front one leaves it
            let mut front = rounded(20.0, 20.0, 36.0, 36.0, 3.0);
            front.push((20.0, 23.0));
            vec![
                line(&[(19.0, 29.0), (14.0, 29.0), (14.0, 14.0), (29.0, 14.0), (29.0, 19.0)], 1.8),
                line(&front, 1.8),
                line(&[(28.0, 24.0), (28.0, 32.0)], 1.8),
                line(&[(24.0, 28.0), (32.0, 28.0)], 1.8),
            ]
        }
        Icon::ActionGroup => vec![line(
            &[(13.0, 17.0), (21.0, 17.0), (23.5, 20.0), (37.0, 20.0), (37.0, 34.0), (13.0, 34.0), (13.0, 17.0)],
            1.8,
        )],
        Icon::SettingsGeneral => {
            vec![line(&[(13.0, 37.0), (27.0, 23.0)], 5.5), line(&arc(31.5, 18.5, 6.5, 6.5, 0.0, PI * 1.5, 18), 4.0)]
        }
        Icon::SettingsImport => vec![
            line(&[(13.0, 27.0), (13.0, 38.0), (37.0, 38.0), (37.0, 27.0)], 3.0),
            line(&[(25.0, 11.0), (25.0, 31.0)], 3.0),
            line(&[(18.0, 24.0), (25.0, 31.0), (32.0, 24.0)], 3.0),
        ],
        Icon::SettingsAppearance => vec![
            fill(&rounded(12.0, 10.0, 38.0, 19.0, 2.0)),
            line(&[(38.0, 14.5), (41.0, 14.5), (41.0, 24.0), (25.0, 24.0), (25.0, 29.0)], 2.2),
            fill(&rounded(22.5, 29.0, 27.5, 41.0, 2.0)),
        ],
        Icon::SettingsGestures => vec![
            line(&[(21.0, 10.0), (21.0, 26.0)], 6.0),
            fill(&rounded(17.0, 22.0, 35.0, 38.0, 5.0)),
            line(&[(18.0, 29.0), (12.5, 24.5)], 5.0),
        ],
        Icon::SettingsKeyboard => {
            let mut out =
                vec![line(&rounded_ring(8.0, 15.0, 42.0, 35.0, 3.0), 2.0), line(&[(17.0, 30.0), (33.0, 30.0)], 2.0)];
            for y in [20.5, 25.0] {
                for k in 0..7 {
                    out.push(disc(13.0 + 4.0 * k as f32, y, 1.1));
                }
            }
            out
        }
        Icon::SettingsBackup => vec![
            line(&arc(26.0, 25.0, 13.0, 13.0, PI * 1.15, PI * 2.9, 28), 2.6),
            fill(&[(9.5, 17.5), (18.5, 18.5), (12.5, 24.5)]),
            line(&[(26.0, 17.0), (26.0, 25.0), (32.0, 29.0)], 2.6),
        ],
        Icon::SettingsInfo => vec![
            fill(&[(7.0, 15.0), (7.6, 12.2), (9.2, 11.25), (19.5, 11.25), (21.3, 12.2), (24.0, 15.0)]),
            fill(&rounded(7.0, 14.5, 43.0, 39.0, 2.0)),
        ],
        Icon::Crop => vec![
            line(&[(17.0, 9.0), (17.0, 33.0), (41.0, 33.0)], 2.4),
            line(&[(9.0, 17.0), (33.0, 17.0), (33.0, 41.0)], 2.4),
        ],
        Icon::LockClosed => {
            vec![line(&arc(25.0, 23.0, 6.5, 6.5, PI, PI * 2.0, 12), 3.0), fill(&rounded(15.0, 23.0, 35.0, 39.0, 2.5))]
        }
        Icon::AlphaLock => vec![
            line(&arc(25.0, 22.0, 6.5, 6.5, PI, PI * 2.0, 12), 2.6),
            line(&rounded_ring(15.0, 22.0, 35.0, 39.0, 2.5), 2.0),
            fill(&[(15.0, 22.0), (25.0, 22.0), (25.0, 30.5), (15.0, 30.5)]),
            fill(&[(25.0, 30.5), (35.0, 30.5), (35.0, 39.0), (25.0, 39.0)]),
        ],
        Icon::ClearKeys => vec![
            disc(25.0, 25.0, 16.0),
            cut_line(&[(19.0, 19.0), (31.0, 31.0)], 2.6),
            cut_line(&[(31.0, 19.0), (19.0, 31.0)], 2.6),
        ],
        Icon::Curves => {
            let mut out: Vec<IconShape> = [16.0f32, 22.0, 28.0, 34.0]
                .iter()
                .flat_map(|&v| {
                    [
                        IconShape::Line { points: vec![v, 12.0, v, 38.0], width: 0.7, cut: false },
                        IconShape::Line { points: vec![12.0, v, 38.0, v], width: 0.7, cut: false },
                    ]
                })
                .collect();
            out.push(line(&rounded_ring(12.0, 12.0, 38.0, 38.0, 1.0), 1.0));
            let s_curve: Vec<(f32, f32)> = (0..=12)
                .map(|i| {
                    let t = i as f32 / 12.0;
                    let e = if t < 0.5 { 2.0 * t * t } else { 1.0 - 2.0 * (1.0 - t) * (1.0 - t) };
                    (14.0 + 22.0 * t, 36.0 - 22.0 * e)
                })
                .collect();
            out.push(line(&s_curve, 1.6));
            out
        }
        Icon::Cross => vec![line(&[(17.0, 17.0), (33.0, 33.0)], 1.6), line(&[(33.0, 17.0), (17.0, 33.0)], 1.6)],
        Icon::BadgeSymbol => vec![
            line(&stadium(21.0, 29.0, 7.0, 5.0, -FRAC_PI_4), 2.4),
            line(&stadium(29.0, 21.0, 7.0, 5.0, -FRAC_PI_4), 2.4),
        ],
        Icon::Camera => {
            let mut body = vec![fill(&rounded(12.5, 25.0, 32.0, 38.0, 2.5))];
            body.push(disc(18.0, 19.5, 5.5));
            body.push(disc(28.0, 19.0, 5.5));
            body.push(fill(&[(31.0, 30.0), (39.0, 25.0), (39.0, 38.0), (31.0, 33.0)]));
            body
        }
        Icon::BadgeVectorGroup => vec![
            line(
                &[(11.0, 15.0), (20.0, 15.0), (22.5, 18.0), (39.0, 18.0), (39.0, 36.0), (11.0, 36.0), (11.0, 15.0)],
                2.0,
            ),
            line(&[(16.0, 31.5), (19.5, 26.5), (25.0, 24.0), (34.0, 23.5)], 2.0),
        ],
        Icon::BadgePixel => {
            let mut v = vec![line(&rounded_ring(12.5, 12.5, 37.5, 37.5, 3.0), 1.3)];
            let at = [16.9, 22.3, 27.7, 33.1];
            for y in at {
                for x in at {
                    v.push(bar(x - 1.3, y - 1.3, x + 1.3, y + 1.3));
                }
            }
            v
        }
        Icon::BadgeVector => vec![
            line(&[(16.5, 32.5), (18.5, 26.0), (22.5, 21.5), (28.0, 18.5), (33.5, 17.5)], 2.4),
            bar(13.5, 29.5, 19.5, 35.5),
            bar(30.5, 14.5, 36.5, 20.5),
        ],
        Icon::ExportVideo => {
            let mut v = vec![line(&rounded_ring(10.0, 15.0, 40.0, 35.0, 2.0), 1.8)];
            v.push(fill(&[(22.0, 20.0), (30.5, 25.0), (22.0, 30.0)]));
            for x in [13.0, 35.0] {
                for y in [18.5, 23.5, 28.5] {
                    v.push(bar(x, y, x + 2.0, y + 2.0));
                }
            }
            v
        }
        Icon::ExportGif => vec![
            line(&[(14.0, 14.0), (38.0, 14.0), (38.0, 31.0)], 1.6),
            line(&rounded_ring(10.0, 18.0, 34.0, 36.0, 1.5), 1.8),
            fill(&[(13.5, 33.0), (20.0, 25.0), (25.0, 30.5), (27.5, 28.0), (31.0, 33.0)]),
            disc(27.0, 23.5, 2.0),
        ],
        Icon::ExportImage => vec![
            line(&rounded_ring(10.0, 14.0, 40.0, 36.0, 2.0), 1.8),
            fill(&[(13.5, 33.0), (21.5, 23.0), (28.0, 30.5)]),
            fill(&[(24.0, 33.0), (30.0, 26.0), (36.5, 33.0)]),
            disc(31.5, 20.5, 2.5),
        ],
        Icon::ExportSequence => vec![
            line(&[(16.0, 11.0), (40.0, 11.0), (40.0, 27.0)], 1.4),
            line(&[(13.0, 14.5), (37.0, 14.5), (37.0, 30.5)], 1.4),
            line(&rounded_ring(10.0, 18.0, 34.0, 38.0, 1.5), 1.8),
            fill(&[(13.5, 35.0), (20.0, 26.5), (25.5, 32.5), (28.0, 30.0), (31.0, 35.0)]),
        ],
        Icon::ExportPsd => vec![
            line(&[(29.0, 10.0), (14.0, 10.0), (14.0, 40.0), (36.0, 40.0), (36.0, 17.0), (29.0, 10.0)], 1.8),
            line(&[(29.0, 10.0), (29.0, 17.0), (36.0, 17.0)], 1.4),
            bar(18.5, 21.5, 31.5, 24.5),
            bar(18.5, 27.5, 31.5, 30.5),
            bar(18.5, 33.5, 31.5, 36.5),
        ],
        Icon::ExportProject => vec![
            fill(&[(8.0, 15.0), (8.6, 12.2), (10.2, 11.25), (19.5, 11.25), (21.3, 12.2), (24.0, 15.0)]),
            fill(&rounded(8.0, 14.5, 42.0, 38.75, 1.6)),
        ],
        // a frame with a smaller square held in its corner: both ways alike
        Icon::ScaleUniform => {
            vec![line(&rounded_ring(15.0, 15.0, 35.0, 35.0, 2.5), 2.0), fill(&rounded(15.0, 23.0, 27.0, 35.0, 2.0))]
        }
        // a frame with a long thin box in its corner: each way on its own
        Icon::ScaleFreeform => {
            vec![line(&rounded_ring(15.0, 15.0, 35.0, 35.0, 2.5), 2.0), fill(&rounded(15.0, 27.0, 31.0, 35.0, 2.0))]
        }
        Icon::ScalePerspective => {
            vec![line(&[(19.0, 15.0), (31.0, 15.0), (37.0, 35.0), (13.0, 35.0), (19.0, 15.0)], 2.0)]
        }
        Icon::ScaleWarp => {
            let mut top = arc(25.0, 27.0, 11.0, 7.0, PI * 1.15, PI * 1.85, 10);
            let mut bottom = arc(25.0, 43.0, 11.0, 7.0, PI * 1.85, PI * 1.15, 10);
            top.append(&mut bottom);
            if let Some(&first) = top.first() {
                top.push(first);
            }
            vec![line(&top, 2.0)]
        }
        // two triangles back to back across a line, one filled
        Icon::FlipAcross => vec![
            line(&[(25.0, 12.0), (25.0, 38.0)], 1.5),
            fill(&[(22.0, 16.0), (22.0, 34.0), (12.0, 34.0)]),
            line(&[(28.0, 16.0), (28.0, 34.0), (38.0, 34.0), (28.0, 16.0)], 1.5),
        ],
        Icon::FlipDown => vec![
            line(&[(12.0, 25.0), (38.0, 25.0)], 1.5),
            fill(&[(16.0, 22.0), (34.0, 22.0), (34.0, 12.0)]),
            line(&[(16.0, 28.0), (34.0, 28.0), (34.0, 38.0), (16.0, 28.0)], 1.5),
        ],
        // a ring with ticks out to the four sides
        Icon::Pivot => vec![
            line(&arc(25.0, 25.0, 7.5, 7.5, 0.0, PI * 2.0, 24), 2.0),
            line(&[(25.0, 11.0), (25.0, 17.5)], 2.0),
            line(&[(25.0, 32.5), (25.0, 39.0)], 2.0),
            line(&[(11.0, 25.0), (17.5, 25.0)], 2.0),
            line(&[(32.5, 25.0), (39.0, 25.0)], 2.0),
        ],
        // most of a circle with an arrowhead at its start
        Icon::ResetTransform => vec![
            line(&arc(25.0, 25.0, 11.0, 11.0, PI * 1.25, PI * 2.95, 28), 2.0),
            fill(&[(12.0, 12.5), (21.5, 14.0), (13.5, 21.5)]),
        ],
        Icon::EnterGroup => vec![
            line(&[(18.0, 20.0), (13.0, 20.0), (13.0, 37.0), (37.0, 37.0), (37.0, 20.0), (32.0, 20.0)], 1.8),
            line(&[(25.0, 11.0), (25.0, 30.0)], 1.8),
            line(&[(19.5, 24.5), (25.0, 30.0), (30.5, 24.5)], 1.8),
        ],
        Icon::MergeDown => vec![
            line(&[(25.0, 11.0), (25.0, 29.0)], 1.8),
            line(&[(19.0, 23.0), (25.0, 29.0), (31.0, 23.0)], 1.8),
            line(&[(13.0, 36.0), (37.0, 36.0)], 2.4),
        ],
        Icon::ClearSelection => {
            let mut out = icon_shapes(Icon::Selection);
            out.push(line(&[(20.0, 20.0), (30.0, 30.0)], 2.0));
            out.push(line(&[(30.0, 20.0), (20.0, 30.0)], 2.0));
            out
        }
        Icon::FilterNearest => {
            // a slope in steps of whole squares
            let mut out = Vec::new();
            for k in 0..4 {
                let x = 13.0 + 6.0 * k as f32;
                let y = 31.0 - 6.0 * k as f32;
                out.push(bar(x, y, x + 6.0, 37.0));
            }
            out
        }
        Icon::FilterBilinear => {
            // the same slope, smooth: a filled ramp under a gentle curve
            let curve: Vec<(f32, f32)> = (0..=12)
                .map(|i| {
                    let t = i as f32 / 12.0;
                    let ease = t * t * (3.0 - 2.0 * t);
                    (13.0 + 24.0 * t, 34.0 - 21.0 * ease)
                })
                .collect();
            vec![faded(&[(13.0, 37.0), (13.0, 34.0), (37.0, 13.0), (37.0, 37.0)], 0.35), line(&curve, 2.0)]
        }
        Icon::Subtract => vec![line(&[(17.0, 25.0), (33.0, 25.0)], 1.6)],
        Icon::SelectFreehand => {
            // a loop open at its lower left, trailing a short tail
            let mut lasso = arc(26.0, 22.0, 11.0, 7.5, PI * 0.72, PI * 2.62, 30);
            lasso.extend([(20.0, 31.0), (17.5, 35.0), (19.5, 38.5)]);
            vec![line(&lasso, 1.8)]
        }
        Icon::SelectRectangle => {
            // two dashes along each side, the corners drawn
            let (a, b) = (15.0, 35.0);
            vec![
                line(&[(a, a + 6.0), (a, a), (a + 6.0, a)], 1.8),
                line(&[(b - 6.0, a), (b, a), (b, a + 6.0)], 1.8),
                line(&[(b, b - 6.0), (b, b), (b - 6.0, b)], 1.8),
                line(&[(a + 6.0, b), (a, b), (a, b - 6.0)], 1.8),
                line(&[(22.5, a), (27.5, a)], 1.8),
                line(&[(22.5, b), (27.5, b)], 1.8),
                line(&[(a, 22.5), (a, 27.5)], 1.8),
                line(&[(b, 22.5), (b, 27.5)], 1.8),
            ]
        }
        Icon::SelectEllipse => (0..8)
            .map(|k| {
                let from = PI * 0.25 * k as f32;
                line(&arc(25.0, 25.0, 10.5, 10.5, from, from + PI * 0.16, 4), 1.8)
            })
            .collect(),
        Icon::ActionCopy => {
            let front = rounded_ring(20.0, 20.0, 36.0, 36.0, 3.0);
            vec![line(&[(17.0, 30.0), (14.0, 30.0), (14.0, 14.0), (30.0, 14.0), (30.0, 17.0)], 1.8), line(&front, 1.8)]
        }
        Icon::ActionCut => vec![
            line(&arc(19.0, 33.0, 4.0, 4.0, 0.0, PI * 2.0, 20), 1.8),
            line(&arc(31.0, 33.0, 4.0, 4.0, 0.0, PI * 2.0, 20), 1.8),
            line(&[(21.5, 29.5), (31.0, 12.0)], 1.8),
            line(&[(28.5, 29.5), (19.0, 12.0)], 1.8),
        ],
        Icon::ActionPaste => vec![
            line(&rounded_ring(15.0, 14.0, 35.0, 38.0, 2.5), 1.8),
            fill(&rounded(20.0, 11.0, 30.0, 17.0, 1.5)),
            bar(19.5, 24.0, 30.5, 25.6),
            bar(19.5, 29.5, 27.0, 31.1),
        ],
        Icon::Invert => {
            let mut half = arc(25.0, 25.0, 10.0, 10.0, FRAC_PI_2, PI * 1.5, 16);
            half.push((25.0, 15.0));
            vec![line(&arc(25.0, 25.0, 10.0, 10.0, 0.0, PI * 2.0, 32), 1.8), fill(&half)]
        }
        Icon::SoftEdge => vec![
            faded(&arc(25.0, 25.0, 12.5, 12.5, 0.0, PI * 2.0, 32), 0.2),
            faded(&arc(25.0, 25.0, 10.0, 10.0, 0.0, PI * 2.0, 32), 0.4),
            fill(&arc(25.0, 25.0, 7.5, 7.5, 0.0, PI * 2.0, 32)),
        ],
        Icon::ClippingMask => {
            // down the middle, then a quarter turn to the left, the head pointing left
            let mut path = vec![(29.0, 9.0), (29.0, 30.0)];
            path.extend(arc(23.0, 30.0, 6.0, 6.0, 0.0, FRAC_PI_2, 6));
            vec![line(&path, 2.0), fill(&[(16.0, 36.0), (22.0, 31.5), (22.0, 40.5)])]
        }
        Icon::Mask => vec![
            line(&rounded_ring(12.0, 12.0, 38.0, 38.0, 4.0), 1.8),
            faded(&rounded(15.0, 15.0, 35.0, 35.0, 2.5), 0.35),
            disc(25.0, 25.0, 6.5),
        ],
        Icon::DisclosureClosed => vec![fill(&[(19.0, 15.0), (33.0, 25.0), (19.0, 35.0)])],
        Icon::DisclosureOpen => vec![fill(&[(15.0, 19.0), (35.0, 19.0), (25.0, 33.0)])],
        Icon::PointCorner => vec![line(&[(11.0, 38.0), (25.0, 24.0), (39.0, 38.0)], 2.0), point_mark(25.0, 24.0)],
        Icon::PointSymmetric => point_handles((13.0, 26.0), (37.0, 26.0)),
        Icon::PointAsymmetric => point_handles((19.0, 26.0), (39.0, 26.0)),
        Icon::PointDisconnected => point_handles((15.0, 17.0), (36.0, 19.0)),
        Icon::ShapeEllipse => vec![line(&arc(25.0, 25.0, 10.5, 10.5, 0.0, PI * 2.0, 32), 1.8)],
        Icon::ShapeRectangle => {
            vec![line(&[(14.5, 14.5), (35.5, 14.5), (35.5, 35.5), (14.5, 35.5), (14.5, 14.5)], 1.8)]
        }
        Icon::ShapeRounded => vec![line(&rounded_ring(14.5, 14.5, 35.5, 35.5, 5.0), 1.8)],
        Icon::OpenPath => vec![
            line(&arc(25.0, 27.0, 12.0, 12.0, PI * 0.75, PI * 2.25, 24), 2.0),
            point_mark(25.0 + 12.0 * (PI * 0.75).cos(), 27.0 + 12.0 * (PI * 0.75).sin()),
            point_mark(25.0 + 12.0 * (PI * 2.25).cos(), 27.0 + 12.0 * (PI * 2.25).sin()),
        ],
        Icon::ClosePath => {
            vec![line(&arc(25.0, 27.0, 12.0, 12.0, 0.0, PI * 2.0, 32), 2.0), point_mark(25.0, 15.0)]
        }
        Icon::ToolBack => {
            vec![line(&[(36.0, 25.0), (14.5, 25.0)], 2.5), line(&[(23.0, 16.5), (14.5, 25.0), (23.0, 33.5)], 2.5)]
        }
        Icon::AddBone => {
            let mut out = bone((14.0, 33.0), (31.0, 16.0), 3.5, 3.2);
            out.push(line(&[(33.5, 37.0), (42.5, 37.0)], 2.4));
            out.push(line(&[(38.0, 32.5), (38.0, 41.5)], 2.4));
            out
        }
        Icon::TransformBone => {
            let mut out = bone((14.0, 33.0), (31.0, 16.0), 3.5, 3.2);
            out.push(fill(&[
                (32.0, 28.0),
                (41.0, 37.0),
                (37.1, 37.3),
                (39.5, 41.8),
                (37.7, 42.7),
                (35.3, 38.2),
                (32.0, 41.2),
            ]));
            out
        }
        Icon::BonePosition => {
            let mut out = vec![line(&[(11.0, 18.0), (29.0, 18.0)], 1.8), line(&[(20.0, 9.0), (20.0, 27.0)], 1.8)];
            out.extend([
                fill(&[(8.0, 18.0), (12.5, 15.0), (12.5, 21.0)]),
                fill(&[(32.0, 18.0), (27.5, 15.0), (27.5, 21.0)]),
                fill(&[(20.0, 6.0), (17.0, 10.5), (23.0, 10.5)]),
                fill(&[(20.0, 30.0), (17.0, 25.5), (23.0, 25.5)]),
            ]);
            out.extend(bone((27.0, 40.0), (38.0, 29.0), 2.6, 2.3));
            out
        }
        Icon::BoneScale => {
            let mut out =
                vec![line(&[(12.0, 12.0), (26.0, 26.0)], 1.8), fill(&[(9.0, 9.0), (16.5, 10.5), (10.5, 16.5)])];
            out.extend(bone((27.0, 40.0), (38.0, 29.0), 2.6, 2.3));
            out
        }
        Icon::BoneBinding => {
            let mut out = vec![
                line(&arc(13.5, 17.0, 6.0, 4.0, 0.0, 2.0 * PI, 16), 1.8),
                line(&arc(23.0, 17.0, 6.0, 4.0, 0.0, 2.0 * PI, 16), 1.8),
            ];
            out.extend(bone((27.0, 40.0), (38.0, 29.0), 2.6, 2.3));
            out
        }
        Icon::HierarchyArrow => {
            let mut path = vec![(16.0, 19.0)];
            path.extend(arc(20.0, 27.0, 4.0, 4.0, PI, FRAC_PI_2, 6));
            path.push((35.5, 31.0));
            vec![line(&path, 2.2), line(&[(31.5, 27.0), (35.5, 31.0), (31.5, 35.0)], 2.2)]
        }
        Icon::MeshAdd => {
            let mut out = mesh_glyph();
            out.push(line(&[(33.5, 37.0), (42.5, 37.0)], 2.4));
            out.push(line(&[(38.0, 32.5), (38.0, 41.5)], 2.4));
            out
        }
        Icon::MeshCut => {
            let mut out = mesh_glyph();
            out.push(line(&[(34.0, 33.0), (42.0, 41.0)], 2.4));
            out.push(line(&[(42.0, 33.0), (34.0, 41.0)], 2.4));
            out
        }
        Icon::MeshTransform => {
            let mut out = mesh_glyph();
            out.push(fill(&[
                (32.0, 28.0),
                (41.0, 37.0),
                (37.1, 37.3),
                (39.5, 41.8),
                (37.7, 42.7),
                (35.3, 38.2),
                (32.0, 41.2),
            ]));
            out
        }
        Icon::Liquify => {
            // a square grid whose middle lines wave, as if pushed about
            let wave = |i: u32| {
                let t = i as f32 / 12.0;
                (16.0 + 18.0 * t, 3.0 * (2.0 * PI * t).sin())
            };
            let across: Vec<(f32, f32)> = (0..=12).map(|i| (wave(i).0, 25.0 + wave(i).1)).collect();
            let down: Vec<(f32, f32)> = (0..=12).map(|i| (25.0 - wave(i).1, wave(i).0)).collect();
            vec![
                line(&[(16.0, 16.0), (34.0, 16.0), (34.0, 34.0), (16.0, 34.0), (16.0, 16.0)], 1.5),
                line(&across, 1.5),
                line(&down, 1.5),
            ]
        }
        Icon::LiquifyPush => vec![
            line(&[(13.0, 25.0), (33.0, 25.0)], 2.2),
            fill(&[(31.0, 19.0), (38.0, 25.0), (31.0, 31.0)]),
            line(&[(15.0, 18.5), (19.5, 17.5), (24.0, 18.5)], 1.6),
            line(&[(15.0, 31.5), (19.5, 32.5), (24.0, 31.5)], 1.6),
        ],
        Icon::LiquifyTwirlRight => spiral(true),
        Icon::LiquifyTwirlLeft => spiral(false),
        Icon::LiquifyPinch => burst(true),
        Icon::LiquifyExpand => burst(false),
        Icon::SoundOn | Icon::SoundOff => {
            // the box and cone of a speaker, facing right
            let mut out =
                vec![bar(13.0, 21.0, 18.0, 29.0), fill(&[(18.0, 21.0), (26.0, 14.5), (26.0, 35.5), (18.0, 29.0)])];
            if icon == Icon::SoundOn {
                out.push(line(&arc(26.0, 25.0, 5.5, 5.5, -FRAC_PI_2 * 0.7, FRAC_PI_2 * 0.7, 8), 1.6));
                out.push(line(&arc(26.0, 25.0, 10.0, 10.0, -FRAC_PI_2 * 0.75, FRAC_PI_2 * 0.75, 12), 1.6));
            } else {
                out.push(line(&[(30.0, 20.5), (38.0, 29.5)], 1.6));
                out.push(line(&[(38.0, 20.5), (30.0, 29.5)], 1.6));
            }
            out
        }
        Icon::Audio => [(14.0, 4.0), (19.5, 10.0), (25.0, 16.0), (30.5, 8.0), (36.0, 5.0)]
            .iter()
            .map(|&(x, half)| line(&[(x, 25.0 - half), (x, 25.0 + half)], 3.0))
            .collect(),
        Icon::Microphone => {
            // a capsule, the cup round it and the stand
            let mut cup = arc(25.0, 24.0, 8.5, 8.5, 0.0, PI, 12);
            cup.insert(0, (33.5, 20.0));
            cup.push((16.5, 20.0));
            vec![
                line(&[(25.0, 14.0), (25.0, 24.0)], 7.0),
                line(&cup, 1.6),
                line(&[(25.0, 32.5), (25.0, 37.0)], 1.6),
                line(&[(20.0, 37.0), (30.0, 37.0)], 1.6),
            ]
        }
        Icon::Stop => vec![bar(18.0, 18.0, 32.0, 32.0)],
        Icon::Help => {
            let mut square = rounded(13.5, 13.5, 36.5, 36.5, 4.5);
            if let Some(&first) = square.first() {
                square.push(first);
            }
            vec![
                line(&square, 2.0),
                line(&arc(25.0, 21.5, 4.2, 4.2, PI * 1.05, PI * 2.45, 14), 2.2),
                line(&[(25.3, 25.7), (25.0, 28.4)], 2.2),
                disc(25.0, 32.2, 1.5),
            ]
        }
        Icon::Guides => {
            let (lo, hi) = (13.5, 36.5);
            let mut out = vec![line(&[(lo, lo), (hi, lo), (hi, hi), (lo, hi), (lo, lo)], 1.6)];
            for k in 1..4 {
                let v = lo + (hi - lo) * k as f32 / 4.0;
                out.push(line(&[(v, lo), (v, hi)], 1.3));
                out.push(line(&[(lo, v), (hi, v)], 1.3));
            }
            out
        }
        Icon::Ruler => {
            // a bar 31 long and 9 wide about the middle, turned 45° up to the right
            let (d, n) = ((FRAC_PI_4.cos(), -FRAC_PI_4.sin()), (FRAC_PI_4.cos(), FRAC_PI_4.sin()));
            let at = |t: f32, s: f32| (25.0 + d.0 * t + n.0 * s, 25.0 + d.1 * t + n.1 * s);
            let mut out =
                vec![line(&[at(-15.5, -4.5), at(15.5, -4.5), at(15.5, 4.5), at(-15.5, 4.5), at(-15.5, -4.5)], 1.8)];
            for k in -3..=3 {
                let t = k as f32 * 4.0;
                let depth = if k % 2 == 0 { 4.0 } else { 2.5 };
                out.push(line(&[at(t, -4.5), at(t, -4.5 + depth)], 1.3));
            }
            out
        }
        Icon::AlignInside => alignment(16.0, 22.0),
        Icon::AlignCenter => alignment(13.0, 19.0),
        Icon::AlignOutside => alignment(10.0, 16.0),
        Icon::CapButt | Icon::CapRound | Icon::CapSquare => {
            // the stroke's band to the point at (30, 25), stopping there, rounded or squared past it
            let band = match icon {
                Icon::CapRound => {
                    let mut out = vec![(10.0, 18.0), (30.0, 18.0)];
                    out.extend(arc(30.0, 25.0, 7.0, 7.0, -FRAC_PI_2, FRAC_PI_2, 10).into_iter().skip(1));
                    out.push((10.0, 32.0));
                    faded(&out, STROKE_BAND)
                }
                Icon::CapSquare => faded(&[(10.0, 18.0), (37.0, 18.0), (37.0, 32.0), (10.0, 32.0)], STROKE_BAND),
                _ => faded(&[(10.0, 18.0), (30.0, 18.0), (30.0, 32.0), (10.0, 32.0)], STROKE_BAND),
            };
            vec![band, line(&[(10.0, 25.0), (30.0, 25.0)], PATH_LINE), disc(30.0, 25.0, PATH_POINT)]
        }
        Icon::JoinMiter | Icon::JoinRound | Icon::JoinBevel => {
            // the path turning at (17, 17), its stroke's two legs and the corner's piece between
            let corner = match icon {
                Icon::JoinMiter => faded(&[(11.0, 11.0), (23.0, 11.0), (23.0, 23.0), (11.0, 23.0)], STROKE_BAND),
                Icon::JoinRound => {
                    let mut out = vec![(17.0, 11.0), (23.0, 11.0), (23.0, 23.0), (11.0, 23.0)];
                    out.extend(arc(17.0, 17.0, 6.0, 6.0, PI, PI * 1.5, 8).into_iter().take(8));
                    faded(&out, STROKE_BAND)
                }
                _ => faded(&[(17.0, 11.0), (23.0, 11.0), (23.0, 23.0), (11.0, 23.0), (11.0, 17.0)], STROKE_BAND),
            };
            vec![
                faded(&[(11.0, 23.0), (23.0, 23.0), (23.0, 40.0), (11.0, 40.0)], STROKE_BAND),
                faded(&[(23.0, 11.0), (40.0, 11.0), (40.0, 23.0), (23.0, 23.0)], STROKE_BAND),
                corner,
                line(&[(17.0, 40.0), (17.0, 17.0), (40.0, 17.0)], PATH_LINE),
                disc(17.0, 17.0, PATH_POINT),
            ]
        }
        Icon::LiquifyReconstruct => {
            // a straight grid, an arrow curling round it from the top right back to the top
            let mut out = vec![
                line(&[(20.0, 25.0), (30.0, 25.0)], 1.4),
                line(&[(25.0, 20.0), (25.0, 30.0)], 1.4),
                line(&[(20.0, 20.0), (30.0, 20.0), (30.0, 30.0), (20.0, 30.0), (20.0, 20.0)], 1.4),
            ];
            let ring = arc(25.0, 25.0, 11.5, 11.5, -PI * 0.35, PI * 1.35, 24);
            out.push(line(&ring, 2.0));
            let (ex, ey) = ((PI * 1.35).cos() * 11.5 + 25.0, (PI * 1.35).sin() * 11.5 + 25.0);
            out.push(head((ex, ey), PI * 1.35 + FRAC_PI_2, 6.0, 3.5));
            out
        }
    }
}

/// The stroke pictures' band (faint), the path's line and its points.
const STROKE_BAND: f32 = 0.45;
const PATH_LINE: f32 = 1.6;
const PATH_POINT: f32 = 2.4;

/// A stroke alignment's picture: the path round the square 16..34 and the stroke's band between
/// the squares `outer` and `inner` from the box's edge (four pieces that don't overlap).
fn alignment(outer: f32, inner: f32) -> Vec<IconShape> {
    let (o0, o1, i0, i1) = (outer, 50.0 - outer, inner, 50.0 - inner);
    vec![
        faded(&[(o0, o0), (o1, o0), (o1, i0), (o0, i0)], STROKE_BAND),
        faded(&[(o0, i1), (o1, i1), (o1, o1), (o0, o1)], STROKE_BAND),
        faded(&[(o0, i0), (i0, i0), (i0, i1), (o0, i1)], STROKE_BAND),
        faded(&[(i1, i0), (o1, i0), (o1, i1), (i1, i1)], STROKE_BAND),
        line(&[(16.0, 16.0), (34.0, 16.0), (34.0, 34.0), (16.0, 34.0), (16.0, 16.0)], PATH_LINE),
    ]
}

/// A small mesh: four points joined round and across into two triangles, each point a dot.
fn mesh_glyph() -> Vec<IconShape> {
    let (a, b, c, d) = ((9.0, 27.0), (20.0, 10.0), (32.0, 18.0), (21.0, 33.0));
    let mut out = vec![line(&[a, b, c, d, a], 1.8), line(&[b, d], 1.8)];
    out.extend([a, b, c, d].map(|(x, y)| disc(x, y, 2.6)));
    out
}
/// A filled arrow head with its tip at `tip`, pointing `angle` (radians, y down), `len` long and
/// `half` wide each side.
fn head(tip: (f32, f32), angle: f32, len: f32, half: f32) -> IconShape {
    let (s, c) = angle.sin_cos();
    let back = (tip.0 - c * len, tip.1 - s * len);
    fill(&[tip, (back.0 - s * half, back.1 + c * half), (back.0 + s * half, back.1 - c * half)])
}

/// A spiral winding out from the middle, clockwise on the screen (else the other way), with an
/// arrow head at its outer end.
fn spiral(clockwise: bool) -> Vec<IconShape> {
    let turn = if clockwise { 1.0 } else { -1.0 };
    let steps = 40;
    let end = 2.3 * PI;
    let points: Vec<(f32, f32)> = (0..=steps)
        .map(|i| {
            let t = end * i as f32 / steps as f32;
            let r = 2.0 + 9.0 * t / end;
            (25.0 + r * t.cos(), 25.0 + turn * r * t.sin())
        })
        .collect();
    let mut out = vec![line(&points, 2.0)];
    if let Some(&tip) = points.last() {
        // along the spiral at its end
        let way = turn * (end + FRAC_PI_2);
        out.push(head(tip, way, 5.5, 3.5));
    }
    out
}

/// Four arrows on the diagonals round a dot: pointing in to it, or out from it.
fn burst(inward: bool) -> Vec<IconShape> {
    let mut out = vec![disc(25.0, 25.0, 2.2)];
    for k in 0..4 {
        let a = FRAC_PI_4 + FRAC_PI_2 * k as f32;
        let (c, s) = (a.cos(), a.sin());
        let (near, far) = (7.0, 15.5);
        let (from, to) = if inward { (far, near) } else { (near, far) };
        out.push(line(
            &[
                (25.0 + c * from, 25.0 + s * from),
                (25.0 + c * (to + if inward { 2.5 } else { -2.5 }), 25.0 + s * (to + if inward { 2.5 } else { -2.5 })),
            ],
            2.0,
        ));
        let tip = (25.0 + c * to, 25.0 + s * to);
        out.push(head(tip, if inward { a + PI } else { a }, 5.0, 3.2));
    }
    out
}

/// A bone from `a` to `b`: a shaft `width` wide with two knobs of radius `knob` at each end.
fn bone(a: (f32, f32), b: (f32, f32), width: f32, knob: f32) -> Vec<IconShape> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy).max(1e-3);
    let (ux, uy) = (dx / len, dy / len);
    let (nx, ny) = (-uy, ux);
    let spread = knob * 0.85;
    let mut out = vec![line(&[a, b], width)];
    for (end, outward) in [(a, -1.0f32), (b, 1.0)] {
        for side in [-1.0f32, 1.0] {
            let x = end.0 + ux * outward * knob * 0.3 + nx * side * spread;
            let y = end.1 + uy * outward * knob * 0.3 + ny * side * spread;
            out.push(disc(x, y, knob));
        }
    }
    out
}

/// A small diamond marking a path's point at (`x`, `y`).
fn point_mark(x: f32, y: f32) -> IconShape {
    fill(&[(x, y - 3.5), (x + 3.5, y), (x, y + 3.5), (x - 3.5, y)])
}

/// A curve over the box's lower half through a point at (25, 26), with its two handles reaching
/// to `a` and `b`, each ending in a dot.
fn point_handles(a: (f32, f32), b: (f32, f32)) -> Vec<IconShape> {
    let curve = arc(25.0, 40.0, 14.0, 14.0, PI, PI * 2.0, 20);
    vec![
        line(&curve, 2.0),
        line(&[a, (25.0, 26.0), b], 1.2),
        disc(a.0, a.1, 2.5),
        disc(b.0, b.1, 2.5),
        point_mark(25.0, 26.0),
    ]
}

/// The tools' icons, in the left bar's order.
#[uniffi::export]
pub fn tool_icon(tool: crate::Tool) -> Icon {
    match tool {
        crate::Tool::Pointer => Icon::Pointer,
        crate::Tool::Selection => Icon::Selection,
        crate::Tool::Brush => Icon::Brush,
        crate::Tool::Eraser => Icon::Eraser,
        crate::Tool::Smudge => Icon::Smudge,
        crate::Tool::Fill => Icon::Fill,
        crate::Tool::Pipette => Icon::Pipette,
        crate::Tool::Text => Icon::Text,
        crate::Tool::Path => Icon::Path,
        crate::Tool::Bone => Icon::TransformBone,
        crate::Tool::Mesh => Icon::MeshTransform,
    }
}

/// The tools of the left bar, top to bottom.
#[uniffi::export]
pub fn tools() -> Vec<crate::Tool> {
    crate::Tool::ALL.to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_shapes_inside_its_box() {
        let all = [
            Icon::Burger,
            Icon::Pointer,
            Icon::Selection,
            Icon::Brush,
            Icon::Eraser,
            Icon::Smudge,
            Icon::Fill,
            Icon::Pipette,
            Icon::Text,
            Icon::Path,
            Icon::Layers,
            Icon::Properties,
            Icon::Trash,
            Icon::Undo,
            Icon::Redo,
            Icon::PreviousFrame,
            Icon::NextFrame,
            Icon::Onion,
            Icon::PegsOff,
            Icon::PegsOn,
            Icon::Loop,
            Icon::FastReverse,
            Icon::Play,
            Icon::Pause,
            Icon::FastForward,
            Icon::Eject,
            Icon::UnEject,
            Icon::Add,
            Icon::Magnet,
            Icon::Hierarchy,
            Icon::Keyframe,
            Icon::Eye,
            Icon::EyeClosed,
            Icon::Fullscreen,
            Icon::Disclosure,
            Icon::Grid,
            Icon::List,
            Icon::AddFolder,
            Icon::Search,
            Icon::Back,
            Icon::Tick,
            Icon::FolderBack,
            Icon::FolderFront,
            Icon::Damaged,
            Icon::CollectionPencil,
            Icon::CollectionNib,
            Icon::CollectionBrush,
            Icon::CollectionVector,
            Icon::CollectionTexture,
            Icon::TabStroke,
            Icon::TabShape,
            Icon::TabGrain,
            Icon::TabScatter,
            Icon::TabSize,
            Icon::TabOpacity,
            Icon::TabRotation,
            Icon::TabDualBrush,
            Icon::TabWetMix,
            Icon::TabColour,
            Icon::TabGeneral,
            Icon::ScaleUniform,
            Icon::ScaleFreeform,
            Icon::ScalePerspective,
            Icon::ScaleWarp,
            Icon::FlipAcross,
            Icon::FlipDown,
            Icon::Pivot,
            Icon::ResetTransform,
            Icon::EnterGroup,
            Icon::MergeDown,
            Icon::ClearSelection,
            Icon::FilterNearest,
            Icon::FilterBilinear,
            Icon::Subtract,
            Icon::SelectFreehand,
            Icon::SelectRectangle,
            Icon::SelectEllipse,
            Icon::ActionCopy,
            Icon::ActionCut,
            Icon::ActionPaste,
            Icon::Invert,
            Icon::SoftEdge,
            Icon::ClippingMask,
            Icon::Mask,
            Icon::Chevron,
            Icon::DisclosureClosed,
            Icon::DisclosureOpen,
            Icon::PointCorner,
            Icon::PointSymmetric,
            Icon::PointAsymmetric,
            Icon::PointDisconnected,
            Icon::ShapeEllipse,
            Icon::ShapeRectangle,
            Icon::ShapeRounded,
            Icon::OpenPath,
            Icon::ClosePath,
            Icon::ToolBack,
            Icon::AddBone,
            Icon::TransformBone,
            Icon::BonePosition,
            Icon::BoneScale,
            Icon::BoneBinding,
            Icon::HierarchyArrow,
            Icon::MeshAdd,
            Icon::MeshCut,
            Icon::MeshTransform,
            Icon::ColourClassic,
            Icon::ColourWheel,
            Icon::ColourValues,
            Icon::ColourPalettes,
            Icon::ActionSelect,
            Icon::ActionRename,
            Icon::ActionShare,
            Icon::ActionImport,
            Icon::More,
            Icon::ActionDuplicate,
            Icon::ActionGroup,
            Icon::SettingsGeneral,
            Icon::SettingsImport,
            Icon::SettingsAppearance,
            Icon::SettingsGestures,
            Icon::SettingsKeyboard,
            Icon::SettingsBackup,
            Icon::SettingsInfo,
            Icon::Crop,
            Icon::ClearKeys,
            Icon::LockClosed,
            Icon::AlphaLock,
            Icon::BadgeVector,
            Icon::BadgeSymbol,
            Icon::Camera,
            Icon::BadgeVectorGroup,
            Icon::BadgePixel,
            Icon::Curves,
            Icon::Cross,
            Icon::ExportVideo,
            Icon::ExportGif,
            Icon::ExportImage,
            Icon::ExportSequence,
            Icon::ExportPsd,
            Icon::ExportProject,
            Icon::Liquify,
            Icon::LiquifyPush,
            Icon::LiquifyTwirlRight,
            Icon::LiquifyTwirlLeft,
            Icon::LiquifyPinch,
            Icon::LiquifyExpand,
            Icon::LiquifyReconstruct,
            Icon::SoundOn,
            Icon::SoundOff,
            Icon::Audio,
            Icon::Microphone,
            Icon::Stop,
            Icon::Help,
            Icon::Guides,
            Icon::Ruler,
            Icon::AlignInside,
            Icon::AlignCenter,
            Icon::AlignOutside,
            Icon::CapButt,
            Icon::CapRound,
            Icon::CapSquare,
            Icon::JoinMiter,
            Icon::JoinRound,
            Icon::JoinBevel,
        ];
        for icon in all {
            let shapes = icon_shapes(icon);
            assert!(!shapes.is_empty(), "{icon:?}");
            for s in shapes {
                let pts = match &s {
                    IconShape::Fill { points, .. } | IconShape::Line { points, .. } => points.clone(),
                    IconShape::Disc { x, y, radius, .. } => vec![x - radius, y - radius, x + radius, y + radius],
                };
                assert!(pts.len() >= 2 && pts.len() % 2 == 0, "{icon:?}");
                assert!(pts.iter().all(|v| (5.0..=45.0).contains(v)), "{icon:?}: {pts:?}");
            }
        }
        assert_eq!(tools().len(), 9);
        assert_eq!(tool_icon(crate::Tool::Path), Icon::Path);
        assert_eq!(tool_icon(crate::Tool::Bone), Icon::TransformBone);
    }

    #[test]
    fn the_eye_is_as_big_and_bold_as_the_measured_one_in_its_button() {
        // a row's eye is drawn in a 38-point button: the reference's measures 22 × 16 points of
        // ink, lids 2 thick, the pupil 10 across with a point between it and each lid
        let pt = 38.0 / 50.0;
        let shapes = icon_shapes(Icon::Eye);
        assert_eq!(shapes.len(), 3);
        let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        let mut lid_width = 0.0;
        let mut tip_slope = 0.0;
        for s in &shapes[..2] {
            let IconShape::Line { points, width, .. } = s else { panic!("a lid is a line") };
            lid_width = *width;
            for p in points.chunks(2) {
                x0 = x0.min(p[0]);
                x1 = x1.max(p[0]);
                y0 = y0.min(p[1]);
                y1 = y1.max(p[1]);
            }
            tip_slope = ((points[3] - points[1]) / (points[2] - points[0])).abs();
        }
        // a lid's flat end at its tip reaches out by half its width times the sine of its angle
        let reach = lid_width / 2.0 * tip_slope.atan().sin();
        let across = (x1 - x0 + 2.0 * reach) * pt;
        let down = (y1 - y0 + lid_width) * pt;
        assert!((across - 22.0).abs() < 0.25, "{across}");
        assert!((down - 16.0).abs() < 0.25, "{down}");
        assert!((lid_width * pt - 2.0).abs() < 0.05);
        let IconShape::Disc { radius, .. } = shapes[2] else { panic!("the pupil is a disc") };
        assert!((2.0 * radius * pt - 10.0).abs() < 0.05);
        let gap = (25.0 - y0 - lid_width / 2.0 - radius) * pt;
        assert!((gap - 1.0).abs() < 0.1, "{gap}");
        // the closed eye keeps the lid's size, its lashes inside the box
        let closed = icon_shapes(Icon::EyeClosed);
        assert_eq!(closed.len(), 4);
        for s in &closed {
            let IconShape::Line { points, .. } = s else { panic!("lines") };
            assert!(points.iter().all(|v| (0.0..=50.0).contains(v)));
        }
    }

    #[test]
    fn the_pixel_badge_is_a_framed_grid_of_four_by_four() {
        let shapes = icon_shapes(Icon::BadgePixel);
        // the frame, then sixteen pixels in four rows of four
        assert_eq!(shapes.len(), 17);
        let IconShape::Line { points, width, .. } = &shapes[0] else { panic!("no frame") };
        let (lo, hi) = points.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
        // 25 units across with its line: 11.6 points of the 22-point badge (the reference's glyph
        // measures 11.5)
        let across = (hi - lo + width) * 22.0 / 50.0;
        assert!((across - 11.5).abs() < 0.3, "{across}");
        let mut lefts: Vec<f32> = shapes[1..]
            .iter()
            .filter_map(|s| match s {
                IconShape::Fill { points, .. } => points.first().copied(),
                _ => None,
            })
            .collect();
        lefts.sort_by(f32::total_cmp);
        lefts.dedup();
        assert_eq!(lefts.len(), 4);
        // the pixels inside the frame's line
        assert!(lefts[0] > lo + width / 2.0 && lefts[3] + 2.6 < hi - width / 2.0);
    }
}
