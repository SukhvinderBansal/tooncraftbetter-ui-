//! The Settings sheet as the interfaces draw it: its eight tabs, each a page of cards; a card's
//! parts (titled, or after a line) and rows, every row's height and control with its value as
//! shown; what each control changes; the keyboard shortcuts' recording; the pressure curve page;
//! and the project's Info. Heights are in interface units, as measured.

use std::path::{Path, PathBuf};

use tooncraft_engine::fill::FillSettings;

use crate::icons::Icon;
use crate::keys::{self, KeyCombo, Shortcut};
use crate::settings::{AppSettings, Curve, Format, Kind, Pref, Prefs};
use crate::tool_api::{self, FillControl};
use crate::touch::GestureSettings;
use crate::{Session, State};

/// A row's height by its control.
pub const ROW: f32 = 47.0;
pub const SLIDER_ROW: f32 = 63.0;
pub const SEGMENTS_ROW: f32 = 80.0;
pub const BUTTON_ROW: f32 = 50.0;
/// Above a card's first row when it has a title (its middle `TITLE_Y` down), and when not; above
/// a part after a line (the line at `LINE_Y`, 2 thick, the title's middle `PART_TITLE_Y` down).
pub const TITLED_TOP: f32 = 33.5;
pub const TITLE_Y: f32 = 18.25;
pub const UNTITLED_TOP: f32 = 3.5;
pub const PART_TOP: f32 = 44.25;
pub const PART_TITLE_Y: f32 = 25.75;
pub const LINE_Y: f32 = 0.5;
/// Below a card's last row, and between cards.
pub const CARD_BOTTOM: f32 = 3.5;
pub const CARD_GAP: f32 = 13.0;

/// Settings' tabs, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SettingsTab {
    General,
    Tools,
    Import,
    Appearance,
    Gestures,
    Keyboard,
    Backup,
    Info,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 8] = [
        SettingsTab::General,
        SettingsTab::Tools,
        SettingsTab::Import,
        SettingsTab::Appearance,
        SettingsTab::Gestures,
        SettingsTab::Keyboard,
        SettingsTab::Backup,
        SettingsTab::Info,
    ];

    fn label(self) -> &'static str {
        match self {
            SettingsTab::General => "General",
            SettingsTab::Tools => "Tools",
            SettingsTab::Import => "Import",
            SettingsTab::Appearance => "Appearance",
            SettingsTab::Gestures => "Gestures",
            SettingsTab::Keyboard => "Keyboard",
            SettingsTab::Backup => "Backup",
            SettingsTab::Info => "Info",
        }
    }

    fn icon(self) -> Icon {
        match self {
            SettingsTab::General => Icon::SettingsGeneral,
            SettingsTab::Tools => Icon::Fill,
            SettingsTab::Import => Icon::SettingsImport,
            SettingsTab::Appearance => Icon::SettingsAppearance,
            SettingsTab::Gestures => Icon::SettingsGestures,
            SettingsTab::Keyboard => Icon::SettingsKeyboard,
            SettingsTab::Backup => Icon::SettingsBackup,
            SettingsTab::Info => Icon::SettingsInfo,
        }
    }

    fn index(self) -> u32 {
        SettingsTab::ALL.iter().position(|t| *t == self).unwrap_or(0) as u32
    }
}

/// A tab of the list on the left.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SettingsTabInfo {
    pub tab: SettingsTab,
    pub label: String,
    pub icon: Icon,
}

/// The tabs, in order.
#[uniffi::export]
pub fn settings_tabs() -> Vec<SettingsTabInfo> {
    SettingsTab::ALL.iter().map(|&tab| SettingsTabInfo { tab, label: tab.label().into(), icon: tab.icon() }).collect()
}

/// The sheet's buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SettingsButton {
    /// The tab's settings back to their defaults.
    Reset,
    BackupNow,
    Crop,
    CleanUpStorage,
    ClearCache,
    SetThumbnailFrame,
    RemoveVectorOverlaps,
    ConvertVectorGroups,
    ResetQuickGuides,
}

impl SettingsButton {
    fn label(self) -> &'static str {
        match self {
            SettingsButton::Reset => "Reset",
            SettingsButton::BackupNow => "Backup Now",
            SettingsButton::Crop => "Crop",
            SettingsButton::CleanUpStorage => "Clean Up Project Storage",
            SettingsButton::ClearCache => "Clear Cache",
            SettingsButton::SetThumbnailFrame => "Set to Current Frame",
            SettingsButton::RemoveVectorOverlaps => "Remove Partial Vector Overlaps",
            SettingsButton::ConvertVectorGroups => "Convert Vector Groups to Vector Layers",
            SettingsButton::ResetQuickGuides => "Reset All Quick Guides",
        }
    }
}

/// What Info shows of the open project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum InfoValue {
    Name,
    Resolution,
    Fps,
    StorageUsage,
    CacheUsage,
    Scenes,
    AnimationClips,
    VideoClips,
    AudioClips,
    ThumbnailFrame,
}

impl InfoValue {
    fn label(self) -> &'static str {
        match self {
            InfoValue::Name => "Name",
            InfoValue::Resolution => "Resolution",
            InfoValue::Fps => "Frames Per Second",
            InfoValue::StorageUsage => "Storage Usage",
            InfoValue::CacheUsage => "Cache Usage",
            InfoValue::Scenes => "Number of Scenes",
            InfoValue::AnimationClips => "Number of Animation Clips",
            InfoValue::VideoClips => "Number of Video Clips",
            InfoValue::AudioClips => "Number of Audio Clips",
            InfoValue::ThumbnailFrame => "Frame",
        }
    }
}

/// What a row changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SettingsControl {
    Pref {
        pref: Pref,
    },
    Fill {
        control: FillControl,
    },
    /// Pushes the pressure curve page.
    PressureCurve,
    Shortcut {
        shortcut: Shortcut,
    },
    Button {
        button: SettingsButton,
    },
    Info {
        value: InfoValue,
    },
}

/// How a row looks, with its value as shown.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum SettingsKind {
    Toggle {
        on: bool,
    },
    /// Side by side choices: the label above them, the chosen one lit.
    Segments {
        labels: Vec<String>,
        chosen: u32,
    },
    /// The label and value above a track; the thumb's place along it (0..1).
    Slider {
        position: f32,
        text: String,
    },
    /// A row that pushes its list, showing the chosen item and a chevron.
    Choice {
        value: String,
    },
    /// A row that pushes a page: a chevron only.
    Disclosure,
    /// A value typed into the row (white): a whole number, or text.
    Field {
        text: String,
        number: bool,
    },
    /// A value shown (grey).
    Value {
        text: String,
    },
    /// A colour well, `0xRRGGBB`.
    Colour {
        rgb: u32,
    },
    /// A full-width button with the row's label (and an icon before it).
    Button {
        icon: Option<Icon>,
    },
    /// A shortcut's keys as shown and a clear button, none without keys; while recording, the
    /// row waits for keys.
    Keys {
        text: Option<String>,
        recording: bool,
    },
}

