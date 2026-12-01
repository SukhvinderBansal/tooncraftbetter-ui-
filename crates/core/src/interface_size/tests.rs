use super::*;
use crate::settings_api::{SettingsButton, SettingsControl, SettingsKind, SettingsTab};
use crate::{Session, Shortcut};

const PHONE: DeviceKind = DeviceKind::Phone;
const TABLET: DeviceKind = DeviceKind::Tablet;
const DESKTOP: DeviceKind = DeviceKind::Desktop;

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

/// The automatic factor for a window `w` × `h` screen pixels at `scale`.
fn auto(w: f32, h: f32, scale: f32, kind: DeviceKind) -> InterfaceScale {
    interface_scale_for(w, h, scale, kind, None)
}

#[test]
fn a_phone_shrinks_the_layout_to_fit_but_keeps_its_buttons_a_fingers_size() {
    // the floor: the bars' 50 buttons at 36 dp
    assert!(near(TOUCH_FLOOR, 0.72));
    for (w, h) in [(360.0, 800.0), (800.0, 360.0), (412.0, 915.0), (915.0, 412.0)] {
        // the layout would fit at 0.48 (360 of 744) and 0.55 (412): the floor holds
        assert!(near(auto_interface_factor(w, h, PHONE), TOUCH_FLOOR), "{w}x{h}");
    }
    // from the phone's pixels and density: 1080 × 2400 at 3 is 360 × 800 dp
    let s = auto(1080.0, 2400.0, 3.0, PHONE);
    assert!(near(s.factor, 0.72) && near(s.density, 2.16) && s.automatic);
    assert!(near(s.width, 500.0) && (s.height - 2400.0 / 2.16).abs() < 1e-3);
    // a 412 dp phone at 2.625, both ways round
    for (w, h) in [(1081.5, 2401.875), (2401.875, 1081.5)] {
        let s = auto(w, h, 2.625, PHONE);
        assert!(near(s.factor, 0.72));
        assert!(near(s.width.min(s.height), 412.0 / 0.72));
    }
    // a phone as wide as the layout is drawn as measured, never larger
    assert!(near(auto_interface_factor(744.0, 1600.0, PHONE), 1.0));
    assert!(near(auto_interface_factor(1000.0, 2000.0, PHONE), 1.0));
}

#[test]
fn a_tablet_draws_the_layout_as_measured_unless_its_window_is_smaller() {
    for (w, h) in [(1280.0, 800.0), (800.0, 1280.0), (1600.0, 2560.0), (2560.0, 1600.0)] {
        assert!(near(auto_interface_factor(w, h, TABLET), 1.0), "{w}x{h}");
    }
    // 1600 × 2560 pixels at 2 (800 × 1280 dp)
    let s = auto(1600.0, 2560.0, 2.0, TABLET);
    assert!(near(s.factor, 1.0) && near(s.density, 2.0) && near(s.width, 800.0));
    // a window a little short of the layout (1000 of 1133 long): 0.88 down to its step, 0.85
    assert!(near(auto_interface_factor(1000.0, 744.0, TABLET), 0.85));
    // half of the screen (640 × 800): 0.70 to fit, the floor holds
    assert!(near(auto_interface_factor(640.0, 800.0, TABLET), TOUCH_FLOOR));
}

#[test]
fn the_screen_the_layout_is_measured_on_is_drawn_as_measured_on_every_kind() {
    for kind in [PHONE, TABLET, DESKTOP] {
        for (w, h) in [(DESIGN_SHORT, DESIGN_LONG), (DESIGN_LONG, DESIGN_SHORT)] {
            let s = auto(w * 2.0, h * 2.0, 2.0, kind);
            assert!(near(s.factor, 1.0) && near(s.density, 2.0), "{kind:?} {w}x{h}");
            assert!(near(s.width, w) && near(s.height, h));
        }
    }
}

/// The automatic factor and the pixels an interface unit takes for a window on a monitor `w` ×
/// `h` pixels at the system's `scale`.
fn on_monitor(window: (f32, f32), (w, h): (f32, f32), scale: f32) -> (f32, f32) {
    let s = interface_scale_on(window.0, window.1, (w, h), scale, DESKTOP, None);
    (s.factor, s.density)
}

