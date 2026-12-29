//! Shared framing for storage, offline library and one-way copy reviews.
use super::*;

pub(in crate::app) fn trail(ui: &mut Ui, glyph: Glyph, path: &[&str], locked: Option<bool>) {
    ui.horizontal(|ui| {
        icon(ui, glyph, BLUE());
        for (i, name) in path.iter().enumerate() {
            if i > 0 {
                icon(ui, Glyph::ChevronRight, TEXT_SOFT());
            }
            ui.label(RichText::new(*name).font(semibold(13.)));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(locked) = locked {
                ui.add_space(26.);
                menubar::protection::transfer_status(ui, locked);
            } else {
                ui.small("Offline");
                icon(ui, Glyph::Check, TEAL);
            }
        });
    });
    ui.separator();
}

pub(in crate::app) fn heading(ui: &mut Ui, glyph: Glyph, title: &str, subtitle: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(43., 43.), Sense::hover());
        ui.painter().rect_filled(r, rad(10.), BLUE_SOFT());
        icons::glyph(ui.painter(), r.shrink(11.), glyph, BLUE());
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.;
            ui.label(RichText::new(title).font(semibold(18.)));
            ui.add(
                egui::Label::new(RichText::new(subtitle).color(TEXT_SOFT()).size(12.)).truncate(),
            )
            .on_hover_text(subtitle);
        });
    });
    ui.add_space(4.);
}

pub(in crate::app) fn section(ui: &mut Ui, g: Glyph, name: &str) {
    ui.horizontal(|ui| {
        icon(ui, g, TEXT_SOFT());
        ui.label(RichText::new(name).font(semibold(12.)).color(TEXT_SOFT()));
    });
}

pub(in crate::app) fn notice(ui: &mut Ui, g: Glyph, ink: Color32, detail: &str) {
    egui::Frame::new()
        .corner_radius(rad(7.))
        .fill(mix(ink, CARD(), 0.92))
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                icon(ui, g, ink);
                ui.add(egui::Label::new(RichText::new(detail).size(13.)).wrap());
            });
        });
}

pub(in crate::app) fn columns(
    ui: &mut Ui,
    key: &str,
    max: f32,
    mut draw: impl FnMut(&mut Ui, bool),
) {
    egui::ScrollArea::vertical()
        .id_salt(key)
        .auto_shrink([false, true])
        .max_height(max)
        .show(ui, |ui| {
            let rect = ui.available_rect_before_wrap();
            let wide = rect.width() >= 650.;
            let width = if wide {
                (rect.width() * 0.265).clamp(210., 266.)
            } else {
                rect.width()
            };
            let min_h = if wide { max.max(10.) } else { 0. };
            let start = rect.min;
            let mut panel = Rect::from_min_size(start, vec2(width, min_h.max(24.)));
            let bg = ui.painter().add(egui::Shape::Noop);
            let mut a = panel.shrink2(vec2(12., 10.));
            a.max.y = a.max.y.max(a.min.y);
            let mut left = ui.new_child(egui::UiBuilder::new().id_salt("review-rail").max_rect(a));
            left.set_width(a.width());
            draw(&mut left, true);
            panel.max.y = panel.bottom().max(left.min_rect().bottom() + 10.);
            let mut b = rect;
            if wide {
                b.min.x = panel.right() + 20.;
            } else {
                b.min.y = panel.bottom() + 14.;
                b.max.y = b.max.y.max(b.min.y);
            }
            let mut right = ui.new_child(egui::UiBuilder::new().id_salt("review-body").max_rect(b));
            right.set_width(b.width());
            draw(&mut right, false);
            ui.painter()
                .set(bg, egui::Shape::rect_filled(panel, rad(7.), INPUT_BG()));
            ui.advance_cursor_after_rect(panel.union(right.min_rect()));
        });
}

// Reserve a right-aligned action group independently of the scrolling content.
pub(in crate::app) fn footer(ui: &mut Ui, hint: &str, buttons: impl FnOnce(&mut Ui)) {
    ui.separator();
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 36.),
        Layout::right_to_left(Align::Center).with_main_wrap(true),
        |ui| {
            buttons(ui);
            if !hint.is_empty() && ui.available_width() > 190. {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    icon(ui, Glyph::Check, TEAL);
                    ui.add(egui::Label::new(RichText::new(hint).size(12.).color(TEAL)).truncate())
                        .on_hover_text(hint);
                });
            }
        },
    );
}

pub(in crate::app) fn list() -> egui::Frame {
    egui::Frame::new()
        .fill(INPUT_BG())
        .corner_radius(rad(7.))
        .inner_margin(2)
        .stroke(Stroke::new(1., BORDER()))
}

pub(in crate::app) fn item(ui: &mut Ui, selected: bool, body: impl FnOnce(&mut Ui)) {
    let fill = if selected {
        mix(BLUE(), INPUT_BG(), 0.88)
    } else {
        Color32::TRANSPARENT
    };
    let r = egui::Frame::new()
        .fill(fill)
        .inner_margin(egui::Margin::symmetric(9, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.set_height(38.);
                body(ui)
            });
        })
        .response
        .rect;
    ui.painter()
        .hline(r.x_range(), r.bottom(), Stroke::new(1., BORDER()));
}

pub(in crate::app) fn count(n: usize, unit: &str) -> String {
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

/// Keep the real checkbox widget for keyboard navigation and accessibility.
pub(in crate::app) fn check(
    ui: &mut Ui,
    checked: &mut bool,
    partial: bool,
    enabled: bool,
) -> egui::Response {
    checkbox(ui, checked, partial, enabled, None)
}

pub(in crate::app) fn option(ui: &mut Ui, checked: &mut bool, label: &str) -> egui::Response {
    checkbox(ui, checked, false, true, Some(label))
}

fn checkbox(
    ui: &mut Ui,
    checked: &mut bool,
    partial: bool,
    enabled: bool,
    label: Option<&str>,
) -> egui::Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        for w in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
        ] {
            if *checked || partial {
                w.bg_fill = BLUE();
                w.weak_bg_fill = BLUE();
                w.fg_stroke.color = theme::on_accent(BLUE());
            } else {
                w.bg_stroke = Stroke::new(1., TEXT_SOFT());
            }
        }
        let widget = match label {
            Some(text) => egui::Checkbox::new(checked, RichText::new(text).color(TEXT())),
            None => egui::Checkbox::without_text(checked),
        };
        ui.add_enabled(enabled, widget.indeterminate(partial))
    })
    .inner
}

pub(in crate::app) fn lines(
    ui: &mut Ui,
    label: &str,
    detail: &str,
    tip: &str,
    reserve: f32,
) -> egui::Response {
    ui.vertical(|ui| {
        ui.set_width((ui.available_width() - reserve).max(38.));
        ui.spacing_mut().item_spacing.y = 1.;
        ui.add(egui::Label::new(RichText::new(label).font(semibold(13.))).truncate())
            .on_hover_text(tip);
        ui.add(egui::Label::new(RichText::new(detail).size(12.).color(TEXT_SOFT())).truncate())
            .on_hover_text(detail);
    })
    .response
}

pub(in crate::app) fn state(ui: &mut Ui, g: Glyph, color: Color32, text: &str) {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.label(RichText::new(text).font(semibold(12.)).color(color));
        icon(ui, g, color);
    });
}

pub(in crate::app) fn file_icon(path: &str) -> Glyph {
    if safety::is_image(Path::new(path)) {
        Glyph::Drive
    } else {
        Glyph::Document
    }
}
