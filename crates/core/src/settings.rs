//! The app's settings that live in the core (the tool settings' fill section, Settings › General's
//! split option), with their defaults, kept between runs in a settings file.

use std::path::Path;

use serde_json::{Value, json};
use tooncraft_engine::fill::{FillBlend, FillSettings, VectorFillMode};

/// The settings file's name in its folder.
pub const FILE: &str = "settings.json";

/// The version written.
const VERSION: i64 = 1;

/// The settings kept between runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AppSettings {
    pub fill: FillSettings,
    /// Settings › General › Split Existing Drawings When Adding New Drawings.
    pub split_drawings: bool,
}

impl Default for AppSettings {
    fn default() -> AppSettings {
        AppSettings { fill: FillSettings::default(), split_drawings: true }
    }
}

impl AppSettings {
    /// The settings from their file's JSON, read leniently: anything missing or unreadable keeps
    /// its default.
    pub fn from_json(v: &Value) -> AppSettings {
        let mut s = AppSettings::default();
        let int = |v: Option<&Value>| v.and_then(|x| x.as_f64()).filter(|x| x.is_finite());
        if let Some(f) = v.get("fill") {
            let d = &mut s.fill;
            if let Some(t) = int(f.get("threshold")) {
                d.threshold = t.round().clamp(0.0, 255.0) as u8;
            }
            if let Some(src) = int(f.get("source")) {
                d.all_layers = src.round() as i64 == 1;
            }
            if let Some(x) = int(f.get("expand")) {
                d.expand = x.round().max(0.0) as u32;
            }
            if let Some(x) = int(f.get("blendMode")) {
                d.blend = FillBlend::from_raw(x.round() as i64);
            }
            if let Some(on) = f.get("antiAliasing").and_then(Value::as_bool) {
                d.anti_aliasing = on;
            }
            if let Some(x) = int(f.get("blur")) {
                d.blur = x.round().max(0.0) as u32;
            }
            if let Some(on) = f.get("smartRecolor").and_then(Value::as_bool) {
                d.smart_recolor = on;
            }
            if let Some(on) = f.get("closeGaps").and_then(Value::as_bool) {
                d.close_gaps = on;
            }
            if let Some(x) = int(f.get("gapSize")) {
                d.gap_size = x.round().max(0.0) as u32;
            }
            if let Some(x) = int(f.get("vectorFillMode")) {
                d.vector_mode = VectorFillMode::from_raw(x.round() as i64);
            }
            if let Some(on) = f.get("mergeVectorShapes").and_then(Value::as_bool) {
                d.merge_vector_shapes = on;
            }
            *d = d.clamped();
        }
        if let Some(on) = v.get("splitDrawings").and_then(Value::as_bool) {
            s.split_drawings = on;
        }
        s
    }

    /// The settings file's JSON.
    pub fn to_json(&self) -> Value {
        let f = &self.fill;
        json!({
            "v": VERSION,
            "fill": {
                "threshold": f.threshold,
                "source": i64::from(f.all_layers),
                "expand": f.expand,
                "blendMode": f.blend.raw(),
                "antiAliasing": f.anti_aliasing,
                "blur": f.blur,
                "smartRecolor": f.smart_recolor,
                "closeGaps": f.close_gaps,
                "gapSize": f.gap_size,
                "vectorFillMode": f.vector_mode.raw(),
                "mergeVectorShapes": f.merge_vector_shapes,
            },
            "splitDrawings": self.split_drawings,
        })
    }

    /// The settings kept in `dir`, or the defaults.
    pub fn load(dir: &Path) -> AppSettings {
        std::fs::read(dir.join(FILE))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .map_or_else(AppSettings::default, |v| AppSettings::from_json(&v))
    }

    /// Keeps the settings in `dir` (made if missing), written whole.
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let bytes = serde_json::to_vec_pretty(&self.to_json()).map_err(std::io::Error::other)?;
        crate::write_whole(&dir.join(FILE), &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_start_at_their_defaults_and_round_trip() {
        let s = AppSettings::default();
        assert_eq!(s.fill.threshold, 90);
        assert_eq!((s.fill.expand, s.fill.blur, s.fill.gap_size), (0, 0, 40));
        assert!(s.fill.anti_aliasing && s.fill.smart_recolor && !s.fill.close_gaps && !s.fill.all_layers);
        assert_eq!(s.fill.blend, FillBlend::Automatic);
        assert!(s.split_drawings);
        let mut changed = s;
        changed.fill = FillSettings { threshold: 12, all_layers: true, close_gaps: true, gap_size: 7, ..s.fill };
        changed.split_drawings = false;
        assert_eq!(AppSettings::from_json(&changed.to_json()), changed);
    }

    #[test]
    fn a_damaged_or_odd_file_keeps_the_defaults_it_cant_read() {
        let v = json!({"fill": {"threshold": "x", "expand": 99, "gapSize": -3, "blendMode": 2}});
        let s = AppSettings::from_json(&v);
        assert_eq!(s.fill.threshold, 90);
        assert_eq!((s.fill.expand, s.fill.gap_size, s.fill.blend), (20, 0, FillBlend::Behind));
        let dir = std::env::temp_dir().join(format!("tooncraft-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(AppSettings::load(&dir), AppSettings::default());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(FILE), b"{oops").unwrap();
        assert_eq!(AppSettings::load(&dir), AppSettings::default());
        s.save(&dir).unwrap();
        assert_eq!(AppSettings::load(&dir), s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
