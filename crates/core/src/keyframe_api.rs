//! Keyframes for the interfaces: keyframe mode's property rows, picking rows and keys, Add and
//! Delete Keyframe, and the easing popover's curve with its settings and graph.

use tooncraft_engine::easing::{EaseKind, EaseMode, Easing, MOST_BACK_INTENSITY, MOST_LOOPED, MOST_STEP, PRESETS};

use crate::Session;
use crate::editor::KeyRowInfo;

/// What Migrate Legacy Keyframes' alert says.
pub const MIGRATE_MESSAGE: &str = "This layer's path keys are kept in an older form. Make them keys of each \
    of its points? Points its keyed paths add or leave out are let go, so the layer can look different \
    between its keys.";

/// How many points the easing popover's graph is drawn through.
pub const CURVE_POINTS: usize = 101;

/// The picked key's easing, as the popover shows it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct EasingView {
    /// Its kind and mode, as indexes into [`easing_kinds`] and [`easing_modes`].
    pub kind: u32,
    pub mode: u32,
    pub has_mode: bool,
    pub has_intensity: bool,
    pub has_graph: bool,
    pub is_bounce: bool,
    pub is_loop: bool,
    pub is_custom: bool,
    pub intensity: f32,
    pub most_intensity: f32,
    pub bounciness: f32,
    pub first_bounce: f32,
    pub looped: u32,
    pub most_looped: u32,
    pub step: u32,
    pub most_step: u32,
    /// The custom curve's control points: x1, y1, x2, y2.
    pub controls: Vec<f32>,
    /// The curve: its value at evenly spaced times from 0 to 1.
    pub curve: Vec<f32>,
}

/// One of the easing popover's sliders.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum EasingSetting {
    Intensity,
    Bounciness,
    FirstBounce,
    PreviousKeyframes,
    Step,
}

/// The easing kinds in the popover's list.
#[uniffi::export]
pub fn easing_kinds() -> Vec<String> {
    EaseKind::ALL.iter().map(|k| k.label().to_owned()).collect()
}

/// The easing modes in the popover's segments.
#[uniffi::export]
pub fn easing_modes() -> Vec<String> {
    EaseMode::ALL.iter().map(|m| m.label().to_owned()).collect()
}

/// The custom curve's presets.
#[uniffi::export]
pub fn easing_presets() -> Vec<String> {
    PRESETS.iter().map(|(name, _)| (*name).to_owned()).collect()
}

fn view(e: &Easing) -> EasingView {
    let index = |i: Option<usize>| u32::try_from(i.unwrap_or(0)).unwrap_or(0);
    EasingView {
        kind: index(EaseKind::ALL.iter().position(|k| *k == e.kind)),
        mode: index(EaseMode::ALL.iter().position(|m| *m == e.mode)),
        has_mode: e.kind.has_mode(),
        has_intensity: e.kind.has_intensity(),
        has_graph: e.kind.has_graph(),
        is_bounce: e.kind == EaseKind::Bounce,
        is_loop: e.kind == EaseKind::Loop,
        is_custom: e.kind == EaseKind::Custom,
        intensity: e.intensity,
        most_intensity: if e.kind == EaseKind::Back { MOST_BACK_INTENSITY } else { 1.0 },
        bounciness: e.bounciness,
        first_bounce: e.first_bounce,
        looped: e.looped,
        most_looped: MOST_LOOPED,
        step: e.step,
        most_step: MOST_STEP,
        controls: e.controls.iter().flatten().copied().collect(),
        curve: (0..CURVE_POINTS).map(|i| e.ease(i as f32 / (CURVE_POINTS - 1) as f32)).collect(),
    }
}

#[uniffi::export]
impl Session {
    /// Keyframe mode's property rows for the selected layer (none on an empty frame).
    pub fn key_rows(&self) -> Vec<KeyRowInfo> {
        self.edit(|e| e.key_rows())
    }

    /// How many lines keyframe mode's rows take, their headers counted.
    pub fn key_lines(&self) -> u32 {
        self.edit(|e| e.key_lines())
    }

    /// Picks property row `row`, or none.
    pub fn pick_key_row(&self, row: Option<u32>) {
        self.edit(|e| e.pick_key_row(row.map(|r| r as usize)));
    }

    /// A tap on property row `row`: picks it; true when it was picked already (its menu opens).
    pub fn tap_key_row(&self, row: u32) -> bool {
        self.edit(|e| e.tap_key_row(row as usize))
    }

    /// A press goes down on property row `row`'s label at (`x`, `y`) (interface units): a tap or a
    /// swipe, told by its moves and its release. False when there is no such row.
    pub fn key_label_press(&self, row: u32, x: f32, y: f32) -> bool {
        self.edit(|e| e.key_label_press(row as usize, tooncraft_engine::geom::Vec2::new(x, y)))
    }

