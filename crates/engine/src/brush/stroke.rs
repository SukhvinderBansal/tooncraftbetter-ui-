//! The stamps a brush lays along a stroke.
//!
//! The pen's samples are smoothed (less while the pen moves fast, when the brush adjusts with
//! speed), then stamps are laid along the smoothed path, one every `spacing` of the stamp's size.
//! At each place the brush's controls set the stamps: how many (stamp count), where (scatter),
//! how big (size, its jitter and pressure, tilt and speed controls), how strong (flow and the
//! opacity ceiling), turned how (rotation), the grain's depth and offset, and their colour
//! (colour dynamics, wet mix). A second brush, when the dual brush is on, lays its own stamps
//! along the same path.

use super::BrushSettings;
use crate::colour::Rgba;
use crate::geom::Vec2;

/// How fast the pen must move (canvas pixels a second) for a speed control's full effect.
pub const FULL_SPEED: f32 = 2000.0;

/// The lowest a pen's height over the surface is read at (radians): leaning further counts the
/// same.
pub const LOWEST_ALTITUDE: f32 = 0.38;

/// How much a setting follows a pressure-like input `p` (0..1): with `control` 1 it is `p`, with
/// 0 it is whole, with −1 it is whole at no pressure and nothing at full.
pub fn pressure_factor(control: f32, p: f32) -> f32 {
    let c = if control.is_finite() { control.clamp(-1.0, 1.0) } else { 0.0 };
    let p = if p.is_finite() { p.clamp(0.0, 1.0) } else { 1.0 };
    if c >= 0.0 { 1.0 - c + c * p } else { 1.0 + c * p }
}

/// One input sample in canvas pixels: pressure 0..1, tilt 0 (upright) to 1 (flat), the way the
/// pen leans on the canvas (radians, 0 toward the top, turning clockwise), and when it was taken
/// (seconds), if the input gives it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
    pub tilt: f32,
    pub orientation: f32,
    pub time: Option<f64>,
}

impl Sample {
    /// A sample with pressure and no tilt or time.
    pub fn new(x: f32, y: f32, pressure: f32) -> Sample {
        Sample { x, y, pressure, tilt: 0.0, orientation: 0.0, time: None }
    }

    fn at(self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }

    fn lerp(self, other: Sample, t: f32) -> Sample {
        Sample {
            x: self.x + (other.x - self.x) * t,
            y: self.y + (other.y - self.y) * t,
            pressure: self.pressure + (other.pressure - self.pressure) * t,
            tilt: self.tilt + (other.tilt - self.tilt) * t,
            orientation: other.orientation,
            time: other.time,
        }
    }

    fn is_finite(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.pressure.is_finite()
            && self.tilt.is_finite()
            && self.orientation.is_finite()
    }
}

/// One stamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dab {
    /// Its centre, canvas pixels.
    pub x: f32,
    pub y: f32,
    /// Half its size.
    pub radius: f32,
    /// How much it adds, 0..1.
    pub flow: f32,
    /// The most the stroke may build up to where it lands, 0..1.
    pub opacity: f32,
    /// Its turn, radians.
    pub angle: f32,
    /// The grain's origin for a grain on each stamp (canvas pixels), and how deep it bites.
    pub grain_x: f32,
    pub grain_y: f32,
    pub grain_depth: f32,
    /// Its own colour, where colour dynamics change it (else the stroke's).
    pub colour: Option<Rgba>,
    /// How much of the colour under it the stamp takes up (wet mix), 0..1.
    pub wet: f32,
    /// A stamp of the second brush (the dual brush).
    pub second: bool,
}

impl Dab {
    /// A plain round stamp: whole flow and opacity, no turn, no grain.
    pub fn round(x: f32, y: f32, radius: f32) -> Dab {
        Dab {
            x,
            y,
            radius,
            flow: 1.0,
            opacity: 1.0,
            angle: 0.0,
            grain_x: 0.0,
            grain_y: 0.0,
            grain_depth: 0.0,
            colour: None,
            wet: 0.0,
            second: false,
        }
    }
}

