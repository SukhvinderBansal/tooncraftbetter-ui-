//! The paper's row selected: a tap on the timeline's Background row (its header or its cells)
//! selects it as any row is selected, and the Properties panel then shows its cards, two without
//! titles: Color (the paper's colour well, the colour picker changing it, one undo step a picking)
//! and Infinite Background with Include in Symbols (a switch each, one undo step a change).
//!
//! The paper is the bottom of a clip's rows; while it is selected the selected row's place is one
//! past the last row, so what acts on a selected row (drawing, the drawing menu, keys) finds none.

use tooncraft_engine::colour::Rgba;

use super::Editor;
use super::effects::{EffectCard, EffectControl, EffectRowKind, Well, colour, row};

/// Whether `control` is one of the paper's cards' rows.
pub(super) fn is_paper_control(control: EffectControl) -> bool {
    matches!(control, EffectControl::PaperColour | EffectControl::PaperInfinite | EffectControl::PaperInSymbols)
}

impl Editor {
    /// Whether the paper's row is the selected one.
    pub fn paper_selected(&self) -> bool {
        self.clip().is_some_and(|c| self.layer == c.layers.len())
    }

    /// The paper's row selected (a tap on its header or its cells): the rows and drawings selected
    /// beside go, as when another row is selected. No undo step.
    pub fn select_paper(&mut self) {
        self.end_stroke();
        let Some(rows) = self.clip().map(|c| c.layers.len()) else { return };
        if self.layer == rows {
            return;
        }
        self.clear_secondary();
        self.key_pick.keys.clear();
        self.drop_lift();
        self.commit_points();
        self.let_points_go();
        self.layer = rows;
        self.drawing_layer = 0;
        self.changed();
        self.liquify_settle();
    }

    /// The Properties panel's cards while the paper's row is selected: an untitled one with its
    /// Color, and an untitled one with Infinite Background and Include in Symbols. None otherwise.
    pub fn paper_cards(&self) -> Vec<EffectCard> {
        if !self.paper_selected() {
            return Vec::new();
        }
        let Some(clip) = self.clip() else { return Vec::new() };
        use EffectControl as C;
        let toggle = |c: C, label: &str, on: bool| row(c, label, EffectRowKind::Toggle { on });
        vec![
            EffectCard {
                id: clip.id,
                title: String::new(),
                rows: vec![colour(C::PaperColour, "Color", clip.background.with_alpha(1.0), false)],
            },
            EffectCard {
                id: clip.id,
                title: String::new(),
                rows: vec![
                    toggle(C::PaperInfinite, "Infinite Background", clip.background_infinite),
                    toggle(C::PaperInSymbols, "Include in Symbols", clip.background_in_symbols),
                ],
            },
        ]
    }

    /// A switch of the paper's cards: Infinite Background or Include in Symbols. One undo step.
    pub(super) fn set_paper_flag(&mut self, control: EffectControl, on: bool) -> bool {
        self.step(|e| {
            let Some(clip) = e.clip_mut() else { return false };
            let flag = match control {
                EffectControl::PaperInfinite => &mut clip.background_infinite,
                EffectControl::PaperInSymbols => &mut clip.background_in_symbols,
                _ => return false,
            };
            let changed = *flag != on;
            *flag = on;
            changed
        })
    }

    /// Opens the paper's colour well: the colour picker shows and changes the paper's colour until
    /// it closes. False without a clip open.
    pub(crate) fn edit_paper_colour(&mut self) -> bool {
        let Some(c) = self.clip().map(|c| c.background) else { return false };
        let brush_hue = self.colour_target.map_or(self.hue, |(_, h)| h);
        self.colour_target = Some((Well::Paper, brush_hue));
        let (h, s, _) = c.to_hsv();
        if s > 0.0 {
            self.hue = h;
        }
        self.changed();
        true
    }

    /// The paper's colour as its well shows it (opaque).
    pub(super) fn paper_colour(&self) -> Option<Rgba> {
        self.clip().map(|c| c.background.with_alpha(1.0))
    }