#[test]
fn a_desktop_monitor_with_more_points_than_a_usual_one_grows_the_interface_by_as_much() {
    // the usual monitor (1920 × 1080 points) and fewer: as measured over the system's scale, as
    // every other program; more: grown by as much, up to twice
    let table = [
        // Full HD at 100, 125, 150 and 200 %: the system's scale alone (200 % leaves 960 × 540
        // points, room for 1.1 at most: 1.0 fits)
        ((1920.0, 1080.0), [(1.0, 1.0), (1.0, 1.25), (1.0, 1.5), (1.0, 2.0)]),
        // QHD: 2560 × 1440 points at 100 % (1440 of 1080: 1.33, its step 1.30), 2048 × 1152 at 125 %
        ((2560.0, 1440.0), [(1.3, 1.3), (1.05, 1.3125), (1.0, 1.5), (1.0, 2.0)]),
        // 4K: about two pixels a unit at every scale (100 % held to the most)
        ((3840.0, 2160.0), [(2.0, 2.0), (1.6, 2.0), (1.3, 1.95), (1.0, 2.0)]),
        // a laptop's 1366 × 768 and a 1920 × 1200 monitor: as measured (the laptop at 200 % has
        // 683 × 384 points: shrunk to keep 640 × 480 units)
        ((1366.0, 768.0), [(1.0, 1.0), (1.0, 1.25), (1.0, 1.5), (0.8, 1.6)]),
        ((1920.0, 1200.0), [(1.0, 1.0), (1.0, 1.25), (1.0, 1.5), (1.0, 2.0)]),
        // an ultrawide 3440 × 1440 at 100 %: by its height, 1.3
        ((3440.0, 1440.0), [(1.3, 1.3), (1.05, 1.3125), (1.0, 1.5), (1.0, 2.0)]),
    ];
    for (monitor, rows) in table {
        for (scale, (factor, density)) in [1.0, 1.25, 1.5, 2.0].into_iter().zip(rows) {
            // the window filling the monitor, and a smaller one on it with room for the size: the
            // same size
            let smaller = (monitor.0 * 0.6, monitor.1 * 0.7);
            let room =
                (smaller.0 / scale / factor) >= LEAST_ROOM_LONG && (smaller.1 / scale / factor) >= LEAST_ROOM_SHORT;
            for window in std::iter::once(monitor).chain(room.then_some(smaller)) {
                let (f, d) = on_monitor(window, monitor, scale);
                assert!(near(f, factor) && near(d, density), "{monitor:?} at {scale}: {f} ({d} px), {window:?}");
            }
        }
    }
    // the pixels a unit takes on a monitor at its usual scale: never less than the system asks,
    // never above twice it, and about the same across monitors bought for a desk
    for (monitor, scale) in [((1920.0, 1080.0), 1.0), ((2560.0, 1440.0), 1.25), ((3840.0, 2160.0), 1.5)] {
        let (_, d) = on_monitor(monitor, monitor, scale);
        assert!(d >= scale - 1e-4 && d <= 2.0 * scale + 1e-4, "{monitor:?} {scale}: {d}");
    }
    // the window's own size when the monitor's isn't known (none, zero or not a number)
    for bad in [(0.0, 0.0), (f32::NAN, 1440.0), (-1.0, -1.0)] {
        let (f, _) = on_monitor((2560.0, 1440.0), bad, 1.0);
        assert!(near(f, 1.3), "{bad:?}: {f}");
    }
    // a window too small for the monitor's size keeps the least room (640 × 480 units)
    let s = interface_scale_on(800.0, 600.0, (3840.0, 2160.0), 1.0, DESKTOP, None);
    assert!(near(s.factor, 1.25) && s.width >= LEAST_ROOM_LONG && s.height >= LEAST_ROOM_SHORT);
    // never larger than the room on a wide or a tall screen: by its shorter side
    assert!(near(auto_interface_factor(3000.0, 800.0, DESKTOP), 1.0));
    assert!(near(auto_interface_factor(1200.0, 2400.0, DESKTOP), 1.1));
}