/// The coverage of a round stamp of `radius` and `fall_off` at `dist` from its centre, 0..1.
pub fn dab_coverage(dist: f32, radius: f32, fall_off: f32) -> f32 {
    // a stamp under a pixel wide covers part of one pixel
    let (r, scale) = if radius < 0.5 { (0.5, (radius * 2.0).max(0.0).powi(2)) } else { (radius, 1.0) };
    let edge = (r - dist + 0.5).clamp(0.0, 1.0);
    edge * fall_off_at(dist / r.max(1e-6), fall_off) * scale
}

/// How much of a stamp is left at `t` of the way out from its middle (0..1) with `fall_off`.
pub fn fall_off_at(t: f32, fall_off: f32) -> f32 {
    let f = if fall_off.is_finite() { fall_off.clamp(0.0, 1.0) } else { 0.0 };
    if f <= 0.0 {
        return 1.0;
    }
    let inner = 1.0 - f;
    if t <= inner {
        1.0
    } else {
        let u = ((t - inner) / f.max(1e-6)).clamp(0.0, 1.0);
        1.0 - u * u * (3.0 - 2.0 * u)
    }
}

/// A small fast random source, the same for the same seed (strokes replay alike).
#[derive(Clone, Debug)]
struct Random(u64);

impl Random {
    fn next(&mut self) -> f32 {
        // xorshift64*
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        ((x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 40) as f32) / (1u64 << 24) as f32
    }

    /// −1..1.
    fn signed(&mut self) -> f32 {
        self.next() * 2.0 - 1.0
    }
}

/// The colours colour dynamics mix between.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colours {
    pub primary: Rgba,
    pub secondary: Rgba,
}

/// Lays stamps along a stroke as its samples come in.
#[derive(Clone, Debug)]
pub struct StrokeBuilder {
    brush: BrushSettings,
    /// The stamp's size from the size slider, pixels.
    size: f32,
    colours: Colours,
    random: Random,
    /// The smoothed pen, where the path has reached.
    smoothed: Option<Sample>,
    /// Distance along the path since the last stamp.
    since_dab: f32,
    last_raw: Option<Sample>,
    /// The pen's speed (smoothed), canvas pixels a second, and the path's heading (radians).
    speed: f32,
    heading: f32,
    /// The stroke's own turn when the base rotation is random.
    base: f32,
    /// How much paint is left on the brush (wet mix), 1 at the start.
    paint: f32,
    second: Option<Box<StrokeBuilder>>,
    /// A smudge's strength: its stamps carry no paint, only how wet they are.
    smudge: Option<f32>,
}

impl StrokeBuilder {
    /// A stroke of `brush` at `size` pixels (the size slider's), from `seed` (strokes with the
    /// same seed and samples lay the same stamps).
    pub fn new(brush: &BrushSettings, size: f32, colours: Colours, seed: u64) -> StrokeBuilder {
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let base = if brush.random_base_rotation { random.next() * std::f32::consts::TAU } else { brush.base_rotation };
        let size = if size.is_finite() { size.max(0.1) } else { 1.0 };
        let second = brush.dual.as_ref().map(|d| {
            let mut b = (**d).clone();
            // the second brush follows the first one's smoothed path
            b.smoothing = 0.0;
            b.dual = None;
            let s = (size * brush.relative_dual_size.clamp(0.001, 5.0)).max(0.5);
            Box::new(StrokeBuilder::new(&b, s, colours, seed.wrapping_add(0x5151)))
        });
        StrokeBuilder {
            brush: brush.clone(),
            size,
            colours,
            random,
            smoothed: None,
            since_dab: 0.0,
            last_raw: None,
            speed: 0.0,
            heading: 0.0,
            base,
            paint: 1.0,
            second,
            smudge: None,
        }
    }

    /// The same stroke as a smudge at `strength` (0..1): each stamp's wetness is 0.8 of the
    /// strength (with the brush's wetness pressure control and jitter); no paint, no attack.
    pub fn smudging(mut self, strength: f32) -> StrokeBuilder {
        self.smudge = Some(if strength.is_finite() { strength.clamp(0.0, 1.0) } else { 1.0 });
        self.second = None;
        self
    }

