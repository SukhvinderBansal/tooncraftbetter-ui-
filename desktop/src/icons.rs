//! The interface's icons, drawn by us with the painter: each in a 50-unit box, scaled to the
//! button it sits in.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
}

/// Draws `icon` centred in `rect`, in `colour`.
pub fn draw(p: &Painter, rect: Rect, icon: Icon, colour: Color32) {
    let s = rect.width().min(rect.height()) / 50.0;
    let o = rect.center() - vec2(25.0, 25.0) * s;
    let at = |x: f32, y: f32| -> Pos2 { o + vec2(x, y) * s };
    let line = |w: f32| Stroke::new(w * s, colour);
    let poly = |pts: &[(f32, f32)]| {
        p.add(Shape::convex_polygon(pts.iter().map(|&(x, y)| at(x, y)).collect(), colour, Stroke::NONE));
    };
    let outline = |pts: &[(f32, f32)], w: f32, closed: bool| {
        let pts: Vec<Pos2> = pts.iter().map(|&(x, y)| at(x, y)).collect();
        if closed {
            p.add(Shape::closed_line(pts, line(w)));
        } else {
            p.add(Shape::line(pts, line(w)));
        }
    };
    let bar =
        |x0: f32, y0: f32, x1: f32, y1: f32| p.rect_filled(Rect::from_two_pos(at(x0, y0), at(x1, y1)), 0.5 * s, colour);
    match icon {
        Icon::Burger => {
            for y in [16.0, 23.5, 31.0] {
                bar(12.5, y, 37.5, y + 3.0);
            }
        }
        Icon::Pointer => {
            poly(&[(18.0, 13.0), (33.0, 28.0), (26.5, 28.5), (30.5, 36.0), (27.5, 37.5), (23.5, 30.0), (18.0, 35.0)])
        }
        Icon::Selection => {
            // a dashed square
            let (a, b) = (14.0f32, 36.0f32);
            let mut t = a;
            while t < b {
                let u = (t + 3.0).min(b);
                outline(&[(t, a), (u, a)], 2.0, false);
                outline(&[(t, b), (u, b)], 2.0, false);
                outline(&[(a, t), (a, u)], 2.0, false);
                outline(&[(b, t), (b, u)], 2.0, false);
                t += 5.5;
            }
        }
        Icon::Brush => {
            outline(&[(36.0, 14.0), (24.5, 25.5)], 2.5, false);
            poly(&[(22.0, 26.0), (26.0, 30.0), (20.0, 36.5), (14.0, 37.0), (14.5, 32.0)]);
        }
        Icon::Eraser => {
            poly(&[(27.0, 13.0), (37.5, 23.5), (24.0, 37.0), (13.5, 26.5)]);
            let band = colour.gamma_multiply(0.45);
            p.add(Shape::convex_polygon(
                [(17.5, 22.5), (28.0, 33.0), (24.0, 37.0), (13.5, 26.5)].iter().map(|&(x, y)| at(x, y)).collect(),
                band,
                Stroke::NONE,
            ));
        }
        Icon::Smudge => {
            // a fingertip pressing down, with a smear behind it
            p.add(Shape::circle_filled(at(28.0, 21.0), 4.5 * s, colour));
            poly(&[(23.5, 21.0), (32.5, 21.0), (33.0, 33.0), (23.0, 33.0)]);
            outline(&[(13.0, 36.0), (21.0, 36.0)], 2.0, false);
            outline(&[(15.0, 31.0), (20.0, 31.0)], 2.0, false);
        }
        Icon::Fill => {
            poly(&[(14.0, 23.0), (26.0, 13.0), (35.0, 24.0), (23.0, 34.0)]);
            p.add(Shape::circle_filled(at(35.5, 32.5), 2.8 * s, colour));
            poly(&[(33.0, 31.5), (35.5, 26.5), (38.0, 31.5)]);
        }
        Icon::Pipette => {
            outline(&[(15.0, 35.0), (29.0, 21.0)], 2.0, false);
            p.add(Shape::circle_filled(at(31.5, 18.5), 4.0 * s, colour));
            outline(&[(26.0, 18.0), (32.0, 24.0)], 2.5, false);
        }
        Icon::Text => {
            bar(16.0, 14.5, 34.0, 17.5);
            bar(23.5, 14.5, 26.5, 35.5);
            bar(21.0, 33.0, 29.0, 35.5);
            bar(16.0, 14.5, 18.0, 19.5);
            bar(32.0, 14.5, 34.0, 19.5);
        }
        Icon::Path => {
            poly(&[(25.0, 13.0), (34.0, 26.0), (29.0, 37.0), (21.0, 37.0), (16.0, 26.0)]);
            p.add(Shape::circle_filled(at(25.0, 27.0), 2.2 * s, Color32::from_rgb(0x1E, 0x1E, 0x1E)));
        }
        Icon::Layers => {
            for (i, dy) in [0.0f32, 6.0, 12.0].iter().enumerate() {
                let c = if i == 0 { colour } else { colour.gamma_multiply(0.75) };
                p.add(Shape::convex_polygon(
                    [(25.0, 13.0 + dy), (38.0, 19.0 + dy), (25.0, 25.0 + dy), (12.0, 19.0 + dy)]
                        .iter()
                        .map(|&(x, y)| at(x, y))
                        .collect(),
                    c,
                    Stroke::new(1.0 * s, Color32::from_rgb(0x1E, 0x1E, 0x1E)),
                ));
            }
        }
        Icon::Properties => {
            outline(&[(13.0, 20.0), (37.0, 20.0)], 2.0, false);
            outline(&[(13.0, 30.0), (37.0, 30.0)], 2.0, false);
            p.add(Shape::circle_filled(at(30.0, 20.0), 4.0 * s, colour));
            p.add(Shape::circle_filled(at(20.0, 30.0), 4.0 * s, colour));
        }
        Icon::Trash => {
            outline(&[(16.0, 18.0), (34.0, 18.0)], 2.0, false);
            outline(&[(21.5, 18.0), (22.5, 14.0), (27.5, 14.0), (28.5, 18.0)], 1.8, false);
            outline(&[(18.0, 18.0), (19.5, 36.0), (30.5, 36.0), (32.0, 18.0)], 1.8, false);
            outline(&[(23.0, 22.0), (23.0, 32.0)], 1.5, false);
            outline(&[(27.0, 22.0), (27.0, 32.0)], 1.5, false);
        }
        Icon::Undo | Icon::Redo => {
            let flip = |x: f32| if icon == Icon::Redo { 50.0 - x } else { x };
            let arc: Vec<(f32, f32)> = (0..=12)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 12.0;
                    (flip(27.0 + 7.0 * a.cos()), 25.0 + 7.0 * a.sin())
                })
                .collect();
            let mut pts = vec![(flip(19.0), 18.0)];
            pts.extend(arc);
            pts.push((flip(22.0), 32.0));
            outline(&pts, 2.2, false);
            poly(&[(flip(14.0), 18.0), (flip(20.5), 12.5), (flip(20.5), 23.5)]);
        }
        Icon::PreviousFrame => {
            bar(13.5, 14.0, 16.5, 36.0);
            poly(&[(36.5, 14.0), (36.5, 36.0), (18.5, 25.0)]);
        }
        Icon::NextFrame => {
            bar(33.5, 14.0, 36.5, 36.0);
            poly(&[(13.5, 14.0), (31.5, 25.0), (13.5, 36.0)]);
        }
        Icon::Onion => {
            p.add(Shape::circle_filled(at(25.0, 28.0), 9.5 * s, colour));
            poly(&[(19.0, 22.0), (25.0, 12.5), (31.0, 22.0)]);
            outline(&[(25.0, 13.0), (27.5, 10.0)], 1.5, false);
        }
        Icon::Loop => {
            let arc = |from: f32, to: f32| -> Vec<(f32, f32)> {
                (0..=10)
                    .map(|i| {
                        let a = from + (to - from) * i as f32 / 10.0;
                        (25.0 + 10.0 * a.cos(), 25.0 + 8.0 * a.sin())
                    })
                    .collect()
            };
            let pi = std::f32::consts::PI;
            outline(&arc(pi * 0.15, pi * 0.95), 2.2, false);
            outline(&arc(pi * 1.15, pi * 1.95), 2.2, false);
            poly(&[(13.0, 22.0), (19.0, 25.0), (12.0, 28.5)]);
            poly(&[(37.0, 28.0), (31.0, 25.0), (38.0, 21.5)]);
        }
        Icon::FastReverse => {
            poly(&[(24.5, 16.5), (24.5, 33.5), (11.5, 25.0)]);
            poly(&[(38.0, 16.5), (38.0, 33.5), (25.0, 25.0)]);
        }
        Icon::FastForward => {
            poly(&[(12.0, 16.5), (25.0, 25.0), (12.0, 33.5)]);
            poly(&[(25.5, 16.5), (38.5, 25.0), (25.5, 33.5)]);
        }
        Icon::Play => poly(&[(17.0, 13.5), (35.5, 25.0), (17.0, 36.5)]),
        Icon::Pause => {
            bar(17.0, 14.0, 22.0, 36.0);
            bar(28.0, 14.0, 33.0, 36.0);
        }
        Icon::Eject => {
            poly(&[(14.0, 28.5), (25.0, 14.0), (36.0, 28.5)]);
            bar(14.0, 32.5, 36.0, 36.0);
        }
        Icon::UnEject => {
            poly(&[(14.0, 14.0), (36.0, 14.0), (25.0, 28.5)]);
            bar(14.0, 32.5, 36.0, 36.0);
        }
        Icon::Add => {
            outline(&[(25.0, 17.0), (25.0, 33.0)], 1.6, false);
            outline(&[(17.0, 25.0), (33.0, 25.0)], 1.6, false);
        }
        Icon::Magnet => {
            // a horseshoe opening to the right, its ends capped
            let pts: Vec<(f32, f32)> = (0..=12)
                .map(|i| {
                    let a = std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 12.0;
                    (24.0 + 8.0 * a.cos(), 25.0 + 8.0 * a.sin())
                })
                .collect();
            let mut all = vec![(31.0, 33.0), (24.0, 33.0)];
            all.extend(pts);
            all.push((31.0, 17.0));
            outline(&all, 3.5, false);
            bar(31.0, 14.5, 36.0, 19.5);
            bar(31.0, 30.5, 36.0, 35.5);
        }
        Icon::Hierarchy => {
            outline(&[(25.0, 17.0), (25.0, 25.0), (17.0, 25.0), (17.0, 33.0)], 1.5, false);
            outline(&[(25.0, 25.0), (33.0, 25.0), (33.0, 33.0)], 1.5, false);
            for (x, y) in [(25.0, 16.5), (17.0, 33.5), (33.0, 33.5)] {
                p.add(Shape::circle_filled(at(x, y), 3.5 * s, colour));
            }
        }
        Icon::Keyframe => poly(&[(25.0, 18.5), (31.5, 25.0), (25.0, 31.5), (18.5, 25.0)]),
        Icon::Eye | Icon::EyeClosed => {
            let lid = |sign: f32| -> Vec<(f32, f32)> {
                (0..=12)
                    .map(|i| {
                        let t = i as f32 / 12.0;
                        (14.0 + 22.0 * t, 25.0 + sign * 8.0 * (std::f32::consts::PI * t).sin())
                    })
                    .collect()
            };
            outline(&lid(1.0), 1.6, false);
            if icon == Icon::Eye {
                outline(&lid(-1.0), 1.6, false);
                p.add(Shape::circle_filled(at(25.0, 25.0), 3.5 * s, colour));
            } else {
                for x in [18.0, 25.0, 32.0] {
                    outline(&[(x, 31.0), (x + (x - 25.0) * 0.2, 34.0)], 1.4, false);
                }
            }
        }
        Icon::Fullscreen => {
            outline(&[(27.0, 23.0), (36.0, 14.0)], 1.5, false);
            outline(&[(30.0, 14.0), (36.0, 14.0), (36.0, 20.0)], 1.5, false);
            outline(&[(23.0, 27.0), (14.0, 36.0)], 1.5, false);
            outline(&[(14.0, 30.0), (14.0, 36.0), (20.0, 36.0)], 1.5, false);
        }
        Icon::Disclosure => poly(&[(20.0, 19.5), (30.0, 25.0), (20.0, 30.5)]),
    }
}

/// A disc of `colour` with a thin grey ring: the colour button.
pub fn colour_disc(p: &Painter, centre: Pos2, colour: Color32) {
    p.circle_filled(centre, 15.0, colour);
    p.circle_stroke(centre, 15.0, Stroke::new(1.0, Color32::from_rgb(0x70, 0x70, 0x70)));
}
