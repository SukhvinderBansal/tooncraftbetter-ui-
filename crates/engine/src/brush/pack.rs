//! Brushes and brush collections as files to share and import: a zip holding one folder, with the
//! library's list (`lib`), the brush or the collection (`data`), and a collection's brushes
//! (`Brushes/<id>`), each a JSON document. Reading takes that, a brush's or a collection's plain
//! JSON, or anything close: whatever brushes can be found.

use serde_json::{Value, json};

use super::BrushSettings;
use super::file;
use crate::projfile::{ZipReader, ZipWriter};

/// The most bytes a brush file may hold to be read.
pub const MAX_FILE: usize = 64 << 20;

/// What a brush file holds: its brushes, in order, and the collection's name if it is one.
#[derive(Clone, Debug, PartialEq)]
pub struct Pack {
    pub collection: Option<String>,
    pub brushes: Vec<BrushSettings>,
}

/// Whether a JSON document is a collection (it lists its brushes) rather than a brush.
fn is_collection(v: &Value) -> bool {
    v.get("brushes").is_some_and(Value::is_array)
}

/// Whether a JSON document looks like a brush (an object with one of a brush's settings).
fn is_brush(v: &Value) -> bool {
    v.is_object()
        && !is_collection(v)
        && ["spacing", "brushMode", "flow", "shapeTexture", "maxSize"].iter().any(|k| v.get(k).is_some())
}

/// A brush's file to share: its folder named by its id.
pub fn write_brush(b: &BrushSettings, unix_seconds: i64) -> Vec<u8> {
    let folder = folder_name(&b.id);
    let mut zip = ZipWriter::new(unix_seconds);
    zip.folder(&folder);
    zip.file(&format!("{folder}/lib"), json!({"v": 1, "textures": []}).to_string().as_bytes());
    zip.file(&format!("{folder}/data"), file::write(b).to_string().as_bytes());
    zip.finish()
}

/// A collection's file to share: its list, and each brush under `Brushes/`.
pub fn write_collection(id: &str, name: &str, brushes: &[BrushSettings], unix_seconds: i64) -> Vec<u8> {
    let folder = folder_name(id);
    let entry = file::CollectionFile {
        id: id.to_owned(),
        name: name.to_owned(),
        brushes: brushes.iter().map(|b| b.id.clone()).collect(),
    };
    let mut zip = ZipWriter::new(unix_seconds);
    zip.folder(&folder);
    zip.file(&format!("{folder}/lib"), json!({"v": 1, "collections": [id], "textures": []}).to_string().as_bytes());
    zip.file(&format!("{folder}/data"), file::write_collection(&entry).to_string().as_bytes());
    zip.folder(&format!("{folder}/Brushes"));
    for b in brushes {
        zip.file(&format!("{folder}/Brushes/{}", folder_name(&b.id)), file::write(b).to_string().as_bytes());
    }
    zip.finish()
}

/// A name for a folder or entry from an id: its letters, digits, dots, dashes and underscores.
fn folder_name(id: &str) -> String {
    let safe: String =
        id.chars().map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '_' }).collect();
    if safe.is_empty() { "unnamed".to_owned() } else { safe }
}

/// What the file in `bytes` holds; None when no brush can be read from it.
pub fn read(bytes: &[u8]) -> Option<Pack> {
    if bytes.len() > MAX_FILE {
        return None;
    }
    let pack = match ZipReader::new(bytes) {
        Some(zip) => read_zip(&zip),
        None => {
            let v: Value = serde_json::from_slice(bytes).ok()?;
            if is_collection(&v) {
                // a collection without its brushes holds nothing to import
                None
            } else if is_brush(&v) {
                file::read(&v).map(|b| Pack { collection: None, brushes: vec![b] })
            } else {
                None
            }
        }
    }?;
    (!pack.brushes.is_empty()).then_some(pack)
}

