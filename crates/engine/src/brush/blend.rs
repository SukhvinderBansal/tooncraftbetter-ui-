//! Blend modes: how a value or colour on top (`s`) combines with the one under it (`b`), each
//! part 0..1, by the usual definitions of these modes.

use super::BlendMode;

/// One channel of a separable mode. The component modes (hue, saturation, colour, luminosity)
/// need all three channels: for a single value they act as Normal.
pub fn channel(mode: BlendMode, b: f32, s: f32) -> f32 {
    let (b, s) = (b.clamp(0.0, 1.0), s.clamp(0.0, 1.0));
    let v = match mode {
        BlendMode::Normal | BlendMode::Erase => s,
        BlendMode::Darken => b.min(s),
        BlendMode::Multiply => b * s,
        BlendMode::ColorBurn => {
            if b >= 1.0 {
                1.0
            } else if s <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - b) / s).min(1.0)
            }
        }
        BlendMode::LinearBurn => b + s - 1.0,
        BlendMode::DarkerColor => b.min(s),
        BlendMode::Lighten | BlendMode::LighterColor => b.max(s),
        BlendMode::Screen => b + s - b * s,
        BlendMode::ColorDodge => {
            if b <= 0.0 {
                0.0
            } else if s >= 1.0 {
                1.0
            } else {
                (b / (1.0 - s)).min(1.0)
            }
        }
        BlendMode::Add => b + s,
        BlendMode::Overlay => hard_light(s, b),
        BlendMode::SoftLight => soft_light(b, s),
        BlendMode::HardLight => hard_light(b, s),
        BlendMode::VividLight => {
            if s <= 0.5 {
                channel(BlendMode::ColorBurn, b, 2.0 * s)
            } else {
                channel(BlendMode::ColorDodge, b, 2.0 * s - 1.0)
            }
        }
        BlendMode::LinearLight => b + 2.0 * s - 1.0,
        BlendMode::PinLight => {
            if s <= 0.5 {
                b.min(2.0 * s)
            } else {
                b.max(2.0 * s - 1.0)
            }
        }
        BlendMode::HardMix => {
            if b + s >= 1.0 {
                1.0
            } else {
                0.0
            }
        }
        BlendMode::Difference => (b - s).abs(),
        BlendMode::Exclusion => b + s - 2.0 * b * s,
        BlendMode::Subtract => b - s,
        BlendMode::Divide => {
            if s <= 0.0 {
                if b > 0.0 { 1.0 } else { 0.0 }
            } else {
                b / s
            }
        }
        BlendMode::Hue | BlendMode::Saturation | BlendMode::Color | BlendMode::Luminosity => s,
        // a height map: the top value lowers what is under it below its middle
        BlendMode::Height => b * (2.0 * s).min(1.0),
        BlendMode::LinearHeight => b + s - 0.5,
    };
    v.clamp(0.0, 1.0)
}

fn hard_light(b: f32, s: f32) -> f32 {
    if s <= 0.5 { b * 2.0 * s } else { channel(BlendMode::Screen, b, 2.0 * s - 1.0) }
}

fn soft_light(b: f32, s: f32) -> f32 {
    if s <= 0.5 {
        b - (1.0 - 2.0 * s) * b * (1.0 - b)
    } else {
        let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
        b + (2.0 * s - 1.0) * (d - b)
    }
}

/// A grain's value over a stamp's coverage: the grain blended onto full coverage, so that white
/// grain leaves the stamp whole and black takes it away under Multiply.
pub fn grain(mode: BlendMode, coverage: f32, grain: f32) -> f32 {
    match mode {
        BlendMode::Normal => coverage * grain,
        // the grain's darkness is taken away from the stamp
        BlendMode::Subtract => (coverage - (1.0 - grain)).max(0.0),
        BlendMode::Height => {
            // the stamp's coverage is a depth: grain below it is filled, above it left
            if grain >= 1.0 - coverage { coverage.min(1.0) } else { 0.0 }
        }
        BlendMode::LinearHeight => ((coverage + grain - 1.0) * 2.0).clamp(0.0, 1.0).min(coverage),
        m => channel(m, coverage, grain),
    }
}

fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn clip_colour(c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut out = c;
    if n < 0.0 && l - n > 1e-6 {
        out = out.map(|v| l + (v - l) * l / (l - n));
    }
    if x > 1.0 && x - l > 1e-6 {
        out = out.map(|v| l + (v - l) * (1.0 - l) / (x - l));
    }
    out
}

fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    clip_colour(c.map(|v| v + d))
}

fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let max = c[0].max(c[1]).max(c[2]);
    let min = c[0].min(c[1]).min(c[2]);
    if max - min <= 1e-6 {
        return [0.0; 3];
    }
    c.map(|v| (v - min) * s / (max - min))
}

/// A colour (straight, 0..1) blended onto the colour under it.
pub fn colour(mode: BlendMode, b: [f32; 3], s: [f32; 3]) -> [f32; 3] {
    match mode {
        BlendMode::Hue => set_lum(set_sat(s, sat(b)), lum(b)),
        BlendMode::Saturation => set_lum(set_sat(b, sat(s)), lum(b)),
        BlendMode::Color => set_lum(s, lum(b)),
        BlendMode::Luminosity => set_lum(b, lum(s)),
        BlendMode::DarkerColor => {
            if lum(s) < lum(b) {
                s
            } else {
                b
            }
        }
        BlendMode::LighterColor => {
            if lum(s) > lum(b) {
                s
            } else {
                b
            }
        }
        m => [channel(m, b[0], s[0]), channel(m, b[1], s[1]), channel(m, b[2], s[2])],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_common_modes_blend_as_defined() {
        assert_eq!(channel(BlendMode::Multiply, 0.5, 0.5), 0.25);
        assert_eq!(channel(BlendMode::Screen, 0.5, 0.5), 0.75);
        assert_eq!(channel(BlendMode::Add, 0.7, 0.7), 1.0);
        assert_eq!(channel(BlendMode::Subtract, 0.7, 0.2), 0.5);
        assert_eq!(channel(BlendMode::Difference, 0.2, 0.7), 0.5);
        assert_eq!(channel(BlendMode::Overlay, 0.25, 1.0), 0.5);
        assert_eq!(channel(BlendMode::Normal, f32::NAN, 0.3), 0.3);
    }

    #[test]
    fn white_grain_keeps_the_stamp_and_black_takes_it() {
        for m in [BlendMode::Multiply, BlendMode::Subtract, BlendMode::LinearBurn] {
            assert!((grain(m, 0.8, 1.0) - 0.8).abs() < 1e-6, "{m:?}");
            assert_eq!(grain(m, 0.8, 0.0), 0.0, "{m:?}");
        }
    }

    #[test]
    fn component_modes_take_the_parts_they_name() {
        let red = [1.0, 0.0, 0.0];
        let grey = [0.5, 0.5, 0.5];
        // a grey's colour over red: grey with red's brightness (the red stays where it was)
        let c = colour(BlendMode::Luminosity, red, grey);
        assert!((lum(c) - 0.5).abs() < 1e-3);
        let c = colour(BlendMode::Color, grey, red);
        assert!(c[0] > c[1] && (lum(c) - 0.5).abs() < 1e-3);
    }
}
