//! Centered, aspect-locked preview. Leave space for the complete action row.
use super::*;

pub(super) struct Bounds {
    min: f32,
    max: f32,
    height: f32,
}

impl Browser {
    // Resolve by path each frame because background indexing can reorder the catalogue.
    pub(super) fn current_shot(&self) -> Option<Entry> {
        let path = self.hub.preview_file.as_ref()?;
        self.cards
            .iter()
            .position(|c| c.save.path == *path)
            .map(Entry::Monkey)
            .or_else(|| {
                self.hub
                    .cat
                    .legacy
                    .iter()
                    .position(|c| c.slot.dir == *path)
                    .map(Entry::Checkpoint)
            })
    }

    pub(super) fn cycle_shots(&mut self, ui: &Ui, states: &mut States) -> Option<(usize, usize)> {
        let row = self.current_shot()?;
        // The manager follows its search and history filters. A shelf preview stays on its title.
        let rows = if self.visible {
            self.rows()
        } else {
            let owner = self.hub.cat.owners.get(&row)?;
            self.hub.cat.by_title.get(owner)?.clone()
        };
        let n = rows.len();
        if n < 2 {
            return None;
        }
        let start = rows.iter().position(|&r| r == row)?;
        let step = if ui.ctx().egui_wants_keyboard_input() || egui::Popup::is_any_open(ui.ctx()) {
            0
        } else {
            ui.input_mut(|input| {
                if !input.focused || !input.modifiers.is_none() {
                    return 0;
                }
                if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) {
                    1
                } else if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) {
                    n - 1
                } else {
                    0
                }
            })
        };
        let mut pos = start;
        if step != 0 {
            for _ in 1..n {
                pos = (pos + step) % n;
                let candidate = rows[pos];
                match candidate {
                    Entry::Monkey(k) => self.perform_preview(ui, k),
                    Entry::Checkpoint(k) => {
                        let slot = &self.hub.cat.legacy[k].slot;
                        if states.checkpoint_texture(ui.ctx(), slot).is_none() {
                            continue;
                        }
                        self.preview_checkpoint(states, slot.dir.clone());
                    }
                }
                if self.hub.preview_file.as_deref() == Some(self.location(candidate)) {
                    if self.visible {
                        self.hub.selected = Some(pos);
                    }
                    return Some((pos + 1, n));
                }
            }
        }
        Some((start + 1, n))
    }
}

impl Bounds {
    pub(super) fn new(screen: egui::Vec2) -> Self {
        let available = (screen.x - 52.).max(1.);
        let height = (screen.y - 206.).max(1.);
        let max = available.min((height / 0.75).max(526.));
        Self {
            min: max.min(382.),
            max,
            height,
        }
    }

    pub(super) fn width(&self, requested: Option<f32>) -> f32 {
        requested.unwrap_or(1024.).clamp(self.min, self.max)
    }

    pub(super) fn image(&self, width: f32) -> egui::Vec2 {
        let height = (width * 0.75).min(self.height);
        vec2(height / 0.75, height)
    }

    pub(super) fn grip(
        &self,
        ui: &mut Ui,
        width: f32,
        preference: &mut Option<f32>,
        position: Option<(usize, usize)>,
    ) {
        let (bar, _) = ui.allocate_exact_size(vec2(width, 18.), Sense::hover());
        if let Some((index, count)) = position {
            ui.painter().text(
                bar.left_center(),
                Align2::LEFT_CENTER,
                format!("{index} / {count}  ·  Left / Right"),
                semibold(11.),
                TEXT_SOFT(),
            );
        }
        let corner = Rect::from_min_max(bar.right_bottom() - vec2(24., 20.), bar.right_bottom());
        let handle = Rect::from_center_size(bar.center(), vec2(104., 18.));
        for (rect, diagonal) in [(handle, false), (corner, true)] {
            let drag = ui
                .interact(
                    rect,
                    ui.make_persistent_id(("preview-resize", diagonal)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(if diagonal {
                    egui::CursorIcon::ResizeNwSe
                } else {
                    egui::CursorIcon::ResizeVertical
                })
                .on_hover_text("Drag to resize · Double-click to reset");
            if diagonal {
                crate::app::resize_dots(ui.painter(), corner.right_bottom());
            } else {
                let ink = if drag.hovered() || drag.dragged() {
                    BLUE()
                } else {
                    TEXT_SOFT()
                };
                ui.painter().rect_filled(
                    Rect::from_center_size(bar.center(), vec2(68., 4.)),
                    2.,
                    ink,
                );
            }
            if drag.double_clicked() {
                *preference = None;
                ui.ctx().request_repaint();
            } else if drag.dragged() {
                let d = drag.drag_delta();
                // Both edges move as the modal stays centered.
                let change = if diagonal && d.x.abs() > d.y.abs() {
                    d.x
                } else {
                    d.y / 0.75
                };
                *preference = Some(self.width(Some(width + change * 2.)));
                ui.ctx().request_repaint();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scale_preserves_display_ratio_and_leaves_room_for_controls() {
        for screen in [vec2(720., 520.), vec2(1000., 740.), vec2(1538., 1146.)] {
            let b = Bounds::new(screen);
            assert!(b.image(b.min).x < b.image(b.max).x);
            for requested in [None, Some(10.), Some(500.), Some(4000.)] {
                let w = b.width(requested);
                let image = b.image(w);
                assert!(w + 52. <= screen.x && image.x <= w + 0.01);
                assert!(image.y + 206. <= screen.y && (image.x * 0.75 - image.y).abs() < 0.01);
            }
        }
    }
}
