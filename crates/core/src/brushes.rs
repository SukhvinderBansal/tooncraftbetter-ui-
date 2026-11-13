//! The brush library: collections of brushes (our own default set, and the user's changes kept in
//! a folder of brush files), and which brush each brush tool holds.

use std::path::{Path, PathBuf};

use tooncraft_engine::brush::{BlendMode, BrushMode, BrushSettings, GrainMode, file};
use tooncraft_engine::colour::Rgba;
use tooncraft_engine::paint::{PaintMode, StrokePaint};
use tooncraft_engine::raster::Raster;

use crate::icons::Icon;

/// A collection: its id, name, icon and brushes in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Collection {
    pub id: String,
    pub name: String,
    pub icon: Icon,
    pub brushes: Vec<BrushSettings>,
}

/// Every collection, in the library's order.
#[derive(Clone, Debug, PartialEq)]
pub struct BrushLibrary {
    pub collections: Vec<Collection>,
}

/// The default brush of each brush tool: the brush, the eraser and the smudge tool.
pub const DEFAULT_BRUSH: &str = "tooncraft.brush.pressure_round";
pub const DEFAULT_ERASER: &str = "tooncraft.brush.hard_round";
pub const DEFAULT_SMUDGE: &str = "tooncraft.brush.soft_round";

fn brush(id: &str, name: &str, f: impl FnOnce(&mut BrushSettings)) -> BrushSettings {
    let mut b = BrushSettings::new_brush();
    b.id = format!("tooncraft.brush.{id}");
    name.clone_into(&mut b.name);
    b.default_size = 0.1;
    f(&mut b);
    b
}

