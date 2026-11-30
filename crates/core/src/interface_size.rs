//! The interface's size: one factor every interface unit is drawn at, on top of the system's own
//! scale (the display's pixels per point on the desktop, the density on Android). The layout is
//! measured on a screen [`DESIGN_SHORT`] × [`DESIGN_LONG`] points; Automatic shrinks it to fit a
//! phone, keeps it as measured on a tablet and grows it with a desktop window, and Settings ›
//! Appearance › Interface Size can pick a size instead. Only the interface is scaled: the bars,
//! panels, popovers, menus, cards and the timeline. The canvas keeps its pixels.
//!
//! Both interfaces ask [`Session::interface_scale`] for the screen units per interface unit and
//! lay everything out in interface units, so the factor lives in this one place.

use crate::Session;
use crate::settings::Pref;

/// The screen the layout is measured on, both ways round (portrait 744 wide and 1133 high).
pub const DESIGN_SHORT: f32 = 744.0;
pub const DESIGN_LONG: f32 = 1133.0;

/// The least room the interface is laid out for (interface units): the desktop window's least
/// size. No size picked makes the window smaller than this, so nothing goes off the screen.
pub const LEAST_ROOM_LONG: f32 = 640.0;
pub const LEAST_ROOM_SHORT: f32 = 480.0;

/// A finger's least target (dp): on a touch screen the factor never shrinks the bars' buttons
/// ([`crate::chrome::BUTTON`], 50) below it, whatever the room.
pub const LEAST_TOUCH_TARGET: f32 = 36.0;
pub const TOUCH_FLOOR: f32 = LEAST_TOUCH_TARGET / crate::chrome::BUTTON;

/// The most a desktop window grows the interface by itself.
pub const DESKTOP_MOST: f32 = 2.0;

/// The automatic factor goes in steps of this many percent (rounded down), so a window being
/// resized changes the interface in a few even steps rather than at every pixel.
pub const STEP_PERCENT: u32 = 5;

/// The sizes Settings offers after Automatic, in percent.
pub const SIZES: [u32; 8] = [75, 90, 100, 110, 125, 150, 175, 200];

/// A touch screen whose shorter side is under this (dp) is a phone's.
pub const PHONE_SHORTEST: f32 = 600.0;

/// What the app runs on, for the automatic size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum DeviceKind {
    Phone,
    Tablet,
    Desktop,
}

/// A touch screen's kind by its shorter side (`smallest_width`, dp, the screen's and not the
/// window's: a tablet's app in half the screen is still a tablet's).
#[uniffi::export]
pub fn touch_device_kind(smallest_width: f32) -> DeviceKind {
    if smallest_width.is_finite() && smallest_width > 0.0 && smallest_width < PHONE_SHORTEST {
        DeviceKind::Phone
    } else {
        DeviceKind::Tablet
    }
}

/// How the interface is drawn in a window.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct InterfaceScale {
    /// The factor on the system's scale (1 as measured).
    pub factor: f32,
    /// Screen pixels per interface unit: the system's scale times the factor. Compose's density,
    /// egui's pixels per point, the core's viewport density.
    pub density: f32,
    /// The window in interface units.
    pub width: f32,
    pub height: f32,
    /// Settings' Interface Size is Automatic.
    pub automatic: bool,
}

/// `v` as a whole number of percent, rounded down to [`STEP_PERCENT`].
fn stepped(v: f32) -> u32 {
    let p = (v * 100.0 + 1e-3).floor().max(0.0) as u32;
    p - p % STEP_PERCENT
}

fn percent(p: u32) -> f32 {
    p as f32 / 100.0
}

/// How far the measured layout fits a window `width` × `height` (interface units at factor 1):
/// its shorter side against the layout's shorter side, its longer against the longer.
fn fit(width: f32, height: f32) -> f32 {
    let (short, long) = (width.min(height), width.max(height));
    (short / DESIGN_SHORT).min(long / DESIGN_LONG)
}

/// The most any size may be in a window `width` × `height`: what leaves it the least room.
fn most(width: f32, height: f32) -> f32 {
    let (short, long) = (width.min(height), width.max(height));
    (short / LEAST_ROOM_SHORT).min(long / LEAST_ROOM_LONG)
}

fn usable(v: f32) -> bool {
    v.is_finite() && v > 0.0
}

/// The automatic factor in a window `width` × `height` (interface units at factor 1, the system's
/// scale already taken):
/// - a phone's or a tablet's: as measured (1) where the layout fits, else shrunk to fit, but
///   never below [`TOUCH_FLOOR`] (the buttons stay a finger's size);
/// - a desktop's: grown with the window as far as the layout fits it, from 1 to
///   [`DESKTOP_MOST`].
///
/// In steps of [`STEP_PERCENT`], rounded down.
#[uniffi::export]
pub fn auto_interface_factor(width: f32, height: f32, kind: DeviceKind) -> f32 {
    if !(usable(width) && usable(height)) {
        return 1.0;
    }
    let f = percent(stepped(fit(width, height)));
    match kind {
        DeviceKind::Phone | DeviceKind::Tablet => f.clamp(TOUCH_FLOOR, 1.0),
        DeviceKind::Desktop => f.clamp(1.0, DESKTOP_MOST),
    }
}

