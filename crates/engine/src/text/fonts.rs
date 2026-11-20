//! The fonts text layers are drawn in, and the resolver from a layer's font name to the face that
//! draws it.
//!
//! A text layer names its font by one string: a font's PostScript name, or "System Font" and a
//! style label for the platform's interface font at a weight. The faces built in are Inter's four
//! weights (SIL Open Font License 1.1, `assets/fonts`); Inter stands in for the interface font and
//! for any named font we don't have, at the weight and slant the name asks for. The name itself is
//! never changed, so files keep it.

use std::sync::OnceLock;

use ttf_parser::gpos::{PairAdjustment, PositioningSubtable};
use ttf_parser::{Face, GlyphId, Tag, name_id};

static INTER_REGULAR: &[u8] = include_bytes!("../../../../assets/fonts/Inter-Regular.ttf");
static INTER_MEDIUM: &[u8] = include_bytes!("../../../../assets/fonts/Inter-Medium.ttf");
static INTER_SEMIBOLD: &[u8] = include_bytes!("../../../../assets/fonts/Inter-SemiBold.ttf");
static INTER_BOLD: &[u8] = include_bytes!("../../../../assets/fonts/Inter-Bold.ttf");

/// The built-in faces' files (the interface's font too), lightest first.
pub const BUILT_IN: [&[u8]; 4] = [INTER_REGULAR, INTER_MEDIUM, INTER_SEMIBOLD, INTER_BOLD];

/// The font a new text layer names.
pub const DEFAULT_FONT: &str = "Helvetica";

/// The start of the names that mean the interface font ("System Font Bold").
pub const SYSTEM_FONT: &str = "System Font";

/// The interface font's style labels, in the order the Style list shows them.
pub const SYSTEM_STYLES: [&str; 18] = [
    "Regular",
    "Italic",
    "Thin",
    "Thin Italic",
    "ExtraLight",
    "ExtraLight Italic",
    "Light",
    "Light Italic",
    "Medium",
    "Medium Italic",
    "SemiBold",
    "SemiBold Italic",
    "Bold",
    "Bold Italic",
    "ExtraBold",
    "ExtraBold Italic",
    "Heavy",
    "Heavy Italic",
];

/// The interface font's line, ascent to descent, in ems.
pub const SYSTEM_LINE_HEIGHT: f32 = 1.1933;

/// How far an upright face is slanted to stand in for an italic one we don't have: about ten
/// degrees (across per unit up).
pub const STAND_IN_SLANT: f32 = 0.176_327;

/// One face we can draw with: its file and what it says it is.
#[derive(Debug)]
pub struct FaceEntry {
    bytes: &'static [u8],
    pub postscript: String,
    pub family: String,
    pub style: String,
    /// 100 (thin) to 900 (heavy).
    pub weight: u16,
    pub italic: bool,
    /// Its pair kerning's lookups (the `kern` feature's), in the order they apply.
    kern_lookups: Vec<u16>,
}

impl FaceEntry {
    fn new(bytes: &'static [u8]) -> Option<FaceEntry> {
        let face = Face::parse(bytes, 0).ok()?;
        let name = |ids: &[u16]| -> String {
            ids.iter()
                .find_map(|&id| face.names().into_iter().filter(|n| n.name_id == id).find_map(|n| n.to_string()))
                .unwrap_or_default()
        };
        Some(FaceEntry {
            bytes,
            postscript: name(&[name_id::POST_SCRIPT_NAME]),
            family: name(&[name_id::TYPOGRAPHIC_FAMILY, name_id::FAMILY]),
            style: name(&[name_id::TYPOGRAPHIC_SUBFAMILY, name_id::SUBFAMILY]),
            weight: face.weight().to_number(),
            italic: face.is_italic(),
            kern_lookups: kern_lookups(&face),
        })
    }