impl BrushLibrary {
    /// Our own brushes, in the collections a new library starts with.
    pub fn defaults() -> BrushLibrary {
        let sketching = vec![
            brush("pencil", "Pencil", |b| {
                b.shape = "tooncraft.texture.shape.chalk".into();
                b.grain = "tooncraft.texture.grain.paper".into();
                b.grain_mode = GrainMode::PerStroke;
                b.grain_scale = 0.5;
                b.max_size = 30.0;
                b.default_size = 0.15;
                b.spacing = 0.08;
                b.size_pressure = 0.5;
                b.flow_pressure = 0.7;
            }),
            brush("soft_pencil", "Soft Pencil", |b| {
                b.shape = "tooncraft.texture.shape.soft_round".into();
                b.grain = "tooncraft.texture.grain.paper".into();
                b.grain_mode = GrainMode::PerStroke;
                b.max_size = 60.0;
                b.default_size = 0.2;
                b.flow = 0.6;
                b.flow_pressure = 0.8;
                b.size_pressure = 0.3;
            }),
            brush("crayon", "Crayon", |b| {
                b.shape = "tooncraft.texture.shape.chalk".into();
                b.grain = "tooncraft.texture.grain.canvas".into();
                b.grain_mode = GrainMode::PerStroke;
                b.grain_scale = 0.4;
                b.grain_contrast = 0.3;
                b.max_size = 80.0;
                b.default_size = 0.2;
                b.size_pressure = 0.3;
            }),
            brush("charcoal", "Charcoal", |b| {
                b.shape = "tooncraft.texture.shape.charcoal".into();
                b.grain = "tooncraft.texture.grain.fibre".into();
                b.grain_mode = GrainMode::PerStroke;
                b.grain_scale = 0.6;
                b.rotation_behaviour = 1.0;
                b.max_size = 120.0;
                b.default_size = 0.25;
                b.flow_pressure = 0.6;
            }),
        ];
        let inking = vec![
            brush("fine_liner", "Fine Liner", |b| {
                b.max_size = 30.0;
                b.default_size = 0.15;
                b.smoothing = 0.25;
            }),
            brush("brush_pen", "Brush Pen", |b| {
                b.max_size = 60.0;
                b.default_size = 0.25;
                b.size_pressure = 1.0;
                b.smoothing = 0.3;
                b.spacing = 0.05;
            }),
            brush("marker", "Marker", |b| {
                b.shape = "tooncraft.texture.shape.flat_tip".into();
                b.base_rotation = 45f32.to_radians();
                b.max_size = 100.0;
                b.default_size = 0.3;
                b.max_opacity = 0.8;
                b.spacing = 0.03;
            }),
            brush("dry_ink", "Dry Ink", |b| {
                b.grain = "tooncraft.texture.grain.noise".into();
                b.grain_depth = 0.55;
                b.grain_scale = 0.3;
                b.size_pressure = 0.7;
                b.max_size = 80.0;
                b.default_size = 0.25;
            }),
        ];
        let painting = vec![
            brush("hard_round", "Hard Round", |_| {}),
            brush("pressure_round", "Pressure Round", |b| b.size_pressure = 0.8),
            brush("soft_round", "Soft Round", |b| {
                b.shape = "tooncraft.texture.shape.mist".into();
                b.flow = 0.3;
                b.flow_pressure = 0.5;
                b.default_size = 0.2;
            }),
            brush("bristle", "Bristle Brush", |b| {
                b.shape = "tooncraft.texture.shape.bristles".into();
                b.rotation_behaviour = 1.0;
                b.grain = "tooncraft.texture.grain.canvas".into();
                b.grain_depth = 0.4;
                b.size_pressure = 0.4;
                b.spacing = 0.04;
                b.default_size = 0.15;
            }),
            brush("sponge", "Sponge", |b| {
                b.shape = "tooncraft.texture.shape.chalk".into();
                b.grain = "tooncraft.texture.grain.sponge".into();
                b.grain_mode = GrainMode::PerStroke;
                b.scatter = 0.3;
                b.rotation_jitter = 1.0;
                b.flow = 0.7;
                b.spacing = 0.2;
                b.default_size = 0.2;
            }),
            brush("splatter", "Splatter", |b| {
                b.shape = "tooncraft.texture.shape.splatter".into();
                b.scatter = 2.0;
                b.stamp_count = 3.0;
                b.size_jitter = 0.6;
                b.rotation_jitter = 1.0;
                b.spacing = 0.6;
                b.default_size = 0.15;
            }),
        ];
        let vector = vec![
            brush("vector_pen", "Vector Pen", |b| {
                b.mode = BrushMode::VectorStroke;
                b.size_pressure = 0.6;
                b.max_size = 40.0;
                b.default_size = 0.25;
            }),
            brush("vector_fill", "Vector Fill", |b| {
                b.mode = BrushMode::VectorShape;
                b.size_pressure = 0.3;
                b.max_size = 60.0;
                b.default_size = 0.25;
            }),
        ];
        let texture = vec![
            brush("leaves", "Leaves", |b| {
                b.shape = "tooncraft.texture.shape.leaf".into();
                b.scatter = 1.5;
                b.rotation_jitter = 1.0;
                b.size_jitter = 0.5;
                b.hue_jitter = 0.08;
                b.brightness_jitter = 0.2;
                b.spacing = 0.6;
                b.default_size = 0.1;
            }),
            brush("stars", "Stars", |b| {
                b.shape = "tooncraft.texture.shape.star".into();
                b.scatter = 2.0;
                b.size_jitter = 0.7;
                b.rotation_jitter = 1.0;
                b.spacing = 1.0;
                b.default_size = 0.08;
            }),
            brush("stipple", "Stipple", |b| {
                b.shape = "tooncraft.texture.shape.speckle".into();
                b.grain = "tooncraft.texture.grain.stipple".into();
                b.scatter = 0.5;
                b.rotation_jitter = 1.0;
                b.spacing = 0.3;
                b.default_size = 0.15;
            }),
            brush("wet_blend", "Wet Blend", |b| {
                b.shape = "tooncraft.texture.shape.soft_round".into();
                b.wetness = 0.7;
                b.flow = 0.5;
                b.load = 0.8;
                b.default_size = 0.2;
            }),
            brush("two_tone", "Two Tone", |b| {
                b.colour_jitter = 0.6;
                b.size_pressure = 0.5;
                b.spacing = 0.15;
                b.default_size = 0.15;
            }),
            brush("carved", "Carved", |b| {
                let mut kept = None;
                b.set_dual(true, &mut kept);
                if let Some(d) = b.dual.as_mut() {
                    d.shape = "tooncraft.texture.shape.splatter".into();
                    d.scatter = 0.6;
                    d.rotation_jitter = 1.0;
                    d.spacing = 0.3;
                }
                b.relative_dual_size = 1.4;
                b.dual_blend_mode = BlendMode::Multiply;
                b.size_pressure = 0.4;
                b.default_size = 0.2;
            }),
        ];
        let collection = |id: &str, name: &str, icon: Icon, brushes: Vec<BrushSettings>| Collection {
            id: format!("tooncraft.brushes.{id}"),
            name: name.to_owned(),
            icon,
            brushes,
        };
        BrushLibrary {
            collections: vec![
                collection("sketching", "Sketching", Icon::CollectionPencil, sketching),
                collection("inking", "Inking", Icon::CollectionNib, inking),
                collection("painting", "Painting", Icon::CollectionBrush, painting),
                collection("vector", "Vector", Icon::CollectionVector, vector),
                collection("texture", "Texture", Icon::CollectionTexture, texture),
            ],
        }
    }