/// How the interface is drawn in a window `width_px` × `height_px` (screen pixels) at the
/// system's `display_scale` (pixels per point or dp) on `kind`: at `size` percent, or Automatic
/// (none). No size leaves the window less than the least room in interface units, except that on
/// a touch screen the factor never goes below [`TOUCH_FLOOR`].
#[uniffi::export]
pub fn interface_scale_for(
    width_px: f32,
    height_px: f32,
    display_scale: f32,
    kind: DeviceKind,
    size: Option<u32>,
) -> InterfaceScale {
    let scale = if usable(display_scale) { display_scale } else { 1.0 };
    let (w, h) = (width_px / scale, height_px / scale);
    if !(usable(w) && usable(h)) {
        let side = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
        return InterfaceScale {
            factor: 1.0,
            density: scale,
            width: side(w),
            height: side(h),
            automatic: size.is_none(),
        };
    }
    let room = percent(stepped(most(w, h)));
    let mut factor = match size {
        None => auto_interface_factor(w, h, kind),
        Some(p) => percent(p),
    }
    .min(room);
    if kind != DeviceKind::Desktop {
        factor = factor.max(TOUCH_FLOOR);
    }
    let density = scale * factor;
    InterfaceScale {
        factor,
        density,
        width: width_px / density,
        height: height_px / density,
        automatic: size.is_none(),
    }
}

/// Settings' Interface Size list: Automatic, then each size.
pub(crate) fn size_of_index(index: u32) -> Option<u32> {
    index.checked_sub(1).and_then(|i| SIZES.get(i as usize).copied())
}

fn index_of_size(p: u32) -> u32 {
    SIZES.iter().position(|s| *s == p).map_or(0, |i| i as u32 + 1)
}

/// The next size up (`larger`) or down from `now` percent, staying at the ends.
pub fn next_size(now: u32, larger: bool) -> u32 {
    if larger {
        SIZES.iter().copied().find(|s| *s > now).or_else(|| SIZES.last().copied()).unwrap_or(now)
    } else {
        SIZES.iter().rev().copied().find(|s| *s < now).or_else(|| SIZES.first().copied()).unwrap_or(now)
    }
}

/// What the interface size keys do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SizeKey {
    Larger,
    Smaller,
    Automatic,
}

/// The size key a shortcut is, if it is one.
pub(crate) fn size_key(s: crate::Shortcut) -> Option<SizeKey> {
    match s {
        crate::Shortcut::LargerInterface => Some(SizeKey::Larger),
        crate::Shortcut::SmallerInterface => Some(SizeKey::Smaller),
        crate::Shortcut::AutomaticInterface => Some(SizeKey::Automatic),
        _ => None,
    }
}

impl crate::State {
    /// Settings' Interface Size: a size in percent, or Automatic (none).
    pub(crate) fn interface_size(&self) -> Option<u32> {
        size_of_index(self.prefs.index(Pref::InterfaceSize))
    }

    /// One of the interface size keys: the next size from the one shown (Automatic's as last
    /// worked out), or Automatic again.
    pub(crate) fn interface_size_key(&mut self, key: SizeKey) {
        let index = match key {
            SizeKey::Automatic => 0,
            SizeKey::Larger | SizeKey::Smaller => {
                let now = self.interface_size().unwrap_or_else(|| (self.interface_factor * 100.0).round() as u32);
                index_of_size(next_size(now, key == SizeKey::Larger))
            }
        };
        self.set_pref(Pref::InterfaceSize, f64::from(index));
    }
}

#[uniffi::export]
impl Session {
    /// How the interface is drawn in a window `width_px` × `height_px` (screen pixels) at the
    /// system's `display_scale` on `kind`, at Settings' Interface Size. The interface lays itself
    /// out in `width` × `height` interface units at `density` pixels each.
    pub fn interface_scale(
        &self,
        width_px: f32,
        height_px: f32,
        display_scale: f32,
        kind: DeviceKind,
    ) -> InterfaceScale {
        self.with(|st| {
            let s = interface_scale_for(width_px, height_px, display_scale, kind, st.interface_size());
            if s.factor != st.interface_factor {
                let how = if s.automatic { "automatic" } else { "picked" };
                log::info!(
                    "the interface drawn at {:.0} % ({how}, {kind:?}): {:.0} x {:.0} units at {:.3} px",
                    s.factor * 100.0,
                    s.width,
                    s.height,
                    s.density
                );
            }
            st.interface_factor = s.factor;
            s
        })
    }

    /// Settings' Interface Size as its list's index (0 Automatic): it moves on whenever the size
    /// is picked, by its row or its keys.
    pub fn interface_size_index(&self) -> u32 {
        self.with(|st| st.prefs.index(Pref::InterfaceSize))
    }
}

#[cfg(test)]
mod tests;
