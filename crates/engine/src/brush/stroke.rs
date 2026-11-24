//! The stamps a brush lays along a stroke.
//!
//! The pen's samples are smoothed (less while the pen moves fast, when the brush adjusts with
//! speed), then stamps are laid along the smoothed path, one every `spacing` of the mean of two
//! neighbouring stamps' sizes, a pixel apart at least; a pen standing still lays none. At each
//! place the brush's controls set the stamps: how many and where (stamp count and scatter, only
//! with a scatter), how big (size with its jitter, pressure and speed controls, held between the
//! least and greatest size, then grown by tilt), how strong (flow and opacity), turned how
//! (rotation), how deep the grain bites, and their colour (colour dynamics, wet mix). Every setting
//! with controls takes them as one mix (see [`mix`]): they add up rather than multiply. A brush with
//! a fall-off runs out of paint along the stroke. A second brush, when the dual brush is on, lays
//! its own stamps along the same path.

use super::BrushSettings;
use super::smoothing::Smoother;
use crate::colour::Rgba;
use crate::geom::Vec2;

/// A speed of 1 is the pen moving this many canvas pixels a millisecond; speeds go up to
/// [`MOST_SPEED`].
pub const SPEED_UNIT: f32 = 10.0;
pub const MOST_SPEED: f32 = 3.0;
/// Pen times are counted in steps of this many milliseconds.
pub const TIME_STEP_MS: f64 = 4.0;
/// The least distance between stamps, pixels.
pub const LEAST_STEP: f32 = 1.0;

/// The lowest a pen's height over the surface is read at (radians): leaning further counts the
/// same.
pub const LOWEST_ALTITUDE: f32 = 0.38;

