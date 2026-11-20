//! The fonts text layers can name beside the built-in one: the app's Fonts folder (the fonts the
//! user imported, read at start), the system's fonts where the platform lets us read them, Import
//! Font (files copied into the Fonts folder and taken in at once), and the Typeface list pushed
//! over the Properties panel, each row's name drawn in its own font.

use std::path::{Path, PathBuf};

use tooncraft_engine::text::fonts;
use tooncraft_engine::text::layout::draw_name;

use crate::editor::text::typeface_face;
use crate::{ImportFile, Session, Thumbnail};

/// The Typeface list: the names, and the selected text layer's typeface's place among them.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct TypefacePage {
    pub names: Vec<String>,
    pub chosen: Option<u32>,
}

/// What Import Font took in: the families of the faces now ours, and a line for each file it
/// couldn't take.
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct FontImport {
    pub families: Vec<String>,
    pub failed: Vec<String>,
}

/// The Typeface page's sizes (interface units, from the page's top) and the shares of the
/// foreground colour its button is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct TypefaceLooks {
    /// The Import Font button: its top, its inset from either side, its height, corners and label.
    pub button_top: f32,
    pub button_inset: f32,
    pub button_height: f32,
    pub button_radius: f32,
    pub button_label_size: f32,
    /// The foreground colour's alpha for the button's ground and for its label.
    pub button_fill_alpha: f32,
    pub button_label_alpha: f32,
    /// Where the list starts, and each row (a line under each) and its name's size.
    pub list_top: f32,
    pub row: f32,
    pub label_size: f32,
}

/// The page's header (the way back) is as tall as the pushed pages'; the button under it.
const BUTTON_TOP: f32 = 50.0;
/// The list starts this far under the button's top.
const LIST_UNDER_BUTTON: f32 = 50.0;
/// Each row's name: its font at this size.
pub const TYPEFACE_LABEL: f32 = 20.0;

#[uniffi::export]
pub fn typeface_looks() -> TypefaceLooks {
    TypefaceLooks {
        button_top: BUTTON_TOP,
        button_inset: 14.0,
        button_height: 44.0,
        button_radius: 8.0,
        button_label_size: 20.0,
        button_fill_alpha: 0.1,
        button_label_alpha: 0.9,
        list_top: BUTTON_TOP + LIST_UNDER_BUTTON,
        row: crate::brush_sizes().picker_row,
        label_size: TYPEFACE_LABEL,
    }
}

/// Typeface `name` drawn in its own font (see [`typeface_face`]) at the rows' size, `scale`
/// pixels a unit: white, its alpha the ink (premultiplied RGBA), as tall as the font's line.
/// None when its font can't be read.
#[uniffi::export]
pub fn typeface_label(name: String, scale: f32) -> Option<Thumbnail> {
    let face = typeface_face(&name)?;
    let (width, height, pixels) = draw_name(face, &name, TYPEFACE_LABEL * scale)?;
    Some(Thumbnail { width, height, pixels })
}

/// A font file of our own for samples and tests: built-in face `face` (lightest first) under
/// family `family` and PostScript name `postscript`, its style "Regular".
pub fn sample_font(face: usize, family: &str, postscript: &str) -> Option<Vec<u8>> {
    fonts::renamed_copy(fonts::BUILT_IN.get(face)?, family, "Regular", postscript)
}

/// The endings of the files Import Font offers, for a file dialog's filter.
#[uniffi::export]
pub fn font_import_endings() -> Vec<String> {
    fonts::FONT_ENDINGS.iter().map(|e| (*e).to_owned()).collect()
}

/// The kinds of file Import Font's picker offers, as the system's media types (fonts are often
/// handed over as plain data; what isn't a font is told).
#[uniffi::export]
pub fn font_import_types() -> Vec<String> {
    [
        "font/ttf",
        "font/otf",
        "font/collection",
        "font/sfnt",
        "application/x-font-ttf",
        "application/x-font-otf",
        "application/vnd.ms-opentype",
        "application/font-sfnt",
        "application/octet-stream",
    ]
    .map(str::to_owned)
    .to_vec()
}

