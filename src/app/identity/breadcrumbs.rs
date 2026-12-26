use super::*;

const ARROW: f32 = 18.;
const MORE: f32 = 26.;

// Pin the device at the left and keep as many trailing folders as fit.
// Return the device's text width and the first visible folder index.
fn fit(widths: &[f32], space: f32) -> (f32, usize) {
    if widths.len() == 1 {
        return (widths[0].min(space), 1);
    }
    let required = widths.iter().sum::<f32>() + ARROW * (widths.len() - 1) as f32;
    if required <= space {
        return (widths[0], 1);
    }
    let last = widths.len() - 1;
    let reserve = if last > 1 { MORE } else { 0. };
    let root = widths[0].min((space - ARROW - reserve - widths[last].min(84.)).max(space * 0.4));
    let mut first = last;
    let mut remaining = space - root - ARROW - widths[last];
    while first > 1 {
        let needed = widths[first - 1] + ARROW + if first == 2 { 0. } else { MORE };
        if remaining < needed {
            break;
        }
        first -= 1;
        remaining -= widths[first] + ARROW;
    }
    (root, first)
}

impl Machine {
    pub(in crate::app) fn breadcrumbs(
        &self,
        ui: &mut Ui,
        idx: usize,
        rect: Rect,
        parts: &[(String, PathBuf)],
    ) -> Option<Action> {
        let mut action = None;
        let last = parts.len() - 1;
        let cy = rect.center().y;
        let p = ui.painter().with_clip_rect(rect);
        let edit = tr!("Ввести путь (Ctrl+L)", "Enter path (Ctrl+L)");
        let click = ui.interact(rect, Id::unique(("crumb-box", idx)), Sense::click());
        if click.clicked() {
            action = Some(Action::EditPath);
        }

        let dr = Rect::from_center_size(rect.right_center() - vec2(17., 0.), vec2(24., 24.));
        let arrow = ui.interact(dr, Id::unique(("crumb-edit", idx)), Sense::click());
        if arrow.hovered() {
            p.rect_filled(dr, rad(6.), HOVER());
        }
        icons::glyph(&p, dr.shrink(4.), Glyph::ChevronDown, TEXT_SOFT());
        if arrow.on_hover_text(edit).clicked() {
            action = Some(Action::EditPath);
        }

        let icon = Rect::from_center_size(rect.left_center() + vec2(18., 0.), vec2(18., 18.));
        let color = ink(self.accent);
        let mut x = rect.left() + 34.;
        let right = dr.left() - 5.;
        let available = (right - x).max(0.);
        let font = |i| if i == 0 { semibold(13.5) } else { regular(14.) };
        let widths: Vec<_> = parts
            .iter()
            .enumerate()
            .map(|(i, (name, _))| p.layout_no_wrap(name.clone(), font(i), TEXT()).size().x)
            .collect();
        let (width, first) = fit(&widths, available);
        let root_width = if last > 0 && available < 74. {
            0.
        } else {
            width
        };
        let root = Rect::from_min_max(
            pos2(rect.left() + 4., cy - 14.),
            pos2(x + root_width + 3., cy + 14.),
        );
        let button = ui.interact(root, Id::unique(("crumb", idx, 0)), Sense::click());
        if button.hovered() {
            p.rect_filled(root, rad(6.), HOVER());
        }
        icons::glyph(&p, icon, Glyph::Microchip, color);
        p.text(
            pos2(x, cy),
            Align2::LEFT_CENTER,
            elide_right(&p, &self.name, &font(0), root_width),
            font(0),
            color,
        );
        if self.hover(button, Some(&parts[last].1)).clicked() {
            action = Some(if last == 0 {
                Action::EditPath
            } else {
                Action::GoTo(parts[0].1.clone())
            });
        }
        x += root_width;
        if first > 1 && right - x >= MORE + 20. {
            let more = Rect::from_center_size(pos2(x + MORE * 0.5, cy), vec2(MORE - 4., 24.));
            let response = ui.interact(more, Id::unique(("crumb-more", idx)), Sense::click());
            if response.hovered() {
                p.rect_filled(more, 5., HOVER());
            }
            p.text(
                more.center(),
                Align2::CENTER_CENTER,
                "…",
                semibold(15.),
                TEXT_SOFT(),
            );
            let response = response.on_hover_text(tr!("Родительские папки", "Parent folders"));
            egui::Popup::menu(&response).show(|ui| {
                menu_style(ui, 180.);
                menu_scroll(ui, |ui| {
                    for (i, (name, path)) in parts[1..first].iter().enumerate() {
                        if ui.push_id(i, |ui| ui.button(name)).inner.clicked() {
                            action = Some(Action::GoTo(path.clone()));
                            ui.close();
                        }
                    }
                });
            });
            x += MORE;
        }
        for (i, (name, path)) in parts.iter().enumerate().skip(first) {
            if right - x < ARROW + 10. {
                break;
            }
            icons::glyph(
                &p,
                Rect::from_center_size(pos2(x + ARROW * 0.5, cy), vec2(11., 11.)),
                Glyph::ChevronRight,
                MUTED(),
            );
            x += ARROW;
            let w = widths[i].min(right - x);
            let hit = Rect::from_min_max(pos2(x - 4., cy - 13.), pos2(x + w + 4., cy + 13.));
            let response = ui.interact(hit, Id::unique(("crumb", idx, i)), Sense::click());
            if response.hovered() {
                p.rect_filled(hit, 6., HOVER());
            }
            let label = elide_right(&p, name, &font(i), w);
            let text = if i == last {
                TEXT()
            } else if response.hovered() {
                color
            } else {
                TEXT_SOFT()
            };
            p.text(pos2(x, cy), Align2::LEFT_CENTER, &label, font(i), text);
            if response.clicked() {
                action = Some(if i == last {
                    Action::EditPath
                } else {
                    Action::GoTo(path.clone())
                });
            }
            if label != *name {
                response.on_hover_text(name);
            } else if i == last {
                response.on_hover_text(edit);
            }
            x += w;
        }
        action
    }
}