    /// The label's press moves to (`x`, `y`) at time `now` (seconds).
    pub fn key_label_move(&self, x: f32, y: f32, now: f64) {
        self.edit(|e| e.key_label_move(tooncraft_engine::geom::Vec2::new(x, y), now));
    }

    /// The label's press is let go at time `now`: a tap picks the row (its menu due when it was
    /// picked already), a swipe to the right puts it into the selected rows or takes it out.
    pub fn key_label_release(&self, now: f64) -> crate::editor::KeyLabelRelease {
        self.edit(|e| e.key_label_release(now))
    }

    /// The system took the label's press: nothing happens, a swiped label goes back.
    pub fn key_label_cancel(&self, now: f64) {
        self.edit(|e| e.key_label_cancel(now));
    }

    /// Whether a label's press is being followed (its moves and release are wanted).
    pub fn key_label_pressed(&self) -> bool {
        self.edit(|e| e.key_label_pressed())
    }

    /// The label shown moved right at time `now` by a swipe, or going back after one.
    pub fn key_label_slide(&self, now: f64) -> Option<crate::editor::KeyLabelSlide> {
        self.edit(|e| e.key_label_slide(now))
    }

    /// A tap on the header over property row `row`: it and the rows under it selected; true when
    /// it was selected already (its menu opens).
    pub fn tap_key_header(&self, row: u32) -> bool {
        self.edit(|e| e.tap_key_header(row as usize))
    }

    /// A press goes down on the header over property row `row` at (`x`, `y`): a tap or a swipe,
    /// told by the label's moves and release as a row's press is. False when the row has no header.
    pub fn key_header_press(&self, row: u32, x: f32, y: f32) -> bool {
        self.edit(|e| e.key_header_press(row as usize, tooncraft_engine::geom::Vec2::new(x, y)))
    }

    /// The "×" of property row `row`: the row hidden (until Show All Properties).
    pub fn hide_key_row(&self, row: u32) -> bool {
        self.edit(|e| e.hide_key_row(row as usize))
    }

    /// Show All Properties: every property row hidden under the selected row shown again.
    pub fn show_all_key_rows(&self) -> bool {
        self.edit(|e| e.show_all_key_rows())
    }

    /// The curves button: true when the easing popover opens; else, with a row selected, the alert
    /// saying no keyframe is selected comes up ([`Session::curves_alert`]).
    pub fn open_curves(&self) -> bool {
        self.edit(|e| e.open_curves())
    }

    /// The curves button's alert while it is up: its title (one button, OK).
    pub fn curves_alert(&self) -> Option<String> {
        self.edit(|e| e.curves_alert().map(str::to_owned))
    }

    /// The curves button's alert's OK.
    pub fn dismiss_curves_alert(&self) {
        self.edit(|e| e.dismiss_curves_alert());
    }

    /// Migrate Legacy Keyframes' alert while it is up: its title, message ([`MIGRATE_MESSAGE`]) and
    /// the button going ahead (beside Cancel).
    pub fn migrate_prompt(&self) -> Option<crate::brush_api::Confirm> {
        self.edit(|e| {
            e.migrate_prompt().then(|| crate::brush_api::Confirm {
                title: "Migrate Legacy Keyframes".to_owned(),
                message: MIGRATE_MESSAGE.to_owned(),
                confirm: "Migrate".to_owned(),
            })
        })
    }

    /// The alert's answer: migrate (one undo step) or leave the keys as they are.
    pub fn answer_migrate_prompt(&self, go: bool) -> bool {
        self.edit(|e| e.answer_migrate_prompt(go))
    }

    /// What the picked property row's menu offers, in its groups.
    pub fn key_row_menu(&self) -> Vec<Vec<crate::editor::KeyRowAction>> {
        self.edit(|e| e.key_row_menu())
    }

    /// Runs the picked property row's menu action.
    pub fn key_row_action(&self, action: crate::editor::KeyRowAction) -> bool {
        self.edit(|e| e.key_row_action(action))
    }

    /// Selects the key of row `row` on frame `frame` alone.
    pub fn pick_key(&self, row: u32, frame: u32) -> bool {
        self.edit(|e| e.pick_key(row as usize, frame))
    }

    /// What the key menu offers (after a tap on a selected key, or on a selected row's empty
    /// frame), in its groups.
    pub fn key_menu(&self) -> Vec<Vec<crate::editor::KeyMenuAction>> {
        self.edit(|e| e.key_menu())
    }