#[test]
fn the_automatic_factor_holds_to_its_bounds_and_takes_no_bad_numbers() {
    // the desktop window's least size: as measured
    assert!(near(auto(640.0, 480.0, 1.0, DESKTOP).factor, 1.0));
    // smaller than the least room (a tiny monitor): shrunk to keep it, 640 × 480 units
    let s = auto(480.0, 360.0, 1.0, DESKTOP);
    assert!(near(s.factor, 0.75) && near(s.width, 640.0) && near(s.height, 480.0));
    // a tiny phone (320 × 568): the room would want 0.66, the finger's floor wins
    assert!(near(auto(320.0, 568.0, 1.0, PHONE).factor, TOUCH_FLOOR));
    // steps of 5 %, rounded down
    assert!(near(auto_interface_factor(2200.0, 1240.0, DESKTOP), 1.1));
    for bad in [f32::NAN, f32::INFINITY, 0.0, -5.0] {
        assert!(near(auto_interface_factor(bad, 800.0, PHONE), 1.0));
        let s = auto(1920.0, bad, 1.0, DESKTOP);
        assert!(near(s.factor, 1.0) && s.width.is_finite() && s.height.is_finite());
        // a bad display scale is taken as 1
        let s = auto(2560.0, 1440.0, bad, DESKTOP);
        assert!(near(s.factor, 1.3) && near(s.density, 1.3));
    }
}

#[test]
fn a_size_picked_is_drawn_as_picked_while_the_window_has_room_for_it() {
    let size = |w, h, scale, kind, p| interface_scale_for(w, h, scale, kind, Some(p));
    let s = size(1920.0, 1080.0, 1.0, DESKTOP, 125);
    assert!(near(s.factor, 1.25) && !s.automatic);
    assert!(near(size(1920.0, 1080.0, 1.0, DESKTOP, 75).factor, 0.75));
    assert!(near(size(2560.0, 1440.0, 1.0, DESKTOP, 200).factor, 2.0));
    // the window's first size (1440 × 900) at 200 %: only room for 1.875, so 1.85
    let s = size(1440.0, 900.0, 1.0, DESKTOP, 200);
    assert!(near(s.factor, 1.85) && s.height >= LEAST_ROOM_SHORT);
    // over the monitor's 150 %: on top of it
    let s = size(2880.0, 1800.0, 1.5, DESKTOP, 125);
    assert!(near(s.factor, 1.25) && near(s.density, 1.875));
    // a 412 dp phone at 100 %: 0.85 keeps 480 across
    assert!(near(size(412.0, 915.0, 1.0, PHONE, 100).factor, 0.85));
    assert!(near(size(412.0, 915.0, 1.0, PHONE, 75).factor, 0.75));
    assert!(near(size(360.0, 800.0, 1.0, PHONE, 200).factor, 0.75));
    // never below the finger's floor on a touch screen
    assert!(near(size(320.0, 568.0, 1.0, PHONE, 75).factor, TOUCH_FLOOR));
}

#[test]
fn no_size_leaves_a_desktop_window_less_than_the_least_room() {
    let choices = std::iter::once(None).chain(SIZES.iter().map(|p| Some(*p)));
    for size in choices {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for (w, h) in [(640.0, 480.0), (800.0, 600.0), (1024.0, 600.0), (1440.0, 900.0), (2560.0, 1440.0)] {
                let s = interface_scale_for(w * scale, h * scale, scale, DESKTOP, size);
                let (short, long) = (s.width.min(s.height), s.width.max(s.height));
                assert!(short >= LEAST_ROOM_SHORT - 1e-3 && long >= LEAST_ROOM_LONG - 1e-3, "{size:?} {scale} {w}x{h}");
                assert!(s.factor >= 0.75 - 1e-4 && s.factor <= 2.0 + 1e-4);
            }
        }
    }
}