impl SettingsKind {
    fn height(&self) -> f32 {
        match self {
            SettingsKind::Slider { .. } => SLIDER_ROW,
            SettingsKind::Segments { .. } => SEGMENTS_ROW,
            SettingsKind::Button { .. } => BUTTON_ROW,
            _ => ROW,
        }
    }
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SettingsItem {
    pub control: SettingsControl,
    pub label: String,
    pub kind: SettingsKind,
    pub height: f32,
}

/// A run of rows: a card's first (with its title or none), or a part after a line.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SettingsGroup {
    pub title: Option<String>,
    /// Above its first row, and the title's middle from its top.
    pub top: f32,
    pub title_y: f32,
    /// A line above it (at `LINE_Y` from its top).
    pub line: bool,
    pub rows: Vec<SettingsItem>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SettingsCard {
    pub groups: Vec<SettingsGroup>,
    pub height: f32,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SettingsPage {
    pub tab: SettingsTab,
    pub cards: Vec<SettingsCard>,
    /// The cards and the gaps between them.
    pub height: f32,
    /// Where the Fill card starts (Tools), for the fill tool's More to show it.
    pub fill_top: Option<f32>,
}

/// A choice row's pushed list: the way back's label, the items and the chosen one.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SettingsChoices {
    pub back: String,
    pub items: Vec<String>,
    pub chosen: Option<u32>,
}

/// What a button did that the interface shows: an alert.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum SettingsOutcome {
    Nothing,
    Alert { title: String, message: String },
}

/// What Convert Vector Groups to Vector Layers tells when it is done.
fn converted_groups(made: usize) -> String {
    match made {
        0 => "No vector group could become a vector layer.".to_owned(),
        1 => "1 vector group became a vector layer.".to_owned(),
        n => format!("{n} vector groups became vector layers."),
    }
}

/// The sizes the interfaces lay the sheet out by.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct SettingsSizes {
    pub card_bottom: f32,
    pub card_gap: f32,
    pub line_y: f32,
}

#[uniffi::export]
pub fn settings_sizes() -> SettingsSizes {
    SettingsSizes { card_bottom: CARD_BOTTOM, card_gap: CARD_GAP, line_y: LINE_Y }
}

/// The pressure curve page: its points and the line through them (both axes 0..1, the pressure
/// across, what the brush gets up), and which points can be deleted.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PressureCurveView {
    pub xs: Vec<f32>,
    pub ys: Vec<f32>,
    /// The line, sampled evenly across.
    pub line: Vec<f32>,
}

/// What a shortcut row shows while it waits for keys.
pub const WAITING_FOR_KEYS: &str = "Press Shortcut Keys\u{2026}";

/// Points along the curve's line.
const CURVE_SAMPLES: usize = 101;

fn item(control: SettingsControl, label: &str, kind: SettingsKind) -> SettingsItem {
    let height = kind.height();
    SettingsItem { control, label: label.to_owned(), kind, height }
}

fn titled(title: &str, rows: Vec<SettingsItem>) -> SettingsGroup {
    SettingsGroup { title: Some(title.to_owned()), top: TITLED_TOP, title_y: TITLE_Y, line: false, rows }
}

fn untitled(rows: Vec<SettingsItem>) -> SettingsGroup {
    SettingsGroup { title: None, top: UNTITLED_TOP, title_y: 0.0, line: false, rows }
}

fn part(title: &str, rows: Vec<SettingsItem>) -> SettingsGroup {
    SettingsGroup { title: Some(title.to_owned()), top: PART_TOP, title_y: PART_TITLE_Y, line: true, rows }
}

fn card(groups: Vec<SettingsGroup>) -> SettingsCard {
    let height = groups.iter().map(|g| g.top + g.rows.iter().map(|r| r.height).sum::<f32>()).sum::<f32>() + CARD_BOTTOM;
    SettingsCard { groups, height }
}

fn button(b: SettingsButton) -> SettingsItem {
    let icon = (b == SettingsButton::Crop).then_some(Icon::Crop);
    item(SettingsControl::Button { button: b }, b.label(), SettingsKind::Button { icon })
}

fn reset_card() -> SettingsCard {
    card(vec![untitled(vec![button(SettingsButton::Reset)])])
}

/// A slider's value as shown.
fn slider_text(format: Format, v: f32) -> String {
    match format {
        Format::Percent => format!("{}%", (v * 100.0).round() as i64),
        Format::Whole => format!("{}", v.round() as i64),
        Format::Seconds => {
            let s = format!("{:.2}", (v * 100.0).round() / 100.0);
            let s = s.trim_end_matches('0').trim_end_matches('.');
            format!("{s}s")
        }
    }
}

/// A preference's row as the settings `prefs` show it.
fn pref_row(prefs: &Prefs, p: Pref) -> SettingsItem {
    let v = prefs.get(p);
    let kind = match p.kind() {
        Kind::Toggle(_) => SettingsKind::Toggle { on: v != 0.0 },
        Kind::Segments(labels, _) => {
            SettingsKind::Segments { labels: labels.iter().map(|s| (*s).to_owned()).collect(), chosen: prefs.index(p) }
        }
        Kind::Choice(labels, _) => {
            SettingsKind::Choice { value: labels.get(prefs.index(p) as usize).copied().unwrap_or_default().to_owned() }
        }
        Kind::Slider { min, max, format, .. } => {
            let position = if max > min { ((v as f32 - min) / (max - min)).clamp(0.0, 1.0) } else { 0.0 };
            SettingsKind::Slider { position, text: slider_text(format, v as f32) }
        }
        Kind::Number { .. } => SettingsKind::Field { text: format!("{}", v as i64), number: true },
        Kind::Colour(_) => SettingsKind::Colour { rgb: v as u32 },
    };
    item(SettingsControl::Pref { pref: p }, p.label(), kind)
}

/// A size in bytes as Info shows it.
pub fn byte_text(bytes: u64) -> String {
    match bytes {
        0 => "0 bytes".to_owned(),
        1 => "1 byte".to_owned(),
        b if b < 1000 => format!("{b} bytes"),
        b if b < 1_000_000 => format!("{} KB", (b as f64 / 1e3).round() as u64),
        b if b < 1_000_000_000 => format!("{:.1} MB", b as f64 / 1e6),
        b => format!("{:.2} GB", b as f64 / 1e9),
    }
}

impl State {
    /// The settings as they are now, to keep.
    fn app_settings(&self) -> AppSettings {
        let mut prefs = self.prefs.clone();
        let (x, y) = self.editor.flipped();
        prefs.set(Pref::FlipCanvasX, f64::from(u8::from(x)));
        prefs.set(Pref::FlipCanvasY, f64::from(u8::from(y)));
        prefs.set(Pref::SplitDrawings, f64::from(u8::from(self.editor.split_drawings())));
        prefs.set(Pref::PivotEditing, f64::from(u8::from(self.editor.pivot_editing())));
        AppSettings {
            fill: self.editor.fill_settings(),
            prefs,
            keys: self.keymap.clone(),
            curve: self.touches.curve.clone(),
            tab: self.settings_tab,
            export: self.export_prefs,
            selection: crate::settings::SelectionToolPrefs {
                subtract: self.editor.selection_subtracts(),
                mode: self.editor.selection_mode().raw(),
            },
            path: self.editor.path_style().prefs(self.editor.path_mode()),
            bones: self.editor.bone_prefs(),
            liquify: self.editor.liquify_prefs(),
        }
    }