/// How deep in the system's font folders font files are looked for.
const SYSTEM_DEPTH: usize = 4;

/// The folders the platform keeps its fonts in, those readable by apps.
pub fn system_font_folders() -> Vec<PathBuf> {
    let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let home = var("HOME");
    let mut out: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "android") {
        out.extend(["/system/fonts", "/product/fonts"].map(PathBuf::from));
    } else if cfg!(target_os = "windows") {
        out.extend(var("WINDIR").or_else(|| var("SystemRoot")).map(|w| w.join("Fonts")));
        out.extend(var("LOCALAPPDATA").map(|l| l.join("Microsoft").join("Windows").join("Fonts")));
    } else if cfg!(target_os = "macos") {
        out.extend(["/System/Library/Fonts", "/Library/Fonts"].map(PathBuf::from));
        out.extend(home.map(|h| h.join("Library").join("Fonts")));
    } else {
        out.extend(["/usr/share/fonts", "/usr/local/share/fonts"].map(PathBuf::from));
        out.extend(
            var("XDG_DATA_HOME")
                .or_else(|| home.as_ref().map(|h| h.join(".local").join("share")))
                .map(|d| d.join("fonts")),
        );
        out.extend(home.map(|h| h.join(".fonts")));
    }
    out
}

/// The ending a font file of `bytes` takes: a collection's, OpenType's with CFF outlines, else
/// TrueType's.
fn sniffed_ending(bytes: &[u8]) -> &'static str {
    match bytes.get(..4) {
        Some(b"ttcf") => "ttc",
        Some(b"OTTO") => "otf",
        _ => "ttf",
    }
}

/// Where an imported font file named `name` goes in `dir`: its own name (folders left out, unsafe
/// characters made underscores, a font's ending added when it has none), or that name with a
/// number where another file has it; the file already there when it holds the same bytes.
fn place_for(dir: &Path, name: &str, bytes: &[u8]) -> Option<PathBuf> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = base.chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    let clean = clean.trim().trim_start_matches('.');
    let (stem, ending) = match clean.rsplit_once('.') {
        Some((s, e)) if fonts::FONT_ENDINGS.iter().any(|f| e.eq_ignore_ascii_case(f)) => (s, e.to_lowercase()),
        _ => (clean, sniffed_ending(bytes).to_owned()),
    };
    let stem = if stem.trim().is_empty() { "Font" } else { stem.trim() };
    (1..1000).find_map(|k| {
        let file = if k == 1 { format!("{stem}.{ending}") } else { format!("{stem} {k}.{ending}") };
        let path = dir.join(file);
        match std::fs::read(&path) {
            Ok(had) => (had == bytes).then_some(path),
            Err(_) => (!path.exists()).then_some(path),
        }
    })
}

/// Copies one picked font file into Fonts folder `dir` (written whole: beside, then moved in) and
/// registers it. Returns the families of its faces, or why it wasn't taken.
fn import_one(dir: Option<&Path>, file: &ImportFile) -> Result<Vec<String>, String> {
    if fonts::faces_in(&file.bytes).is_empty() {
        return Err("not a font this app can draw".to_owned());
    }
    let dir = dir.ok_or("there is no Fonts folder")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = place_for(dir, &file.name, &file.bytes).ok_or("too many fonts of that name")?;
    if !path.exists() {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let beside = dir.join(format!(".{name}.new"));
        std::fs::write(&beside, &file.bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&beside, &path).map_err(|e| {
            let _ = std::fs::remove_file(&beside);
            e.to_string()
        })?;
    }
    let mut families: Vec<String> = Vec::new();
    for f in fonts::register_file(&path) {
        if !families.contains(&f.family) {
            families.push(f.family.clone());
        }
    }
    if families.is_empty() {
        return Err("its file couldn't be read back".to_owned());
    }
    Ok(families)
}

