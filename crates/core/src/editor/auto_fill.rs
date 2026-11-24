//! Auto Fill: a brush that fills the outline its stroke's pen drew when the stroke ends.

use super::{Editor, Painter, open_clip};

impl Editor {
    /// With a brush that auto-fills, the outline the stroke's pen drew (through its smoothed
    /// places, closed back to the start) is filled into the stroke as it ends, at the stroke's
    /// strength; a pixel layer's stroke (a vector stroke fills its own shape), not a wet one.
    pub(super) fn auto_fill_stroke(&mut self) {
        if !self.brush().auto_fill {
            return;
        }
        let Some(stroke) = self.stroke.as_mut() else { return };
        if stroke.vector.is_some() {
            return;
        }
        let Painter::Paint(paint) = &mut stroke.paint else { return };
        let rect = paint.fill_path(stroke.builder.path());
        if rect.is_empty() {
            return;
        }
        let (scene, layer, drawing, target) = (stroke.scene, stroke.layer, stroke.drawing, stroke.drawing_layer);
        let raster = open_clip(&mut self.project, scene, stroke.symbol)
            .and_then(|c| c.layers.get_mut(layer))
            .and_then(|r| r.drawings.iter_mut().find(|d| d.id == drawing))
            .and_then(|d| d.layers.iter_mut().find(|l| l.id == target))
            .map(|l| &mut l.pixels);
        if let Some(raster) = raster {
            paint.apply(raster, rect);
        }
        self.changed();
    }
}

#[cfg(test)]
mod tests;
