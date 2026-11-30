//! What the interfaces ask of the colour picker: its page, the wheel, the Values sliders, the
//! palettes and their menu, and keeping the palettes, the recent colours and the page in the
//! palette folder.

use std::path::PathBuf;

use tooncraft_engine::colour::Rgba;
use tooncraft_engine::palette::{self, Swatch};

use crate::colours::{self, ColourTab, ValueChange, ValueKind, ValueSlider, Wheel, WheelLayout, WheelPart};
use crate::editor::gradients::{GradientStopView, stop_views};
use crate::palettes::{self, PaletteAction, PaletteError, PaletteLibrary};
use crate::{Phase, Session, State, Tool};

/// The colour picker's own state: the palettes, the page shown, the wheel's part held, and where
/// it is all kept.
#[derive(Debug)]
pub(crate) struct Picker {
    pub(crate) palettes: PaletteLibrary,
    pub(crate) tab: ColourTab,
    wheel: Option<WheelPart>,
    dir: Option<PathBuf>,
    /// The recent colours as last kept.
    kept_recent: Vec<Swatch>,
}

impl Default for Picker {
    fn default() -> Self {
        Picker {
            palettes: PaletteLibrary::default(),
            tab: ColourTab::Classic,
            wheel: None,
            dir: None,
            kept_recent: Vec::new(),
        }
    }
}

/// A palette as the picker shows it: its name, its slots (`0xRRGGBB` or empty; a gradient's first
/// colour) and beside them each slot's gradient stops (none for a colour or an empty slot; drawn
/// evenly spaced from the cell's top left corner to its bottom right).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PaletteView {
    pub name: String,
    pub slots: Vec<Option<u32>>,
    pub stops: Vec<Vec<GradientStopView>>,
    pub current: bool,
}

/// The picker's page, the colour as the hexadecimal field writes it, and the current palette.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ColourPickerView {
    pub tab: ColourTab,
    pub hex: String,
    pub palette: PaletteView,
    pub current_palette: u32,
}

fn palette_view(p: &palette::Palette, current: bool) -> PaletteView {
    let mut slots = p.slot_colours();
    slots.resize(palette::CAPACITY.max(slots.len()), None);
    let mut stops: Vec<Vec<GradientStopView>> = p.slot_stops().iter().map(|s| stop_views(s)).collect();
    stops.resize(slots.len(), Vec::new());
    PaletteView { name: p.name.clone(), slots, stops, current }
}

fn index(i: u32) -> usize {
    usize::try_from(i).unwrap_or(usize::MAX)
}

/// Keeps the recent colours in the palette folder, if they changed since they were last kept.
pub(crate) fn keep_recent(st: &mut State) {
    let now = st.editor.recent_kept().to_vec();
    if now == st.picker.kept_recent {
        return;
    }
    if let Some(dir) = &st.picker.dir
        && let Err(e) = palettes::save_recent(dir, st.editor.recent_kept())
    {
        log::warn!("keeping the recent colours in {}: {e}", dir.display());
    }
    st.picker.kept_recent = now;
}

/// Keeps palette `i` and the library file.
fn keep_palette(st: &State, i: usize) {
    let Some(dir) = &st.picker.dir else { return };
    let kept = st
        .picker
        .palettes
        .palettes
        .get(i)
        .map_or(Ok(()), |p| palettes::save_palette(dir, p))
        .and_then(|()| palettes::save_library(dir, &st.picker.palettes));
    if let Err(e) = kept {
        log::warn!("keeping the palettes in {}: {e}", dir.display());
    }
}

fn keep_library(st: &State) {
    let Some(dir) = &st.picker.dir else { return };
    if let Err(e) = palettes::save_library(dir, &st.picker.palettes) {
        log::warn!("keeping the palettes in {}: {e}", dir.display());
    }
}