    /// Takes the next sample and returns the stamps it lays. The first sample lays its stamps at
    /// once.
    pub fn add(&mut self, s: Sample) -> Vec<Dab> {
        if !s.is_finite() {
            return Vec::new();
        }
        if let (Some(last), Some(now)) = (self.last_raw, s.time)
            && let Some(then) = last.time
        {
            let dt = (now - then) as f32;
            if dt > 1e-4 {
                let v = last.at().distance(s.at()) / dt;
                self.speed += (v.min(FULL_SPEED * 4.0) - self.speed) * 0.4;
            }
        }
        self.last_raw = Some(s);
        let Some(from) = self.smoothed else {
            self.smoothed = Some(s);
            self.since_dab = 0.0;
            let mut out = self.stamps(s);
            if let Some(second) = self.second.as_mut() {
                second.smoothed = Some(s);
                second.last_raw = Some(s);
                out.extend(second.stamps(s).into_iter().map(|d| Dab { second: true, ..d }));
            }
            return out;
        };
        // each sample pulls the smoothed pen part of the way toward it
        let mut smoothing = self.brush.smoothing.clamp(0.0, 1.0);
        if self.brush.adjust_with_speed {
            smoothing *= 1.0 - 0.6 * self.speed_norm();
        }
        let follow = 1.0 - 0.9 * smoothing;
        let to = from.lerp(s, follow);
        self.smoothed = Some(to);
        self.walk(from, to)
    }

    /// The stroke ends: the smoothed pen catches up with the last sample, if the brush does.
    pub fn finish(&mut self) -> Vec<Dab> {
        if self.brush.catch_up
            && let (Some(from), Some(to)) = (self.smoothed, self.last_raw)
            && from.at().distance(to.at()) > 1e-3
        {
            self.smoothed = Some(to);
            return self.walk(from, to);
        }
        Vec::new()
    }

    fn speed_norm(&self) -> f32 {
        (self.speed / FULL_SPEED).clamp(0.0, 1.0)
    }

    /// How far the pen leans, 0..1: not at all while it stands higher over the surface than
    /// the lowest it is read at (0.38 rad) and the brush's tilt threshold together, wholly at
    /// that lowest.
    fn tilt(&self, s: Sample) -> f32 {
        let right = std::f32::consts::FRAC_PI_2;
        let altitude = (1.0 - s.tilt.clamp(0.0, 1.0)) * right;
        let top = (self.brush.tilt_threshold.clamp(0.0, right) + LOWEST_ALTITUDE).min(right);
        let upright = ((altitude - LOWEST_ALTITUDE) / (top - LOWEST_ALTITUDE).max(1e-6)).clamp(0.0, 1.0);
        1.0 - upright
    }

    /// A stamp's size at `s` before its jitter.
    fn nominal_diameter(&self, s: Sample) -> f32 {
        let b = &self.brush;
        let t = self.tilt(s);
        let mut d = self.size * pressure_factor(b.size_pressure, s.pressure);
        d *= 1.0 + b.size_tilt.clamp(0.0, 1.0) * t;
        d *= pressure_factor(b.size_speed, self.speed_norm());
        d.max(0.05)
    }

