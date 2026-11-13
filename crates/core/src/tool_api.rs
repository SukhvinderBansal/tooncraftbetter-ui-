//! What the interfaces ask of the tools' settings: the fill tool's (the top bar's Threshold and the
//! Fill section of the tool settings), kept between runs with the app's other core settings.

use std::path::PathBuf;

use tooncraft_engine::fill::{FillBlend, FillSettings, MAX_BLUR, MAX_EXPAND, MAX_GAP, VectorFillMode};

use crate::brush_editor::RowKind;

use crate::settings::AppSettings;
use crate::{Session, State};

/// How a fill's colour goes into the layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FillBlendMode {
    Automatic,
    InFront,
    Behind,
    Erase,
}

impl From<FillBlend> for FillBlendMode {
    fn from(b: FillBlend) -> FillBlendMode {
        match b {
            FillBlend::Automatic => FillBlendMode::Automatic,
            FillBlend::InFront => FillBlendMode::InFront,
            FillBlend::Behind => FillBlendMode::Behind,
            FillBlend::Erase => FillBlendMode::Erase,
        }
    }
}

impl From<FillBlendMode> for FillBlend {
    fn from(b: FillBlendMode) -> FillBlend {
        match b {
            FillBlendMode::Automatic => FillBlend::Automatic,
            FillBlendMode::InFront => FillBlend::InFront,
            FillBlendMode::Behind => FillBlend::Behind,
            FillBlendMode::Erase => FillBlend::Erase,
        }
    }
}

/// The fill tool's settings as the interfaces show them.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct FillOptions {
    /// The Threshold slider, 0..1 (out of 255).
    pub threshold: f32,
    /// Source: All Layers (else Selected Layer).
    pub all_layers: bool,
    /// Pixels, 0..20.
    pub expand: u32,
    pub blend: FillBlendMode,
    pub anti_aliasing: bool,
    /// Pixels, 0..20.
    pub blur: u32,
    pub smart_recolor: bool,
    pub close_gaps: bool,
    /// Pixels, 0..50.
    pub gap_size: u32,
}

impl From<FillSettings> for FillOptions {
    fn from(s: FillSettings) -> FillOptions {
        FillOptions {
            threshold: f32::from(s.threshold) / 255.0,
            all_layers: s.all_layers,
            expand: s.expand,
            blend: s.blend.into(),
            anti_aliasing: s.anti_aliasing,
            blur: s.blur,
            smart_recolor: s.smart_recolor,
            close_gaps: s.close_gaps,
            gap_size: s.gap_size,
        }
    }
}

impl FillOptions {
    /// The settings these give, the vector ones kept from `now`.
    fn settings(self, now: FillSettings) -> FillSettings {
        let t = if self.threshold.is_finite() { self.threshold.clamp(0.0, 1.0) } else { 90.0 / 255.0 };
        FillSettings {
            threshold: (t * 255.0).round() as u8,
            all_layers: self.all_layers,
            expand: self.expand,
            blend: self.blend.into(),
            anti_aliasing: self.anti_aliasing,
            blur: self.blur,
            smart_recolor: self.smart_recolor,
            close_gaps: self.close_gaps,
            gap_size: self.gap_size,
            ..now
        }
        .clamped()
    }
}

/// A row of the tool settings' Fill section.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FillControl {
    Source,
    Expand,
    BlendMode,
    AntiAliasing,
    Blur,
    SmartRecolor,
    CloseGaps,
    GapSize,
    VectorFillMode,
    MergeShapes,
}

/// One row: what it sets, its label and its control with the value shown.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SettingsRow {
    pub control: FillControl,
    pub label: String,
    pub kind: RowKind,
}

/// A titled run of rows (the Fill section's parts are divided by lines).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SettingsSection {
    pub title: String,
    pub rows: Vec<SettingsRow>,
}

/// A choice row's list and the chosen item.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct FillChoices {
    pub items: Vec<String>,
    pub chosen: Option<u32>,
}

