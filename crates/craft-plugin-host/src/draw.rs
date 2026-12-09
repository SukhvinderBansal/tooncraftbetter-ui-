//! Drawn panels: a panel a plugin draws itself, for what rows can't show (a graph, a curve to drag,
//! a preview), painted by the app with its own painter, so it needs no web view.
//!
//! - `ui.draw_panel { id, title?, size: [width, height] }` shows it ([`read_panel`]), in points.
//! - As it shows, and after `ui.redraw { panel }`, the app asks the plugin for its picture with a
//!   `draw` message ([`draw_message`]: `{ "type": "draw", "panel", "width", "height" }`), and the
//!   plugin answers on it with `ui.draw { panel, ops }`, a display list ([`read`]):
//!
//! ```json
//! { "panel": "curve", "ops": [
//!   { "op": "rect", "rect": [0, 0, 200, 100], "fill": "#202020" },
//!   { "op": "round_rect", "rect": [10, 10, 80, 30], "radius": 6, "stroke": "#ffffff80", "width": 1 },
//!   { "op": "line", "from": [0, 50], "to": [200, 50], "stroke": "#ff3b30", "width": 2 },
//!   { "op": "path", "points": [[0, 0], [10, 20], [30, 5]], "closed": true, "fill": "#34c75940" },
//!   { "op": "text", "at": [10, 90], "text": "Hello", "size": 13, "fill": "#ffffff", "align": "start" },
//!   { "op": "image", "asset": "knob.png", "rect": [150, 10, 40, 40] },
//!   { "op": "clip", "rect": [0, 0, 100, 100] },
//!   { "op": "unclip" }
//! ] }
//! ```
//!
//!   Colours are `#rrggbb` or `#rrggbbaa`; a stroke's `width` is 1 unless given; `text` sits on its
//!   baseline at `at`, `align` (`start`, `middle`, `end`) about it; an image is one of its package's
//!   `assets/` (as `assets.read` takes it); a clip holds for the ops after it, until `unclip` or the
//!   next clip. An op the app doesn't know is passed over, so newer ops don't break older apps; one
//!   it knows but that doesn't hold up refuses the whole list (`bad_arguments`, saying which), and
//!   the app keeps showing the last good picture.
//! - Touches on it go to the plugin as `pointer` messages ([`pointer_message`]), in its points.
//! - One `draw` is asked at a time ([`Drawing`]): asked again while one is out, the next follows
//!   its answer; a plugin slow to answer leaves its panel as it was, never holding up the app. One
//!   done with the message without drawing has answered nothing (the last picture stays).

use serde_json::{Value, json};

use crate::app::ApiError;
use crate::text::{safe_path, shows_plainly};

/// The most ops in one picture, points in all its paths, and characters in all its text.
pub const MOST_OPS: usize = 4096;
pub const MOST_POINTS: usize = 65_536;
pub const MOST_TEXT: usize = 16_384;

/// The farthest a coordinate may be from the panel's corner, either way.
pub const FARTHEST: f32 = 100_000.0;

/// The smallest and largest a drawn panel is, each way, in points.
pub const SMALLEST_PANEL: f32 = 40.0;
pub const LARGEST_PANEL: f32 = 2000.0;

/// A point, `[x, y]` from the panel's top left, in points.
pub type Point = [f32; 2];

/// A rectangle: its top left, width and height (none negative).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// A colour as 0xRRGGBBAA.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colour(pub u32);

impl Colour {
    /// `#rrggbb` (opaque) or `#rrggbbaa`.
    pub fn parse(text: &str) -> Option<Colour> {
        let digits = text.strip_prefix('#')?;
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let value = u32::from_str_radix(digits, 16).ok()?;
        match digits.len() {
            6 => Some(Colour((value << 8) | 0xff)),
            8 => Some(Colour(value)),
            _ => None,
        }
    }
}

/// How a shape is painted: filled, outlined (a stroke `width` wide), or both.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub fill: Option<Colour>,
    pub stroke: Option<Colour>,
    pub width: f32,
}