fn read_zip(zip: &ZipReader) -> Option<Pack> {
    let json = |name: &str| zip.read(name).and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let names: Vec<String> = zip.names().filter(|n| !n.ends_with('/')).map(str::to_owned).collect();
    // the brushes under a Brushes folder, by the name of their entry
    let mut found: Vec<(String, BrushSettings)> = names
        .iter()
        .filter(|n| n.split('/').rev().nth(1) == Some("Brushes"))
        .filter_map(|n| {
            let v = json(n).filter(is_brush)?;
            let b = file::read(&v)?;
            Some((n.rsplit('/').next().unwrap_or_default().to_owned(), b))
        })
        .collect();
    // the brush or collection itself: the shallowest `data`
    let data = names
        .iter()
        .filter(|n| n.rsplit('/').next() == Some("data"))
        .min_by_key(|n| n.matches('/').count())
        .and_then(|n| json(n));
    match data {
        Some(v) if is_collection(&v) => {
            let c = file::read_collection(&v)?;
            // the collection's order first, then any brush it doesn't list
            let mut brushes = Vec::new();
            for id in &c.brushes {
                if let Some(i) = found.iter().position(|(entry, b)| b.id == *id || *entry == folder_name(id)) {
                    brushes.push(found.remove(i).1);
                }
            }
            brushes.extend(found.into_iter().map(|(_, b)| b));
            Some(Pack { collection: Some(c.name), brushes })
        }
        Some(v) if is_brush(&v) => {
            let mut brushes: Vec<BrushSettings> = file::read(&v).into_iter().collect();
            brushes.extend(found.into_iter().map(|(_, b)| b));
            Some(Pack { collection: None, brushes })
        }
        _ => {
            // no list: any brush in it
            let mut brushes: Vec<BrushSettings> = found.into_iter().map(|(_, b)| b).collect();
            if brushes.is_empty() {
                brushes = names.iter().filter_map(|n| json(n).filter(is_brush).and_then(|v| file::read(&v))).collect();
            }
            Some(Pack { collection: None, brushes })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brush(id: &str, name: &str, spacing: f32) -> BrushSettings {
        let mut b = BrushSettings::new_brush();
        b.id = id.into();
        b.name = name.into();
        b.spacing = spacing;
        b
    }

    #[test]
    fn a_brush_and_a_collection_read_back_as_shared() {
        let b = brush("tooncraft.brush.a", "Ink", 0.3);
        let one = read(&write_brush(&b, 1_700_000_000)).unwrap();
        assert_eq!(one, Pack { collection: None, brushes: vec![b.clone()] });
        let c = brush("c-2", "Chalk", 0.5);
        let two = read(&write_collection("my.set", "My Set", &[c.clone(), b.clone()], 0)).unwrap();
        assert_eq!(two.collection.as_deref(), Some("My Set"));
        assert_eq!(two.brushes, vec![c, b]);
        // the archive holds one folder of the list, the collection and its brushes
        let bytes = write_collection("my.set", "My Set", &[brush("x", "X", 0.1)], 0);
        let zip = ZipReader::new(&bytes).unwrap();
        let names: Vec<&str> = zip.names().collect();
        assert_eq!(names, ["my.set/", "my.set/lib", "my.set/data", "my.set/Brushes/", "my.set/Brushes/x"]);
    }

    #[test]
    fn plain_json_and_odd_archives_are_read_leniently() {
        let b = brush("p", "Plain", 0.2);
        let plain = read(file::write(&b).to_string().as_bytes()).unwrap();
        assert_eq!(plain.brushes, vec![b.clone()]);
        // a collection's list alone, something else, damaged bytes: nothing
        let list = file::write_collection(&file::CollectionFile {
            id: "c".into(),
            name: "C".into(),
            brushes: vec!["p".into()],
        });
        assert!(read(list.to_string().as_bytes()).is_none());
        assert!(read(br#"{"colors": []}"#).is_none());
        assert!(read(b"PK\x03\x04 nonsense").is_none());
        assert!(read(&[]).is_none());
        // an archive of brushes with no list still gives its brushes
        let mut zip = ZipWriter::new(0);
        zip.file("loose/one", file::write(&b).to_string().as_bytes());
        zip.file("loose/notes.txt", b"hello");
        assert_eq!(read(&zip.finish()).unwrap().brushes, vec![b]);
    }
}
