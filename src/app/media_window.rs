//! Shared library launch and picture viewer frame.
use super::backup::icon;
use super::*;
pub(super) use super::{
    backup::layout,
    disk_tools::chrome::{ActionStyle::*, action},
    sid_player::view::item,
};

pub(super) fn sub(ui: &mut Ui, s: impl Into<String>) {
    ui.label(RichText::new(s).font(regular(12.)).color(TEXT_SOFT()));
}
pub(super) fn caption(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).font(semibold(11.5)).color(TEXT_SOFT()));
}
pub(super) fn line(ui: &mut Ui, g: Glyph, ink: Color32, s: &str) {
    ui.horizontal(|ui| {
        icon(ui, g, ink);
        ui.add(egui::Label::new(RichText::new(s).font(regular(12.)).color(TEXT_SOFT())).wrap());
    });
}
pub(super) fn bottom(ui: &mut Ui) {
    ui.add_space((ui.available_height() - 55.).max(0.));
    ui.separator();
}
pub(super) fn fields(ui: &mut Ui, pairs: &[(&str, &str)]) {
    layout::list().inner_margin(14).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let width = (ui.available_width() * 0.29).min(196.);
        for &(k, v) in pairs {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(width, 17.), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(width);
                    sub(ui, k);
                });
                ui.add(egui::Label::new(RichText::new(v).font(regular(13.))).wrap());
            });
        }
    });
}
pub(super) struct Frame<'a> {
    pub key: &'static str,
    pub glyph: Glyph,
    pub parent: &'a str,
    pub title: &'a str,
    pub badge: &'a str,
    pub badge_color: Color32,
    pub footer: &'a str,
    pub height: f32,
}
pub(super) enum Area {
    Side,
    Body,
    Footer,
}
impl Frame<'_> {
    pub fn show(&self, ctx: &egui::Context, mut draw: impl FnMut(&mut Ui, Area)) -> bool {
        let mut close = false;
        let size = (ctx.content_rect().size() - vec2(24., 26.))
            .min(vec2(992., self.height))
            .max(vec2(1., 1.));
        let modal = egui::Modal::new(Id::unique(self.key))
            .frame(
                egui::Frame::NONE
                    .fill(CARD())
                    .stroke(Stroke::new(1., BORDER()))
                    .corner_radius(rad(10.))
                    .shadow(ctx.global_style().visuals.window_shadow),
            )
            .show(ctx, |ui| {
                ui.set_width(size.x);
                ui.spacing_mut().item_spacing.y = 0.;
                ui.horizontal(|ui| {
                    ui.set_height(47.);
                    ui.add_space(14.);
                    icon(ui, self.glyph, BLUE());
                    ui.label(self.parent);
                    icon(ui, Glyph::ChevronRight, TEXT_SOFT());
                    ui.strong(self.title);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(9.);
                        if sid_player::view::button(ui, Glyph::Close, "Close (Esc)", None) {
                            close = true;
                        }
                        if size.x > 530. {
                            ui.label(
                                RichText::new(self.badge)
                                    .font(semibold(12.))
                                    .color(self.badge_color),
                            );
                            icon(
                                ui,
                                if self.key == "vice-launch" {
                                    Glyph::Microchip
                                } else {
                                    Glyph::Check
                                },
                                self.badge_color,
                            );
                        }
                    });
                });
                let (r, _) =
                    ui.allocate_exact_size(vec2(size.x, (size.y - 93.).max(105.)), Sense::hover());
                let split = if self.key == "lynx-browse" {
                    if size.x >= 710. { size.x * 0.53 } else { 0. }
                } else if size.x >= 680. {
                    235.
                } else if size.x >= 540. {
                    180.
                } else {
                    0.
                };
                let p = ui.painter();
                let side = Rect::from_min_size(r.min, vec2(split, r.height()));
                p.rect_filled(side, 0., INPUT_BG());
                p.vline(side.right(), r.y_range(), Stroke::new(1., BORDER()));
                for y in [r.top(), r.bottom()] {
                    p.hline(r.x_range(), y, Stroke::new(1., BORDER()));
                }
                let mut main = r;
                main.min.x += split;
                for (is_side, rect) in [(true, side), (false, main)] {
                    if rect.width() <= 0. {
                        continue;
                    }
                    let narrow = split == 0.;
                    let rect = rect.shrink2(vec2(if is_side || narrow { 13. } else { 20. }, 16.));
                    let mut col = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt((self.key, is_side))
                            .max_rect(rect),
                    );
                    col.set_clip_rect(rect.intersect(ui.clip_rect()));
                    col.spacing_mut().item_spacing.y = if is_side { 6. } else { 10. };
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .id_salt("content")
                        .show(&mut col, |ui| {
                            ui.set_width(ui.available_width());
                            if narrow {
                                draw(ui, Area::Side);
                                ui.separator();
                            }
                            draw(ui, if is_side { Area::Side } else { Area::Body });
                        });
                }
                ui.horizontal(|ui| {
                    ui.set_height(45.);
                    ui.add_space(14.);
                        if size.x > 510. && (self.key != "lynx-browse" || size.x > 690.) {
                        line(
                            ui,
                            match self.key {
                                "vice-launch" => Glyph::Desktop,
                                "lynx-copy" | "lynx-result" => Glyph::Check,
                                "lynx-browse" => Glyph::Info,
                                _ => Glyph::Eye,
                            },
                            TEAL,
                            self.footer,
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(12.);
                        draw(ui, Area::Footer);
                    });
                });
            });
        close || modal.should_close()
    }
}