    /// Hands the preferences to the editor and the touches.
    fn apply_prefs(&mut self) {
        let p = &self.prefs;
        self.editor.set_split_drawings(p.on(Pref::SplitDrawings));
        self.editor.set_double_tap_select(p.on(Pref::DoubleTapSelect));
        self.editor.set_drawing_length(p.number(Pref::DrawingLength) as u32);
        self.editor.set_min_smoothing(p.number(Pref::MinSmoothing));
        self.editor.set_merge_vector_strokes(p.on(Pref::MergeVectorStrokes));
        self.editor.set_vector_groups(p.index(Pref::VectorWorkflow) == 1);
        self.editor.set_create_vector_groups(p.on(Pref::CreateVectorGroups));
        self.editor.set_text_drag_selects(p.index(Pref::TextDrag) == 1);
        self.editor.set_add_subpaths(p.on(Pref::FreehandSubpaths));
        self.editor.set_merge_after_paste(p.on(Pref::MergeAfterPaste));
        self.editor.set_merge_behaviour(p.index(Pref::MergeBehaviour) as usize);
        self.editor.set_library_insert(p.index(Pref::NewDrawingStart) == 0, p.on(Pref::ImagesIntoDrawing));
        self.editor.set_keyframe_settings(p.on(Pref::AutoKeyframes), p.on(Pref::FirstFrameKeyframe));
        self.editor.set_only_selected_effect(p.on(Pref::OnlySelectedEffect));
        self.editor.set_reset_on_pause(p.on(Pref::ResetFrameOnPause));
        self.editor.set_follow_camera(p.on(Pref::FollowCamera));
        self.editor.set_pivot_editing(p.on(Pref::PivotEditing));
        self.editor.set_motion_path(p.on(Pref::MotionPath));
        self.editor.set_quick_selection(p.on(Pref::QuickSelection));
        self.editor.set_manual_close(p.on(Pref::ManualClose));
        self.editor.set_temporary_pivot(p.on(Pref::TemporaryPivots));
        self.editor.set_selection_visibility(p.number(Pref::SelectionMask));
        self.editor.set_effect_quality(p.index(Pref::EffectQuality) as usize);
        self.media.deck.set_memory(crate::video::decoding_memory(p.index(Pref::VideoMemory)));
        self.editor.set_symbol_context(p.on(Pref::SymbolContext), p.number(Pref::SymbolContextOpacity));
        self.editor.set_light_theme(p.index(Pref::Theme) == 1);
        self.editor.set_bone_settings(
            p.on(Pref::ClosestBone),
            p.get(Pref::BoneColour) as u32,
            p.get(Pref::SelectedBoneColour) as u32,
        );
        self.touches.settings = GestureSettings {
            finger_drawing: p.on(Pref::FingerDrawing),
            rotate_with_two_fingers: p.on(Pref::RotateWithFingers),
            pinch_to_refocus: p.on(Pref::PinchToRefocus),
            two_finger_tap_undo: p.on(Pref::TwoFingerUndo),
            three_finger_tap_redo: p.on(Pref::ThreeFingerRedo),
            pipette_finger: p.on(Pref::PipetteFinger),
            pipette_pen: p.on(Pref::PipettePencil),
            pipette_in_fill: p.on(Pref::PipetteInFill),
            touch_sensitivity: p.number(Pref::TouchSensitivity),
            page_flip: crate::page_flip::PageFlipSettings {
                on: p.on(Pref::PageFlip),
                frames: p.number(Pref::PageFlipFrames) as u32,
                sensitivity: p.number(Pref::PageFlipSensitivity),
                invert: p.on(Pref::PageFlipInvert),
                reset: p.on(Pref::PageFlipReset),
                drawings: p.on(Pref::PageFlipDrawings),
            },
        };
    }

    /// Sets preference `p` to `v`; the flips go to the canvas at once.
    fn set_pref(&mut self, p: Pref, v: f64) {
        match p {
            Pref::FlipCanvasX | Pref::FlipCanvasY => {
                let (mut x, mut y) = self.editor.flipped();
                if p == Pref::FlipCanvasX {
                    x = v != 0.0;
                } else {
                    y = v != 0.0;
                }
                self.editor.set_flip(x, y);
            }
            _ => {
                if self.prefs.set(p, v) {
                    self.apply_prefs();
                }
            }
        }
        keep_settings(self);
    }

    fn change_fill(&mut self, f: impl FnOnce(&mut FillSettings)) {
        let mut s = self.editor.fill_settings();
        f(&mut s);
        self.editor.set_fill_settings(s);
        keep_settings(self);
    }

    fn pref_rows(&self, list: &[Pref]) -> Vec<SettingsItem> {
        let prefs = self.app_settings().prefs;
        list.iter().map(|&p| pref_row(&prefs, p)).collect()
    }