#[uniffi::export]
impl Session {
    /// Reads the palettes, the recent colours and the picker's last page kept in `path` (a
    /// folder, made when first kept) and keeps them there from now on.
    pub fn set_palette_folder(&self, path: String) {
        let dir = PathBuf::from(path);
        let first = !dir.join(palettes::LIBRARY_FILE).exists();
        let kept = palettes::load(&dir);
        self.with(|st| {
            if let Some(recent) = kept.recent {
                st.editor.set_recent(recent);
            }
            st.picker.palettes = kept.library;
            st.picker.tab = kept.tab.unwrap_or(ColourTab::Classic);
            st.picker.kept_recent = st.editor.recent_kept().to_vec();
            if first && let Err(e) = palettes::save_all(&dir, &st.picker.palettes) {
                log::warn!("keeping the palettes in {}: {e}", dir.display());
            }
            st.picker.dir = Some(dir);
        });
    }

    pub fn colour_picker(&self) -> ColourPickerView {
        self.with(|st| {
            let lib = &st.picker.palettes;
            let current = lib.current_index();
            ColourPickerView {
                tab: st.picker.tab,
                hex: palette::hex_text(st.editor.colour().rgb_hex()),
                palette: lib.current().map_or_else(
                    || PaletteView {
                        name: String::new(),
                        slots: vec![None; palette::CAPACITY],
                        stops: vec![Vec::new(); palette::CAPACITY],
                        current: true,
                    },
                    |p| palette_view(p, true),
                ),
                current_palette: u32::try_from(current).unwrap_or(0),
            }
        })
    }

    /// A tab of the picker's bar: its page, or for Pick the pipette (the page stays). Returns
    /// whether the pipette was taken up.
    pub fn select_colour_tab(&self, tab: ColourTab) -> bool {
        self.with(|st| {
            if tab == ColourTab::Pick {
                if st.editor.tool() != Tool::Pipette {
                    st.editor.tap_tool(Tool::Pipette);
                }
                return true;
            }
            if st.picker.tab != tab {
                st.picker.tab = tab;
                if let Some(dir) = &st.picker.dir
                    && let Err(e) = palettes::save_tab(dir, tab)
                {
                    log::warn!("keeping the picker's page: {e}");
                }
            }
            false
        })
    }

    // ---- the wheel ----

    /// The wheel for the colour in a box `side` square.
    pub fn wheel_layout(&self, side: f32) -> WheelLayout {
        self.edit(|e| {
            let (h, s, v) = e.colour_hsv();
            Wheel { side: side.max(1.0) }.layout(h, s, v)
        })
    }

    /// A touch on the wheel (a box `side` square, (`x`, `y`) from its top left): going down on the
    /// ring's band turns the hue to the touch's angle, anywhere else (and on the triangle's knob)
    /// moves the colour in the triangle; it keeps moving that part until it lifts.
    pub fn wheel_touch(&self, phase: Phase, x: f32, y: f32, side: f32) {
        self.with(|st| {
            let wheel = Wheel { side: side.max(1.0) };
            let (h, s, v) = st.editor.colour_hsv();
            if phase == Phase::Down {
                st.picker.wheel = Some(wheel.part_at(x, y, wheel.point(s, v)));
            }
            let Some(part) = st.picker.wheel else { return };
            match part {
                WheelPart::Ring => {
                    if let Some(hue) = wheel.hue_at(x, y) {
                        st.editor.set_colour_hsv(hue, s, v);
                    }
                }
                WheelPart::Triangle => {
                    if let Some((s, v)) = wheel.saturation_brightness_at(x, y) {
                        st.editor.set_colour_hsv(h, s, v);
                    }
                }
            }
            if matches!(phase, Phase::Up | Phase::Cancel) {
                st.picker.wheel = None;
            }
        });
    }

    // ---- Values ----

    /// The Values tab's six sliders for the colour.
    pub fn colour_values(&self) -> Vec<ValueSlider> {
        self.edit(|e| {
            let (h, s, v) = e.colour_hsv();
            colours::value_sliders(e.colour().rgb_hex(), h, s, v)
        })
    }

