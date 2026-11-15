//! Blend modes: how a value or colour on top (`s`) combines with the one under it (`b`), each
//! part 0..1, by the formulas layers are laid with (see `blending`), and the brush-only height modes.

use super::BlendMode;

/// One channel of a separable mode (the layers' formulas, clamped). The component modes (hue,
/// saturation, colour, luminosity) need all three channels: for a single value they act as Normal.
pub fn channel(mode: BlendMode, b: f32, s: f32) -> f32 {
    let (b, s) = (b.clamp(0.0, 1.0), s.clamp(0.0, 1.0));
    let v = match mode {
        BlendMode::Normal | BlendMode::Erase => s,
        BlendMode::DarkerColor => b.min(s),
        BlendMode::LighterColor => b.max(s),
        BlendMode::Hue | BlendMode::Saturation | BlendMode::Color | BlendMode::Luminosity => s,
        // a height map: the top value lowers what is under it below its middle
        BlendMode::Height => b * (2.0 * s).min(1.0),
        BlendMode::LinearHeight => b + s - 0.5,
        m => crate::blending::channel(m, b, s),
    };
    v.clamp(0.0, 1.0)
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

/// A colour (straight, 0..1) blended onto the colour under it (the layers' formulas, clamped).
pub fn colour(mode: BlendMode, b: [f32; 3], s: [f32; 3]) -> [f32; 3] {
    match mode {
        BlendMode::Hue
        | BlendMode::Saturation
        | BlendMode::Color
        | BlendMode::Luminosity
        | BlendMode::DarkerColor
        | BlendMode::LighterColor => crate::blending::mix(mode, b, s).map(|v| v.clamp(0.0, 1.0)),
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
        let lum = |c: [f32; 3]| 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
        let c = colour(BlendMode::Luminosity, red, grey);
        assert!((lum(c) - 0.5).abs() < 1e-3);
        let c = colour(BlendMode::Color, grey, red);
        assert!(c[0] > c[1] && (lum(c) - 0.5).abs() < 1e-3);
    }
}