    fn page(&self, tab: SettingsTab) -> SettingsPage {
        use Pref as P;
        let rows = |list: &[Pref]| self.pref_rows(list);
        let mut fill_card = None;
        let cards = match tab {
            SettingsTab::General => vec![
                card(vec![titled(
                    "General",
                    rows(&[
                        P::FlipCanvasX,
                        P::FlipCanvasY,
                        P::ScrubbingAudio,
                        P::QuickDelete,
                        P::FollowCamera,
                        P::ResetFrameOnPause,
                        P::StepButtons,
                        P::VectorWorkflow,
                    ]),
                )]),
                card(vec![titled("Drawings", rows(&[P::DrawingLength, P::NewDrawingStart, P::SplitDrawings]))]),
                card(vec![titled(
                    "Keyframes",
                    rows(&[
                        P::KeyframesFor,
                        P::UmbrellaRow,
                        P::OnlyKeyframed,
                        P::OnlySelectedEffect,
                        P::AutoKeyframes,
                        P::FirstFrameKeyframe,
                    ]),
                )]),
                card(vec![titled("Animation Layer Merging", rows(&[P::MergeBehaviour]))]),
                card(vec![titled("Copy & Paste", rows(&[P::MergeAfterPaste]))]),
                card(vec![titled("Effects", rows(&[P::EffectQuality]))]),
                reset_card(),
            ],
            SettingsTab::Tools => {
                let mut brush = rows(&[
                    P::CursorBrush,
                    P::CursorEraser,
                    P::CursorSmudge,
                    P::HoverPreview,
                    P::OnlyErasePaths,
                    P::OnlySmudgePaths,
                    P::MergeVectorStrokes,
                ]);
                brush.push(item(SettingsControl::PressureCurve, "Pressure Curve", SettingsKind::Disclosure));
                brush.extend(rows(&[P::MinSmoothing, P::OverrideSmoothing]));
                let fill = tool_api::fill_rows(&self.editor.fill_settings());
                let fill_groups = fill
                    .into_iter()
                    .enumerate()
                    .map(|(k, (title, list))| {
                        let r = list
                            .into_iter()
                            .map(|(control, label, kind)| item(SettingsControl::Fill { control }, label, kind))
                            .collect();
                        if k == 0 { titled(title, r) } else { part(title, r) }
                    })
                    .collect();
                fill_card = Some(3);
                vec![
                    card(vec![titled(
                        "Transform",
                        rows(&[
                            P::PivotEditing,
                            P::TemporaryPivots,
                            P::MotionPath,
                            P::QuickSelection,
                            P::PixelEditSwitching,
                        ]),
                    )]),
                    card(vec![titled("Selection", rows(&[P::ManualClose]))]),
                    card(vec![titled("Brush", brush)]),
                    card(fill_groups),
                    card(vec![titled("Path", rows(&[P::FreehandSubpaths, P::CreateVectorGroups]))]),
                    card(vec![titled("Bones", rows(&[P::ClosestBone, P::BoneColour, P::SelectedBoneColour]))]),
                    reset_card(),
                ]
            }
            SettingsTab::Import => vec![
                card(vec![titled("General", rows(&[P::ImagesAsSymbols, P::ImagesIntoDrawing]))]),
                card(vec![titled("PSD", rows(&[P::PsdMode, P::PsdLimit, P::PsdLocked, P::PsdTextAsPixels]))]),
                card(vec![titled("Resources", rows(&[P::VideoMemory]))]),
                reset_card(),
            ],
            SettingsTab::Appearance => vec![
                card(vec![titled(
                    "Appearance",
                    rows(&[
                        P::Theme,
                        P::LeftHanded,
                        P::BackgroundGrid,
                        P::SymbolContext,
                        P::SymbolContextOpacity,
                        P::CheckerThumbnails,
                        P::SelectionMask,
                    ]),
                )]),
                card(vec![titled("Bones", rows(&[P::BoneColour, P::SelectedBoneColour]))]),
                reset_card(),
            ],
            SettingsTab::Gestures => vec![
                card(vec![titled(
                    "General",
                    rows(&[
                        P::FingerDrawing,
                        P::RotateWithFingers,
                        P::PinchToRefocus,
                        P::DoubleTapSelect,
                        P::SelectOnCanvas,
                        P::TouchSensitivity,
                    ]),
                )]),
                card(vec![titled("History", rows(&[P::TwoFingerUndo, P::ThreeFingerRedo]))]),
                card(vec![titled("Pipette", rows(&[P::PipetteFinger, P::PipettePencil, P::PipetteInFill]))]),
                card(vec![titled("Shape Assist", rows(&[P::ShapeAssist, P::ShapeAssistDelay]))]),
                card(vec![titled("Keyframes", rows(&[P::KeyframeHold]))]),
                card(vec![titled(
                    "Page Flip",
                    rows(&[
                        P::PageFlip,
                        P::PageFlipFrames,
                        P::PageFlipSensitivity,
                        P::PageFlipInvert,
                        P::PageFlipReset,
                        P::PageFlipDrawings,
                    ]),
                )]),
                card(vec![titled("Text", rows(&[P::TextDrag]))]),
                reset_card(),
            ],
            SettingsTab::Keyboard => keys::cards()
                .into_iter()
                .map(|(title, list)| {
                    let r = list
                        .into_iter()
                        .map(|s| {
                            let recording = self.recording == Some(s);
                            let text = if recording {
                                Some(WAITING_FOR_KEYS.to_owned())
                            } else {
                                self.keymap.combo(s).map(KeyCombo::text)
                            };
                            let kind = SettingsKind::Keys { text, recording };
                            item(SettingsControl::Shortcut { shortcut: s }, keys::label(s), kind)
                        })
                        .collect();
                    card(vec![match title {
                        Some(t) => titled(t, r),
                        None => untitled(r),
                    }])
                })
                .collect(),
            SettingsTab::Backup => {
                let mut first = rows(&[P::BackupReminders, P::BackupInterval, P::BackupsKept]);
                first.push(button(SettingsButton::Reset));
                vec![card(vec![untitled(first)]), card(vec![untitled(vec![button(SettingsButton::BackupNow)])])]
            }
            SettingsTab::Info => {
                let info = |v: InfoValue| {
                    let kind = match v {
                        InfoValue::Name => {
                            SettingsKind::Field { text: self.editor.project.name.clone(), number: false }
                        }
                        _ => SettingsKind::Value { text: self.info_text(v) },
                    };
                    item(SettingsControl::Info { value: v }, v.label(), kind)
                };
                vec![
                    card(vec![untitled(vec![info(InfoValue::Name)])]),
                    card(vec![untitled(vec![
                        info(InfoValue::Resolution),
                        button(SettingsButton::Crop),
                        info(InfoValue::Fps),
                    ])]),
                    card(vec![titled(
                        "Memory",
                        vec![
                            info(InfoValue::StorageUsage),
                            info(InfoValue::CacheUsage),
                            button(SettingsButton::CleanUpStorage),
                            button(SettingsButton::ClearCache),
                        ],
                    )]),
                    card(vec![untitled(vec![
                        info(InfoValue::Scenes),
                        info(InfoValue::AnimationClips),
                        info(InfoValue::VideoClips),
                        info(InfoValue::AudioClips),
                    ])]),
                    card(vec![titled(
                        "Thumbnail",
                        vec![info(InfoValue::ThumbnailFrame), button(SettingsButton::SetThumbnailFrame)],
                    )]),
                    card(vec![titled(
                        "Project Actions",
                        vec![button(SettingsButton::RemoveVectorOverlaps), button(SettingsButton::ConvertVectorGroups)],
                    )]),
                    card(vec![titled("Quick Guides", vec![button(SettingsButton::ResetQuickGuides)])]),
                ]
            }
        };
        let mut height = 0.0;
        let mut fill_top = None;
        for (k, c) in cards.iter().enumerate() {
            if Some(k) == fill_card {
                fill_top = Some(height);
            }
            height += c.height + CARD_GAP;
        }
        SettingsPage { tab, cards, height: (height - CARD_GAP).max(0.0), fill_top }
    }

    fn info_text(&self, v: InfoValue) -> String {
        let p = &self.editor.project;
        match v {
            InfoValue::Name => p.name.clone(),
            InfoValue::Resolution => format!("{} x {}px", p.width, p.height),
            InfoValue::Fps => format!("{}", self.editor.timeline().fps),
            InfoValue::StorageUsage => {
                byte_text(self.file.as_ref().and_then(|f| std::fs::metadata(f).ok()).map_or(0, |m| m.len()))
            }
            InfoValue::CacheUsage => byte_text(0),
            InfoValue::Scenes => format!("{}", p.scenes.len()),
            InfoValue::AnimationClips | InfoValue::VideoClips | InfoValue::AudioClips => "0".to_owned(),
            InfoValue::ThumbnailFrame => format!("{}", self.editor.clip().map_or(1, |c| c.thumbnail_frame)),
        }
    }

    /// The tab's settings back to their defaults.
    fn reset_tab(&mut self, tab: SettingsTab) {
        let page = self.page(tab);
        let mut fill = false;
        for row in page.cards.iter().flat_map(|c| &c.groups).flat_map(|g| &g.rows) {
            match row.control {
                SettingsControl::Pref { pref: Pref::FlipCanvasX | Pref::FlipCanvasY } => {
                    self.editor.set_flip(false, false)
                }
                SettingsControl::Pref { pref } => {
                    self.prefs.reset(pref);
                }
                SettingsControl::Fill { .. } => fill = true,
                _ => {}
            }
        }
        if fill {
            // the top bar's threshold isn't one of these
            let threshold = self.editor.fill_settings().threshold;
            self.editor.set_fill_settings(FillSettings { threshold, ..FillSettings::default() });
        }
        self.apply_prefs();
        keep_settings(self);
    }
}

/// Keeps the settings in the settings folder, if there is one and they changed since last kept.
pub(crate) fn keep_settings(st: &mut State) {
    let now = st.app_settings();
    if st.kept_settings.as_ref() == Some(&now) {
        return;
    }
    if let Some(dir) = st.settings_dir.clone()
        && let Err(e) = now.save(&dir)
    {
        log::warn!("keeping the settings in {}: {e}", dir.display());
    }
    st.kept_settings = Some(now);
}

/// The backups' folder for the project at `file`, beside the settings' folder.
fn backup_folder(settings: &Path, file: &Path) -> PathBuf {
    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Project".into());
    settings.with_file_name("backups").join(stem)
}

/// A date and time (UTC) from seconds since 1970, as `YYYY-MM-DD HH.MM.SS`.
fn date_text(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    // civil date from days since 1970-01-01
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}.{:02}.{:02}", rest / 3600, rest / 60 % 60, rest % 60)
}

/// Copies the project file `file` into `folder` named by `now`, keeping the newest `keep`.
fn write_backup(file: &Path, folder: &Path, now: i64, keep: usize) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let ext = file.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    let mut to = folder.join(format!("{}.{ext}", date_text(now)));
    let mut n = 2;
    while to.exists() {
        to = folder.join(format!("{} {n}.{ext}", date_text(now)));
        n += 1;
    }
    let bytes = std::fs::read(file)?;
    crate::write_whole(&to, &bytes)?;
    let mut kept: Vec<PathBuf> = std::fs::read_dir(folder)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().map(|e| e.to_string_lossy().into_owned()) == Some(ext.clone()))
        .collect();
    // the names sort by their dates
    kept.sort();
    let extra = kept.len().saturating_sub(keep.max(1));
    for old in kept.iter().take(extra) {
        let _ = std::fs::remove_file(old);
    }
    Ok(to)
}