    /// Slider `kind` moved to `position` (0..1 along it).
    pub fn set_colour_value(&self, kind: ValueKind, position: f32) {
        self.edit(|e| {
            let (h, s, v) = e.colour_hsv();
            match colours::value_change(kind, position, e.colour().rgb_hex(), h, s, v) {
                Some(ValueChange::Rgb(rgb)) => e.set_colour(Rgba::from_rgb_hex(rgb)),
                Some(ValueChange::Hsv(h, s, v)) => e.set_colour_hsv(h, s, v),
                None => {}
            }
        });
    }

    /// The hexadecimal field committed (Return): `#RRGGBB` (or without the `#`, or `#RGB`) sets
    /// the colour; anything else leaves it. Returns whether it was a colour.
    pub fn set_colour_hex(&self, text: String) -> bool {
        let Some(rgb) = palette::parse_hex(&text) else { return false };
        self.edit(|e| e.set_colour(Rgba::from_rgb_hex(rgb)));
        true
    }

    // ---- palettes ----

    /// The palettes, in order.
    pub fn palettes(&self) -> Vec<PaletteView> {
        self.with(|st| {
            let lib = &st.picker.palettes;
            let current = lib.current_index();
            lib.palettes.iter().enumerate().map(|(i, p)| palette_view(p, i == current)).collect()
        })
    }

    /// A tap on slot `slot` of palette `palette`: a colour there becomes the colour, a gradient
    /// goes to a path layer's stroke or fill (else its first colour becomes the colour); an empty
    /// slot takes what the picker shows (a gradient's stops while it shows one).
    pub fn tap_palette_slot(&self, palette: u32, slot: u32) {
        self.with(|st| {
            let (i, k) = (index(palette), index(slot));
            let value = st.editor.picker_value();
            let Some(p) = st.picker.palettes.get_mut(i) else { return };
            match p.swatch(k).cloned() {
                Some(s) => st.editor.take_swatch(&s),
                None => {
                    if p.put(k, value) {
                        keep_palette(st, i);
                    }
                }
            }
        });
    }

    /// A tap on recent colour `index` (newest first): taken as a palette's slot is; the recent
    /// colours are never changed by hand.
    pub fn tap_recent_colour(&self, index: u32) {
        self.with(|st| {
            if let Some(s) = st.editor.recent().get(index as usize).cloned() {
                st.editor.take_swatch(&s);
            }
        });
    }

    /// Puts what the picker shows (a colour or a gradient's stops) in slot `slot` of palette
    /// `palette`.
    pub fn set_palette_slot(&self, palette: u32, slot: u32) {
        self.with(|st| {
            let (i, k) = (index(palette), index(slot));
            let value = st.editor.picker_value();
            if st.picker.palettes.get_mut(i).is_some_and(|p| p.put(k, value)) {
                keep_palette(st, i);
            }
        });
    }

    /// A colour dragged from slot `from` to slot `to` of palette `palette`: it leaves `from`, and
    /// the colours from `to` on move along into the next empty slot to make room.
    pub fn move_palette_slot(&self, palette: u32, from: u32, to: u32) {
        self.with(|st| {
            let i = index(palette);
            if st.picker.palettes.move_slot(i, index(from), index(to)) {
                keep_palette(st, i);
            }
        });
    }

    /// Empties slot `slot` of palette `palette` (a held slot's Delete).
    pub fn clear_palette_slot(&self, palette: u32, slot: u32) {
        self.with(|st| {
            let (i, k) = (index(palette), index(slot));
            if st.picker.palettes.get_mut(i).is_some_and(|p| p.clear(k)) {
                keep_palette(st, i);
            }
        });
    }

    /// What palette `palette`'s menu offers, top to bottom.
    pub fn palette_actions(&self, palette: u32) -> Vec<PaletteAction> {
        self.with(|st| st.picker.palettes.actions(index(palette)))
    }

    /// The add button: a new empty palette at the top, made current. Returns its place.
    pub fn add_palette(&self) -> u32 {
        self.with(|st| {
            let i = st.picker.palettes.add();
            keep_palette(st, i);
            u32::try_from(i).unwrap_or(0)
        })
    }