    /// Where the brush of `id` is: its collection and place in it.
    pub fn find(&self, id: &str) -> Option<(usize, usize)> {
        self.collections
            .iter()
            .enumerate()
            .find_map(|(c, col)| col.brushes.iter().position(|b| b.id == id).map(|b| (c, b)))
    }

    pub fn get(&self, collection: usize, index: usize) -> Option<&BrushSettings> {
        self.collections.get(collection)?.brushes.get(index)
    }

    pub fn get_mut(&mut self, collection: usize, index: usize) -> Option<&mut BrushSettings> {
        self.collections.get_mut(collection)?.brushes.get_mut(index)
    }

    /// The brush of `id` as it ships (for Reset), if it is one of ours.
    pub fn factory(id: &str) -> Option<BrushSettings> {
        let lib = BrushLibrary::defaults();
        let (c, b) = lib.find(id)?;
        lib.get(c, b).cloned()
    }

    /// The library as kept in `dir`: `library.json` lists the collections' ids, each collection
    /// is `<id>.tsbrushes` listing its brushes' ids, each brush `<id>.tsbrush`. A brush or
    /// collection that can't be read keeps our default (or is left out); with no list the
    /// defaults stand.
    pub fn load(dir: &Path) -> BrushLibrary {
        let mut lib = BrushLibrary::defaults();
        let read = |name: String| -> Option<serde_json::Value> {
            let bytes = std::fs::read(dir.join(name)).ok()?;
            serde_json::from_slice(&bytes).ok()
        };
        let Some(list) = read("library.json".into()) else { return lib };
        let ids: Vec<String> = list
            .get("collections")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        let defaults = std::mem::take(&mut lib.collections);
        for id in ids {
            let Some(c) = read(file_name(&id, "tsbrushes")).as_ref().and_then(file::read_collection) else {
                if let Some(d) = defaults.iter().find(|d| d.id == id) {
                    lib.collections.push(d.clone());
                }
                continue;
            };
            let known = defaults.iter().find(|d| d.id == id);
            let brushes = c
                .brushes
                .iter()
                .filter_map(|bid| {
                    read(file_name(bid, "tsbrush")).as_ref().and_then(file::read).or_else(|| BrushLibrary::factory(bid))
                })
                .collect();
            lib.collections.push(Collection {
                id: c.id.clone(),
                name: if c.name.is_empty() { known.map(|d| d.name.clone()).unwrap_or_default() } else { c.name },
                icon: known.map_or(Icon::CollectionBrush, |d| d.icon),
                brushes,
            });
        }
        if lib.collections.is_empty() {
            return BrushLibrary::defaults();
        }
        lib
    }

    /// Keeps the library in `dir` (made if missing), each file written beside and moved over.
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let ids: Vec<&str> = self.collections.iter().map(|c| c.id.as_str()).collect();
        write_json(dir, "library.json", &serde_json::json!({"v": 1, "collections": ids}))?;
        for c in &self.collections {
            let entry = file::CollectionFile {
                id: c.id.clone(),
                name: c.name.clone(),
                brushes: c.brushes.iter().map(|b| b.id.clone()).collect(),
            };
            write_json(dir, &file_name(&c.id, "tsbrushes"), &file::write_collection(&entry))?;
            for b in &c.brushes {
                write_json(dir, &file_name(&b.id, "tsbrush"), &file::write(b))?;
            }
        }
        Ok(())
    }
}

/// A file name for an id: its letters, digits, dots, dashes and underscores.
fn file_name(id: &str, ext: &str) -> String {
    let safe: String =
        id.chars().map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '_' }).collect();
    format!("{}.{ext}", if safe.is_empty() { "unnamed" } else { &safe })
}