#[uniffi::export]
impl Session {
    /// Reads the settings kept in `path` (a folder, made when first kept) and keeps them there
    /// from now on.
    pub fn set_settings_folder(&self, path: String) {
        let dir = PathBuf::from(path);
        let kept = AppSettings::load(&dir);
        self.with(|st| {
            st.editor.set_fill_settings(kept.fill);
            let x = kept.prefs.on(Pref::FlipCanvasX);
            let y = kept.prefs.on(Pref::FlipCanvasY);
            st.editor.set_flip(x, y);
            st.prefs = kept.prefs.clone();
            st.keymap = kept.keys.clone();
            st.touches.curve = kept.curve.clone();
            st.settings_tab = kept.tab;
            st.export_prefs = kept.export;
            st.editor.set_selection_subtracts(kept.selection.subtract);
            st.editor.set_selection_mode(crate::editor::SelectionMode::from_raw(kept.selection.mode));
            st.editor.set_path_mode(crate::editor::PathMode::from_raw(kept.path.mode));
            st.editor.set_path_style(crate::editor::PathStyle::from_prefs(&kept.path));
            st.editor.set_bone_prefs(&kept.bones);
            st.editor.set_liquify_prefs(&kept.liquify);
            st.apply_prefs();
            st.editor.take_settings_changed();
            st.settings_dir = Some(dir);
            st.kept_settings = Some(st.app_settings());
        });
    }

    /// Settings › General › Split Existing Drawings When Adding New Drawings (on by default).
    pub fn set_split_drawings(&self, on: bool) {
        self.with(|st| st.set_pref(Pref::SplitDrawings, f64::from(u8::from(on))));
    }

    /// Settings › Appearance › Theme is Light: the interfaces draw with [`crate::chrome::LIGHT`]
    /// (`theme_for(true)`), at once when it changes.
    pub fn light_theme(&self) -> bool {
        self.with(|st| st.editor.light_theme())
    }

    /// The colours of the theme Settings picks.
    pub fn theme(&self) -> crate::chrome::Theme {
        self.with(|st| *crate::chrome::theme_of(st.editor.light_theme()))
    }

    /// The tab Settings opens on (the one last shown).
    pub fn settings_tab(&self) -> SettingsTab {
        self.with(|st| SettingsTab::ALL.get(st.settings_tab as usize).copied().unwrap_or(SettingsTab::General))
    }

    pub fn set_settings_tab(&self, tab: SettingsTab) {
        self.with(|st| {
            st.settings_tab = tab.index();
            st.recording = None;
            keep_settings(st);
        });
    }

    pub fn settings_page(&self, tab: SettingsTab) -> SettingsPage {
        self.with(|st| st.page(tab))
    }

    /// A toggle row was tapped to `on`.
    pub fn settings_toggle(&self, control: SettingsControl, on: bool) {
        self.with(|st| match control {
            SettingsControl::Pref { pref } => st.set_pref(pref, f64::from(u8::from(on))),
            SettingsControl::Fill { control } => st.change_fill(|f| tool_api::fill_toggle(f, control, on)),
            _ => {}
        });
    }

    /// A slider row's thumb moved to `position` (0..1 along its track).
    pub fn settings_slider(&self, control: SettingsControl, position: f32) {
        if !position.is_finite() {
            return;
        }
        let t = position.clamp(0.0, 1.0);
        self.with(|st| match control {
            SettingsControl::Pref { pref } => {
                if let Kind::Slider { min, max, .. } = pref.kind() {
                    st.set_pref(pref, f64::from(min + (max - min) * t));
                }
            }
            SettingsControl::Fill { control } => st.change_fill(|f| tool_api::fill_slider(f, control, t)),
            _ => {}
        });
    }

    /// Choice `index` of a segments row was tapped.
    pub fn settings_segment(&self, control: SettingsControl, index: u32) {
        self.with(|st| match control {
            SettingsControl::Pref { pref } => st.set_pref(pref, f64::from(index)),
            SettingsControl::Fill { control } => st.change_fill(|f| tool_api::fill_segment(f, control, index)),
            _ => {}
        });
    }

    /// The list a choice row pushes.
    pub fn settings_choices(&self, control: SettingsControl) -> SettingsChoices {
        self.with(|st| {
            let back = SettingsTab::ALL.get(st.settings_tab as usize).copied().unwrap_or(SettingsTab::General);
            let (items, chosen) = match control {
                SettingsControl::Pref { pref } => match pref.kind() {
                    Kind::Choice(items, _) => {
                        (items.iter().map(|s| (*s).to_owned()).collect(), Some(st.prefs.index(pref)))
                    }
                    _ => (Vec::new(), None),
                },
                SettingsControl::Fill { control } => tool_api::fill_choices(&st.editor.fill_settings(), control),
                _ => (Vec::new(), None),
            };
            SettingsChoices { back: back.label().to_owned(), items, chosen }
        })
    }

    /// Item `index` of a choice row's list was picked.
    pub fn settings_choose(&self, control: SettingsControl, index: u32) {
        self.with(|st| match control {
            SettingsControl::Pref { pref } => st.set_pref(pref, f64::from(index)),
            SettingsControl::Fill { control } => st.change_fill(|f| tool_api::fill_choose(f, control, index)),
            _ => {}
        });
    }

    /// The text typed into a field row, on Return or leaving it: a number within its range (the
    /// value stays when it holds none), or the project's name.
    pub fn settings_text(&self, control: SettingsControl, text: String) {
        match control {
            SettingsControl::Pref { pref } => self.with(|st| {
                if let Kind::Number { min, max, .. } = pref.kind() {
                    let now = st.prefs.number(pref) as u32;
                    let v = crate::library::number_from_text(text, min, max, now);
                    st.set_pref(pref, f64::from(v));
                }
            }),
            SettingsControl::Info { value: InfoValue::Name } => {
                if let Err(e) = self.rename_project(text) {
                    log::warn!("renaming the project: {e}");
                }
            }
            _ => {}
        }
    }

    /// A colour well's colour, `0xRRGGBB`.
    pub fn settings_colour(&self, control: SettingsControl, rgb: u32) {
        if let SettingsControl::Pref { pref } = control
            && matches!(pref.kind(), Kind::Colour(_))
        {
            self.with(|st| st.set_pref(pref, f64::from(rgb & 0xFF_FFFF)));
        }
    }

    /// A button row was tapped.
    pub fn settings_button(&self, control: SettingsControl) -> SettingsOutcome {
        let SettingsControl::Button { button } = control else { return SettingsOutcome::Nothing };
        match button {
            SettingsButton::Reset => {
                self.with(|st| {
                    let tab = SettingsTab::ALL.get(st.settings_tab as usize).copied().unwrap_or(SettingsTab::General);
                    st.reset_tab(tab);
                });
                SettingsOutcome::Nothing
            }
            SettingsButton::BackupNow => match self.backup_now() {
                Ok(()) => SettingsOutcome::Alert {
                    title: "Backed Up".into(),
                    message: "A copy of the project was put with its backups.".into(),
                },
                Err(reason) => SettingsOutcome::Alert { title: "Couldn't Back Up".into(), message: reason },
            },
            SettingsButton::SetThumbnailFrame => {
                self.with(|st| st.editor.set_thumbnail_frame());
                SettingsOutcome::Nothing
            }
            SettingsButton::ConvertVectorGroups => {
                let made = self.with(|st| st.editor.convert_vector_groups());
                SettingsOutcome::Alert { title: "Convert Vector Groups".into(), message: converted_groups(made) }
            }
            // these need what isn't made yet: cropping, partial overlaps, quick guides, a cache
            _ => SettingsOutcome::Nothing,
        }
    }