    /// The face, parsed (cheap: only its table directory is read).
    pub fn face(&self) -> Option<Face<'static>> {
        Face::parse(self.bytes, 0).ok()
    }

    /// The pair kerning between glyphs `a` and `b` in font units: what moves `b` after `a`.
    pub fn kerning(&self, face: &Face, a: GlyphId, b: GlyphId) -> i32 {
        let Some(gpos) = face.tables().gpos else { return 0 };
        let mut total = 0;
        for &i in &self.kern_lookups {
            let Some(lookup) = gpos.lookups.get(i) else { continue };
            for j in 0..lookup.subtables.len() {
                let Some(PositioningSubtable::Pair(pair)) = lookup.subtables.get::<PositioningSubtable>(j) else {
                    continue;
                };
                let Some(found) = pair_value(&pair, a, b) else { continue };
                total += i32::from(found);
                break;
            }
        }
        total
    }
}

/// The advance a pair subtable gives the first glyph of `a`, `b`; none when it doesn't take the
/// pair (the next subtable is asked then).
fn pair_value(pair: &PairAdjustment, a: GlyphId, b: GlyphId) -> Option<i16> {
    match pair {
        PairAdjustment::Format1 { coverage, sets } => {
            let set = sets.get(coverage.get(a)?)?;
            Some(set.get(b)?.0.x_advance)
        }
        PairAdjustment::Format2 { coverage, classes, matrix } => {
            coverage.get(a)?;
            let (first, _) = matrix.get((classes.0.get(a), classes.1.get(b)))?;
            Some(first.x_advance)
        }
    }
}

/// The lookups of a face's `kern` features, each once, in the order lookups apply.
fn kern_lookups(face: &Face) -> Vec<u16> {
    let Some(gpos) = face.tables().gpos else { return Vec::new() };
    let kern = Tag::from_bytes(b"kern");
    let mut out = Vec::new();
    for i in 0..gpos.features.len() {
        let Some(f) = gpos.features.get(i).filter(|f| f.tag == kern) else { continue };
        for l in f.lookup_indices {
            if !out.contains(&l) {
                out.push(l);
            }
        }
    }
    out.sort_unstable();
    out
}

/// Every face we can draw with: the built-in ones.
pub fn faces() -> &'static [FaceEntry] {
    static FACES: OnceLock<Vec<FaceEntry>> = OnceLock::new();
    FACES.get_or_init(|| BUILT_IN.iter().filter_map(|b| FaceEntry::new(b)).collect())
}

/// What a font name draws with.
#[derive(Clone, Copy, Debug)]
pub struct Font {
    pub face: &'static FaceEntry,
    /// The weight and slant the name asks for (the face may be another weight).
    pub weight: u16,
    pub italic: bool,
    /// Across per unit up given to the outlines (an italic drawn by an upright face).
    pub slant: f32,
    /// The line's parts, in ems: above the baseline, below it, and the gap to the next line.
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
    /// The interface font's style (its place in [`SYSTEM_STYLES`]), for a system name.
    pub system: Option<usize>,
    /// The name is a font we don't have, drawn by a stand-in.
    pub stand_in: bool,
}

impl Font {
    /// The line's height (ascent, descent and gap) in ems.
    pub fn line_height(&self) -> f32 {
        self.ascent + self.descent + self.leading
    }
}

/// The weight of a style label of the interface font (`"Bold Italic"` → 700).
pub fn system_weight(label: &str) -> u16 {
    match label.strip_suffix("Italic").map_or(label, str::trim_end) {
        "" | "Regular" => 400,
        "Thin" => 100,
        "ExtraLight" => 200,
        "Light" => 300,
        "Medium" => 500,
        "SemiBold" => 600,
        "Bold" => 700,
        "ExtraBold" => 800,
        "Heavy" => 900,
        _ => 400,
    }
}

/// The place in [`SYSTEM_STYLES`] of the interface font's style named by font name `name`
/// ("System Font" and one of the labels), if it is one.
pub fn system_style(name: &str) -> Option<usize> {
    let label = name.strip_prefix(SYSTEM_FONT)?.strip_prefix(' ')?;
    SYSTEM_STYLES.iter().position(|s| *s == label)
}

/// The font name of the interface font at `weight` (100 … 900, rounded to the hundred), upright
/// or italic.
pub fn system_name(weight: i64, italic: bool) -> String {
    let base = match (weight.clamp(100, 900) + 50) / 100 {
        1 => "Thin",
        2 => "ExtraLight",
        3 => "Light",
        5 => "Medium",
        6 => "SemiBold",
        7 => "Bold",
        8 => "ExtraBold",
        9 => "Heavy",
        _ => "Regular",
    };
    let label = match (base, italic) {
        ("Regular", true) => "Italic".to_owned(),
        (b, true) => format!("{b} Italic"),
        (b, false) => b.to_owned(),
    };
    format!("{SYSTEM_FONT} {label}")
}

