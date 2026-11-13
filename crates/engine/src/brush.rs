//! A round brush and the stamps it lays along a stroke.
//!
//! The pen's samples are smoothed, then stamps (dabs) are laid along the smoothed path, one every
//! `spacing` of the stamp's size. Pressure scales each stamp's size, and may lower its flow.

use crate::geom::Vec2;

/// A brush's settings (the parts of the brush editor a round brush uses).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Brush {
    /// The size slider's range, pixels: its left end is `min_size`, its right end `max_size`.
    pub min_size: f32,
    pub max_size: f32,
    /// The size slider, 0..1 of the way from `min_size` to `max_size`.
    pub size: f32,
    /// The strength slider: the stroke's opacity, 0..1.
    pub strength: f32,
    /// The gap between stamps, as a fraction of a stamp's size (0..2).
    pub spacing: f32,
    /// How soft the stamp's edge is: 0 hard, 1 soft from the middle out.
    pub fall_off: f32,
    /// How much pressure sets the size, −1..1 (negative: harder presses draw smaller).
    pub size_pressure: f32,
    /// How much pressure sets each stamp's flow, −1..1.
    pub flow_pressure: f32,
    /// Each stamp's flow, 0..1.
    pub flow: f32,
    /// How much the path is smoothed, 0..1.
    pub smoothing: f32,
}

impl Brush {
    /// The default brush: round, hard, its size following the pressure.
    pub const DEFAULT: Brush = Brush {
        min_size: 1.0,
        max_size: 512.0,
        size: 0.1,
        strength: 1.0,
        spacing: 0.1,
        fall_off: 0.0,
        size_pressure: 0.8,
        flow_pressure: 0.0,
        flow: 1.0,
        smoothing: 0.1,
    };

    /// The size the slider gives, in whole pixels.
    pub fn size_px(&self) -> f32 {
        let (lo, hi) = (self.min_size.max(0.1), self.max_size.max(self.min_size.max(0.1)));
        let t = if self.size.is_finite() { self.size.clamp(0.0, 1.0) } else { 0.0 };
        (lo + t * (hi - lo)).round().max(1.0)
    }

    /// The slider position that gives `px` pixels.
    pub fn slider_for_px(&self, px: f32) -> f32 {
        let (lo, hi) = (self.min_size.max(0.1), self.max_size.max(self.min_size.max(0.1)));
        if hi - lo < 1e-6 || !px.is_finite() { 0.0 } else { ((px - lo) / (hi - lo)).clamp(0.0, 1.0) }
    }

    /// A stamp's diameter at `pressure` (0..1).
    pub fn diameter_at(&self, pressure: f32) -> f32 {
        self.size_px() * pressure_factor(self.size_pressure, pressure)
    }

    /// A stamp's flow at `pressure` (0..1).
    pub fn flow_at(&self, pressure: f32) -> f32 {
        (self.flow.clamp(0.0, 1.0) * pressure_factor(self.flow_pressure, pressure)).clamp(0.0, 1.0)
    }
}

impl Default for Brush {
    fn default() -> Brush {
        Brush::DEFAULT
    }
}

/// How much a setting follows the pressure: with `control` 1 it is the pressure, with 0 it is
/// whole, with −1 it is whole at no pressure and nothing at full.
pub fn pressure_factor(control: f32, pressure: f32) -> f32 {
    let c = if control.is_finite() { control.clamp(-1.0, 1.0) } else { 0.0 };
    let p = if pressure.is_finite() { pressure.clamp(0.0, 1.0) } else { 1.0 };
    if c >= 0.0 { 1.0 - c + c * p } else { 1.0 + c * p }
}

/// One input sample in canvas pixels, pressure 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
}

impl Sample {
    fn at(self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }

    fn lerp(self, other: Sample, t: f32) -> Sample {
        Sample {
            x: self.x + (other.x - self.x) * t,
            y: self.y + (other.y - self.y) * t,
            pressure: self.pressure + (other.pressure - self.pressure) * t,
        }
    }

    fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.pressure.is_finite()
    }
}

/// One stamp: its centre (canvas pixels), radius and flow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dab {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub flow: f32,
}

/// The coverage of a round stamp of `radius` and `fall_off` at `dist` from its centre, 0..1.
pub fn dab_coverage(dist: f32, radius: f32, fall_off: f32) -> f32 {
    // a stamp under a pixel wide covers part of one pixel
    let (r, scale) = if radius < 0.5 { (0.5, (radius * 2.0).max(0.0).powi(2)) } else { (radius, 1.0) };
    let edge = (r - dist + 0.5).clamp(0.0, 1.0);
    let f = fall_off.clamp(0.0, 1.0);
    let soft = if f <= 0.0 {
        1.0
    } else {
        let inner = r * (1.0 - f);
        if dist <= inner {
            1.0
        } else {
            let t = ((dist - inner) / (r - inner).max(1e-6)).clamp(0.0, 1.0);
            1.0 - t * t * (3.0 - 2.0 * t)
        }
    };
    edge * soft * scale
}

/// Lays stamps along a stroke as its samples come in.
#[derive(Clone, Debug)]
pub struct StrokeBuilder {
    brush: Brush,
    /// The smoothed pen, where the path has reached.
    smoothed: Option<Sample>,
    /// Distance along the path since the last stamp.
    since_dab: f32,
    last_raw: Option<Sample>,
}