/// One setting's value under its controls: of `base`, the share the controls' weights leave
/// (1 − Σ|w|), plus `other` times what each control gives (its input `x` times its weight `w`, or
/// `1 − x` times `−w` for a weight below 0). One control alone gives what [`pressure_factor`]
/// gives; several add up. A jitter is a control whose input is a fresh random number.
pub fn mix(base: f32, other: f32, controls: &[(f32, f32)]) -> f32 {
    let mut share = 1.0;
    let mut gives = 0.0;
    for &(x, w) in controls {
        let w = if w.is_finite() { w.clamp(-1.0, 1.0) } else { 0.0 };
        let x = if x.is_finite() { x } else { 0.0 };
        share -= w.abs();
        gives += if w >= 0.0 { x * w } else { (1.0 - x) * -w };
    }
    share * base + other * gives
}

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
    /// How much it lays (its strength over what the stroke has, at full coverage; above 1 for the
    /// smallest stamps).
    pub flow: f32,
    /// The most the stroke builds up to where it lands, unless it was already past it, 0..1.
    pub opacity: f32,
    /// Its turn, radians.
    pub angle: f32,
    /// For a grain on each stamp: how far it is fixed to the canvas rather than to the stamp
    /// (0..1), and how deep it bites.
    pub grain_movement: f32,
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
            grain_movement: 1.0,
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
    /// The smoothed pen, where the path has reached, and the smoothing.
    smoothed: Option<Sample>,
    smoother: Smoother,
    /// Distance along the path since the last stamp.
    since_dab: f32,
    last_raw: Option<Sample>,
    /// The pen's speed (smoothed, in [`SPEED_UNIT`]s, 0 to [`MOST_SPEED`]) and the path's heading
    /// (radians).
    speed: f32,
    heading: f32,
    /// The stroke's own turn when the base rotation is random.
    base: f32,
    /// How much paint is left on the brush (wet mix), 1 at the start.
    paint: f32,
    /// The paint load (0..1), from the brush's Load: a fall-off drains it stamp by stamp.
    load: f32,
    /// The last stamp's size (the next step is spaced by it and the next one's), none before the
    /// first.
    last_size: Option<f32>,
    /// The smoothed place before the last one: a stretch bends through it.
    before: Option<Sample>,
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
            smoother: Smoother::new(brush.smoothing, brush.adjust_with_speed),
            since_dab: 0.0,
            last_raw: None,
            speed: 0.0,
            heading: 0.0,
            base,
            paint: 1.0,
            load: if brush.load.is_finite() { brush.load.clamp(0.0, 1.0) } else { 1.0 },
            last_size: None,
            before: None,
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

    /// Takes the next sample and returns the stamps it lays. The first sample lays one stamp at
    /// once.
    pub fn add(&mut self, s: Sample) -> Vec<Dab> {
        if !s.is_finite() {
            return Vec::new();
        }
        if let (Some(last), Some(now)) = (self.last_raw, s.time)
            && let Some(then) = last.time
        {
            // milliseconds counted in whole steps; none: the speed stays as it was
            let ms = ((now - then) * 1000.0 / TIME_STEP_MS).round() * TIME_STEP_MS;
            if ms > 0.0 && ms.is_finite() {
                let raw = (last.at().distance(s.at()) / ms as f32 / SPEED_UNIT).clamp(0.0, MOST_SPEED);
                self.speed = 0.8 * self.speed + 0.2 * raw;
            }
        }
        self.last_raw = Some(s);
        let to = self.smoother.add(s);
        let Some(from) = self.smoothed else {
            self.smoothed = Some(s);
            self.since_dab = 0.0;
            let mut out = self.first_stamp(s);
            if let Some(second) = self.second.as_mut() {
                second.smoothed = Some(s);
                second.last_raw = Some(s);
                out.extend(second.first_stamp(s).into_iter().map(|d| Dab { second: true, ..d }));
            }
            return out;
        };
        self.smoothed = Some(to);
        self.walk(from, to)
    }

    /// The stroke ends: the smoothed pen catches up with the last sample along a curve, if the
    /// brush does.
    pub fn finish(&mut self) -> Vec<Dab> {
        let mut out = Vec::new();
        if self.brush.catch_up
            && let (Some(mut from), Some(pen)) = (self.smoothed, self.last_raw)
            && from.at().distance(pen.at()) > 1e-3
        {
            for to in self.smoother.catch_up(pen) {
                out.extend(self.walk(from, to));
                from = to;
            }
            self.smoothed = Some(from);
        }
        out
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

    /// A stamp's size at `s`: the size slider's under its jitter (a fresh random number), pressure
    /// and speed controls, held between the brush's least (a pixel at least) and greatest size,
    /// then grown by the pen's lean up to ten times.
    fn size_at(&mut self, s: Sample) -> f32 {
        let u = self.random.next();
        let b = &self.brush;
        let p = s.pressure.clamp(0.0, 1.0);
        let controls = [(u, b.size_jitter), (p, b.size_pressure), (self.speed, b.size_speed)];
        let lo = b.min_size.clamp(1.0, 5000.0);
        let hi = b.max_size.clamp(lo, 5000.0);
        let d = mix(self.size, self.size, &controls).clamp(lo, hi);
        let lean = self.tilt(s).powf(2.7);
        (d * (1.0 + 9.0 * b.size_tilt.clamp(0.0, 1.0) * lean)).max(0.05)
    }

    /// The stroke's first stamp, at the first sample: one, unscattered.
    fn first_stamp(&mut self, s: Sample) -> Vec<Dab> {
        let size = self.size_at(s);
        self.last_size = Some(size);
        vec![self.stamp(s, size, (0.0, 0.0))]
    }

    /// The stamps laid at `s`, the first `size` across: as many as the stamp count gives, each
    /// scattered, when the brush scatters; else one.
    fn stamps(&mut self, s: Sample, size: f32) -> Vec<Dab> {
        let b = &self.brush;
        let p = s.pressure.clamp(0.0, 1.0);
        let scatter = b.scatter.clamp(0.0, 10.0);
        let (count, jitter, pressure) = (b.stamp_count, b.stamp_count_jitter, b.stamp_count_pressure);
        let c = b.scatter_pressure.clamp(-1.0, 1.0);
        let all = b.scatter_all_directions;
        if scatter <= 0.0 {
            return vec![self.stamp(s, size, (0.0, 0.0))];
        }
        let u = self.random.next();
        let count = mix(count, count, &[(u, jitter), (p, pressure)]).clamp(1.0, 64.0).trunc() as usize;
        let by_pressure = if c >= 0.0 { p } else { 1.0 - p };
        let reach_per_size = scatter * (1.0 - c.abs() + c.abs() * by_pressure) / 2.0;
        let mut out = Vec::with_capacity(count);
        for k in 0..count {
            // each stamp after the first its own size
            let d = if k == 0 { size } else { self.size_at(s) };
            let reach = reach_per_size * d;
            let mut off = (0.0, 0.0);
            if reach >= 1e-4 {
                let across = self.random.signed() * reach;
                let along = if all { self.random.signed() * reach } else { 0.0 };
                let (sin, cos) = self.heading.sin_cos();
                off = (cos * along - sin * across, sin * along + cos * across);
            }
            out.push(self.stamp(s, d, off));
        }
        out
    }

    /// One stamp `size` across at `s` moved by `off`.
    fn stamp(&mut self, s: Sample, size: f32, off: (f32, f32)) -> Dab {
        let b = &self.brush;
        let p = s.pressure.clamp(0.0, 1.0);
        let lean = self.tilt(s);
        let v = self.speed;
        // the paint running out below a fifth of the load (not for wet strokes)
        let wet_stroke = self.smudge.is_some() || b.wetness > 0.0;
        let load = if wet_stroke { 1.0 } else { smoothstep((self.load / 0.2).clamp(0.0, 1.0)) };
        let u = self.random.next();
        let flow_controls = [(u, b.flow_jitter), (p, b.flow_pressure), (1.0 - lean, b.flow_tilt), (v, b.flow_speed)];
        let flow = mix(b.flow, b.flow, &flow_controls).clamp(0.0, 1.0) * load;
        let (lo, hi) = (b.min_opacity.clamp(0.0, 1.0), b.max_opacity.clamp(0.0, 1.0));
        let mut opacity = mix(flow, flow, &[(p, b.opacity_pressure)]).clamp(lo.min(hi), hi);
        // the cap a stamp builds the stroke to: its opacity over its flow
        let cap = if flow > 0.0 { (opacity / flow).min(1.0) } else { 1.0 };
        // the smallest smooth stamps lay more, up to six times
        if b.anti_aliasing && size < 4.0 {
            let k = 1.0 - (size - 1.0) / 3.0;
            opacity *= (1.0 + 6.0 * k * k).clamp(1.0, 6.0);
        }
        // turned toward the stroke's way (above 0) or the way the pen points (below 0), and by a
        // jitter toward any way, each taking its share from the base
        let behaviour = b.rotation_behaviour.clamp(-1.0, 1.0);
        let way = if behaviour >= 0.0 { self.heading } else { s.orientation - std::f32::consts::FRAC_PI_2 };
        let turn = self.random.next() * std::f32::consts::TAU;
        let angle = mix(self.base, 1.0, &[(turn, b.rotation_jitter.clamp(0.0, 1.0)), (way, behaviour.abs())]);
        let u = self.random.next();
        let depth_controls = [
            (u, b.grain_depth_jitter),
            (p, b.grain_depth_pressure),
            (lean, b.grain_depth_tilt),
            (v, b.grain_depth_speed),
        ];
        let depth = mix(b.grain_depth, b.grain_depth, &depth_controls).clamp(0.0, 1.0);
        let (colour, wet, opacity) = match self.smudge {
            Some(strength) => {
                let wet = strength
                    * 0.8
                    * pressure_factor(b.wetness_pressure, p)
                    * (1.0 - b.wetness_jitter.clamp(0.0, 1.0) * self.random.next());
                (None, wet.clamp(0.0, 1.0), opacity)
            }
            None => paint_of(b, &mut self.random, &mut self.paint, self.colours, p, lean, opacity),
        };
        // a fall-off drains the load stamp by stamp
        let fall_off = b.fall_off.clamp(0.0, 1.0);
        if !(self.load >= 1.0 && fall_off <= 0.0) {
            let share = if fall_off > 0.0 { fall_off } else { 1.0 };
            self.load *= 1.0 - opacity.min(1.0) * share * (0.001 + 0.008 * fall_off);
        }
        Dab {
            x: s.x + off.0,
            y: s.y + off.1,
            radius: size / 2.0,
            flow: opacity.max(0.0),
            opacity: cap,
            angle,
            grain_movement: b.grain_movement.clamp(0.0, 1.0),
            grain_depth: depth,
            colour,
            wet,
            second: false,
        }
    }

    /// Stamps from `from` to `to`; the second brush's along the same stretch.
    fn walk(&mut self, from: Sample, to: Sample) -> Vec<Dab> {
        let path = bend(self.before, from, to);
        self.before = Some(from);
        let mut out = Vec::new();
        let mut at = from;
        for &next in &path {
            out.extend(self.walk_own(at, next));
            at = next;
        }
        if let Some(second) = self.second.as_mut() {
            second.smoothed = Some(to);
            second.last_raw = Some(to);
            second.speed = self.speed;
            let mut at = from;
            for &next in &path {
                out.extend(second.walk_own(at, next).into_iter().map(|d| Dab { second: true, ..d }));
                at = next;
            }
        }
        out
    }

    /// Stamps from `from` to `to`, each a step on from the last: the spacing of the mean of the
    /// last stamp's size and its own, a pixel at least (carried over from stretch to stretch). A
    /// stretch of no length lays none.
    fn walk_own(&mut self, from: Sample, to: Sample) -> Vec<Dab> {
        let mut out = Vec::new();
        let length = from.at().distance(to.at());
        if !(length.is_finite() && length > 0.0) {
            return out;
        }
        self.heading = (to.y - from.y).atan2(to.x - from.x);
        let spacing = self.brush.spacing.clamp(0.0, 2.0);
        let mut at = 0.0;
        // bounded: each step moves on at least a pixel
        for _ in 0..1_000_000 {
            let last = self.last_size.unwrap_or(1.0);
            // where the next stamp would be by the last one's size alone, then its own size there
            let guess = at + ((spacing * last).max(LEAST_STEP) - self.since_dab).max(0.0);
            if guess > length {
                self.since_dab += length - at;
                break;
            }
            let size = self.size_at(from.lerp(to, guess / length));
            let step = (spacing * (last + size) / 2.0).max(LEAST_STEP);
            let next = at + (step - self.since_dab).max(0.0);
            if next > length {
                self.since_dab += length - at;
                break;
            }
            at = next;
            self.since_dab = 0.0;
            self.last_size = Some(size);
            out.extend(self.stamps(from.lerp(to, at / length), size));
        }
        out
    }
}