fn write_json(dir: &Path, name: &str, v: &serde_json::Value) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(v).map_err(std::io::Error::other)?;
    let path: PathBuf = dir.join(name);
    let beside = dir.join(format!(".{name}.new"));
    std::fs::write(&beside, bytes)?;
    std::fs::rename(&beside, &path)
}

/// A brush's preview: a white stroke across a picture `width` × `height` pixels, thinning at its
/// ends, drawn by the brush itself. Premultiplied RGBA, row by row.
pub fn preview(b: &BrushSettings, width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (width.clamp(1, 2048), height.clamp(1, 2048));
    let mut raster = Raster::new(w, h);
    let mut settings = b.clone();
    settings.smoothing = 0.0;
    let size = h as f32 * 0.24;
    let colours =
        tooncraft_engine::brush::stroke::Colours { primary: Rgba::WHITE, secondary: Rgba::from_rgb_hex(0x9D9D9D) };
    let mut builder = tooncraft_engine::brush::StrokeBuilder::new(&settings, size, colours, 1);
    let mut paint = StrokePaint::new(&raster, Rgba::WHITE, 1.0, &settings, PaintMode::Paint);
    let steps = 48;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let x = w as f32 * (0.07 + 0.86 * t);
        let y = h as f32 * (0.36 - 0.12 * (t * std::f32::consts::TAU).sin());
        // pressure rises and falls along the stroke
        let pressure = (t * std::f32::consts::PI).sin().powf(0.6).max(0.05);
        let dabs = builder.add(tooncraft_engine::brush::Sample::new(x, y, pressure));
        let r = paint.add_dabs(&dabs);
        paint.apply(&mut raster, r);
    }
    let r = paint.add_dabs(&builder.finish());
    paint.apply(&mut raster, r);
    raster.read_rect(raster.bounds())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_library_has_our_brushes_with_unique_ids() {
        let lib = BrushLibrary::defaults();
        let names: Vec<&str> = lib.collections.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Sketching", "Inking", "Painting", "Vector", "Texture"]);
        let mut ids = std::collections::HashSet::new();
        for c in &lib.collections {
            assert!(!c.brushes.is_empty());
            for b in &c.brushes {
                assert!(ids.insert(b.id.clone()), "{}", b.id);
                assert_eq!(b.clone().clamped(), *b, "{} is out of range", b.id);
                assert!(tooncraft_engine::brush::textures::find(&b.shape).is_some(), "{}", b.id);
                assert!(tooncraft_engine::brush::textures::find(&b.grain).is_some(), "{}", b.id);
            }
        }
        for id in [DEFAULT_BRUSH, DEFAULT_ERASER, DEFAULT_SMUDGE] {
            assert!(lib.find(id).is_some(), "{id}");
        }
        // the default brush has the measured settings
        let (c, i) = lib.find(DEFAULT_BRUSH).unwrap();
        let b = lib.get(c, i).unwrap();
        assert_eq!((b.size_pressure, b.spacing, b.smoothing, b.max_size, b.default_size), (0.8, 0.1, 0.1, 512.0, 0.1));
    }

    #[test]
    fn the_library_keeps_changes_in_its_folder() {
        let dir = std::env::temp_dir().join(format!("tooncraft-brushes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(BrushLibrary::load(&dir), BrushLibrary::defaults());
        let mut lib = BrushLibrary::defaults();
        lib.get_mut(0, 0).unwrap().spacing = 0.5;
        lib.collections.swap(0, 1);
        lib.save(&dir).unwrap();
        let back = BrushLibrary::load(&dir);
        assert_eq!(back, lib);
        // a damaged brush file falls back to ours
        std::fs::write(dir.join("tooncraft.brush.pencil.tsbrush"), b"{not json").unwrap();
        let back = BrushLibrary::load(&dir);
        assert_eq!(back.get(1, 0).map(|b| b.spacing), Some(0.08));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn previews_show_a_stroke() {
        let lib = BrushLibrary::defaults();
        for c in &lib.collections {
            for b in &c.brushes {
                let px = preview(b, 250, 80);
                assert_eq!(px.len(), 250 * 80 * 4);
                let painted = px.chunks(4).filter(|p| p[3] > 0).count();
                assert!(painted > 200, "{}: {painted}", b.id);
            }
        }
    }
}