#[uniffi::export]
impl Session {
    /// Reads the fonts kept in `path` (the app's Fonts folder, made when a font is first
    /// imported) and keeps imported fonts there from now on. Text layers naming them are drawn
    /// in them at once.
    pub fn set_font_folder(&self, path: String) {
        let dir = PathBuf::from(path);
        let before = fonts::generation();
        fonts::register_folder(&dir, 1);
        self.with(|st| {
            st.font_dir = Some(dir);
            if fonts::generation() != before {
                st.editor.redraw_texts();
            }
        });
    }

    /// Takes in the system's fonts (the platform's font folders apps may read) for text layers
    /// and the Typeface list; text layers naming them are drawn in them at once. Reads only each
    /// file's names; may take a moment, so an app can call it off its interface's thread. Returns
    /// how many faces were new.
    pub fn use_system_fonts(&self) -> u32 {
        let before = fonts::generation();
        let n: usize = system_font_folders().iter().map(|d| fonts::register_folder(d, SYSTEM_DEPTH)).sum();
        if fonts::generation() != before {
            self.edit(|e| e.redraw_texts());
        }
        u32::try_from(n).unwrap_or(u32::MAX)
    }

    /// Import Font: the font files a picker handed over (TrueType, OpenType, collections),
    /// copied into the Fonts folder and taken in at once; text layers naming them are drawn in
    /// them. What isn't a font (or couldn't be kept) is told of in a line.
    pub fn import_fonts(&self, files: Vec<ImportFile>) -> FontImport {
        let dir = self.with(|st| st.font_dir.clone());
        let before = fonts::generation();
        let mut report = FontImport::default();
        for file in &files {
            match import_one(dir.as_deref(), file) {
                Ok(families) => {
                    for f in families {
                        if !report.families.contains(&f) {
                            report.families.push(f);
                        }
                    }
                }
                Err(why) => report.failed.push(format!("{}: {why}", file.name)),
            }
        }
        if fonts::generation() != before {
            self.edit(|e| e.redraw_texts());
        }
        report
    }

    /// The Typeface list of the selected text layer, pushed over the Properties panel by its Font
    /// card's Typeface row; none when no text layer is selected.
    pub fn typeface_page(&self) -> Option<TypefacePage> {
        self.edit(|e| {
            let (names, chosen) = e.typeface_list()?;
            Some(TypefacePage { names, chosen: chosen.and_then(|c| u32::try_from(c).ok()) })
        })
    }