    pub fn select_palette(&self, palette: u32) {
        self.with(|st| {
            if st.picker.palettes.select(index(palette)) {
                keep_library(st);
            }
        });
    }

    /// Renames palette `palette` to `name` as typed.
    pub fn rename_palette(&self, palette: u32, name: String) {
        self.with(|st| {
            let i = index(palette);
            if st.picker.palettes.rename(i, &name) {
                keep_palette(st, i);
            }
        });
    }

    /// What the delete alert asks before palette `palette` goes.
    pub fn delete_palette_message(&self, palette: u32) -> String {
        self.with(|st| {
            palettes::delete_message(st.picker.palettes.palettes.get(index(palette)).map_or("", |p| p.name.as_str()))
        })
    }

    /// Deletes palette `palette` (after its alert; never one of ours).
    pub fn delete_palette(&self, palette: u32) {
        self.with(|st| {
            let Some(gone) = st.picker.palettes.delete(index(palette)) else { return };
            if let Some(dir) = &st.picker.dir
                && let Err(e) = palettes::remove_palette(dir, &gone.id)
            {
                log::warn!("removing a palette's file: {e}");
            }
            keep_library(st);
        });
    }

    /// Palette `palette`'s file, to share.
    pub fn palette_file(&self, palette: u32) -> Option<Vec<u8>> {
        self.with(|st| {
            let p = st.picker.palettes.palettes.get(index(palette))?;
            serde_json::to_vec_pretty(&palette::write(p)).ok()
        })
    }

    /// The name palette `palette`'s shared file goes by (`Name.palette`).
    pub fn palette_file_name(&self, palette: u32) -> String {
        self.with(|st| {
            let name = st.picker.palettes.palettes.get(index(palette)).map_or("", |p| p.name.as_str());
            palettes::share_file_name(name)
        })
    }