    /// The stamps laid at `s`.
    fn stamps(&mut self, s: Sample) -> Vec<Dab> {
        let p = s.pressure.clamp(0.0, 1.0);
        let t = self.tilt(s);
        let v = self.speed_norm();
        let count = {
            let b = &self.brush;
            let jitter = b.stamp_count_jitter.clamp(0.0, 1.0) * self.random.next();
            (b.stamp_count * pressure_factor(b.stamp_count_pressure, p) * (1.0 - jitter)).round().clamp(1.0, 10.0)
                as usize
        };
        let nominal = self.nominal_diameter(s);
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            out.push(self.stamp(s, p, t, v, nominal));
        }
        out
    }

    fn stamp(&mut self, s: Sample, p: f32, t: f32, v: f32, nominal: f32) -> Dab {
        let b = &self.brush;
        let diameter = nominal * (1.0 - b.size_jitter.clamp(0.0, 1.0) * self.random.next());
        // scatter: anywhere round the place, or only across the path
        let reach = b.scatter.clamp(0.0, 10.0) * nominal * pressure_factor(b.scatter_pressure, p);
        let (mut x, mut y) = (s.x, s.y);
        if reach > 0.0 {
            if b.scatter_all_directions {
                let a = self.random.next() * std::f32::consts::TAU;
                let r = self.random.next().sqrt() * reach;
                x += a.cos() * r;
                y += a.sin() * r;
            } else {
                let off = self.random.signed() * reach;
                x += -self.heading.sin() * off;
                y += self.heading.cos() * off;
            }
        }
        let flow = b.flow.clamp(0.01, 1.0)
            * pressure_factor(b.flow_pressure, p)
            * (1.0 - b.flow_tilt.clamp(0.0, 1.0) * t)
            * pressure_factor(b.flow_speed, v)
            * (1.0 - b.flow_jitter.clamp(0.0, 1.0) * self.random.next());
        let (lo, hi) = (b.min_opacity.clamp(0.0, 1.0), b.max_opacity.clamp(0.0, 1.0));
        let opacity = lo + (hi - lo) * pressure_factor(b.opacity_pressure, p);
        // turned with the stroke's way (above 0) or the way the pen points (below 0)
        let behaviour = b.rotation_behaviour.clamp(-1.0, 1.0);
        let follow = if behaviour >= 0.0 {
            behaviour * self.heading
        } else {
            -behaviour * (s.orientation - std::f32::consts::FRAC_PI_2)
        };
        let angle =
            self.base + follow + b.rotation_jitter.clamp(0.0, 1.0) * self.random.signed() * std::f32::consts::PI;
        let depth = (b.grain_depth
            * pressure_factor(b.grain_depth_pressure, p)
            // the grain bites deepest with the pen leaning
            * (1.0 - b.grain_depth_tilt.clamp(0.0, 1.0) * (1.0 - t))
            * pressure_factor(b.grain_depth_speed, v)
            * (1.0 - b.grain_depth_jitter.clamp(0.0, 1.0) * self.random.next()))
        .clamp(0.0, 1.0);
        let movement = b.grain_movement.clamp(0.0, 1.0);
        let (colour, wet, flow) = match self.smudge {
            Some(strength) => {
                let wet = strength
                    * 0.8
                    * pressure_factor(b.wetness_pressure, p)
                    * (1.0 - b.wetness_jitter.clamp(0.0, 1.0) * self.random.next());
                (None, wet.clamp(0.0, 1.0), flow)
            }
            None => paint_of(b, &mut self.random, &mut self.paint, self.colours, p, t, flow),
        };
        Dab {
            x,
            y,
            radius: diameter / 2.0,
            flow: flow.clamp(0.0, 1.0),
            opacity,
            angle,
            grain_x: x * movement,
            grain_y: y * movement,
            grain_depth: depth,
            colour,
            wet,
            second: false,
        }
    }

    /// Stamps from `from` to `to`, one every spacing of the stamp's size there; the second
    /// brush's along the same stretch.
    fn walk(&mut self, from: Sample, to: Sample) -> Vec<Dab> {
        let mut out = self.walk_own(from, to);
        if let Some(second) = self.second.as_mut() {
            second.smoothed = Some(to);
            second.last_raw = Some(to);
            second.speed = self.speed;
            out.extend(second.walk_own(from, to).into_iter().map(|d| Dab { second: true, ..d }));
        }
        out
    }

    fn walk_own(&mut self, from: Sample, to: Sample) -> Vec<Dab> {
        let mut out = Vec::new();
        let length = from.at().distance(to.at());
        if !(length.is_finite() && length > 0.0) {
            return out;
        }
        self.heading = (to.y - from.y).atan2(to.x - from.x);
        let spacing = self.brush.spacing.clamp(0.0, 2.0);
        let mut at = 0.0;
        // bounded: each step moves on at least a quarter pixel
        for _ in 0..1_000_000 {
            let here = from.lerp(to, at / length);
            let d = self.nominal_diameter(here);
            let step = (spacing * d).max(0.25).max(d * 0.01);
            let next = at + (step - self.since_dab);
            if next > length {
                self.since_dab += length - at;
                break;
            }
            at = next.max(at);
            self.since_dab = 0.0;
            out.extend(self.stamps(from.lerp(to, at / length)));
        }
        out
    }
}