    /// A shortcut row was tapped: it waits for keys (the next key press with its modifiers
    /// becomes its keys; Escape stops waiting). Tapping it again stops waiting.
    pub fn settings_record_keys(&self, shortcut: Shortcut) {
        self.with(|st| st.recording = if st.recording == Some(shortcut) { None } else { Some(shortcut) });
    }

    /// The shortcut waiting for its keys, if any.
    pub fn settings_recording(&self) -> Option<Shortcut> {
        self.with(|st| st.recording)
    }

    /// Stops waiting for keys.
    pub fn settings_stop_recording(&self) {
        self.with(|st| st.recording = None);
    }

    /// A shortcut row's clear button: it has no keys any more.
    pub fn settings_clear_keys(&self, shortcut: Shortcut) {
        self.with(|st| {
            st.keymap.set(shortcut, None);
            if st.recording == Some(shortcut) {
                st.recording = None;
            }
            keep_settings(st);
        });
    }

    /// Names the open project `name` (Info's Name); its file follows the name. A blank name
    /// leaves it as it was.
    pub fn rename_project(&self, name: String) -> Result<(), crate::FileError> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Ok(());
        }
        let file = self.with(|st| {
            st.editor.set_project_name(name.clone());
            st.file.clone()
        });
        let Some(path) = file else { return Ok(()) };
        self.save()?;
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let stem = crate::library::safe_stem(&name);
        let ext = tooncraft_engine::projfile::EXTENSION;
        let Some(to) = crate::library::unused(&dir, &stem, Some(ext), Some(&path)) else { return Ok(()) };
        if to != path {
            std::fs::rename(&path, &to)
                .map_err(|e| crate::FileError::Io { reason: format!("{}: {e}", path.display()) })?;
            self.with(|st| {
                if st.file.as_ref() == Some(&path) {
                    st.file = Some(to);
                }
            });
        }
        Ok(())
    }

    /// The pressure curve page's points and line.
    pub fn pressure_curve(&self) -> PressureCurveView {
        self.with(|st| {
            let c = st.touches.curve.clone().unwrap_or_default();
            PressureCurveView {
                xs: c.points().iter().map(|p| p.0).collect(),
                ys: c.points().iter().map(|p| p.1).collect(),
                line: (0..CURVE_SAMPLES).map(|i| c.apply(i as f32 / (CURVE_SAMPLES - 1) as f32)).collect(),
            }
        })
    }

    /// A press on the curve's square at (`x`, `y`) (0..1, `y` up): the point within `reach`, or a
    /// new one there. Returns the point's index, to drag.
    pub fn pressure_curve_press(&self, x: f32, y: f32, reach: f32) -> Option<u32> {
        self.change_curve(|c| c.point_at(x, y, reach).or_else(|| c.add(x, y)))
    }

    /// Whether a press at (`x`, `y`) lands on a point within `reach` (a tap there opens its
    /// menu); its index.
    pub fn pressure_curve_point_at(&self, x: f32, y: f32, reach: f32) -> Option<u32> {
        self.with(|st| st.touches.curve.clone().unwrap_or_default().point_at(x, y, reach).map(|i| i as u32))
    }

    pub fn pressure_curve_move(&self, index: u32, x: f32, y: f32) {
        self.change_curve(|c| {
            c.move_point(index as usize, x, y);
            None::<usize>
        });
    }

    /// Deletes point `index` (never an end point); true when it went.
    pub fn pressure_curve_delete(&self, index: u32) -> bool {
        self.change_curve(|c| c.remove(index as usize).then_some(0)).is_some()
    }

    /// Whether point `index` can be deleted (its menu offers Delete).
    pub fn pressure_curve_can_delete(&self, index: u32) -> bool {
        self.with(|st| {
            let n = st.touches.curve.as_ref().map_or(2, |c| c.points().len());
            index > 0 && (index as usize) + 1 < n
        })
    }

    /// The straight line again.
    pub fn pressure_curve_reset(&self) {
        self.with(|st| {
            st.touches.curve = None;
            keep_settings(st);
        });
    }
}

impl Session {
    /// Settings › Backup › Backup Now: saves the project and puts a copy with its backups,
    /// keeping as many as Settings says.
    pub fn backup_now(&self) -> Result<(), String> {
        self.save().map_err(|e| e.to_string())?;
        let (file, settings, keep) =
            self.with(|st| (st.file.clone(), st.settings_dir.clone(), st.prefs.number(Pref::BackupsKept) as usize));
        let file = file.ok_or("The project isn't kept in a file yet.")?;
        let settings = settings.ok_or("There's no folder to keep backups in.")?;
        let folder = backup_folder(&settings, &file);
        write_backup(&file, &folder, crate::unix_now(), keep).map(|_| ()).map_err(|e| e.to_string())
    }