/// The Fill section's parts and rows for settings `f`.
fn fill_sections(f: &FillSettings) -> Vec<SettingsSection> {
    let row = |control, label: &str, kind| SettingsRow { control, label: label.to_owned(), kind };
    let px = |v: u32, most: u32| RowKind::Slider { position: v as f32 / most as f32, text: format!("{v}px") };
    vec![
        SettingsSection {
            title: "Fill".into(),
            rows: vec![row(
                FillControl::Source,
                "Source",
                RowKind::Segments {
                    labels: vec!["Selected Layer".into(), "All Layers".into()],
                    chosen: u32::from(f.all_layers),
                },
            )],
        },
        SettingsSection {
            title: "Pixel Fill".into(),
            rows: vec![
                row(FillControl::Expand, "Expand", px(f.expand, MAX_EXPAND)),
                row(FillControl::BlendMode, "Blend Mode", RowKind::Choice { value: f.blend.label().into() }),
                row(FillControl::AntiAliasing, "Anti-Aliasing", RowKind::Toggle { on: f.anti_aliasing }),
                row(FillControl::Blur, "Blur", px(f.blur, MAX_BLUR)),
                row(FillControl::SmartRecolor, "Smart Recolor", RowKind::Toggle { on: f.smart_recolor }),
                row(FillControl::CloseGaps, "Close Gaps", RowKind::Toggle { on: f.close_gaps }),
                row(FillControl::GapSize, "Gap Size", px(f.gap_size, MAX_GAP)),
            ],
        },
        SettingsSection {
            title: "Vector Fill".into(),
            rows: vec![
                row(
                    FillControl::VectorFillMode,
                    "Vector Fill Mode",
                    RowKind::Choice { value: f.vector_mode.label().into() },
                ),
                row(
                    FillControl::MergeShapes,
                    "Merge New Shapes If Possible",
                    RowKind::Toggle { on: f.merge_vector_shapes },
                ),
            ],
        },
    ]
}

impl Session {
    /// Changes the fill settings by `f` and keeps them.
    fn change_fill(&self, f: impl FnOnce(&mut FillSettings)) {
        self.with(|st| {
            let mut s = st.editor.fill_settings();
            f(&mut s);
            st.editor.set_fill_settings(s);
            keep_settings(st);
        });
    }
}