#[test]
fn the_quick_guide_card_and_alerts_fit_the_screen_in_its_scaled_units() {
    let screens = [
        (1080.0, 2400.0, 3.0, PHONE),
        (2400.0, 1080.0, 3.0, PHONE),
        (1600.0, 2560.0, 2.0, TABLET),
        (1920.0, 1080.0, 1.0, DESKTOP),
        (640.0, 480.0, 1.0, DESKTOP),
        (3840.0, 2160.0, 1.5, DESKTOP),
    ];
    let session = Session::new();
    session.show_quick_guide(crate::QuickGuide::Editor);
    for (w, h, scale, kind) in screens {
        for size in [None, Some(75), Some(125), Some(200)] {
            let s = interface_scale_for(w, h, scale, kind, size);
            let guide = session.quick_guide(s.width, s.height).expect("the guide shows");
            let card = guide.card;
            assert!(card.x >= 0.0 && card.y >= 0.0, "{w}x{h} {size:?}");
            assert!(card.right() <= s.width + 1e-3 && card.bottom() <= s.height + 1e-3, "{w}x{h} {size:?}");
            let alert = crate::alert::alert_layout(s.width, s.height, 2, 3, vec![60.0, 80.0]);
            assert!(alert.card.x >= 0.0 && alert.card.right() <= s.width + 1e-3);
            assert!(alert.card.y >= 0.0 && alert.card.bottom() <= s.height + 1e-3);
        }
    }
}

#[test]
fn a_touch_screens_kind_is_told_by_its_shorter_side() {
    assert_eq!(touch_device_kind(360.0), PHONE);
    assert_eq!(touch_device_kind(599.0), PHONE);
    assert_eq!(touch_device_kind(600.0), TABLET);
    assert_eq!(touch_device_kind(800.0), TABLET);
    // nothing known: a tablet's (the app's own screen)
    assert_eq!(touch_device_kind(f32::NAN), TABLET);
    assert_eq!(touch_device_kind(0.0), TABLET);
}

#[test]
fn the_sizes_step_up_and_down_and_stay_at_the_ends() {
    assert_eq!(next_size(100, true), 110);
    assert_eq!(next_size(100, false), 90);
    // from Automatic's 145: the next ones round it
    assert_eq!(next_size(145, true), 150);
    assert_eq!(next_size(145, false), 125);
    assert_eq!(next_size(200, true), 200);
    assert_eq!(next_size(75, false), 75);
    assert_eq!(next_size(72, true), 75);
    assert_eq!(next_size(250, false), 200);
}

fn size_control() -> SettingsControl {
    SettingsControl::Pref { pref: Pref::InterfaceSize }
}