    /// The paper's colour set (opaque: the paper has no alpha); a picker's changes in a row make one
    /// undo step.
    pub(super) fn set_paper_colour(&mut self, c: Rgba) -> bool {
        let Some(id) = self.clip().map(|c| c.id) else { return false };
        let c = c.clamped().with_alpha(1.0);
        if !c.r.is_finite() || !c.g.is_finite() || !c.b.is_finite() {
            return false;
        }
        self.step_merging(("paper colour", id), |e| {
            let Some(clip) = e.clip_mut() else { return false };
            if clip.background == c {
                return false;
            }
            clip.background = c;
            true
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::Viewport;
    use tooncraft_engine::geom::Vec2;
    use tooncraft_engine::project::Project;

    fn editor() -> Editor {
        let mut e = Editor::new(Project::new("t", 64, 48, 24));
        e.set_viewport(Viewport { width: 800.0, height: 600.0, density: 1.0, insets: [0.0; 4] });
        e
    }

    #[test]
    fn the_papers_row_is_selected_and_shows_its_two_untitled_cards() {
        let mut e = editor();
        assert!(!e.paper_selected() && e.paper_cards().is_empty());
        let rows = e.clip().map_or(0, |c| c.layers.len());
        e.select_paper();
        assert!(e.paper_selected());
        assert_eq!(e.layer, rows);
        // no tabs, no blank header, the timeline marks the paper and no row
        assert!(e.property_tabs().is_empty());
        assert!(!e.properties_blank());
        let tl = e.timeline();
        assert!(tl.paper_selected && tl.rows.iter().all(|r| !r.selected));
        let cards = e.paper_cards();
        assert_eq!(cards.len(), 2);
        assert!(cards.iter().all(|c| c.title.is_empty()));
        let labels: Vec<Vec<&str>> = cards.iter().map(|c| c.rows.iter().map(|r| r.label.as_str()).collect()).collect();
        assert_eq!(labels, vec![vec!["Color"], vec!["Infinite Background", "Include in Symbols"]]);
        assert!(matches!(
            cards[0].rows[0].kind,
            EffectRowKind::Colour { r, g, b, a, alpha: false, .. } if (r, g, b, a) == (1.0, 1.0, 1.0, 1.0)
        ));
        assert!(cards[1].rows.iter().all(|r| matches!(r.kind, EffectRowKind::Toggle { on: false })));
        // another row selected: the paper isn't any more
        e.select_layer(0);
        assert!(!e.paper_selected() && e.paper_cards().is_empty());
        assert!(!e.timeline().paper_selected);
    }

    #[test]
    fn the_switches_and_the_colour_change_the_paper_each_one_undo_step() {
        let mut e = editor();
        e.select_paper();
        let id = e.clip().map_or(0, |c| c.id);
        assert!(e.set_effect_flag(false, id, EffectControl::PaperInfinite, true));
        assert!(e.clip().is_some_and(|c| c.background_infinite && !c.background_in_symbols));
        assert!(e.render_frame().paper_infinite);
        assert!(e.set_effect_flag(false, id, EffectControl::PaperInSymbols, true));
        assert!(e.clip().is_some_and(|c| c.background_in_symbols));
        // the same again changes nothing
        assert!(!e.set_effect_flag(false, id, EffectControl::PaperInSymbols, true));
        // the well: the picker edits the paper (opaque), one undo step for a run of picks
        assert!(e.edit_paper_colour());
        e.set_colour(Rgba::new(1.0, 0.0, 0.0, 0.5));
        e.set_colour(Rgba::new(0.0, 0.0, 1.0, 1.0));
        assert_eq!(e.clip().map(|c| c.background), Some(Rgba::new(0.0, 0.0, 1.0, 1.0)));
        assert_eq!(e.colour(), Rgba::new(0.0, 0.0, 1.0, 1.0));
        e.colour_picker_closed();
        assert!(e.undo());
        assert_eq!(e.clip().map(|c| c.background), Some(Rgba::WHITE));
        // the paper stays selected through undo
        assert!(e.paper_selected());
        assert!(e.undo() && e.undo());
        assert!(e.clip().is_some_and(|c| !c.background_infinite && !c.background_in_symbols));
        assert!(e.paper_selected());
        assert!(e.redo());
        assert!(e.clip().is_some_and(|c| c.background_infinite));
    }

    #[test]
    fn drawing_with_the_paper_selected_leaves_every_row_alone() {
        let mut e = editor();
        let before = e.clip().cloned();
        e.select_paper();
        let v = e.view().to_screen();
        let (a, b) = (v.apply(Vec2::new(10.0, 10.0)), v.apply(Vec2::new(40.0, 30.0)));
        e.stroke_begin(a, 1.0);
        e.stroke_to(b, 1.0);
        e.stroke_end();
        assert_eq!(e.clip().map(|c| c.layers.clone()), before.map(|c| c.layers));
        assert!(e.paper_selected());
    }

    #[test]
    fn deleting_the_bottom_row_selects_the_row_above_not_the_paper() {
        let mut e = editor();
        assert!(e.add_layer());
        let rows = e.clip().map_or(0, |c| c.layers.len());
        e.select_layer(rows - 1);
        assert!(e.delete_layer(rows - 1));
        assert!(!e.paper_selected());
        assert_eq!(e.layer, rows - 2);
    }

    #[test]
    fn a_tap_on_the_papers_cells_selects_it_and_goes_to_the_frame() {
        let mut e = editor();
        let (rows, paper_top, _) = e.grid_rows();
        assert!(!rows.is_empty());
        let fw = crate::chrome::FRAME_WIDTH;
        let at = Vec2::new(fw * 2.5, paper_top + crate::chrome::TIMELINE_ROW / 2.0);
        assert!(e.grid_tap(at, fw).is_none());
        assert!(e.paper_selected());
        assert_eq!(e.frame(), 3);
        // below the paper's row: nothing
        e.select_layer(0);
        let below = Vec2::new(fw * 0.5, paper_top + crate::chrome::TIMELINE_ROW * 1.5);
        assert!(e.grid_tap(below, fw).is_none());
        assert!(!e.paper_selected());
    }
}