    /// Takes in a palette file's `bytes` as a new palette at the top, made current. Returns its
    /// place.
    pub fn import_palette(&self, bytes: Vec<u8>) -> Result<u32, PaletteError> {
        let kb = bytes.len() / 1024;
        let done = self.with(|st| {
            let i = st.picker.palettes.import(&bytes)?;
            keep_palette(st, i);
            Ok(u32::try_from(i).unwrap_or(0))
        });
        match &done {
            Ok(_) => crate::applog::work::told("import", false, &format!("a palette file ({kb} KB) taken in")),
            Err(e) => crate::applog::work::told(
                "import",
                true,
                &format!("a palette file ({kb} KB) couldn't be taken in: {e:?}"),
            ),
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colours::WHEEL_SIDE;

    #[test]
    fn the_wheel_moves_the_part_a_touch_went_down_on() {
        let s = Session::new();
        // down on the ring at the bottom: a hue of 90 degrees, at full saturation and brightness
        s.set_colour(0xFF0000);
        s.wheel_touch(Phase::Down, 170.0, 330.0, WHEEL_SIDE);
        let c = s.colour_state();
        assert!((c.hue - 90.0).abs() < 0.5, "{}", c.hue);
        // dragging into the middle keeps turning the hue (it went down on the ring)
        s.wheel_touch(Phase::Move, 10.0, 170.0, WHEEL_SIDE);
        assert!((s.colour_state().hue - 180.0).abs() < 0.5);
        s.wheel_touch(Phase::Up, 10.0, 170.0, WHEEL_SIDE);
        // down in the triangle: by the white corner (just inside the ring), white
        let l = s.wheel_layout(WHEEL_SIDE);
        let inside = |p: crate::WheelPoint| (p.x + (l.centre.x - p.x) * 0.02, p.y + (l.centre.y - p.y) * 0.02);
        let (x, y) = inside(l.white_corner);
        s.wheel_touch(Phase::Down, x, y, WHEEL_SIDE);
        let c = s.colour_state().primary;
        assert!([16, 8, 0].iter().all(|sh| (c >> sh) & 0xFF >= 0xF8), "{c:06X}");
        // dragging out onto the ring keeps to the triangle's edge, the hue unchanged
        let out = |p: crate::WheelPoint| (p.x + (p.x - l.centre.x) * 0.15, p.y + (p.y - l.centre.y) * 0.15);
        let (x, y) = out(l.hue_corner);
        s.wheel_touch(Phase::Move, x, y, WHEEL_SIDE);
        let c = s.colour_state();
        assert!((c.hue - 180.0).abs() < 0.5);
        assert_eq!(c.primary, 0x00FFFF);
        s.wheel_touch(Phase::Up, x, y, WHEEL_SIDE);
        // a move without a touch down does nothing
        s.wheel_touch(Phase::Move, 170.0, 330.0, WHEEL_SIDE);
        assert_eq!(s.colour_state().primary, 0x00FFFF);
    }

    #[test]
    fn values_and_the_hexadecimal_field_set_the_colour() {
        let s = Session::new();
        s.set_colour_value(ValueKind::Red, 1.0);
        assert_eq!(s.colour_state().primary, 0xFF0000);
        s.set_colour_value(ValueKind::Blue, 0.5);
        assert_eq!(s.colour_state().primary, 0xFF0080);
        s.set_colour_value(ValueKind::Brightness, 0.0);
        assert_eq!(s.colour_state().primary, 0x000000);
        let v = s.colour_values();
        assert_eq!(v.len(), 6);
        assert!(s.set_colour_hex("#12ab9F".into()));
        assert_eq!(s.colour_picker().hex, "#12AB9F");
        assert!(!s.set_colour_hex("#12ab9".into()));
        assert_eq!(s.colour_state().primary, 0x12AB9F);
        assert!(s.set_colour_hex("fff".into()));
        assert_eq!(s.colour_state().primary, 0xFFFFFF);
    }

    #[test]
    fn palette_slots_give_and_take_colours() {
        let s = Session::new();
        let p = s.colour_picker();
        assert_eq!((p.tab, p.palette.name.as_str(), p.palette.slots.len()), (ColourTab::Classic, "Basic", 30));
        // a filled slot gives its colour; the recent colours wait for the picker to close
        s.tap_palette_slot(0, 0);
        assert_eq!(s.colour_state().primary, 0xEB1313);
        assert!(s.colour_state().recent.is_empty());
        // an empty slot takes the colour
        let i = s.add_palette();
        assert_eq!((i, s.colour_picker().current_palette), (0, 0));
        s.tap_palette_slot(i, 5);
        assert_eq!(s.palettes()[i as usize].slots[5], Some(0xEB1313));
        s.set_colour(0x00FF00);
        s.set_palette_slot(i, 5);
        assert_eq!(s.palettes()[i as usize].slots[5], Some(0x00FF00));
        // dragged to the first slot
        s.move_palette_slot(i, 5, 0);
        assert_eq!(s.palettes()[i as usize].slots[..6], [Some(0x00FF00), None, None, None, None, None]);
        s.clear_palette_slot(i, 0);
        assert_eq!(s.palettes()[i as usize].slots[0], None);
        // out of range does nothing
        s.tap_palette_slot(99, 0);
        s.set_palette_slot(0, 99);
        // the tabs: Pick takes the pipette and keeps the page
        assert!(!s.select_colour_tab(ColourTab::Wheel));
        assert!(s.select_colour_tab(ColourTab::Pick));
        assert_eq!(s.tool_state().tool, Tool::Pipette);
        assert_eq!(s.colour_picker().tab, ColourTab::Wheel);
    }

    #[test]
    fn palettes_and_recent_colours_hold_gradients_kept_between_runs() {
        use crate::editor::gradients::ColourKind;
        let dir = std::env::temp_dir().join(format!("tooncraft-colour-gradients-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Session::with_canvas(400, 300, 24);
        s.set_palette_folder(dir.to_string_lossy().into_owned());
        // a hexagon path layer (the colour button bound to its fill) made a gradient
        s.add_shape(crate::ShapePreset::Hexagon);
        s.set_colour(0xE5_43_2B);
        assert!(s.set_colour_kind(ColourKind::Linear));
        // an empty slot takes the gradient's stops
        let i = s.add_palette();
        s.tap_palette_slot(i, 2);
        let view = &s.palettes()[i as usize];
        assert_eq!((view.slots[2], view.stops[2].len(), view.stops[0].len()), (Some(0xE5432B), 2, 0));
        assert_eq!(view.stops.len(), view.slots.len());
        assert_eq!(s.colour_picker().palette.stops[2].len(), 2);
        // the picker closing makes it a recent one (its stops beside its first colour)
        s.colour_picker_closed();
        let c = s.colour_state();
        assert_eq!((c.recent.first(), c.recent_stops.first().map(Vec::len)), (Some(&0xE5432B), Some(2)));
        // the fill made a colour again; the palette's gradient tapped: a linear gradient again
        assert!(s.set_colour_kind(ColourKind::Solid));
        assert_eq!(s.colour_fill().unwrap().kind, ColourKind::Solid);
        s.tap_palette_slot(i, 2);
        let f = s.colour_fill().unwrap();
        assert_eq!((f.kind, f.stops.len()), (ColourKind::Linear, 2));
        // and the recent one: the same
        assert!(s.set_colour_kind(ColourKind::Solid));
        s.tap_recent_colour(0);
        assert_eq!(s.colour_fill().unwrap().kind, ColourKind::Linear);
        // the brush takes its first colour
        s.tap_tool(Tool::Brush);
        s.tap_recent_colour(0);
        assert_eq!(s.colour_state().primary, 0xE5432B);
        s.tap_recent_colour(9);
        // kept as stops in both files
        let again = Session::new();
        again.set_palette_folder(dir.to_string_lossy().into_owned());
        assert_eq!(again.palettes()[0].stops[2].len(), 2);
        assert_eq!(again.colour_state().recent_stops[0].len(), 2);
        let kept: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("tooncraft.palette.recent.palette")).unwrap()).unwrap();
        assert_eq!(kept["colors"][0]["rgba"], serde_json::Value::Null);
        assert_eq!(kept["colors"][0]["gradient"]["c"].as_array().map(Vec::len), Some(2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_palette_folder_keeps_everything_between_runs() {
        let dir = std::env::temp_dir().join(format!("tooncraft-colour-api-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Session::new();
        s.set_palette_folder(dir.to_string_lossy().into_owned());
        assert!(dir.join(palettes::LIBRARY_FILE).exists());
        let i = s.add_palette();
        s.rename_palette(i, "Mine".into());
        s.set_colour(0x123456);
        s.tap_palette_slot(i, 0);
        s.select_colour_tab(ColourTab::Palettes);
        s.colour_picker_closed();
        s.set_colour(0x654321);
        s.colour_picker_closed();
        // ours can't go; another can
        s.delete_palette(1);
        assert_eq!(s.palettes().len(), 4);
        let j = s.add_palette();
        assert!(s.delete_palette_message(j).contains("New Palette"));
        s.delete_palette(j);
        let file = s.palette_file(1).unwrap();
        assert_eq!(s.palette_file_name(1), "Basic.palette");
        let again = Session::new();
        again.set_palette_folder(dir.to_string_lossy().into_owned());
        let names: Vec<String> = again.palettes().into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Mine", "Basic", "Skin", "Greys"]);
        let p = again.colour_picker();
        assert_eq!((p.tab, p.palette.name.as_str(), p.palette.slots[0]), (ColourTab::Palettes, "Mine", Some(0x123456)));
        assert_eq!(again.colour_state().recent, [0x654321, 0x123456]);
        // a shared file comes back in as a palette of its own, at the top
        let at = again.import_palette(file).unwrap();
        assert_eq!((at, again.palettes()[0].name.as_str()), (0, "Basic"));
        assert_eq!(again.palette_actions(0).last(), Some(&PaletteAction::Delete));
        assert!(again.import_palette(b"[]".to_vec()).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