/// Keeps the settings in the settings folder, if there is one and they changed.
pub(crate) fn keep_settings(st: &mut State) {
    if !st.editor.take_settings_changed() {
        return;
    }
    let Some(dir) = st.settings_dir.clone() else { return };
    let s = AppSettings { fill: st.editor.fill_settings(), split_drawings: st.editor.split_drawings() };
    if let Err(e) = s.save(&dir) {
        log::warn!("keeping the settings in {}: {e}", dir.display());
    }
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
            st.editor.set_split_drawings(kept.split_drawings);
            st.editor.take_settings_changed();
            st.settings_dir = Some(dir);
        });
    }

    pub fn fill_options(&self) -> FillOptions {
        self.edit(|e| e.fill_settings().into())
    }

    pub fn set_fill_options(&self, options: FillOptions) {
        self.with(|st| {
            let now = st.editor.fill_settings();
            st.editor.set_fill_settings(options.settings(now));
            keep_settings(st);
        });
    }

    /// The fill tool's settings as the tool settings' Fill section lists them.
    pub fn fill_settings_sections(&self) -> Vec<SettingsSection> {
        self.edit(|e| fill_sections(&e.fill_settings()))
    }

    /// A slider row of the Fill section moved to `position` (0..1 along its track).
    pub fn set_fill_slider(&self, control: FillControl, position: f32) {
        if !position.is_finite() {
            return;
        }
        self.change_fill(|f| {
            let at = |most: u32| (position.clamp(0.0, 1.0) * most as f32).round() as u32;
            match control {
                FillControl::Expand => f.expand = at(MAX_EXPAND),
                FillControl::Blur => f.blur = at(MAX_BLUR),
                FillControl::GapSize => f.gap_size = at(MAX_GAP),
                _ => {}
            }
        });
    }

    pub fn set_fill_toggle(&self, control: FillControl, on: bool) {
        self.change_fill(|f| match control {
            FillControl::AntiAliasing => f.anti_aliasing = on,
            FillControl::SmartRecolor => f.smart_recolor = on,
            FillControl::CloseGaps => f.close_gaps = on,
            FillControl::MergeShapes => f.merge_vector_shapes = on,
            _ => {}
        });
    }

    pub fn set_fill_segment(&self, control: FillControl, index: u32) {
        if control == FillControl::Source {
            self.change_fill(|f| f.all_layers = index == 1);
        }
    }

    /// The list a choice row opens, and the chosen item.
    pub fn fill_choices(&self, control: FillControl) -> FillChoices {
        let f = self.edit(|e| e.fill_settings());
        match control {
            FillControl::BlendMode => FillChoices {
                items: FillBlend::ALL.iter().map(|b| b.label().to_owned()).collect(),
                chosen: FillBlend::ALL.iter().position(|b| *b == f.blend).map(|i| i as u32),
            },
            FillControl::VectorFillMode => FillChoices {
                items: VectorFillMode::ALL.iter().map(|m| m.label().to_owned()).collect(),
                chosen: VectorFillMode::ALL.iter().position(|m| *m == f.vector_mode).map(|i| i as u32),
            },
            _ => FillChoices { items: Vec::new(), chosen: None },
        }
    }

    /// Item `index` of a choice row's list was picked.
    pub fn choose_fill(&self, control: FillControl, index: u32) {
        self.change_fill(|f| match control {
            FillControl::BlendMode => {
                if let Some(b) = FillBlend::ALL.get(index as usize) {
                    f.blend = *b;
                }
            }
            FillControl::VectorFillMode => {
                if let Some(m) = VectorFillMode::ALL.get(index as usize) {
                    f.vector_mode = *m;
                }
            }
            _ => {}
        });
    }

    /// The top bar's Threshold slider moved to `slider` (0..1).
    pub fn set_fill_threshold(&self, slider: f32) {
        self.with(|st| {
            st.editor.set_fill_threshold(slider);
            keep_settings(st);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Phase, PointerEvent, PointerKind, Tool};

    fn tap(s: &Session, x: f32, y: f32) {
        for phase in [Phase::Down, Phase::Up] {
            s.pointer(PointerEvent {
                id: 1,
                phase,
                kind: PointerKind::Pen,
                x,
                y,
                pressure: 1.0,
                radius: 0.0,
                tilt: 0.0,
                orientation: 0.0,
                time: 0.0,
            });
        }
    }

    #[test]
    fn the_fill_settings_start_at_their_defaults_and_are_kept_between_runs() {
        let dir = std::env::temp_dir().join(format!("tooncraft-tool-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Session::new();
        s.set_settings_folder(dir.to_string_lossy().into_owned());
        let o = s.fill_options();
        assert_eq!((o.threshold * 255.0).round(), 90.0);
        assert_eq!((o.blend, o.gap_size, o.anti_aliasing, o.smart_recolor), (FillBlendMode::Automatic, 40, true, true));
        s.set_fill_threshold(0.5);
        s.set_fill_options(FillOptions { close_gaps: true, expand: 99, ..s.fill_options() });
        let again = Session::new();
        again.set_settings_folder(dir.to_string_lossy().into_owned());
        let o = again.fill_options();
        assert_eq!(((o.threshold * 255.0).round(), o.close_gaps, o.expand), (128.0, true, 20));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_fill_section_lists_its_rows_and_sets_them() {
        let s = Session::new();
        let sections = s.fill_settings_sections();
        let titles: Vec<&str> = sections.iter().map(|x| x.title.as_str()).collect();
        assert_eq!(titles, ["Fill", "Pixel Fill", "Vector Fill"]);
        assert_eq!(sections[1].rows.len(), 7);
        assert_eq!(sections[1].rows[6].kind, RowKind::Slider { position: 0.8, text: "40px".into() });
        s.set_fill_slider(FillControl::Expand, 0.5);
        s.set_fill_toggle(FillControl::CloseGaps, true);
        s.set_fill_segment(FillControl::Source, 1);
        s.choose_fill(FillControl::BlendMode, 2);
        assert_eq!(s.fill_choices(FillControl::BlendMode).chosen, Some(2));
        let o = s.fill_options();
        assert_eq!((o.expand, o.close_gaps, o.all_layers, o.blend), (10, true, true, FillBlendMode::Behind));
        s.choose_fill(FillControl::VectorFillMode, 9);
        assert_eq!(s.fill_choices(FillControl::VectorFillMode).chosen, Some(0));
    }

    #[test]
    fn a_tap_with_the_fill_tool_fills_and_undoes_in_one_step() {
        let s = Session::with_canvas(200, 100, 12);
        s.set_viewport(200.0, 100.0, 1.0, 0.0, 0.0, 0.0, 0.0);
        s.fit();
        s.tap_tool(Tool::Fill);
        assert!(!s.tool_state().can_undo);
        tap(&s, 100.0, 50.0);
        assert!(s.tool_state().can_undo);
        assert!(!s.timeline().rows[0].cells[0].clear);
        assert!(s.undo());
        assert!(s.timeline().rows[0].cells[0].clear);
        assert!(!s.tool_state().can_undo);
    }
}
