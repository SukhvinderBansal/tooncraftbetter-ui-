//! The transform tool for the interfaces: the gizmo over the canvas, its menu, the top bar's
//! options (snapping, scaling mode, the flips) and the Properties panel's Transform card.

use crate::Session;
use crate::editor::{
    ScalingMode, TransformAction, TransformField, TransformGizmo, TransformMenu, TransformValues, transform as xf,
};
use crate::icons::Icon;

/// How the gizmo looks, for an interface that can't read the core's constants: sizes in interface
/// units, colours as `0xRRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct TransformLooks {
    pub handle: f32,
    pub handle_outer: u32,
    pub handle_ring: u32,
    pub handle_middle: u32,
    pub handle_middle_side: f32,
    pub handle_ring_width: f32,
    pub box_line: u32,
    pub box_line_width: f32,
    pub box_line_dimmed: f32,
    pub pivot_mark: f32,
    pub pivot_colour: u32,
    pub guide_colour: u32,
    pub guide_width: f32,
    pub angle_label_width: f32,
    pub angle_label_height: f32,
    pub angle_label_radius: f32,
    pub angle_label_fill: u32,
    pub angle_label_text: f32,
    pub angle_label_alpha: f32,
    pub angle_label_y: f32,
    pub path_dot: f32,
    pub path_dot_colour: u32,
    pub path_key: f32,
    pub option_width: f32,
    pub option_height: f32,
    pub option_on: u32,
    pub option_radius: f32,
}

#[uniffi::export]
pub fn transform_looks() -> TransformLooks {
    use crate::chrome;
    TransformLooks {
        handle: xf::HANDLE,
        handle_outer: xf::HANDLE_OUTER,
        handle_ring: xf::HANDLE_RING,
        handle_middle: xf::HANDLE_MIDDLE,
        handle_middle_side: xf::HANDLE_MIDDLE_SIDE,
        handle_ring_width: xf::HANDLE_RING_WIDTH,
        box_line: xf::BOX_LINE,
        box_line_width: xf::BOX_LINE_WIDTH,
        box_line_dimmed: xf::BOX_LINE_DIMMED,
        pivot_mark: xf::PIVOT_MARK,
        pivot_colour: xf::PIVOT_COLOUR,
        guide_colour: xf::GUIDE_COLOUR,
        guide_width: xf::GUIDE_WIDTH,
        angle_label_width: xf::ANGLE_LABEL_WIDTH,
        angle_label_height: xf::ANGLE_LABEL_HEIGHT,
        angle_label_radius: xf::ANGLE_LABEL_RADIUS,
        angle_label_fill: xf::ANGLE_LABEL_FILL,
        angle_label_text: xf::ANGLE_LABEL_TEXT,
        angle_label_alpha: xf::ANGLE_LABEL_ALPHA,
        angle_label_y: xf::ANGLE_LABEL_Y,
        path_dot: xf::PATH_DOT,
        path_dot_colour: xf::PATH_DOT_COLOUR,
        path_key: xf::PATH_KEY,
        option_width: chrome::OPTION_WIDTH,
        option_height: chrome::OPTION_HEIGHT,
        option_on: chrome::OPTION_ON,
        option_radius: chrome::OPTION_RADIUS,
    }
}

/// The scaling modes, in the drop-down's order.
#[uniffi::export]
pub fn scaling_modes() -> Vec<ScalingMode> {
    ScalingMode::ALL.to_vec()
}

#[uniffi::export]
pub fn scaling_mode_label(mode: ScalingMode) -> String {
    mode.label().to_owned()
}

/// Whether picking `mode` does anything yet (the others show greyed).
#[uniffi::export]
pub fn scaling_mode_available(mode: ScalingMode) -> bool {
    mode.available()
}

#[uniffi::export]
pub fn scaling_mode_icon(mode: ScalingMode) -> Icon {
    match mode {
        ScalingMode::Uniform => Icon::ScaleUniform,
        ScalingMode::Freeform => Icon::ScaleFreeform,
        ScalingMode::Perspective => Icon::ScalePerspective,
        ScalingMode::Warp => Icon::ScaleWarp,
    }
}

#[uniffi::export]
pub fn transform_action_icon(action: TransformAction) -> Icon {
    match action {
        TransformAction::TogglePivotEditing => Icon::Pivot,
        TransformAction::ResetTransform => Icon::ResetTransform,
        TransformAction::Duplicate => Icon::ActionDuplicate,
    }
}

/// The transform tool's options as the top bar shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct TransformOptions {
    pub snapping: bool,
    pub scaling: ScalingMode,
    pub pivot_editing: bool,
}

#[uniffi::export]
impl Session {
    /// What the transform tool shows over the canvas (none for another tool or an empty layer).
    pub fn transform_gizmo(&self) -> Option<TransformGizmo> {
        self.edit(|e| e.transform_gizmo())
    }

    /// The transform menu while a tap on the box has it open.
    pub fn transform_menu(&self) -> Option<TransformMenu> {
        self.edit(|e| e.transform_menu())
    }

    pub fn close_transform_menu(&self) {
        self.edit(|e| e.close_transform_menu());
    }

    /// Does what the menu's `action` says (pivot editing is kept with the settings).
    pub fn transform_action(&self, action: TransformAction) -> bool {
        self.with(|st| {
            let done = st.editor.transform_action(action);
            st.prefs.set(crate::settings::Pref::PivotEditing, f64::from(u8::from(st.editor.pivot_editing())));
            crate::settings_api::keep_settings(st);
            done
        })
    }

    pub fn transform_options(&self) -> TransformOptions {
        self.edit(|e| TransformOptions {
            snapping: e.transform_snapping(),
            scaling: e.scaling_mode(),
            pivot_editing: e.pivot_editing(),
        })
    }

    pub fn set_transform_snapping(&self, on: bool) {
        self.edit(|e| e.set_transform_snapping(on));
    }

    /// Picks how handles scale; false for a mode not made yet.
    pub fn set_scaling_mode(&self, mode: ScalingMode) -> bool {
        self.edit(|e| e.set_scaling_mode(mode))
    }

    /// Flips the selected layer across (or up and down) about its pivot. One undo step.
    pub fn flip_layer(&self, horizontally: bool) -> bool {
        self.edit(|e| e.flip_layer(horizontally))
    }

    /// The Transform card's values at the current frame (none on an empty frame).
    pub fn transform_values(&self) -> Option<TransformValues> {
        self.edit(|e| e.transform_values())
    }

    /// Sets a Transform card field (the turn in degrees). One undo step.
    pub fn set_transform_field(&self, field: TransformField, value: f32) -> bool {
        self.edit(|e| e.set_transform_field(field, value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_options_sit_where_the_bar_has_them() {
        // a 744-wide bar: snapping at 423, the mode at 489, the flips at 555 and 615
        assert_eq!(crate::chrome::transform_option_lefts(744.0), vec![423.0, 489.0, 555.0, 615.0]);
        assert_eq!(scaling_modes().len(), 4);
        assert!(scaling_mode_available(ScalingMode::Freeform) && !scaling_mode_available(ScalingMode::Warp));
    }
}