/// A stamp's colour (colour dynamics), how much it takes up of what is under it, and its
/// flow after the wet mix's attack.
fn paint_of(
    b: &BrushSettings,
    random: &mut Random,
    paint: &mut f32,
    colours: Colours,
    p: f32,
    t: f32,
    flow: f32,
) -> (Option<Rgba>, f32, f32) {
    let mut colour = None;
    let jitter = b.colour_jitter.clamp(0.0, 1.0);
    let control = b.colour_pressure.clamp(-1.0, 1.0);
    let (hj, sj, bj) =
        (b.hue_jitter.clamp(0.0, 1.0), b.saturation_jitter.clamp(0.0, 1.0), b.brightness_jitter.clamp(0.0, 1.0));
    if jitter > 0.0 || control != 0.0 || hj > 0.0 || sj > 0.0 || bj > 0.0 {
        // toward the second colour: at random by the jitter, and by the pressure
        let by_pressure = if control >= 0.0 { control * p } else { -control * (1.0 - p) };
        let mix = (jitter * random.next() + by_pressure).clamp(0.0, 1.0);
        let (c1, c2) = (colours.primary, colours.secondary);
        let c = Rgba::new(c1.r + (c2.r - c1.r) * mix, c1.g + (c2.g - c1.g) * mix, c1.b + (c2.b - c1.b) * mix, 1.0);
        let (h, s, v) = c.to_hsv();
        let h = h + hj * random.signed() * 180.0;
        let s = (s + sj * random.signed()).clamp(0.0, 1.0);
        let v = (v + bj * random.signed()).clamp(0.0, 1.0);
        colour = Some(Rgba::from_hsv(h, s, v));
    }
    let mut wet = 0.0;
    let mut flow = flow;
    if b.wetness > 0.0 {
        wet = (b.wetness
            * pressure_factor(b.wetness_pressure, p)
            * (1.0 - b.wetness_jitter.clamp(0.0, 1.0) * random.next()))
        .clamp(0.0, 1.0);
        let attack = (b.attack
            * pressure_factor(b.attack_pressure, p)
            * (1.0 - b.attack_tilt.clamp(0.0, 1.0) * t)
            * (1.0 - b.attack_jitter.clamp(0.0, 1.0) * random.next()))
        .clamp(0.0, 1.0);
        // attack sets how much paint each stamp lays down (half way is the flow as set)
        flow *= (0.5 + attack).min(1.0);
        // the brush runs dry along the stroke unless it holds its whole load
        wet = (wet + (1.0 - *paint) * (1.0 - wet)).clamp(0.0, 1.0);
        *paint *= 1.0 - (1.0 - b.load.clamp(0.0, 1.0)) * 0.02;
    }
    (colour, wet, flow)
}

#[cfg(test)]
mod tests {
    use super::*;

    const INK: Colours = Colours { primary: Rgba::BLACK, secondary: Rgba::WHITE };

    fn brush(f: impl FnOnce(&mut BrushSettings)) -> BrushSettings {
        let mut b = BrushSettings::new_brush();
        b.smoothing = 0.0;
        f(&mut b);
        b
    }

    fn line(b: &BrushSettings, size: f32, to: f32) -> Vec<Dab> {
        let mut s = StrokeBuilder::new(b, size, INK, 7);
        let mut dabs = s.add(Sample::new(0.0, 0.0, 1.0));
        dabs.extend(s.add(Sample::new(to, 0.0, 1.0)));
        dabs.extend(s.finish());
        dabs
    }

    #[test]
    fn pressure_scales_the_size() {
        let b = brush(|b| b.size_pressure = 0.8);
        let s = StrokeBuilder::new(&b, 52.0, INK, 1);
        assert!((s.nominal_diameter(Sample::new(0.0, 0.0, 1.0)) - 52.0).abs() < 1e-4);
        assert!((s.nominal_diameter(Sample::new(0.0, 0.0, 0.0)) - 52.0 * 0.2).abs() < 1e-4);
        assert!((pressure_factor(-1.0, 1.0)).abs() < 1e-6);
        assert_eq!(pressure_factor(0.5, f32::NAN), 1.0);
    }