/// Where text sits about its point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Middle,
    End,
}

/// One thing a picture draws, checked.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// A rectangle, its corners rounded by `radius` (0 for square).
    Rect {
        rect: Rect,
        radius: f32,
        paint: Paint,
    },
    Line {
        from: Point,
        to: Point,
        colour: Colour,
        width: f32,
    },
    /// Straight lines through `points`, closed back to the first if `closed`.
    Path {
        points: Vec<Point>,
        closed: bool,
        paint: Paint,
    },
    /// `text` on its baseline at `at`, `size` points high.
    Text {
        at: Point,
        text: String,
        size: f32,
        colour: Colour,
        align: Align,
    },
    /// One of the plugin's assets (a path inside `assets/`), drawn into `rect`.
    Image {
        asset: String,
        rect: Rect,
    },
    /// What follows is drawn only inside this (none: the whole panel again).
    Clip(Option<Rect>),
}

/// A drawn panel as `ui.draw_panel` asks for it.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawPanel {
    pub id: String,
    pub title: Option<String>,
    pub width: f32,
    pub height: f32,
}

fn bad(at: usize, why: impl std::fmt::Display) -> ApiError {
    ApiError::bad(format!("ops[{at}]: {why}"))
}

fn number(value: Option<&Value>) -> Option<f32> {
    let n = value?.as_f64()? as f32;
    (n.is_finite() && n.abs() <= FARTHEST).then_some(n)
}

fn point(value: Option<&Value>) -> Option<Point> {
    match value?.as_array()?.as_slice() {
        [x, y] => Some([number(Some(x))?, number(Some(y))?]),
        _ => None,
    }
}

fn rect(value: Option<&Value>) -> Option<Rect> {
    match value?.as_array()?.as_slice() {
        [x, y, w, h] => {
            let r =
                Rect { x: number(Some(x))?, y: number(Some(y))?, width: number(Some(w))?, height: number(Some(h))? };
            (r.width >= 0.0 && r.height >= 0.0).then_some(r)
        }
        _ => None,
    }
}

/// A colour field: none if it isn't there, an error if it doesn't read.
fn colour(op: &Value, field: &str, at: usize) -> Result<Option<Colour>, ApiError> {
    match op.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let read = value.as_str().and_then(Colour::parse);
            read.map(Some).ok_or_else(|| bad(at, format!("`{field}` is a colour, #rrggbb or #rrggbbaa")))
        }
    }
}

/// A stroke's width: 1 unless given, more than 0 and at most 100.
fn width(op: &Value, at: usize) -> Result<f32, ApiError> {
    match op.get("width") {
        None => Ok(1.0),
        Some(value) => number(Some(value))
            .filter(|w| *w > 0.0 && *w <= 100.0)
            .ok_or_else(|| bad(at, "`width` is more than 0 and at most 100")),
    }
}

fn paint(op: &Value, at: usize) -> Result<Paint, ApiError> {
    let (fill, stroke) = (colour(op, "fill", at)?, colour(op, "stroke", at)?);
    if fill.is_none() && stroke.is_none() {
        return Err(bad(at, "it needs a `fill`, a `stroke` or both"));
    }
    Ok(Paint { fill, stroke, width: width(op, at)? })
}