    /// Typeface `index` of the list picked for the selected text layer (the page stays). One undo
    /// step; whether it changed.
    pub fn choose_typeface(&self, index: u32) -> bool {
        self.edit(|e| e.choose_typeface(index as usize))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{EffectControl, EffectRowKind};
    use tooncraft_engine::text::fonts::{BUILT_IN, renamed_copy};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tooncraft-core-fonts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// A session whose selected layer is a text layer (typed "Hi" by the text tool).
    fn with_text() -> std::sync::Arc<Session> {
        let s = Session::new();
        s.edit(|e| {
            e.set_viewport(crate::editor::Viewport { width: 800.0, height: 600.0, density: 1.0, insets: [0.0; 4] });
            e.tap_tool(crate::editor::Tool::Text);
            let at = e.view().to_screen().apply(tooncraft_engine::geom::Vec2::new(200.0, 200.0));
            assert!(e.stroke_begin(at, 1.0));
            e.stroke_end();
            e.text_insert("Hi");
            e.end_text_edit();
        });
        s
    }

    fn font_of(s: &Session) -> String {
        s.edit(|e| {
            let i = e.selected_drawing_layer();
            e.current_drawing().unwrap().layers[i].text.as_ref().unwrap().font.clone()
        })
    }

    #[test]
    fn import_font_copies_the_files_into_the_fonts_folder_and_takes_them_in() {
        let dir = temp_dir("import");
        let s = with_text();
        s.set_font_folder(dir.to_string_lossy().into_owned());
        let regular = renamed_copy(BUILT_IN[0], "Tc Import", "Regular", "TcImport-Regular").unwrap();
        let bold = renamed_copy(BUILT_IN[3], "Tc Import", "Bold", "TcImport-Bold").unwrap();
        // before: the family isn't listed
        let page = s.typeface_page().unwrap();
        assert!(!page.names.contains(&"Tc Import".to_owned()));
        let report = s.import_fonts(vec![
            ImportFile { name: "TcImport-Regular.ttf".into(), bytes: regular.clone() },
            ImportFile { name: "folder/TcImport Bold".into(), bytes: bold.clone() },
            ImportFile { name: "notes.txt".into(), bytes: b"not a font".to_vec() },
        ]);
        assert_eq!(report.families, ["Tc Import"]);
        assert_eq!(report.failed, ["notes.txt: not a font this app can draw"]);
        // copied in, the second given a font's ending; nothing else written
        let mut kept: Vec<String> =
            std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        kept.sort();
        assert_eq!(kept, ["TcImport Bold.ttf", "TcImport-Regular.ttf"]);
        assert_eq!(std::fs::read(dir.join("TcImport-Regular.ttf")).unwrap(), regular);
        // listed now, in order, and picked: its regular face, its two styles
        let page = s.typeface_page().unwrap();
        let i = page.names.iter().position(|n| n == "Tc Import").unwrap();
        let mut sorted = page.names.clone();
        sorted.sort();
        assert_eq!(page.names, sorted, "by their characters' codes");
        assert!(s.choose_typeface(i as u32));
        assert_eq!(font_of(&s), "TcImport-Regular");
        let i = s.typeface_page().unwrap().names.iter().position(|n| n == "Tc Import").unwrap();
        assert_eq!(s.typeface_page().unwrap().chosen, Some(i as u32), "its own typeface left the list");
        let cards = s.edit(|e| e.text_cards());
        let EffectRowKind::Choice { options, .. } = &cards[0].rows[1].kind else { panic!() };
        assert_eq!(options, &["Regular", "Bold"]);
        assert!(s.edit(|e| e.choose_effect_option(false, 0, EffectControl::TextStyle, 1)));
        assert_eq!(font_of(&s), "TcImport-Bold");
        // the same file again: kept once; another file of the same name: a numbered copy
        let again = s.import_fonts(vec![ImportFile { name: "TcImport-Regular.ttf".into(), bytes: regular }]);
        assert_eq!((again.families.as_slice(), again.failed.len()), (["Tc Import".to_owned()].as_slice(), 0));
        let other = renamed_copy(BUILT_IN[1], "Tc Import Two", "Medium", "TcImportTwo-Medium").unwrap();
        let two = s.import_fonts(vec![ImportFile { name: "TcImport-Regular.ttf".into(), bytes: other }]);
        assert_eq!(two.families, ["Tc Import Two"]);
        assert!(dir.join("TcImport-Regular 2.ttf").exists());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);
        // kept for next time: a new session reading the folder lists the family
        let next = with_text();
        next.set_font_folder(dir.to_string_lossy().into_owned());
        assert!(next.typeface_page().unwrap().names.contains(&"Tc Import Two".to_owned()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_a_fonts_folder_nothing_is_imported() {
        let s = Session::new();
        let font = renamed_copy(BUILT_IN[0], "Tc Nowhere", "Regular", "TcNowhere-Regular").unwrap();
        let report = s.import_fonts(vec![ImportFile { name: "a.ttf".into(), bytes: font }]);
        assert!(report.families.is_empty());
        assert_eq!(report.failed, ["a.ttf: there is no Fonts folder"]);
        assert!(s.typeface_page().is_none(), "no text layer selected");
    }

    #[test]
    fn a_text_naming_a_font_found_later_is_drawn_in_it_at_once() {
        let dir = temp_dir("later");
        std::fs::create_dir_all(&dir).unwrap();
        // a text in a font we don't have: drawn by the stand-in (Inter Regular)
        let s = with_text();
        let i = s.edit(|e| e.selected_drawing_layer());
        let pixels = |s: &Session| s.edit(|e| e.current_drawing().unwrap().layers[i].pixels.clone());
        s.edit(|e| {
            let d = e.current_drawing_mut().unwrap();
            d.layers[i].text.as_mut().unwrap().font = "TcLater-Wide".into();
            d.layers[i].redraw();
        });
        let stand_in = pixels(&s);
        let revision = s.edit(|e| e.revision());
        // the font arrives in the Fonts folder: drawn bold now, the canvas told
        let bold = renamed_copy(BUILT_IN[3], "Tc Later", "Wide", "TcLater-Wide").unwrap();
        std::fs::write(dir.join("TcLater-Wide.ttf"), bold).unwrap();
        s.set_font_folder(dir.to_string_lossy().into_owned());
        let drawn = pixels(&s);
        assert_ne!(drawn, stand_in);
        assert!(drawn.painted_bounds().width() > stand_in.painted_bounds().width());
        assert_ne!(s.edit(|e| e.revision()), revision);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn imported_names_are_made_safe_and_given_a_font_s_ending() {
        let dir = temp_dir("names");
        std::fs::create_dir_all(&dir).unwrap();
        let ttf = BUILT_IN[0];
        let name = |n: &str, bytes: &[u8]| {
            place_for(&dir, n, bytes).unwrap().file_name().unwrap().to_string_lossy().into_owned()
        };
        assert_eq!(name("Fancy.TTF", ttf), "Fancy.ttf");
        assert_eq!(name("C:\\Users\\me\\Fancy.otf", ttf), "Fancy.otf");
        assert_eq!(name("a/b/Fancy", ttf), "Fancy.ttf");
        assert_eq!(name("..hidden.ttf", ttf), "hidden.ttf");
        assert_eq!(name("what?.ttf", ttf), "what_.ttf");
        assert_eq!(name("", ttf), "Font.ttf");
        assert_eq!(name("Many", b"ttcf...."), "Many.ttc");
        assert_eq!(name("Cff", b"OTTO...."), "Cff.otf");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_typeface_row_is_drawn_in_its_own_font() {
        // System Font and a family we don't have in the interface font; Inter in Inter
        let system = typeface_label("System Font".into(), 2.0).unwrap();
        assert_eq!(system.pixels.len(), (system.width * system.height * 4) as usize);
        assert!(system.pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
        // 20 units at 2 pixels a unit: about 48 pixels tall (Inter's line at 40 px)
        assert!((44..54).contains(&system.height), "{}", system.height);
        let missing = typeface_label("Avenir".into(), 1.0).unwrap();
        assert!(missing.width > 0 && missing.height > 0);
        // a family's row in its own face: the same name drawn bold has more ink
        let dir = temp_dir("rows");
        std::fs::create_dir_all(&dir).unwrap();
        let bold = renamed_copy(BUILT_IN[3], "Tc Rows", "Bold", "TcRows-Bold").unwrap();
        std::fs::write(dir.join("rows.ttf"), bold).unwrap();
        fonts::register_folder(&dir, 1);
        let ink = |t: &Thumbnail| t.pixels.as_chunks::<4>().0.iter().map(|p| u64::from(p[3])).sum::<u64>();
        let own = typeface_label("Tc Rows".into(), 1.0).unwrap();
        let (w, h, px) = draw_name(&fonts::built_in()[0], "Tc Rows", TYPEFACE_LABEL).unwrap();
        let plain = Thumbnail { width: w, height: h, pixels: px };
        assert!(ink(&own) > ink(&plain) * 11 / 10);
        let looks = typeface_looks();
        assert_eq!(
            (looks.button_top, looks.button_height, looks.list_top, looks.label_size),
            (50.0, 44.0, 100.0, 20.0)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_system_s_font_folders_are_the_platform_s() {
        let dirs = system_font_folders();
        assert!(!dirs.is_empty());
        if cfg!(target_os = "windows") {
            assert!(dirs[0].ends_with("Fonts"));
        }
    }
}