    #[test]
    fn stamps_are_spaced_by_a_tenth_of_their_size() {
        let b = brush(|_| {});
        let mut s = StrokeBuilder::new(&b, 52.0, INK, 1);
        let mut dabs = s.add(Sample::new(0.0, 0.0, 1.0));
        dabs.extend(s.add(Sample::new(100.0, 0.0, 1.0)));
        // 52 px stamps every 5.2 px: one at 0, then 19 more up to 98.8
        assert_eq!(dabs.len(), 20);
        assert!((dabs[1].x - 5.2).abs() < 1e-3 && (dabs[19].x - 98.8).abs() < 1e-2);
        let more = s.add(Sample::new(110.0, 0.0, 1.0));
        assert!((more[0].x - 104.0).abs() < 1e-2, "{more:?}");
    }

    #[test]
    fn smoothing_lags_and_the_end_catches_up_if_asked() {
        let b = brush(|b| b.smoothing = 1.0);
        let mut s = StrokeBuilder::new(&b, 52.0, INK, 1);
        s.add(Sample::new(0.0, 0.0, 1.0));
        let mid = s.add(Sample::new(100.0, 0.0, 1.0));
        assert!(mid.last().unwrap().x < 15.0);
        assert!(s.finish().last().unwrap().x > 94.0);
        assert!(s.finish().is_empty());
        assert!(s.add(Sample::new(f32::NAN, 0.0, 1.0)).is_empty());
        let lazy = brush(|b| {
            b.smoothing = 1.0;
            b.catch_up = false;
        });
        let mut s = StrokeBuilder::new(&lazy, 52.0, INK, 1);
        s.add(Sample::new(0.0, 0.0, 1.0));
        s.add(Sample::new(100.0, 0.0, 1.0));
        assert!(s.finish().is_empty());
    }

    #[test]
    fn scatter_and_stamp_count_spread_more_stamps() {
        let plain = line(&brush(|_| {}), 20.0, 100.0);
        let b = brush(|b| {
            b.stamp_count = 3.0;
            b.scatter = 1.0;
        });
        let many = line(&b, 20.0, 100.0);
        assert_eq!(many.len(), plain.len() * 3);
        assert!(many.iter().any(|d| d.y.abs() > 2.0));
        assert!(many.iter().all(|d| d.y.abs() <= 20.0 + 1e-3));
        // across the path only: no stamp moves along it
        let across = brush(|b| {
            b.scatter = 1.0;
            b.scatter_all_directions = false;
        });
        let dabs = line(&across, 20.0, 100.0);
        for (d, p) in dabs.iter().zip(&plain).skip(1) {
            assert!((d.x - p.x).abs() < 1e-3);
        }
    }

    #[test]
    fn jitters_vary_the_size_flow_and_turn_the_same_way_for_a_seed() {
        let b = brush(|b| {
            b.size_jitter = 1.0;
            b.flow_jitter = 0.5;
            b.rotation_jitter = 1.0;
        });
        let a = line(&b, 40.0, 200.0);
        assert!(a.iter().any(|d| d.radius < 15.0) && a.iter().all(|d| d.radius <= 20.0 + 1e-4));
        assert!(a.iter().any(|d| d.flow < 0.9) && a.iter().all(|d| d.flow >= 0.5 - 1e-4));
        assert!(a.iter().any(|d| d.angle.abs() > 0.5));
        assert_eq!(a, line(&b, 40.0, 200.0));
    }