/// The weight and slant a font's name suggests (its style words: "Avenir-HeavyOblique" → 900,
/// italic), for a stand-in.
pub fn weight_in_name(name: &str) -> (u16, bool) {
    let n = name.to_lowercase();
    let italic = n.contains("italic") || n.contains("oblique");
    // the longer words first: "extrabold" holds "bold", "extralight" holds "light"
    let words: [(&str, u16); 13] = [
        ("hairline", 100),
        ("thin", 100),
        ("ultralight", 200),
        ("extralight", 200),
        ("semibold", 600),
        ("demibold", 600),
        ("extrabold", 800),
        ("ultrabold", 800),
        ("light", 300),
        ("medium", 500),
        ("heavy", 900),
        ("black", 900),
        ("bold", 700),
    ];
    let weight = words.iter().find(|(w, _)| n.contains(w)).map_or(400, |&(_, v)| v);
    (weight, italic)
}

/// The built-in upright face nearest `weight` (the lighter one of two as near).
fn nearest(weight: u16) -> Option<&'static FaceEntry> {
    faces().iter().filter(|f| !f.italic).min_by_key(|f| (i32::from(f.weight) - i32::from(weight)).abs())
}

/// The face and line metrics font name `name` draws with: the interface font's stand-in at a
/// system name's weight (its line as tall as that font's); the face with that PostScript name; else
/// a stand-in at the weight and slant the name suggests.
pub fn resolve(name: &str) -> Option<Font> {
    let metrics = |face: &FaceEntry| -> Option<(f32, f32, f32)> {
        let f = face.face()?;
        let em = f32::from(f.units_per_em().max(1));
        Some((f32::from(f.ascender()) / em, -f32::from(f.descender()) / em, f32::from(f.line_gap()) / em))
    };
    let font = |face: &'static FaceEntry, weight: u16, italic: bool, system: Option<usize>, stand_in: bool| {
        let (mut ascent, mut descent, mut leading) = metrics(face)?;
        if system.is_some() {
            // as tall as the interface font's line, split as the stand-in splits its own
            let share = ascent / (ascent + descent).max(1e-6);
            (ascent, descent, leading) = (SYSTEM_LINE_HEIGHT * share, SYSTEM_LINE_HEIGHT * (1.0 - share), 0.0);
        }
        let slant = if italic && !face.italic { STAND_IN_SLANT } else { 0.0 };
        Some(Font { face, weight, italic, slant, ascent, descent, leading, system, stand_in })
    };
    if let Some(i) = system_style(name) {
        let label = SYSTEM_STYLES.get(i)?;
        let (weight, italic) = (system_weight(label), label.ends_with("Italic"));
        return font(nearest(weight)?, weight, italic, Some(i), false);
    }
    let exact = faces().iter().find(|f| f.postscript == name);
    if let Some(face) = exact.or_else(|| faces().iter().find(|f| f.postscript.eq_ignore_ascii_case(name))) {
        return font(face, face.weight, face.italic, None, false);
    }
    let (weight, italic) = weight_in_name(name);
    font(nearest(weight)?, weight, italic, None, true)
}