    fn change_curve<T>(&self, f: impl FnOnce(&mut Curve) -> Option<T>) -> Option<u32>
    where
        T: TryInto<u32>,
    {
        self.with(|st| {
            let mut c = st.touches.curve.clone().unwrap_or_default();
            let out = f(&mut c);
            st.touches.curve = (!c.is_straight()).then_some(c);
            keep_settings(st);
            out.and_then(|v| v.try_into().ok())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Tool;

    fn rows(page: &SettingsPage) -> Vec<&SettingsItem> {
        page.cards.iter().flat_map(|c| &c.groups).flat_map(|g| &g.rows).collect()
    }

    fn row(page: &SettingsPage, control: SettingsControl) -> &SettingsItem {
        rows(page).into_iter().find(|r| r.control == control).unwrap()
    }

    #[test]
    fn every_tab_lists_its_cards_with_the_measured_heights() {
        let s = Session::new();
        let tabs = settings_tabs();
        assert_eq!(tabs.len(), 8);
        assert_eq!(tabs[1].icon, Icon::Fill);
        let general = s.settings_page(SettingsTab::General);
        // General: 3 toggles, a segments row, 2 toggles, 2 segments rows, under a title
        assert_eq!(general.cards[0].height, TITLED_TOP + 5.0 * ROW + 3.0 * SEGMENTS_ROW + CARD_BOTTOM);
        assert_eq!(general.cards[0].height, 512.0);
        assert_eq!(general.cards[1].height, 211.0);
        // Tools: the Fill card with its two parts, as measured (676.5)
        let tools = s.settings_page(SettingsTab::Tools);
        let fill = &tools.cards[3];
        assert_eq!(fill.groups.len(), 3);
        assert!(fill.groups[1].line && !fill.groups[0].line);
        assert_eq!(fill.height, 676.5);
        assert_eq!(tools.cards[0].height, 272.0);
        assert_eq!(tools.cards[2].height, 523.0);
        assert_eq!(tools.fill_top, Some(272.0 + 84.0 + 523.0 + 3.0 * CARD_GAP));
        // Info and Backup: untitled cards of rows and buttons
        let info = s.settings_page(SettingsTab::Info);
        assert_eq!(info.cards[0].height, 54.0);
        assert_eq!(info.cards[1].height, 151.0);
        assert_eq!(info.cards[2].height, 231.0);
        let backup = s.settings_page(SettingsTab::Backup);
        assert_eq!((backup.cards[0].height, backup.cards[1].height), (198.0, 57.0));
        let keyboard = s.settings_page(SettingsTab::Keyboard);
        assert_eq!(keyboard.cards[0].height, 101.0);
        assert_eq!(keyboard.cards.len(), 10);
        // the values as shown
        let gestures = s.settings_page(SettingsTab::Gestures);
        let r = row(&gestures, SettingsControl::Pref { pref: Pref::ShapeAssistDelay });
        assert_eq!(r.kind, SettingsKind::Slider { position: 0.5 / 1.4, text: "0.6s".into() });
        let r = row(&gestures, SettingsControl::Pref { pref: Pref::PageFlipFrames });
        assert_eq!(r.kind, SettingsKind::Slider { position: 9.0 / 49.0, text: "10".into() });
        let r = row(&general, SettingsControl::Pref { pref: Pref::EffectQuality });
        assert_eq!(r.kind, SettingsKind::Choice { value: "High".into() });
        let r = row(&info, SettingsControl::Info { value: InfoValue::Resolution });
        assert_eq!(r.kind, SettingsKind::Value { text: "1920 x 1080px".into() });
        let r = row(&keyboard, SettingsControl::Shortcut { shortcut: Shortcut::Redo });
        assert_eq!(r.kind, SettingsKind::Keys { text: Some("\u{21E7}\u{2318}Z".into()), recording: false });
    }

    #[test]
    fn rows_change_their_settings_and_reset_puts_them_back() {
        let s = Session::new();
        let pref = |pref| SettingsControl::Pref { pref };
        s.settings_toggle(pref(Pref::FingerDrawing), false);
        s.settings_slider(pref(Pref::TouchSensitivity), 0.25);
        s.settings_segment(pref(Pref::TextDrag), 1);
        s.settings_choose(pref(Pref::EffectQuality), 3);
        s.settings_text(pref(Pref::DrawingLength), "4 frames".into());
        s.settings_text(pref(Pref::BackupInterval), "x".into());
        s.settings_colour(pref(Pref::BoneColour), 0x10203040);
        s.settings_slider(SettingsControl::Fill { control: FillControl::GapSize }, 0.5);
        let g = s.settings_page(SettingsTab::Gestures);
        assert_eq!(row(&g, pref(Pref::FingerDrawing)).kind, SettingsKind::Toggle { on: false });
        assert_eq!(
            row(&g, pref(Pref::TouchSensitivity)).kind,
            SettingsKind::Slider { position: 0.25, text: "25%".into() }
        );
        let general = s.settings_page(SettingsTab::General);
        assert_eq!(
            row(&general, pref(Pref::DrawingLength)).kind,
            SettingsKind::Field { text: "4".into(), number: true }
        );
        assert_eq!(row(&general, pref(Pref::EffectQuality)).kind, SettingsKind::Choice { value: "Ultra".into() });
        let b = s.settings_page(SettingsTab::Backup);
        assert_eq!(row(&b, pref(Pref::BackupInterval)).kind, SettingsKind::Field { text: "20".into(), number: true });
        let a = s.settings_page(SettingsTab::Appearance);
        assert_eq!(row(&a, pref(Pref::BoneColour)).kind, SettingsKind::Colour { rgb: 0x203040 });
        assert_eq!(s.fill_options().gap_size, 25);
        // a choice row's list
        let c = s.settings_choices(pref(Pref::EffectQuality));
        assert_eq!((c.items.len(), c.chosen), (4, Some(3)));
        let c = s.settings_choices(SettingsControl::Fill { control: FillControl::BlendMode });
        assert_eq!((c.items.len(), c.chosen), (4, Some(0)));
        // Reset on a tab puts back only that tab's settings
        s.set_settings_tab(SettingsTab::Gestures);
        s.settings_button(SettingsControl::Button { button: SettingsButton::Reset });
        let g = s.settings_page(SettingsTab::Gestures);
        assert_eq!(row(&g, pref(Pref::FingerDrawing)).kind, SettingsKind::Toggle { on: true });
        let general = s.settings_page(SettingsTab::General);
        assert_eq!(row(&general, pref(Pref::EffectQuality)).kind, SettingsKind::Choice { value: "Ultra".into() });
        s.set_fill_threshold(0.2);
        s.set_settings_tab(SettingsTab::Tools);
        s.settings_button(SettingsControl::Button { button: SettingsButton::Reset });
        assert_eq!(s.fill_options().gap_size, 40);
        assert_eq!((s.fill_options().threshold * 255.0).round(), 51.0);
    }

    #[test]
    fn the_video_decoding_memory_row_sets_what_the_decoder_holds() {
        let s = Session::new();
        let pref = SettingsControl::Pref { pref: Pref::VideoMemory };
        // the Import tab's last card before Reset: Low | Medium | High, on Medium
        let page = s.settings_page(SettingsTab::Import);
        let r = row(&page, pref);
        assert_eq!(r.label, "Video Decoding Memory Usage");
        assert_eq!(
            r.kind,
            SettingsKind::Segments { labels: vec!["Low".into(), "Medium".into(), "High".into()], chosen: 1 }
        );
        assert_eq!(page.cards[page.cards.len() - 2].groups[0].title.as_deref(), Some("Resources"));
        // Low: two movies open at most, 256 MB of pictures kept
        s.settings_segment(pref, 0);
        let (movies, bytes) = s.with(|st| st.media.deck.memory());
        assert_eq!((movies, bytes >> 20), (2, 256));
        s.settings_segment(pref, 2);
        assert_eq!(s.with(|st| st.media.deck.memory()).0, 8);
        // Reset: Medium again
        s.set_settings_tab(SettingsTab::Import);
        s.settings_button(SettingsControl::Button { button: SettingsButton::Reset });
        assert_eq!(s.with(|st| st.media.deck.memory()), (5, 512 << 20));
    }

    #[test]
    fn the_preferences_reach_the_editor() {
        let s = Session::with_canvas(200, 100, 12);
        s.set_viewport(200.0, 100.0, 1.0, 0.0, 0.0, 0.0, 0.0);
        s.fit();
        let pref = |pref| SettingsControl::Pref { pref };
        // flipping by the row or the menu shows on the other
        s.settings_toggle(pref(Pref::FlipCanvasX), true);
        s.flip_canvas(false);
        let general = s.settings_page(SettingsTab::General);
        assert_eq!(row(&general, pref(Pref::FlipCanvasX)).kind, SettingsKind::Toggle { on: true });
        assert_eq!(row(&general, pref(Pref::FlipCanvasY)).kind, SettingsKind::Toggle { on: true });
        // a new drawing takes the default length
        s.settings_text(pref(Pref::DrawingLength), "3".into());
        s.add_drawing();
        let tl = s.timeline();
        assert_eq!(tl.rows[0].cells.last().map(|c| c.length), Some(3));
        // the buttons step by drawings
        s.settings_segment(pref(Pref::StepButtons), 1);
        s.go_to_frame(1);
        s.next_frame();
        assert_eq!(s.timeline().frame, 2);
        s.settings_segment(pref(Pref::StepButtons), 0);
        s.next_frame();
        assert_eq!(s.timeline().frame, 3);
        // pausing goes back to where playback started
        s.settings_toggle(pref(Pref::ResetFrameOnPause), true);
        s.go_to_frame(1);
        s.play_pause();
        s.with(|st| st.editor.go_to_frame(2));
        s.play_pause();
        assert_eq!(s.timeline().frame, 1);
        // finger drawing off: a finger doesn't draw
        s.settings_toggle(pref(Pref::FingerDrawing), false);
        s.with(|st| assert!(!st.touches.settings.finger_drawing));
        s.tap_tool(Tool::Brush);
    }

    #[test]
    fn shortcuts_are_recorded_cleared_and_run_by_their_new_keys() {
        let s = Session::new();
        s.settings_record_keys(Shortcut::AddAnimationLayer);
        let page = s.settings_page(SettingsTab::Keyboard);
        let r = row(&page, SettingsControl::Shortcut { shortcut: Shortcut::AddAnimationLayer });
        assert_eq!(r.kind, SettingsKind::Keys { text: Some(WAITING_FOR_KEYS.into()), recording: true });
        assert_eq!(s.settings_recording(), Some(Shortcut::AddAnimationLayer));
        // the next key press becomes its keys and runs nothing
        assert_eq!(s.key("n".into(), false, false, true), None);
        assert_eq!(s.timeline().rows.len(), 1);
        assert_eq!(s.key("n".into(), false, false, true), Some(Shortcut::AddAnimationLayer));
        assert_eq!(s.timeline().rows.len(), 2);
        let page = s.settings_page(SettingsTab::Keyboard);
        let r = row(&page, SettingsControl::Shortcut { shortcut: Shortcut::AddAnimationLayer });
        assert_eq!(r.kind, SettingsKind::Keys { text: Some("\u{2325}N".into()), recording: false });
        s.settings_clear_keys(Shortcut::Undo);
        assert_eq!(s.key("z".into(), true, false, false), None);
        // Escape stops waiting
        s.settings_record_keys(Shortcut::Redo);
        assert_eq!(s.key("escape".into(), false, false, false), None);
        assert_eq!(s.key("z".into(), true, true, false), Some(Shortcut::Redo));
    }

    #[test]
    fn the_pressure_curve_page_adds_moves_and_deletes_points_and_is_kept() {
        let dir = std::env::temp_dir().join(format!("tooncraft-curve-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Session::new();
        s.set_settings_folder(dir.to_string_lossy().into_owned());
        let v = s.pressure_curve();
        assert_eq!((v.xs.clone(), v.ys.clone()), (vec![0.0, 1.0], vec![0.0, 1.0]));
        assert_eq!(v.line.len(), CURVE_SAMPLES);
        // a press away from the points adds one; on a point, takes it
        assert_eq!(s.pressure_curve_press(0.5, 0.2, 0.04), Some(1));
        assert_eq!(s.pressure_curve_press(0.51, 0.21, 0.04), Some(1));
        s.pressure_curve_move(1, 0.4, 0.3);
        assert!(s.pressure_curve_can_delete(1) && !s.pressure_curve_can_delete(0));
        let again = Session::new();
        again.set_settings_folder(dir.to_string_lossy().into_owned());
        let v = again.pressure_curve();
        assert_eq!(v.xs.len(), 3);
        assert!((v.xs[1] - 0.4).abs() < 1e-6 && (v.ys[1] - 0.3).abs() < 1e-6);
        assert!(again.pressure_curve_delete(1));
        assert!(!again.pressure_curve_delete(0));
        again.pressure_curve_press(0.5, 0.9, 0.04);
        again.pressure_curve_reset();
        assert_eq!(again.pressure_curve().xs.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_theme_row_switches_the_colours_at_once_and_is_kept() {
        let dir = std::env::temp_dir().join(format!("tooncraft-theme-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Session::with_canvas(200, 100, 12);
        s.set_settings_folder(dir.to_string_lossy().into_owned());
        assert!(!s.light_theme());
        assert_eq!(s.theme(), crate::chrome::DARK);
        let r = s.revision();
        s.settings_segment(SettingsControl::Pref { pref: Pref::Theme }, 1);
        // at once: the colours, the canvas's surround (drawn again) and the page's row
        assert!(s.light_theme());
        assert_eq!(s.theme(), crate::chrome::LIGHT);
        assert_eq!(s.edit(|e| e.surround()), 0xB4B4B4);
        assert_ne!(s.revision(), r);
        let page = s.settings_page(SettingsTab::Appearance);
        let theme = row(&page, SettingsControl::Pref { pref: Pref::Theme });
        assert!(matches!(&theme.kind, SettingsKind::Segments { chosen: 1, .. }), "{:?}", theme.kind);
        // kept for the next run
        let again = Session::new();
        again.set_settings_folder(dir.to_string_lossy().into_owned());
        assert!(again.light_theme());
        assert_eq!(again.edit(|e| e.surround()), 0xB4B4B4);
        again.settings_segment(SettingsControl::Pref { pref: Pref::Theme }, 0);
        assert_eq!((again.theme(), again.edit(|e| e.surround())), (crate::chrome::DARK, 0x141414));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn backups_keep_the_newest_copies_and_info_shows_the_project() {
        let root = std::env::temp_dir().join(format!("tooncraft-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("Walk.tsproj");
        std::fs::write(&file, b"project").unwrap();
        let folder = backup_folder(&root.join("settings"), &file);
        assert_eq!(folder, root.join("backups").join("Walk"));
        for t in [100, 200, 300] {
            write_backup(&file, &folder, t, 2).unwrap();
        }
        let mut names: Vec<String> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["1970-01-01 00.03.20.tsproj", "1970-01-01 00.05.00.tsproj"]);
        assert_eq!(date_text(1_763_000_000), "2025-11-13 02.13.20");
        assert_eq!(byte_text(0), "0 bytes");
        assert_eq!(byte_text(112_400), "112 KB");
        assert_eq!(byte_text(2_345_678), "2.3 MB");
        // a session not from a file can't back up
        let s = Session::new();
        assert!(s.backup_now().is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn convert_vector_groups_tells_how_many_became_vector_layers() {
        let s = Session::with_canvas(32, 32, 12);
        let button = SettingsControl::Button { button: SettingsButton::ConvertVectorGroups };
        let SettingsOutcome::Alert { message, .. } = s.settings_button(button) else { panic!("no alert") };
        assert_eq!(message, "No vector group could become a vector layer.");
        assert_eq!(converted_groups(1), "1 vector group became a vector layer.");
        assert_eq!(converted_groups(3), "3 vector groups became vector layers.");
    }

    #[test]
    fn the_thumbnail_shows_the_frame_set_in_info_and_is_kept_in_the_file() {
        let s = Session::with_canvas(32, 32, 12);
        let frame = SettingsControl::Info { value: InfoValue::ThumbnailFrame };
        assert_eq!(row(&s.settings_page(SettingsTab::Info), frame).kind, SettingsKind::Value { text: "1".into() });
        s.add_drawing();
        s.add_drawing();
        s.settings_button(SettingsControl::Button { button: SettingsButton::SetThumbnailFrame });
        assert_eq!(row(&s.settings_page(SettingsTab::Info), frame).kind, SettingsKind::Value { text: "3".into() });
        // one undo step
        assert!(s.undo());
        assert_eq!(row(&s.settings_page(SettingsTab::Info), frame).kind, SettingsKind::Value { text: "1".into() });
        assert!(s.redo());
        let bytes = s.project_file().unwrap();
        let again = Session::new();
        again.open_project_file(bytes).unwrap();
        assert_eq!(row(&again.settings_page(SettingsTab::Info), frame).kind, SettingsKind::Value { text: "3".into() });
        // changed in a project read from a file, its record follows
        again.go_to_frame(2);
        again.settings_button(SettingsControl::Button { button: SettingsButton::SetThumbnailFrame });
        let third = Session::new();
        third.open_project_file(again.project_file().unwrap()).unwrap();
        assert_eq!(row(&third.settings_page(SettingsTab::Info), frame).kind, SettingsKind::Value { text: "2".into() });
    }

    #[test]
    fn renaming_the_project_in_info_moves_its_file() {
        let root = std::env::temp_dir().join(format!("tooncraft-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let s = Session::with_canvas(32, 32, 12);
        let path = root.join("Old.tsproj");
        s.save_project(path.to_string_lossy().into_owned()).unwrap();
        s.open_project(path.to_string_lossy().into_owned()).unwrap();
        s.settings_text(SettingsControl::Info { value: InfoValue::Name }, "Bouncing Ball".into());
        assert_eq!(s.project_name(), "Bouncing Ball");
        let moved = root.join("Bouncing Ball.tsproj");
        assert_eq!(s.project_path(), Some(moved.to_string_lossy().into_owned()));
        assert!(moved.is_file() && !path.exists());
        let info = s.settings_page(SettingsTab::Info);
        assert_eq!(
            row(&info, SettingsControl::Info { value: InfoValue::Name }).kind,
            SettingsKind::Field { text: "Bouncing Ball".into(), number: false }
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