#[test]
fn the_interface_size_row_is_on_the_appearance_page_and_its_choice_is_kept() {
    let dir = std::env::temp_dir().join(format!("tooncraft-interface-size-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let s = Session::new();
    s.set_settings_folder(dir.to_string_lossy().into_owned());
    let page = s.settings_page(SettingsTab::Appearance);
    let card = page
        .cards
        .iter()
        .find(|c| c.groups.first().and_then(|g| g.title.as_deref()) == Some("Interface"))
        .expect("the Interface card");
    let row = card.groups.iter().flat_map(|g| &g.rows).find(|r| r.control == size_control()).expect("the row");
    assert_eq!(row.label, "Interface Size");
    assert_eq!(row.kind, SettingsKind::Choice { value: "Automatic".into() });
    let choices = s.settings_choices(size_control());
    assert_eq!(choices.items, ["Automatic", "75%", "90%", "100%", "110%", "125%", "150%", "175%", "200%"]);
    assert_eq!(choices.chosen, Some(0));
    assert_eq!(s.interface_size_index(), 0);
    // 125 % picked: drawn so, and kept in the settings file for the next run
    s.settings_choose(size_control(), 5);
    assert!(near(s.interface_scale(1920.0, 1080.0, 1.0, DESKTOP).factor, 1.25));
    assert_eq!(s.interface_size_index(), 5);
    let again = Session::new();
    again.set_settings_folder(dir.to_string_lossy().into_owned());
    assert_eq!(again.interface_size_index(), 5);
    let page = again.settings_page(SettingsTab::Appearance);
    let shown = page.cards.iter().flat_map(|c| &c.groups).flat_map(|g| &g.rows).find(|r| r.control == size_control());
    assert_eq!(shown.map(|r| r.kind.clone()), Some(SettingsKind::Choice { value: "125%".into() }));
    // the file is written whole: no half-written file left beside it
    let names: Vec<String> = std::fs::read_dir(&dir)
        .expect("the folder")
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
        .collect();
    assert_eq!(names, [crate::settings::FILE]);
    // the Appearance tab's Reset puts Automatic back
    again.set_settings_tab(SettingsTab::Appearance);
    again.settings_button(SettingsControl::Button { button: SettingsButton::Reset });
    assert_eq!(again.interface_size_index(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_size_keys_step_from_the_size_shown_and_go_back_to_automatic() {
    let s = Session::new();
    // Automatic on a 2560 × 1440 monitor at 100 %: 130 %
    assert!(near(s.interface_scale(2560.0, 1440.0, 1.0, DESKTOP).factor, 1.3));
    // ctrl, shift and = (which types a plus with shift): one size up from 130
    assert_eq!(s.key("+".into(), true, true, false), Some(Shortcut::LargerInterface));
    assert_eq!(s.interface_size_index(), 6);
    assert!(near(s.interface_scale(2560.0, 1440.0, 1.0, DESKTOP).factor, 1.5));
    assert_eq!(s.key("-".into(), true, true, false), Some(Shortcut::SmallerInterface));
    assert_eq!(s.key("-".into(), true, true, false), Some(Shortcut::SmallerInterface));
    assert_eq!(s.interface_size_index(), 4);
    // the ends hold
    for _ in 0..10 {
        s.key("-".into(), true, true, false);
    }
    assert_eq!(s.interface_size_index(), 1);
    assert_eq!(s.key("0".into(), true, true, false), Some(Shortcut::AutomaticInterface));
    assert_eq!(s.interface_size_index(), 0);
    // (the next frame works Automatic out again)
    assert!(near(s.interface_scale(2560.0, 1440.0, 1.0, DESKTOP).factor, 1.3));
    // ctrl and = alone still zoom the canvas, leaving the interface alone
    assert_eq!(s.key("=".into(), true, false, false), Some(Shortcut::ZoomIn));
    assert_eq!(s.interface_size_index(), 0);
    // on the projects screen (no canvas) they size the interface too
    assert_eq!(s.projects_key("=".into(), true, false, false), Some(Shortcut::ZoomIn));
    assert_eq!(s.interface_size_index(), 6);
    assert_eq!(s.projects_key("-".into(), true, true, false), Some(Shortcut::SmallerInterface));
    assert_eq!(s.interface_size_index(), 5);
    assert_eq!(s.projects_key("0".into(), true, false, false), Some(Shortcut::ZoomToFit));
    assert_eq!(s.interface_size_index(), 0);
    // other keys do nothing there
    assert_eq!(s.projects_key("z".into(), true, false, false), None);
}

#[test]
fn the_size_keys_are_listed_with_the_shortcuts_and_yield_keys_an_older_file_gave_away() {
    let s = Session::new();
    let page = s.settings_page(SettingsTab::Keyboard);
    let last = page.cards.last().expect("a card");
    assert_eq!(last.groups.first().and_then(|g| g.title.as_deref()), Some("Interface Size"));
    let rows: Vec<(String, SettingsKind)> =
        last.groups.iter().flat_map(|g| &g.rows).map(|r| (r.label.clone(), r.kind.clone())).collect();
    let keys = |t: &str| SettingsKind::Keys { text: Some(t.into()), recording: false };
    assert_eq!(
        rows,
        [
            ("Larger Interface".to_owned(), keys("\u{21E7}\u{2318}=")),
            ("Smaller Interface".to_owned(), keys("\u{21E7}\u{2318}-")),
            ("Automatic Interface Size".to_owned(), keys("\u{21E7}\u{2318}0")),
        ]
    );
    // a file from before them that gave ctrl, shift and = to Undo: Undo keeps them
    let file = serde_json::json!({"v": 2, "Undo": {"key": "=", "command": true, "shift": true, "alt": false}});
    let map = crate::keys::Keymap::from_json(&file);
    assert_eq!(map.combo(Shortcut::LargerInterface), None);
    assert_eq!(map.combo(Shortcut::SmallerInterface).map(crate::KeyCombo::text).as_deref(), Some("\u{21E7}\u{2318}-"));
}