/// How many straight pieces a bent stretch is walked in.
const BEND_PIECES: usize = 16;
/// Stretches shorter than this (pixels) stay straight.
const LEAST_BENT: f32 = 5.0;

/// The places a stretch from `from` to `to` is walked through: straight to `to`, or, when it is
/// long enough and a place `before` came first, along the curve through `before`, `from` and `to`
/// (each reached at its share of the two stretches' lengths, those shares kept between a fifth and
/// four fifths), in short straight pieces; the pressure and the rest go evenly from `from` to `to`.
fn bend(before: Option<Sample>, from: Sample, to: Sample) -> Vec<Sample> {
    let (d1, d2) = (before.map_or(0.0, |b| b.at().distance(from.at())), from.at().distance(to.at()));
    let Some(b) = before.filter(|_| d2 >= LEAST_BENT && d1 > 0.0 && (d1 + d2).is_finite()) else {
        return vec![to];
    };
    let k = (d2 / (d1 + d2)).clamp(0.2, 0.8);
    let u = 1.0 - k;
    let (p0, p1, p2) = (b.at(), from.at(), to.at());
    (1..=BEND_PIECES)
        .map(|i| {
            let t = i as f32 / BEND_PIECES as f32;
            let x = u + k * t;
            // through p0 at 0, p1 at u and p2 at 1
            let l0 = (x - u) * (x - 1.0) / u;
            let l1 = x * (x - 1.0) / (u * (u - 1.0));
            let l2 = x * (x - u) / (1.0 - u);
            let at = p0 * l0 + p1 * l1 + p2 * l2;
            let s = from.lerp(to, t);
            if i == BEND_PIECES { to } else { Sample { x: at.x, y: at.y, ..s } }
        })
        .collect()
}

