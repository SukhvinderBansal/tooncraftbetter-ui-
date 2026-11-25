//! Shape layers: a record's vector mask (`vmsk` or `vsms`: its path's parts and points), its fill
//! (`SoCo`, or `vscg` with a solid colour) and its stroke (`vstk`).

use super::descriptor::{Descriptor, Value, versioned};
use super::{Cursor, Record};

/// A point of a path: the control before it, the point, the control after it (canvas pixels).
pub type Knot = [[f64; 2]; 3];

/// A path's parts: each closed or not, with its points.
pub type Parts = Vec<(bool, Vec<Knot>)>;

/// A shape layer's path and style.
#[derive(Clone, Debug, PartialEq)]
pub struct PsdShapeProps {
    /// Each part: whether it is closed, and its points.
    pub subpaths: Parts,
    /// The fill's colour, 0..1 a part (none: not filled, or not a plain colour).
    pub fill: Option<[f64; 3]>,
    pub stroke: Option<PsdStrokeProps>,
    /// The mask is turned off.
    pub disabled: bool,
}

/// A shape's stroke.
#[derive(Clone, Debug, PartialEq)]
pub struct PsdStrokeProps {
    /// 0..1 a part.
    pub colour: [f64; 3],
    pub opacity: f64,
    pub width: f64,
    /// `strokeStyleButtCap`, `strokeStyleRoundJoin`, `strokeStyleAlignInside`…
    pub cap: String,
    pub join: String,
    pub align: String,
}

/// A descriptor's colour (`Clr `: red, green and blue 0..255) as 0..1.
fn colour(d: &Descriptor) -> Option<[f64; 3]> {
    let c = d.object("Clr ")?;
    let part = |k: &str| c.number(k).map(|v| (v / 255.0).clamp(0.0, 1.0));
    Some([part("Rd  ")?, part("Grn ")?, part("Bl  ")?])
}

impl Record<'_> {
    /// Its vector mask's path, for a canvas `width` × `height`: each part and its points.
    pub fn vector_path(&self, width: u32, height: u32) -> Option<(Parts, bool)> {
        let data = self.block(b"vmsk").or_else(|| self.block(b"vsms"))?;
        let mut c = Cursor::new(data);
        c.u32().ok()?;
        let flags = c.u32().ok()?;
        let (w, h) = (f64::from(width), f64::from(height));
        let fixed = |v: i32, side: f64| f64::from(v) / 16_777_216.0 * side;
        let mut parts: Parts = Vec::new();
        while c.left() >= 26 {
            let selector = c.u16().ok()?;
            let record = c.take(24).ok()?;
            let mut r = Cursor::new(record);
            match selector {
                0 | 3 => parts.push((selector == 0, Vec::new())),
                1 | 2 | 4 | 5 => {
                    let mut knot = [[0.0; 2]; 3];
                    for p in &mut knot {
                        let y = r.i32().ok()?;
                        let x = r.i32().ok()?;
                        *p = [fixed(x, w), fixed(y, h)];
                    }
                    match parts.last_mut() {
                        Some((_, points)) => points.push(knot),
                        None => parts.push((selector <= 2, vec![knot])),
                    }
                }
                _ => {}
            }
        }
        parts.retain(|(_, p)| !p.is_empty());
        Some((parts, flags & 4 != 0))
    }

    /// Its shape: path, fill and stroke, if it is a shape layer (it has a vector mask and a fill
    /// or a stroke block).
    pub fn shape(&self, width: u32, height: u32) -> Option<PsdShapeProps> {
        let fill_block = self.block(b"SoCo").or_else(|| self.block(b"vscg").map(|d| d.get(4..).unwrap_or_default()));
        let stroke_block = self.block(b"vstk");
        if fill_block.is_none() && stroke_block.is_none() {
            return None;
        }
        let (subpaths, disabled) = self.vector_path(width, height)?;
        let stroke_style = stroke_block.and_then(|d| versioned(d).ok());
        let filled = stroke_style.as_ref().and_then(|s| s.bool("fillEnabled")).unwrap_or(true);
        let fill = if filled { fill_block.and_then(|d| versioned(d).ok()).and_then(|d| colour(&d)) } else { None };
        let stroke = stroke_style.filter(|s| s.bool("strokeEnabled").unwrap_or(false)).map(|s| {
            let content = s.object("strokeStyleContent");
            let named = |k: &str| match s.get(k) {
                Some(Value::Enum(_, v)) => v.clone(),
                _ => String::new(),
            };
            PsdStrokeProps {
                colour: content.and_then(colour).unwrap_or([0.0; 3]),
                opacity: s.number("strokeStyleOpacity").map_or(1.0, |v| (v / 100.0).clamp(0.0, 1.0)),
                width: s.number("strokeStyleLineWidth").unwrap_or(1.0),
                cap: named("strokeStyleLineCapType"),
                join: named("strokeStyleLineJoinType"),
                align: named("strokeStyleLineAlignment"),
            }
        });
        Some(PsdShapeProps { subpaths, fill, stroke, disabled })
    }
}