impl StrokeBuilder {
    pub fn new(brush: Brush) -> StrokeBuilder {
        StrokeBuilder { brush, smoothed: None, since_dab: 0.0, last_raw: None }
    }

    /// Takes the next sample and returns the stamps it lays. The first sample lays one at once.
    pub fn add(&mut self, s: Sample) -> Vec<Dab> {
        if !s.is_finite() {
            return Vec::new();
        }
        self.last_raw = Some(s);
        let Some(from) = self.smoothed else {
            self.smoothed = Some(s);
            self.since_dab = 0.0;
            return vec![self.dab(s)];
        };
        // each sample pulls the smoothed pen part of the way toward it
        let follow = 1.0 - 0.9 * self.brush.smoothing.clamp(0.0, 1.0);
        let to = from.lerp(s, follow);
        self.smoothed = Some(to);
        self.walk(from, to)
    }

    /// The stroke ends: the smoothed pen catches up with the last sample.
    pub fn finish(&mut self) -> Vec<Dab> {
        match (self.smoothed, self.last_raw) {
            (Some(from), Some(to)) if from.at().distance(to.at()) > 1e-3 => {
                self.smoothed = Some(to);
                self.walk(from, to)
            }
            _ => Vec::new(),
        }
    }

    fn dab(&self, s: Sample) -> Dab {
        Dab { x: s.x, y: s.y, radius: self.brush.diameter_at(s.pressure) / 2.0, flow: self.brush.flow_at(s.pressure) }
    }

    /// Stamps from `from` to `to`, one every spacing of the stamp's size there.
    fn walk(&mut self, from: Sample, to: Sample) -> Vec<Dab> {
        let mut out = Vec::new();
        let length = from.at().distance(to.at());
        if !(length.is_finite() && length > 0.0) {
            return out;
        }
        let mut at = 0.0;
        // bounded: each step moves on at least a quarter pixel
        for _ in 0..1_000_000 {
            let here = from.lerp(to, at / length);
            let step = (self.brush.spacing.clamp(0.0, 2.0) * self.brush.diameter_at(here.pressure)).max(0.25);
            let next = at + (step - self.since_dab);
            if next > length {
                self.since_dab += length - at;
                break;
            }
            at = next;
            self.since_dab = 0.0;
            out.push(self.dab(from.lerp(to, at / length)));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_slider_maps_onto_whole_pixels() {
        let b = Brush::DEFAULT;
        assert_eq!(b.size_px(), 52.0);
        assert_eq!(Brush { size: 0.0, ..b }.size_px(), 1.0);
        assert_eq!(Brush { size: 1.0, ..b }.size_px(), 512.0);
        assert!((b.slider_for_px(52.1) - 0.1).abs() < 1e-3);
    }

    #[test]
    fn pressure_scales_the_size() {
        let b = Brush::DEFAULT;
        assert!((b.diameter_at(1.0) - 52.0).abs() < 1e-4);
        assert!((b.diameter_at(0.0) - 52.0 * 0.2).abs() < 1e-4);
        assert!((pressure_factor(-1.0, 1.0)).abs() < 1e-6);
        assert_eq!(pressure_factor(0.5, f32::NAN), 1.0);
    }

    #[test]
    fn stamps_are_spaced_by_a_tenth_of_their_size() {
        let mut s = StrokeBuilder::new(Brush { smoothing: 0.0, size_pressure: 0.0, ..Brush::DEFAULT });
        let mut dabs = s.add(Sample { x: 0.0, y: 0.0, pressure: 1.0 });
        dabs.extend(s.add(Sample { x: 100.0, y: 0.0, pressure: 1.0 }));
        // 52 px stamps every 5.2 px: one at 0, then 19 more up to 98.8
        assert_eq!(dabs.len(), 20);
        assert!((dabs[1].x - 5.2).abs() < 1e-3 && (dabs[19].x - 98.8).abs() < 1e-2);
        // the rest of the gap carries on into the next segment
        let more = s.add(Sample { x: 110.0, y: 0.0, pressure: 1.0 });
        assert!((more[0].x - 104.0).abs() < 1e-2, "{more:?}");
    }

    #[test]
    fn smoothing_lags_and_the_end_catches_up() {
        let mut s = StrokeBuilder::new(Brush { smoothing: 1.0, size_pressure: 0.0, ..Brush::DEFAULT });
        s.add(Sample { x: 0.0, y: 0.0, pressure: 1.0 });
        let mid = s.add(Sample { x: 100.0, y: 0.0, pressure: 1.0 });
        assert!(mid.last().unwrap().x < 15.0);
        let end = s.finish();
        assert!(end.last().unwrap().x > 94.0);
        assert!(s.finish().is_empty());
        assert!(s.add(Sample { x: f32::NAN, y: 0.0, pressure: 1.0 }).is_empty());
    }

    #[test]
    fn coverage_is_solid_inside_and_soft_at_the_edge() {
        assert_eq!(dab_coverage(0.0, 10.0, 0.0), 1.0);
        assert!((dab_coverage(10.0, 10.0, 0.0) - 0.5).abs() < 1e-6);
        assert_eq!(dab_coverage(11.0, 10.0, 0.0), 0.0);
        assert!(dab_coverage(5.0, 10.0, 1.0) < 1.0 && dab_coverage(5.0, 10.0, 1.0) > 0.0);
        assert!((dab_coverage(0.0, 0.25, 0.0) - 0.25).abs() < 1e-6);
    }
}