/// A picture a plugin drew on a `draw` message (`ui.draw`'s arguments, `{ "ops": [...] }`),
/// checked: every op the app knows holding up, within the limits ([`MOST_OPS`], [`MOST_POINTS`],
/// [`MOST_TEXT`]).
pub fn read(reply: &Value) -> Result<Vec<Op>, ApiError> {
    let ops = reply.get("ops").and_then(Value::as_array).ok_or_else(|| ApiError::bad("`ops` is a list"))?;
    if ops.len() > MOST_OPS {
        return Err(ApiError::new("too_big", format!("a picture has at most {MOST_OPS} ops")));
    }
    let (mut points, mut text) = (0_usize, 0_usize);
    let mut read = Vec::with_capacity(ops.len());
    for (at, op) in ops.iter().enumerate() {
        let kind = op.get("op").and_then(Value::as_str).ok_or_else(|| bad(at, "`op` names what it draws"))?;
        let drawn = match kind {
            "rect" | "round_rect" => {
                let rect = rect(op.get("rect")).ok_or_else(|| bad(at, "`rect` is [x, y, width, height]"))?;
                let radius = match (kind, op.get("radius")) {
                    ("rect", _) => 0.0,
                    (_, value) => {
                        number(value).filter(|r| *r >= 0.0).ok_or_else(|| bad(at, "`radius` is 0 or more"))?
                    }
                };
                Op::Rect { rect, radius, paint: paint(op, at)? }
            }
            "line" => {
                let (from, to) = (point(op.get("from")), point(op.get("to")));
                let (Some(from), Some(to)) = (from, to) else { return Err(bad(at, "`from` and `to` are [x, y]")) };
                let colour = colour(op, "stroke", at)?.ok_or_else(|| bad(at, "a line needs a `stroke`"))?;
                Op::Line { from, to, colour, width: width(op, at)? }
            }
            "path" => {
                let list = op.get("points").and_then(Value::as_array).ok_or_else(|| bad(at, "`points` is a list"))?;
                points += list.len();
                if points > MOST_POINTS {
                    return Err(ApiError::new(
                        "too_big",
                        format!("a picture's paths have at most {MOST_POINTS} points"),
                    ));
                }
                let read: Option<Vec<Point>> = list.iter().map(|p| point(Some(p))).collect();
                let points_read = read.ok_or_else(|| bad(at, "each of `points` is [x, y]"))?;
                if points_read.len() < 2 {
                    return Err(bad(at, "a path has at least two points"));
                }
                let closed = op.get("closed").and_then(Value::as_bool).unwrap_or(false);
                Op::Path { points: points_read, closed, paint: paint(op, at)? }
            }
            "text" => {
                let at_point = point(op.get("at")).ok_or_else(|| bad(at, "`at` is [x, y]"))?;
                let words = op.get("text").and_then(Value::as_str).ok_or_else(|| bad(at, "`text` is text"))?;
                text += words.chars().count();
                if text > MOST_TEXT {
                    return Err(ApiError::new("too_big", format!("a picture has at most {MOST_TEXT} characters")));
                }
                // (its own panel: what it writes there names nothing of the app's, so only what
                // painters can't draw is refused)
                if words.chars().any(char::is_control) {
                    return Err(bad(at, "`text` has no control characters"));
                }
                let size = match op.get("size") {
                    None => 13.0,
                    value => number(value)
                        .filter(|s| (1.0..=200.0).contains(s))
                        .ok_or_else(|| bad(at, "`size` is 1 to 200"))?,
                };
                let colour = colour(op, "fill", at)?.unwrap_or(Colour(0xffff_ffff));
                let align = match op.get("align").and_then(Value::as_str) {
                    None | Some("start") => Align::Start,
                    Some("middle") => Align::Middle,
                    Some("end") => Align::End,
                    Some(_) => return Err(bad(at, "`align` is start, middle or end")),
                };
                Op::Text { at: at_point, text: words.to_owned(), size, colour, align }
            }
            "image" => {
                let asset = op.get("asset").and_then(Value::as_str).filter(|p| safe_path(p));
                let asset = asset.ok_or_else(|| bad(at, "`asset` is a path in its assets"))?;
                let rect = rect(op.get("rect")).ok_or_else(|| bad(at, "`rect` is [x, y, width, height]"))?;
                Op::Image { asset: asset.to_owned(), rect }
            }
            "clip" => Op::Clip(Some(rect(op.get("rect")).ok_or_else(|| bad(at, "`rect` is [x, y, width, height]"))?)),
            "unclip" => Op::Clip(None),
            // an op of a newer app: passed over
            _ => continue,
        };
        read.push(drawn);
    }
    Ok(read)
}