    /// Runs the key menu's action.
    pub fn key_menu_action(&self, action: crate::editor::KeyMenuAction) -> bool {
        self.edit(|e| e.key_menu_action(action))
    }

    /// Whether a property row is selected: the curves button, Add Keyframe and Delete Keyframe
    /// show.
    pub fn key_picked(&self) -> bool {
        self.edit(|e| e.key_picked())
    }

    pub fn add_keyframe(&self) -> bool {
        self.edit(|e| e.add_keyframe())
    }

    pub fn delete_keyframe(&self) -> bool {
        self.edit(|e| e.delete_keyframe())
    }

    /// Moves the selected keys together, the first of them to frame `to`.
    pub fn move_picked_key(&self, to: u32) -> bool {
        self.edit(|e| e.move_picked_key(to))
    }

    /// The selected keys' easing (the first's), for the popover.
    pub fn easing(&self) -> Option<EasingView> {
        self.edit(|e| e.picked_easing()).map(|e| view(&e))
    }

    /// The picked key takes easing kind `index` with its defaults (the mode kept where the new
    /// kind has one).
    pub fn set_easing_kind(&self, index: u32) {
        self.edit(|e| {
            let Some(&kind) = EaseKind::ALL.get(index as usize) else { return };
            let Some(was) = e.picked_easing() else { return };
            if was.kind == kind {
                return;
            }
            let mut next = Easing::new(kind);
            if kind.has_mode() {
                next.mode = was.mode;
            }
            next.step = was.step;
            e.set_picked_easing(next);
        });
    }

    /// The picked key's easing mode, by index into [`easing_modes`].
    pub fn set_easing_mode(&self, index: u32) {
        self.edit(|e| {
            let (Some(&mode), Some(mut next)) = (EaseMode::ALL.get(index as usize), e.picked_easing()) else { return };
            next.mode = mode;
            e.set_picked_easing(next);
        });
    }

    /// One of the popover's sliders moved to `value` (counts are rounded).
    pub fn set_easing_setting(&self, setting: EasingSetting, value: f32) {
        self.edit(|e| {
            let Some(mut next) = e.picked_easing() else { return };
            if !value.is_finite() {
                return;
            }
            let count = |most: u32| (value.round().max(1.0) as u32).min(most);
            match setting {
                EasingSetting::Intensity => {
                    let most = if next.kind == EaseKind::Back { MOST_BACK_INTENSITY } else { 1.0 };
                    next.intensity = value.clamp(0.0, most);
                }
                EasingSetting::Bounciness => next.bounciness = value.clamp(0.0, 1.0),
                EasingSetting::FirstBounce => next.first_bounce = value.clamp(0.0, 1.0),
                EasingSetting::PreviousKeyframes => next.looped = count(MOST_LOOPED),
                EasingSetting::Step => next.step = count(MOST_STEP),
            }
            e.set_picked_easing(next);
        });
    }

    /// The custom curve's control points (x kept within 0..1; y within 0..1 unless `overshoot`,
    /// then -0.5..1.5).
    pub fn set_easing_controls(&self, x1: f32, y1: f32, x2: f32, y2: f32, overshoot: bool) {
        self.edit(|e| {
            let Some(mut next) = e.picked_easing() else { return };
            let (lo, hi) = if overshoot { (-0.5, 1.5) } else { (0.0, 1.0) };
            let x = |v: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
            let y = |v: f32| if v.is_finite() { v.clamp(lo, hi) } else { 0.0 };
            next.controls = [[x(x1), y(y1)], [x(x2), y(y2)]];
            e.set_picked_easing(next);
        });
    }

    /// The custom curve takes preset `index`'s control points.
    pub fn set_easing_preset(&self, index: u32) {
        self.edit(|e| {
            let (Some((_, controls)), Some(mut next)) = (PRESETS.get(index as usize), e.picked_easing()) else {
                return;
            };
            next.controls = *controls;
            e.set_picked_easing(next);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_popovers_lists_and_view_come_from_the_curve() {
        assert_eq!(easing_kinds().len(), 14);
        assert_eq!(easing_kinds()[13], "Custom");
        assert_eq!(easing_modes(), ["Ease In", "Ease In Out", "Ease Out"]);
        assert_eq!(easing_presets().len(), 4);
        let v = view(&Easing::new(EaseKind::Back));
        assert_eq!((v.kind, v.mode, v.most_intensity), (10, 1, MOST_BACK_INTENSITY));
        assert_eq!(v.curve.len(), CURVE_POINTS);
        assert!(v.curve.iter().any(|y| *y < 0.0));
        let l = view(&Easing::new(EaseKind::Loop));
        assert!(l.is_loop && !l.has_graph && !l.has_mode);
    }
}