/// The smooth step `3t² − 2t³` of `t` (0..1).
fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// A stamp's colour (colour dynamics), how much it takes up of what is under it, and its
/// strength after the wet mix's attack.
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
        // how much of the first colour: less at random by the jitter, and with light pressure
        let keep = mix(1.0, 1.0, &[(random.next(), jitter), (p, control)]).clamp(0.0, 1.0);
        let c = crate::colour::mix_oklab(colours.primary, colours.secondary, 1.0 - keep).with_alpha(1.0);
        // the jitters only add: the hue on round the wheel, more saturation, more brightness
        let (h, s, v) = c.to_hsv();
        let h = h + hj * random.next() * 360.0;
        let s = (s + sj * random.next()).clamp(0.0, 1.0);
        let v = (v + bj * random.next()).clamp(0.0, 1.0);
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
        let mut s = StrokeBuilder::new(&b, 52.0, INK, 1);
        assert!((s.size_at(Sample::new(0.0, 0.0, 1.0)) - 52.0).abs() < 1e-4);
        assert!((s.size_at(Sample::new(0.0, 0.0, 0.0)) - 52.0 * 0.2).abs() < 1e-4);
        assert!((pressure_factor(-1.0, 1.0)).abs() < 1e-6);
        assert_eq!(pressure_factor(0.5, f32::NAN), 1.0);
    }

    #[test]
    fn controls_add_up_and_the_size_stays_between_the_least_and_greatest() {
        let near = |a: f32, b: f32| (a - b).abs() < 1e-5;
        // one control: as the pressure factor; two add up: 80 % pressure and 50 % jitter
        assert!(near(mix(10.0, 10.0, &[(0.25, 0.8)]), 10.0 * pressure_factor(0.8, 0.25)));
        assert!(near(mix(10.0, 10.0, &[(0.5, 0.8), (0.5, 0.5)]), 10.0 * (-0.3 + 0.4 + 0.25)));
        assert!(near(mix(10.0, 10.0, &[(0.5, 0.8), (0.0, 0.5)]), 1.0));
        // a weight below 0 counts what the input leaves
        assert!(near(mix(10.0, 10.0, &[(0.25, -1.0)]), 7.5));
        // a share taken toward another value: half of 2 and half of 1 x 6
        assert!(near(mix(2.0, 1.0, &[(6.0, 0.5)]), 4.0));
        // the size held at the brush's least: 80 % pressure at none would give 10.4 px
        let b = brush(|b| {
            b.size_pressure = 0.8;
            b.min_size = 20.0;
            b.max_size = 40.0;
        });
        let mut s = StrokeBuilder::new(&b, 52.0, INK, 1);
        assert_eq!(s.size_at(Sample::new(0.0, 0.0, 0.0)), 20.0);
        assert_eq!(s.size_at(Sample::new(0.0, 0.0, 1.0)), 40.0);
        // never under a pixel
        let b = brush(|b| b.size_pressure = 1.0);
        let mut s = StrokeBuilder::new(&b, 52.0, INK, 1);
        assert_eq!(s.size_at(Sample::new(0.0, 0.0, 0.0)), 1.0);
    }

    #[test]
    fn small_brushes_step_a_pixel_and_a_still_pen_lays_nothing() {
        // a 5 px brush with no spacing: a stamp every pixel, 11 over 10 px
        let b = brush(|b| b.spacing = 0.0);
        let dabs = line(&b, 5.0, 10.0);
        assert_eq!(dabs.len(), 11, "{dabs:?}");
        assert!(dabs.windows(2).all(|w| (w[1].x - w[0].x - 1.0).abs() < 1e-4));
        // the pen standing still adds nothing
        let mut s = StrokeBuilder::new(&b, 5.0, INK, 1);
        assert_eq!(s.add(Sample::new(3.0, 3.0, 1.0)).len(), 1);
        assert!(s.add(Sample::new(3.0, 3.0, 1.0)).is_empty());
        // the step is the spacing of the mean of the last stamp's size and the next one's: from 10
        // px growing to 30 px under the pressure, the steps grow between 1 and 3 px
        let b = brush(|b| {
            b.spacing = 0.1;
            b.size_pressure = 1.0;
        });
        let mut s = StrokeBuilder::new(&b, 30.0, INK, 1);
        s.add(Sample::new(0.0, 0.0, 1.0 / 3.0));
        let dabs = s.add(Sample::new(60.0, 0.0, 1.0));
        let steps: Vec<f32> = dabs.windows(2).map(|w| w[1].x - w[0].x).collect();
        assert!(steps.windows(2).all(|w| w[1] >= w[0] - 1e-4), "{steps:?}");
        assert!(steps.first().is_some_and(|s| *s > 1.0 && *s < 1.5) && steps.iter().all(|s| *s <= 3.0 + 1e-4));
    }

    #[test]
    fn a_fall_off_runs_the_paint_out_along_the_stroke() {
        let b = brush(|b| {
            b.fall_off = 1.0;
            b.spacing = 0.0;
        });
        let dabs = line(&b, 10.0, 600.0);
        // the load loses 0.9 % a stamp: whole for 170 stamps, then fading below a fifth of it
        assert!(dabs.iter().take(170).all(|d| (d.flow - 1.0).abs() < 1e-5));
        assert!((dabs[250].flow - 0.623).abs() < 0.01, "{}", dabs[250].flow);
        assert!((dabs[400].flow - 0.266).abs() < 0.01 && dabs[600].flow < dabs[400].flow, "{}", dabs[400].flow);
        // without a fall-off the load stays whole
        let plain = line(&brush(|b| b.spacing = 0.0), 10.0, 600.0);
        assert!(plain.iter().all(|d| (d.flow - 1.0).abs() < 1e-5));
    }

    #[test]
    fn the_smallest_stamps_lay_more_and_opacity_caps_the_build_up() {
        let mut s = StrokeBuilder::new(&brush(|_| {}), 1.0, INK, 1);
        assert!((s.add(Sample::new(0.0, 0.0, 1.0))[0].flow - 6.0).abs() < 1e-5);
        let mut s = StrokeBuilder::new(&brush(|b| b.flow = 0.5), 2.5, INK, 1);
        assert!((s.add(Sample::new(0.0, 0.0, 1.0))[0].flow - 1.25).abs() < 1e-5);
        let mut s = StrokeBuilder::new(&brush(|b| b.anti_aliasing = false), 1.0, INK, 1);
        assert_eq!(s.add(Sample::new(0.0, 0.0, 1.0))[0].flow, 1.0);
        // flow 30 %, opacity pressure 100 % at half: stamps lay 15 % and build to half
        let b = brush(|b| {
            b.flow = 0.3;
            b.opacity_pressure = 1.0;
        });
        let mut s = StrokeBuilder::new(&b, 20.0, INK, 1);
        let d = s.add(Sample::new(0.0, 0.0, 0.5))[0];
        assert!((d.flow - 0.15).abs() < 1e-5 && (d.opacity - 0.5).abs() < 1e-5, "{d:?}");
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
        assert!(mid.iter().all(|d| d.x < 15.0));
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
        // a stamp count without scatter lays one stamp a place
        let stacked = brush(|b| b.stamp_count = 3.0);
        assert_eq!(line(&stacked, 20.0, 100.0).len(), plain.len());
        let b = brush(|b| {
            b.stamp_count = 3.0;
            b.scatter = 1.0;
        });
        let many = line(&b, 20.0, 100.0);
        // the first stamp alone, then three a place
        assert_eq!(many.len(), 1 + (plain.len() - 1) * 3);
        assert!(many.iter().any(|d| d.y.abs() > 2.0));
        // within half the size times the scatter, across and along (a square, not a disc)
        assert!(many.iter().all(|d| d.y.abs() <= 10.0 + 1e-3));
        let places = plain.iter().skip(1).flat_map(|p| [p, p, p]);
        let offsets: Vec<(f32, f32)> = many.iter().skip(1).zip(places).map(|(d, p)| (d.x - p.x, d.y - p.y)).collect();
        assert!(offsets.iter().all(|(x, y)| x.abs() <= 10.0 + 1e-3 && y.abs() <= 10.0 + 1e-3));
        assert!(offsets.iter().any(|(x, y)| x.hypot(*y) > 10.5), "no corner reached");
        // with jitter the count is cut down, never up
        let jittered = brush(|b| {
            b.stamp_count = 3.0;
            b.stamp_count_jitter = 1.0;
            b.scatter = 1.0;
        });
        assert!(line(&jittered, 20.0, 100.0).len() < many.len());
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
        // a whole rotation jitter: any way round, from 0 to a full turn
        assert!(a.iter().any(|d| d.angle > 3.5) && a.iter().all(|d| (0.0..std::f32::consts::TAU).contains(&d.angle)));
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
        // 200 px in 4 ms is past the fastest (3): a fifth of the way there, 0.6 of the size
        let mut s = StrokeBuilder::new(&b, 40.0, INK, 1);
        s.add(Sample { time: Some(0.0), ..Sample::new(0.0, 0.0, 1.0) });
        let fast = s.add(Sample { time: Some(0.004), ..Sample::new(200.0, 0.0, 1.0) });
        assert!((s.speed - 0.6).abs() < 1e-5 && fast.iter().all(|d| (d.radius - 12.0).abs() < 1e-3), "{fast:?}");
        // times under half a step apart don't change the speed
        s.add(Sample { time: Some(0.0055), ..Sample::new(400.0, 0.0, 1.0) });
        assert!((s.speed - 0.6).abs() < 1e-5);
        let c = brush(|b| b.hue_jitter = 1.0);
        let mut s = StrokeBuilder::new(&c, 10.0, Colours { primary: Rgba::from_rgb_hex(0xFF0000), ..INK }, 3);
        s.add(Sample::new(0.0, 0.0, 1.0));
        let dabs = s.add(Sample::new(100.0, 0.0, 1.0));
        assert!(dabs.iter().any(|d| d.colour.is_some_and(|c| c.g > 0.2 || c.b > 0.2)));
        // brightness jitter only lightens; pressure toward the second colour comes with a light touch
        let lighter = brush(|b| b.brightness_jitter = 1.0);
        let grey = Colours { primary: Rgba::from_rgb_hex(0x808080), ..INK };
        let mut s = StrokeBuilder::new(&lighter, 10.0, grey, 5);
        s.add(Sample::new(0.0, 0.0, 1.0));
        assert!(s.add(Sample::new(100.0, 0.0, 1.0)).iter().all(|d| d.colour.is_some_and(|c| c.r >= 0.5 - 1e-3)));
        let pressed = brush(|b| b.colour_pressure = 1.0);
        let mut s = StrokeBuilder::new(&pressed, 10.0, INK, 5);
        let light = s.add(Sample::new(0.0, 0.0, 0.0))[0].colour.unwrap();
        let mut s = StrokeBuilder::new(&pressed, 10.0, INK, 5);
        let heavy = s.add(Sample::new(0.0, 0.0, 1.0))[0].colour.unwrap();
        assert!(light.r > 0.99 && heavy.r < 0.01, "{light:?} {heavy:?}");
    }

    #[test]
    fn tilt_past_the_threshold_grows_the_stamp() {
        let b = brush(|b| b.size_tilt = 1.0);
        let mut s = StrokeBuilder::new(&b, 20.0, INK, 1);
        assert_eq!(s.size_at(Sample { tilt: 0.2, ..Sample::new(0.0, 0.0, 1.0) }), 20.0);
        // lying flat: ten times
        assert!((s.size_at(Sample { tilt: 1.0, ..Sample::new(0.0, 0.0, 1.0) }) - 200.0).abs() < 1e-3);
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
    fn a_long_stretch_bends_through_the_place_before() {
        let b = brush(|_| {});
        let mut s = StrokeBuilder::new(&b, 4.0, INK, 1);
        s.add(Sample::new(0.0, 0.0, 1.0));
        s.add(Sample::new(40.0, 0.0, 1.0));
        let turn = s.add(Sample::new(40.0, 40.0, 1.0));
        // straight it would keep to x 40; bent it swings out to 45 and comes back to the pen
        let most = turn.iter().map(|d| d.x).fold(0.0, f32::max);
        assert!((most - 45.0).abs() < 0.5, "{most}");
        assert!(turn.last().is_some_and(|d| (d.x - 40.0).abs() < 1.0 && (d.y - 40.0).abs() < 1.0));
        // a stretch under 5 px stays straight
        let mut s = StrokeBuilder::new(&b, 4.0, INK, 1);
        s.add(Sample::new(0.0, 0.0, 1.0));
        s.add(Sample::new(40.0, 0.0, 1.0));
        assert!(s.add(Sample::new(40.0, 4.0, 1.0)).iter().all(|d| (d.x - 40.0).abs() < 1e-4));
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
