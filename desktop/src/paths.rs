//! The path tool in egui: Add Shape's popover beside the tool bar, its arrow toward the tool. What
//! it shows and does is the core's.

use egui::{Align2, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use tooncraft_core::{Session, chrome, shape_popover_looks, shape_preset_picture, shape_presets};

use crate::ui::{c, semibold, theme};

/// The presets' pictures, made for one size (pixels a side).
#[derive(Default)]
pub struct ShapePictures {
    side: u32,
    textures: Vec<egui::TextureHandle>,
}

impl ShapePictures {
    fn get(&mut self, ui: &Ui, side: u32) -> &[egui::TextureHandle] {
        if self.side != side || self.textures.is_empty() {
            self.side = side;
            self.textures = shape_presets()
                .into_iter()
                .enumerate()
                .map(|(i, p)| {
                    let t = shape_preset_picture(p, side);
                    let image =
                        egui::ColorImage::from_rgba_premultiplied([t.width as usize, t.height as usize], &t.pixels);
                    ui.ctx().load_texture(format!("shape preset {i}"), image, egui::TextureOptions::LINEAR)
                })
                .collect();
        }
        &self.textures
    }
}

/// Add Shape's popover beside the tool bar, its middle level with the tool at `anchor` (kept on the
/// screen): the title, then the presets two to a row. Returns its card (with the arrow) and
/// whether a preset was put in.
pub fn add_shape(
    ui: &mut Ui,
    session: &Session,
    pictures: &mut ShapePictures,
    anchor: Pos2,
    screen: Rect,
) -> (Rect, bool) {
    let l = shape_popover_looks();
    let tip_x = screen.left() + chrome::SIDE_BAR + l.arrow_gap;
    let left = tip_x + l.arrow_depth;
    let top =
        (anchor.y - l.height / 2.0).clamp(screen.top() + 10.0, (screen.bottom() - l.height - 10.0).max(screen.top()));
    let card = Rect::from_min_size(pos2(left, top), vec2(l.width, l.height));
    let layer = egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("add shape"));
    let p = ui.ctx().layer_painter(layer);
    let fill = c(theme().background3);
    let edge = Stroke::new(1.0, c(theme().popover_border));
    p.rect_filled(card, CornerRadius::same(14), fill);
    p.rect_stroke(card, CornerRadius::same(14), edge, StrokeKind::Inside);
    let ay = anchor.y.clamp(top + 26.0, card.bottom() - 26.0);
    let (a0, tip, a1) = (pos2(left + 1.0, ay - l.arrow_half), pos2(tip_x, ay), pos2(left + 1.0, ay + l.arrow_half));
    p.add(egui::Shape::convex_polygon(vec![a0, tip, a1], fill, Stroke::NONE));
    p.line_segment([a0 + vec2(-0.5, 0.0), tip], edge);
    p.line_segment([tip, a1 + vec2(-0.5, 0.0)], edge);
    p.text(
        pos2(left + l.title_x, top + l.title_y + l.title_height / 2.0),
        Align2::LEFT_CENTER,
        &l.title,
        semibold(l.title_size),
        c(theme().foreground),
    );
    let side = (l.icon * ui.ctx().pixels_per_point()).round().max(1.0) as u32;
    let textures = pictures.get(ui, side).to_vec();
    let tint = c(theme().foreground).gamma_multiply(l.icon_alpha);
    let columns = l.columns.max(1) as usize;
    let mut picked = false;
    for (i, preset) in shape_presets().into_iter().enumerate() {
        let cell = Rect::from_min_size(
            pos2(left + (i % columns) as f32 * l.cell, top + l.grid_top + (i / columns) as f32 * l.cell),
            vec2(l.cell, l.cell),
        );
        if let Some(t) = textures.get(i) {
            let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            p.image(t.id(), cell.shrink(l.icon_inset), uv, tint);
        }
        let clicked = egui::Area::new(ui.scope_id().with(("add shape cell", i)))
            .order(egui::Order::Foreground)
            .fixed_pos(cell.min)
            .show(ui.ctx(), |ui| ui.allocate_rect(cell, Sense::click()).clicked())
            .inner;
        if clicked {
            session.add_shape(preset);
            picked = true;
        }
    }
    (card.union(Rect::from_points(&[a0, tip, a1])), picked)
}