    #[test]
    fn rotation_follows_the_stroke_and_opacity_the_pressure() {
        let b = brush(|b| {
            b.rotation_behaviour = 1.0;
            b.opacity_pressure = 1.0;
            b.min_opacity = 0.2;
        });
        let mut s = StrokeBuilder::new(&b, 10.0, INK, 1);
        s.add(Sample::new(0.0, 0.0, 0.0));
        let dabs = s.add(Sample::new(0.0, 50.0, 0.0));
        let d = dabs.last().unwrap();
        assert!((d.angle - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
        assert!((d.opacity - 0.2).abs() < 1e-4);
    }

    #[test]
    fn speed_and_colour_dynamics_take_effect() {
        let b = brush(|b| b.size_speed = 1.0);
        let mut s = StrokeBuilder::new(&b, 40.0, INK, 1);
        s.add(Sample { time: Some(0.0), ..Sample::new(0.0, 0.0, 1.0) });
        let slow = s.add(Sample { time: Some(1.0), ..Sample::new(10.0, 0.0, 1.0) });
        assert!(slow.iter().all(|d| d.radius < 5.0), "{slow:?}");
        let c = brush(|b| b.hue_jitter = 1.0);
        let mut s = StrokeBuilder::new(&c, 10.0, Colours { primary: Rgba::from_rgb_hex(0xFF0000), ..INK }, 3);
        s.add(Sample::new(0.0, 0.0, 1.0));
        let dabs = s.add(Sample::new(100.0, 0.0, 1.0));
        assert!(dabs.iter().any(|d| d.colour.is_some_and(|c| c.g > 0.2 || c.b > 0.2)));
    }

    #[test]
    fn tilt_past_the_threshold_grows_the_stamp() {
        let b = brush(|b| b.size_tilt = 1.0);
        let s = StrokeBuilder::new(&b, 20.0, INK, 1);
        assert_eq!(s.nominal_diameter(Sample { tilt: 0.2, ..Sample::new(0.0, 0.0, 1.0) }), 20.0);
        assert!(s.nominal_diameter(Sample { tilt: 1.0, ..Sample::new(0.0, 0.0, 1.0) }) > 39.0);
    }

    #[test]
    fn the_lean_counts_from_the_threshold_down_to_the_lowest_reading() {
        use std::f32::consts::FRAC_PI_2;
        let b = brush(|_| {});
        let s = StrokeBuilder::new(&b, 20.0, INK, 1);
        // the pen's tilt from upright, radians
        let lean = |from_upright: f32| s.tilt(Sample { tilt: from_upright / FRAC_PI_2, ..Sample::new(0.0, 0.0, 1.0) });
        assert_eq!(lean(0.0), 0.0);
        assert_eq!(lean(FRAC_PI_2 - LOWEST_ALTITUDE - b.tilt_threshold - 0.01), 0.0);
        assert!((lean(FRAC_PI_2 - LOWEST_ALTITUDE - b.tilt_threshold / 2.0) - 0.5).abs() < 1e-3);
        assert!(lean(FRAC_PI_2 - LOWEST_ALTITUDE + 1e-4) > 0.999);
        assert_eq!(lean(FRAC_PI_2), 1.0);
    }

    #[test]
    fn grain_bites_deeper_leaning_and_stamps_can_follow_the_pen() {
        use std::f32::consts::{FRAC_PI_2, PI};
        let b = brush(|b| {
            b.grain_depth_tilt = 1.0;
            b.rotation_behaviour = -1.0;
        });
        let mut s = StrokeBuilder::new(&b, 20.0, INK, 1);
        let upright = s.add(Sample::new(0.0, 0.0, 1.0));
        assert_eq!(upright[0].grain_depth, 0.0);
        let mut s = StrokeBuilder::new(&b, 20.0, INK, 1);
        let flat = s.add(Sample { tilt: 1.0, orientation: PI, ..Sample::new(0.0, 0.0, 1.0) });
        assert_eq!(flat[0].grain_depth, 1.0);
        // pointing down the screen turns a stamp a quarter
        assert!((flat[0].angle - FRAC_PI_2).abs() < 1e-5);
    }

    #[test]
    fn the_second_brush_lays_its_own_stamps() {
        let mut b = brush(|b| b.relative_dual_size = 0.5);
        let mut kept = None;
        b.set_dual(true, &mut kept);
        let dabs = line(&b, 40.0, 100.0);
        let second: Vec<_> = dabs.iter().filter(|d| d.second).collect();
        assert!(!second.is_empty() && second.len() < dabs.len());
        assert!(second.iter().all(|d| (d.radius - 10.0).abs() < 1e-3));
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