/// The drawn panel `ui.draw_panel` asks for, checked: an id (lowercase letters, digits, `-` and
/// `_`, at most 64, as a rows panel's), a title of at most 60 characters, a size within
/// [`SMALLEST_PANEL`] and [`LARGEST_PANEL`] each way.
pub fn read_panel(args: &Value) -> Result<DrawPanel, ApiError> {
    let id = args.get("id").and_then(Value::as_str).unwrap_or_default();
    let id_holds = !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'));
    if !id_holds {
        return Err(ApiError::bad("`id` is lowercase letters, digits, - and _ (at most 64)"));
    }
    let title = match args.get("title") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let title = value.as_str().filter(|t| shows_plainly(t, 60));
            Some(title.ok_or_else(|| ApiError::bad("`title` is plain text of at most 60 characters"))?.to_owned())
        }
    };
    let size = |value: Option<&Value>| number(value).filter(|n| (SMALLEST_PANEL..=LARGEST_PANEL).contains(n));
    let (width, height) = match args.get("size").and_then(Value::as_array).map(Vec::as_slice) {
        Some([w, h]) => (size(Some(w)), size(Some(h))),
        _ => (None, None),
    };
    let (Some(width), Some(height)) = (width, height) else {
        return Err(ApiError::bad(format!("`size` is [width, height], each {SMALLEST_PANEL} to {LARGEST_PANEL}")));
    };
    Ok(DrawPanel { id: id.to_owned(), title, width, height })
}

/// The message asking for panel `panel`'s picture at its size now.
pub fn draw_message(panel: &str, width: f32, height: f32) -> Value {
    json!({ "type": "draw", "panel": panel, "width": width, "height": height })
}

/// What a touch on a drawn panel does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
    Down,
    Move,
    Up,
    /// The touch went to something else (a gesture took it, the panel closed).
    Cancel,
}

/// The message telling the plugin a touch on panel `panel` at `at` (its points), with the pen's
/// `pressure` (0 to 1) if it has one.
pub fn pointer_message(panel: &str, pointer: Pointer, at: Point, pressure: Option<f32>) -> Value {
    let kind = match pointer {
        Pointer::Down => "down",
        Pointer::Move => "move",
        Pointer::Up => "up",
        Pointer::Cancel => "cancel",
    };
    let mut message = json!({ "type": "pointer", "panel": panel, "pointer": kind, "x": at[0], "y": at[1] });
    if let (Some(pressure), Some(m)) = (pressure.filter(|p| p.is_finite()), message.as_object_mut()) {
        m.insert("pressure".into(), json!(pressure.clamp(0.0, 1.0)));
    }
    message
}

/// One drawn panel's asking: one `draw` out at a time, asks while it's out folded into one that
/// follows its answer, and the last good picture kept.
#[derive(Debug, Default)]
pub struct Drawing {
    out: bool,
    again: bool,
    picture: Option<std::sync::Arc<Vec<Op>>>,
    problem: Option<String>,
}

impl Drawing {
    /// The panel wants drawing (it showed, changed size, or the plugin asked): whether to send a
    /// `draw` message now (false: one is out, and another follows its answer).
    pub fn ask(&mut self) -> bool {
        if self.out {
            self.again = true;
            return false;
        }
        self.out = true;
        true
    }

    /// The plugin answered the `draw` out with `reply` (`ui.draw`'s arguments; none: it was done
    /// with the message without drawing, failed or stopped): the picture kept if it holds up (else
    /// the last good one stays, and why is kept); whether to send the next `draw` now.
    pub fn answered(&mut self, reply: Option<&Value>) -> bool {
        match reply.map(read) {
            Some(Ok(ops)) => {
                self.picture = Some(std::sync::Arc::new(ops));
                self.problem = None;
            }
            Some(Err(error)) => self.problem = Some(error.message),
            None => self.problem = Some("it didn't answer".to_owned()),
        }
        self.out = std::mem::take(&mut self.again);
        self.out
    }

    /// What the panel shows: the last good picture (none before the first).
    pub fn picture(&self) -> Option<std::sync::Arc<Vec<Op>>> {
        self.picture.clone()
    }

    /// Why the last answer drew nothing new, if it didn't.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }
}

#[cfg(test)]
mod tests;
