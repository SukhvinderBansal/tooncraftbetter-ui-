//! A pen the app reads itself, where winit reads none. On Wayland winit has no tablet protocol,
//! and a compositor that no longer makes a mouse of a pen for the apps without it (KWin from 6.8)
//! gives the app nothing of the pen at all: its tools are read from the tablet protocol on winit's
//! own connection (`wayland`), and what they do is handed to the app as the touches a pen makes on
//! Windows (a touch with a pressure while it draws; a touch moving that never started while it
//! hovers), with its lean beside them. Under X11 (XWayland too) winit gives a tablet's pen as the
//! mouse, without pressure or lean.

// what reads the protocol is Linux's; the mapping is tested everywhere
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::collections::HashMap;
use std::hash::Hash;

/// The ids of the pens read here: apart from the system's touches (which count up from small
/// numbers) and the mouse.
const FIRST_ID: u64 = 0x5045_4E00_0000;
const LAST_ID: u64 = FIRST_ID + 0xFFFF_FFFF;

/// The barrel's buttons (linux/input-event-codes.h: BTN_STYLUS, BTN_STYLUS2, BTN_STYLUS3).
const BARREL_BUTTONS: [u32; 3] = [0x14b, 0x14c, 0x149];

/// Whether touch `id` is a pen read here: its lean comes with its samples, not from winit.
pub fn reads(id: u64) -> bool {
    (FIRST_ID..=LAST_ID).contains(&id)
}

/// One event of a tablet tool's, as the protocol gives them: each group of them ends with a
/// frame, and what they did together is handed on then.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ToolEvent {
    /// The tool says it gives a pressure (one that doesn't, a tablet's mouse, presses fully).
    GivesPressure,
    /// Came into the tablet's range over a surface: the window's (true) or another.
    ProximityIn {
        on_window: bool,
    },
    ProximityOut,
    /// The tip touched the tablet, or left it.
    Down,
    Up,
    /// Where it is on the surface, logical pixels.
    Motion {
        x: f64,
        y: f64,
    },
    /// 0..65535.
    Pressure(u32),
    /// Degrees towards the right and towards the user (each -90..90).
    Tilt {
        x: f64,
        y: f64,
    },
    Button {
        button: u32,
        pressed: bool,
    },
    /// The end of a group.
    Frame,
    /// The tool is gone (its tablet unplugged).
    Removed,
}