/// The font name an older record's typeface, weight and slant come to: the interface font's
/// name for "System Font"; a face of ours of that family at that weight and slant by its PostScript
/// name; else the family as it is.
pub fn legacy_name(typeface: &str, weight: i64, italic: bool) -> String {
    if typeface == SYSTEM_FONT {
        return system_name(weight, italic);
    }
    let w = weight.clamp(100, 900);
    faces()
        .iter()
        .find(|f| f.family == typeface && i64::from(f.weight) == w && f.italic == italic)
        .map_or_else(|| typeface.to_owned(), |f| f.postscript.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_faces_are_inter_s_four_weights() {
        let f = faces();
        assert_eq!(f.len(), 4);
        assert!(f.iter().all(|f| f.family == "Inter" && !f.italic), "{f:?}");
        assert_eq!(f.iter().map(|f| f.weight).collect::<Vec<_>>(), [400, 500, 600, 700]);
        assert!(f.iter().all(|f| f.postscript.starts_with("Inter-")));
        assert!(f.iter().all(|f| !f.kern_lookups.is_empty()), "Inter kerns through its positioning table");
    }

    #[test]
    fn system_names_take_the_interface_font_at_their_weight_with_its_line() {
        assert_eq!(system_style("System Font Bold"), Some(12));
        assert_eq!(system_style("System Font Heavy Italic"), Some(17));
        assert_eq!(system_style("System Font"), None);
        assert_eq!(system_style("System FontBold"), None);
        let bold = resolve("System Font Bold").unwrap();
        assert_eq!((bold.face.weight, bold.weight, bold.italic, bold.stand_in), (700, 700, false, false));
        assert!((bold.line_height() - SYSTEM_LINE_HEIGHT).abs() < 1e-5);
        assert_eq!(bold.leading, 0.0);
        // a thin one is drawn by the lightest face we have; an italic slanted
        let thin = resolve("System Font Thin Italic").unwrap();
        assert_eq!((thin.face.weight, thin.weight, thin.italic), (400, 100, true));
        assert!((thin.slant - STAND_IN_SLANT).abs() < 1e-6);
        assert_eq!(resolve("System Font Heavy").unwrap().face.weight, 700);
        assert_eq!(resolve("System Font SemiBold").unwrap().face.weight, 600);
        assert_eq!(resolve("System Font Regular").unwrap().slant, 0.0);
    }

    #[test]
    fn postscript_names_find_our_faces_and_others_get_a_stand_in() {
        let inter = resolve("Inter-SemiBold").unwrap();
        assert_eq!((inter.face.weight, inter.stand_in, inter.system), (600, false, None));
        // its own line: ascent, descent and gap from the face
        let f = inter.face.face().unwrap();
        let em = f32::from(f.units_per_em());
        assert!((inter.ascent - f32::from(f.ascender()) / em).abs() < 1e-6);
        // fonts we don't have are drawn by Inter at the weight and slant their names say
        let h = resolve(DEFAULT_FONT).unwrap();
        assert_eq!((h.face.weight, h.stand_in, h.italic), (400, true, false));
        let hb = resolve("Helvetica-BoldOblique").unwrap();
        assert_eq!((hb.face.weight, hb.italic), (700, true));
        assert!(hb.slant > 0.0);
        assert_eq!(weight_in_name("Avenir-Heavy"), (900, false));
        assert_eq!(weight_in_name("HelveticaNeue-UltraLight"), (200, false));
        assert_eq!(weight_in_name("Futura-MediumItalic"), (500, true));
        assert_eq!(weight_in_name("SomeFont-ExtraBold"), (800, false));
        assert_eq!(weight_in_name("Georgia"), (400, false));
        assert_eq!(resolve("Avenir-Medium").unwrap().face.weight, 500);
    }

    #[test]
    fn older_records_typefaces_come_to_one_name() {
        assert_eq!(legacy_name("System Font", 600, false), "System Font SemiBold");
        assert_eq!(legacy_name("System Font", 800, false), "System Font ExtraBold");
        assert_eq!(legacy_name("System Font", 400, true), "System Font Italic");
        assert_eq!(legacy_name("System Font", 700, true), "System Font Bold Italic");
        assert_eq!(legacy_name("System Font", 400, false), "System Font Regular");
        assert_eq!(legacy_name("Inter", 700, false), "Inter-Bold");
        // a family we don't have stays as it is
        assert_eq!(legacy_name("Avenir Next", 700, false), "Avenir Next");
        assert_eq!(system_name(640, false), "System Font SemiBold");
    }

    #[test]
    fn inter_kerns_pairs_from_its_positioning_table() {
        let entry = resolve("Inter-Regular").unwrap().face;
        let face = entry.face().unwrap();
        let g = |c: char| face.glyph_index(c).unwrap();
        // a capital A and V pull together; two H's don't
        assert!(entry.kerning(&face, g('A'), g('V')) < 0);
        assert_eq!(entry.kerning(&face, g('H'), g('H')), 0);
    }
}