/// What a pen did, for the app: where it is in the window (logical pixels), its pressure (0..1),
/// and its lean (its tilt from upright and the way its top leans, clockwise from up, radians;
/// none from a pen that doesn't say).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PenSample {
    pub id: u64,
    pub phase: PenPhase,
    pub x: f64,
    pub y: f64,
    pub pressure: f32,
    pub lean: Option<(f32, f32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PenPhase {
    /// Over the window, its tip up.
    Hover,
    Down,
    Move,
    Up,
    /// Out of the tablet's range, or off the window.
    Gone,
    /// A barrel button pressed (it stands in for a double tap on the pen).
    Button,
}

/// A tool as its events build up between frames.
#[derive(Default)]
struct Tool {
    id: u64,
    /// In range over the window, and leaving it in this group.
    over: bool,
    leaving: bool,
    at: (f64, f64),
    gives_pressure: bool,
    pressure: f32,
    tilt: Option<(f64, f64)>,
    /// The tip on the tablet; whether it came down in this group (a tap down and up in one group
    /// still draws); whether the app was told it is down.
    tip: bool,
    landed: bool,
    told_tip: bool,
    /// The barrel buttons held, and those pressed in this group.
    held: Vec<u32>,
    presses: u32,
}

/// The tablet tools by the protocol's key for each (an object id; a number in tests).
pub struct Tools<K> {
    tools: HashMap<K, Tool>,
    next_id: u64,
}

impl<K: Eq + Hash + Clone> Default for Tools<K> {
    fn default() -> Self {
        Tools { tools: HashMap::new(), next_id: FIRST_ID }
    }
}

impl<K: Eq + Hash + Clone> Tools<K> {
    /// Tool `key` said `event`: what it did, at the end of a group (or as it went).
    pub fn event(&mut self, key: &K, event: ToolEvent) -> Vec<PenSample> {
        if !self.tools.contains_key(key) {
            let id = self.next_id;
            self.next_id = if id >= LAST_ID { FIRST_ID } else { id + 1 };
            self.tools.insert(key.clone(), Tool { id, ..Tool::default() });
        }
        let Some(t) = self.tools.get_mut(key) else { return Vec::new() };
        match event {
            ToolEvent::GivesPressure => t.gives_pressure = true,
            ToolEvent::ProximityIn { on_window } => {
                t.over = on_window;
                t.leaving = false;
            }
            ToolEvent::ProximityOut => t.leaving = t.over,
            ToolEvent::Down => {
                t.tip = true;
                t.landed = true;
            }
            ToolEvent::Up => t.tip = false,
            ToolEvent::Motion { x, y } => t.at = (x, y),
            ToolEvent::Pressure(p) => {
                t.gives_pressure = true;
                t.pressure = pressure_of(p);
            }
            ToolEvent::Tilt { x, y } => t.tilt = Some((x, y)),
            ToolEvent::Button { button, pressed } if BARREL_BUTTONS.contains(&button) => {
                let was = t.held.contains(&button);
                t.held.retain(|b| *b != button);
                if pressed {
                    t.held.push(button);
                    if !was {
                        t.presses += 1;
                    }
                }
            }
            ToolEvent::Button { .. } => {}
            ToolEvent::Frame => return frame(t),
            ToolEvent::Removed => {
                // unplugged over the window: its stroke ends and it goes
                t.leaving = t.over;
                let out = frame(t);
                self.tools.remove(key);
                return out;
            }
        }
        Vec::new()
    }
}

/// What tool `t` did in the group just ended.
fn frame(t: &mut Tool) -> Vec<PenSample> {
    let presses = std::mem::take(&mut t.presses);
    let landed = std::mem::take(&mut t.landed);
    if !t.over && !t.leaving {
        return Vec::new();
    }
    let pressure = if t.gives_pressure { t.pressure } else { 1.0 };
    let lean = t.tilt.map(|(x, y)| lean_of(x as f32, y as f32));
    let sample = |phase| PenSample { id: t.id, phase, x: t.at.0, y: t.at.1, pressure, lean };
    let mut out = Vec::new();
    let down = t.tip && !t.leaving;
    match (down, t.told_tip) {
        (true, false) => out.push(sample(PenPhase::Down)),
        (true, true) => out.push(sample(PenPhase::Move)),
        (false, true) => out.push(sample(PenPhase::Up)),
        (false, false) if landed => {
            out.push(sample(PenPhase::Down));
            out.push(sample(PenPhase::Up));
        }
        (false, false) if !t.leaving => out.push(sample(PenPhase::Hover)),
        (false, false) => {}
    }
    for _ in 0..presses {
        out.push(sample(PenPhase::Button));
    }
    t.told_tip = down;
    if t.leaving {
        out.push(sample(PenPhase::Gone));
        t.over = false;
        t.leaving = false;
        t.tip = false;
    }
    out
}

/// A pressure as the protocol gives it (0..65535) as 0..1.
pub fn pressure_of(raw: u32) -> f32 {
    raw.min(65535) as f32 / 65535.0
}

/// The lean of a pen tilted `tilt_x` degrees towards the right and `tilt_y` towards the user
/// (each -90..90): its angle from upright, and the way its top leans, clockwise from up.
pub fn lean_of(tilt_x: f32, tilt_y: f32) -> (f32, f32) {
    // short of flat, where the tangent runs off
    let tangent = |degrees: f32| degrees.clamp(-89.9, 89.9).to_radians().tan();
    let (x, y) = (tangent(tilt_x), tangent(tilt_y));
    (x.hypot(y).atan(), x.atan2(-y).rem_euclid(std::f32::consts::TAU))
}

/// The window event winit would make of `sample` (as a pen gives it on Windows), for a window at
/// `scale` physical pixels a logical one; none for a button.
pub fn window_event(sample: &PenSample, scale: f64) -> Option<winit::event::WindowEvent> {
    use winit::dpi::PhysicalPosition;
    use winit::event::{DeviceId, Force, Touch, TouchPhase, WindowEvent};
    let device_id = DeviceId::dummy();
    let location = PhysicalPosition::new(sample.x * scale, sample.y * scale);
    let pressed = Some(Force::Normalized(f64::from(sample.pressure)));
    let touch = |phase, force| WindowEvent::Touch(Touch { device_id, phase, location, force, id: sample.id });
    Some(match sample.phase {
        // a hovering pen: a touch moving that never started, no pressure
        PenPhase::Hover => touch(TouchPhase::Moved, None),
        PenPhase::Down => touch(TouchPhase::Started, pressed),
        PenPhase::Move => touch(TouchPhase::Moved, pressed),
        PenPhase::Up => touch(TouchPhase::Ended, pressed),
        PenPhase::Gone => WindowEvent::CursorLeft { device_id },
        PenPhase::Button => return None,
    })
}

/// Starts reading the pens on Wayland (nothing under X11 or elsewhere), `wake` waking the app for
/// what they do (see [`take_samples`]).
pub fn watch(window: &winit::window::Window, wake: winit::event_loop::EventLoopProxy<()>) {
    #[cfg(target_os = "linux")]
    wayland::watch(window, wake);
    #[cfg(not(target_os = "linux"))]
    let _ = (window, wake);
}

/// Stops reading the pens, before winit closes the connection they are read on.
pub fn stop() {
    #[cfg(target_os = "linux")]
    wayland::stop();
}

/// What the pens read here did since the last call.
pub fn take_samples() -> Vec<PenSample> {
    #[cfg(target_os = "linux")]
    {
        wayland::take_samples()
    }
    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}

/// The cursor the interface wants, shown for a pen over the window as for the mouse.
pub fn set_cursor(icon: egui::CursorIcon) {
    #[cfg(target_os = "linux")]
    wayland::set_cursor(icon);
    #[cfg(not(target_os = "linux"))]
    let _ = icon;
}

#[cfg(target_os = "linux")]
mod wayland;

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds `events` of tool 7, then gives what came of them.
    fn run(tools: &mut Tools<u32>, events: &[ToolEvent]) -> Vec<PenSample> {
        events.iter().flat_map(|e| tools.event(&7, *e)).collect()
    }

    fn phases(samples: &[PenSample]) -> Vec<PenPhase> {
        samples.iter().map(|s| s.phase).collect()
    }

    #[test]
    fn a_tools_events_come_out_a_frame_at_a_time_as_hovering_drawing_and_leaving() {
        use ToolEvent as E;
        let mut tools = Tools::default();
        // the tool describes itself, comes in over the window and hovers: nothing until its frame
        let near = [E::GivesPressure, E::ProximityIn { on_window: true }, E::Motion { x: 10.0, y: 20.0 }];
        assert!(run(&mut tools, &near).is_empty());
        let hover = run(&mut tools, &[E::Frame]);
        assert_eq!(phases(&hover), [PenPhase::Hover]);
        assert_eq!((hover[0].x, hover[0].y, hover[0].lean), (10.0, 20.0, None));
        assert!(reads(hover[0].id));
        // down, two moves, up: one sample each frame, however many of its axes the frame changed
        let down = run(&mut tools, &[E::Down, E::Pressure(0), E::Motion { x: 11.0, y: 20.0 }, E::Frame]);
        let moved = run(
            &mut tools,
            &[E::Pressure(65535), E::Tilt { x: 30.0, y: 0.0 }, E::Motion { x: 12.0, y: 21.0 }, E::Frame],
        );
        let pressed = run(&mut tools, &[E::Pressure(32768), E::Frame]);
        let up = run(&mut tools, &[E::Up, E::Pressure(0), E::Frame]);
        assert_eq!(phases(&down), [PenPhase::Down]);
        assert_eq!(phases(&moved), [PenPhase::Move]);
        assert_eq!(phases(&pressed), [PenPhase::Move]);
        assert_eq!(phases(&up), [PenPhase::Up]);
        // pressure 0..65535 as 0..1; the place and tilt held from frame to frame
        assert_eq!((down[0].pressure, moved[0].pressure, up[0].pressure), (0.0, 1.0, 0.0));
        assert!((pressed[0].pressure - 0.5).abs() < 1e-4);
        assert_eq!((pressed[0].x, pressed[0].y), (12.0, 21.0));
        // tilted 30° to the right: 30° from upright, leaning a quarter turn clockwise from up
        let (tilt, towards) = pressed[0].lean.unwrap();
        assert!((tilt - 30f32.to_radians()).abs() < 1e-4 && (towards - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
        // hovering again, then out of range: gone
        assert_eq!(phases(&run(&mut tools, &[E::Motion { x: 5.0, y: 5.0 }, E::Frame])), [PenPhase::Hover]);
        assert_eq!(phases(&run(&mut tools, &[E::ProximityOut, E::Frame])), [PenPhase::Gone]);
        // nothing more from it until it comes back
        assert!(run(&mut tools, &[E::Motion { x: 6.0, y: 6.0 }, E::Frame]).is_empty());
    }

    #[test]
    fn leaving_the_tablets_range_while_drawing_ends_the_stroke_and_a_quick_tap_still_draws() {
        use ToolEvent as E;
        let mut tools = Tools::default();
        run(&mut tools, &[E::ProximityIn { on_window: true }, E::Frame]);
        run(&mut tools, &[E::Down, E::Pressure(40000), E::Frame]);
        let left = run(&mut tools, &[E::ProximityOut, E::Frame]);
        assert_eq!(phases(&left), [PenPhase::Up, PenPhase::Gone]);
        // down and up within one frame: a tap
        run(&mut tools, &[E::ProximityIn { on_window: true }, E::Frame]);
        let tap = run(&mut tools, &[E::Down, E::Pressure(30000), E::Up, E::Frame]);
        assert_eq!(phases(&tap), [PenPhase::Down, PenPhase::Up]);
        // unplugged while drawing: its stroke ends too
        run(&mut tools, &[E::Down, E::Frame]);
        assert_eq!(phases(&run(&mut tools, &[E::Removed])), [PenPhase::Up, PenPhase::Gone]);
    }

    #[test]
    fn a_tool_over_another_surface_says_nothing_and_each_tool_has_its_own_pointer() {
        use ToolEvent as E;
        let mut tools = Tools::default();
        let away = [E::ProximityIn { on_window: false }, E::Motion { x: 1.0, y: 1.0 }, E::Down, E::Frame];
        assert!(run(&mut tools, &away).is_empty());
        let pen = run(&mut tools, &[E::Up, E::ProximityIn { on_window: true }, E::Frame]);
        let eraser =
            [E::ProximityIn { on_window: true }, E::Frame].iter().flat_map(|e| tools.event(&8, *e)).collect::<Vec<_>>();
        assert_ne!(pen[0].id, eraser[0].id);
        assert!(reads(pen[0].id) && reads(eraser[0].id) && !reads(0) && !reads(u64::MAX));
    }

    #[test]
    fn a_tool_without_pressure_presses_fully_and_barrel_buttons_count_once_a_press() {
        use ToolEvent as E;
        let mut tools = Tools::default();
        let down = run(&mut tools, &[E::ProximityIn { on_window: true }, E::Down, E::Frame]);
        assert_eq!(phases(&down), [PenPhase::Down]);
        assert_eq!(down[0].pressure, 1.0);
        // the first barrel button pressed, held through two frames, let go; a button not on the
        // barrel (a pad's) left out
        let press = E::Button { button: 0x14b, pressed: true };
        let pressed = run(&mut tools, &[press, E::Button { button: 0x110, pressed: true }, E::Frame]);
        assert_eq!(phases(&pressed), [PenPhase::Move, PenPhase::Button]);
        assert_eq!(phases(&run(&mut tools, &[press, E::Frame])), [PenPhase::Move]);
        let released = run(&mut tools, &[E::Button { button: 0x14b, pressed: false }, E::Frame]);
        assert_eq!(phases(&released), [PenPhase::Move]);
        let second = run(&mut tools, &[E::Button { button: 0x14c, pressed: true }, E::Frame]);
        assert_eq!(phases(&second), [PenPhase::Move, PenPhase::Button]);
    }

    #[test]
    fn a_tilt_becomes_a_lean_clockwise_from_up() {
        let (tilt, _) = lean_of(0.0, 0.0);
        assert_eq!(tilt, 0.0);
        // towards the user (down the screen) is half a turn; towards the left three quarters
        let (tilt, towards) = lean_of(0.0, 45.0);
        assert!((tilt - 45f32.to_radians()).abs() < 1e-4 && (towards - std::f32::consts::PI).abs() < 1e-4);
        let (_, towards) = lean_of(-20.0, 0.0);
        assert!((towards - 3.0 * std::f32::consts::FRAC_PI_2).abs() < 1e-4);
        // leaning across both: its true lean, more than either; flat stays short of a quarter turn
        let (tilt, towards) = lean_of(40.0, -40.0);
        assert!(tilt > 40f32.to_radians() && tilt < std::f32::consts::FRAC_PI_2);
        assert!((towards - std::f32::consts::FRAC_PI_4).abs() < 1e-4);
        let (tilt, _) = lean_of(90.0, 0.0);
        assert!(tilt < std::f32::consts::FRAC_PI_2 && tilt > 89f32.to_radians());
        assert_eq!(pressure_of(70000), 1.0);
    }

    #[test]
    fn samples_become_the_touches_a_pen_makes_on_windows() {
        use winit::event::{Force, TouchPhase, WindowEvent};
        let at = |phase, pressure| PenSample { id: FIRST_ID, phase, x: 100.0, y: 50.5, pressure, lean: None };
        let touch = |s: PenSample| match window_event(&s, 1.5) {
            Some(WindowEvent::Touch(t)) => (t.phase, t.location.x, t.location.y, t.force, t.id),
            other => panic!("{other:?}"),
        };
        let hover = touch(at(PenPhase::Hover, 0.0));
        assert_eq!(hover, (TouchPhase::Moved, 150.0, 75.75, None, FIRST_ID));
        assert_eq!(touch(at(PenPhase::Down, 0.25)).0, TouchPhase::Started);
        assert_eq!(touch(at(PenPhase::Move, 0.5)).3, Some(Force::Normalized(0.5)));
        assert_eq!(touch(at(PenPhase::Up, 0.0)).0, TouchPhase::Ended);
        assert!(matches!(window_event(&at(PenPhase::Gone, 0.0), 1.0), Some(WindowEvent::CursorLeft { .. })));
        assert!(window_event(&at(PenPhase::Button, 0.0), 1.0).is_none());
    }
}
