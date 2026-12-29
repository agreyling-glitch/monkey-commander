//! Common library context for the three reviews and the contextual command finder.
//! Navigation is applied after painting, never while a review is using its pinned files.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Page {
    Set,
    Play,
    Copy,
    Finder,
    Results,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(in crate::app) enum Nav {
    #[default]
    Stay,
    Details,
    Version(usize),
    Page(Page),
    Queue,
}

pub(in crate::app) fn wide(ctx: &egui::Context) -> bool {
    let size = ctx.content_rect().size();
    size.x >= 790. && size.y >= 550.
}

pub(in crate::app) fn device_color(t: &UltimateTarget) -> Color32 {
    identity::ink(
        t.accent
            .map(identity::rgb)
            .unwrap_or_else(|| identity::automatic(&t.site.host)),
    )
}

pub(super) fn tile(ui: &mut Ui, glyph: Glyph, index: usize) {
    let (rect, _) = ui.allocate_exact_size(vec2(32., 32.), Sense::hover());
    paint_tile(ui, rect, glyph, index);
}

pub(in crate::app) fn paint_tile(ui: &Ui, rect: Rect, glyph: Glyph, index: usize) {
    let color = identity::ink([Color32::from_rgb(98, 171, 246), ORANGE, TEAL][index % 3]);
    ui.painter().rect_filled(rect, 7., mix(color, CARD(), 0.89));
    icons::glyph(ui.painter(), rect.shrink(7.), glyph, color);
}

pub(super) fn notice(ui: &mut Ui, glyph: Glyph, color: Color32, text: &str) {
    egui::Frame::new()
        .fill(mix(color, CARD(), 0.91))
        .corner_radius(7.)
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(17., 17.), Sense::hover());
                icons::glyph(ui.painter(), rect, glyph, identity::ink(color));
                ui.add(
                    egui::Label::new(RichText::new(text).color(if color == YELLOW {
                        identity::ink(color)
                    } else {
                        TEXT()
                    }))
                    .wrap(),
                );
            });
        });
}

fn nav_button(ui: &mut Ui, glyph: Glyph, label: &str, active: bool) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), active, label)
    });
    let ink = if active { BLUE() } else { TEXT() };
    let p = ui.painter();
    if active || response.hovered() || response.has_focus() {
        p.rect_filled(r, 6., if active { NAV_SEL() } else { TRACK() });
    }
    if active {
        p.rect_filled(Rect::from_min_size(r.min, vec2(3., r.height())), 2., ink);
    }
    icons::glyph(
        p,
        Rect::from_center_size(r.left_center() + vec2(18., 0.), vec2(15., 15.)),
        glyph,
        ink,
    );
    p.text(
        r.left_center() + vec2(34., 0.),
        Align2::LEFT_CENTER,
        label,
        semibold(12.5),
        ink,
    );
    response.clicked() && !active
}

fn rail(
    ui: &mut Ui,
    lib: &mut Library,
    targets: &[UltimateTarget],
    page: Page,
    pinned: bool,
    nav: &mut Nav,
) {
    let i = lib.selected;
    let w = ui.available_width();
    let h = (ui.ctx().content_rect().height() - 480.).clamp(76., w * 0.91);
    let (art, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    lib.cover(ui, i, art, false);
    let t = lib.index.title(i);
    let g = &lib.db.games[i];
    ui.add_space(5.);
    ui.add(egui::Label::new(RichText::new(&t.name).font(semibold(18.))).truncate())
        .on_hover_text(&t.name);
    let source = lib.source_names.label(g);
    let desc = if g.files.len() > 1 {
        format!("{source} · {} disks", g.files.len())
    } else {
        source
    };
    ui.add(egui::Label::new(RichText::new(&desc).small().color(TEXT_SOFT())).truncate())
        .on_hover_text(desc);
    ui.add_space(6.);
    ui.strong("Version");
    ui.add_enabled_ui(!pinned, |ui| {
        ui.spacing_mut().interact_size.y = 31.;
        egui::ComboBox::from_id_salt("review-version")
            .width(w)
            .truncate()
            .selected_text(if t.members.len() == 1 {
                let origin = if g.release.is_some() {
                    "Assembly64"
                } else {
                    "Original"
                };
                format!("{} · {origin}", g.format())
            } else {
                lib.source_names.description(g)
            })
            .show_ui(ui, |ui| {
                for &j in &t.members {
                    let version = &lib.db.games[j];
                    if ui
                        .selectable_label(i == j, lib.source_names.description(version))
                        .on_hover_text(version.location())
                        .clicked()
                        && i != j
                    {
                        *nav = Nav::Version(j);
                    }
                }
            });
    });
    ui.add_space(5.);
    if pinned && page != Page::Results {
        if nav_button(ui, Glyph::Download, "File results", false) {
            *nav = Nav::Queue;
        }
        if nav_button(ui, Glyph::Search, "Command finder", false) {
            *nav = Nav::Page(Page::Finder);
        }
    } else if matches!(page, Page::Set | Page::Play) {
        if ui
            .add_enabled_ui(disk_launch::grouped(g), |ui| {
                nav_button(ui, Glyph::Drive, "Use as disk set", page == Page::Set)
            })
            .inner
        {
            *nav = Nav::Page(Page::Set);
        }
        if nav_button(ui, Glyph::Resume, "Play on…", page == Page::Play) {
            *nav = Nav::Page(Page::Play);
        }
    } else {
        if nav_button(ui, Glyph::Game, "Game details", false) {
            *nav = Nav::Details;
        }
        if nav_button(ui, Glyph::Search, "Command finder", page == Page::Finder) {
            *nav = Nav::Page(Page::Finder);
        }
    }
    if page == Page::Results {
        nav_button(ui, Glyph::Download, "File results", true);
    } else if pinned {
        nav_button(ui, Glyph::Check, "Verified copy", true);
    } else if nav_button(ui, Glyph::Copy, "Copy to and play…", page == Page::Copy) {
        *nav = Nav::Page(Page::Copy);
    }
    if !targets.is_empty() {
        ui.add_space(8.);
        ui.separator();
        ui.small("ULTIMATES");
        for target in targets {
            ui.horizontal(|ui| {
                let ink = device_color(target);
                let (rect, _) = ui.allocate_exact_size(vec2(15., 15.), Sense::hover());
                icons::glyph(ui.painter(), rect, Glyph::Microchip, ink);
                ui.add(egui::Label::new(RichText::new(&target.name).color(ink)).truncate())
                    .on_hover_text(ultimate::target_label(target));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.small(if target.client.protection_details().wifi {
                        "Wi-Fi"
                    } else {
                        "Ethernet"
                    });
                });
            });
        }
    }
}

// The finder lives in the main viewport, while disk and copy reviews live in
// the library viewport. Both use the same responsive two-column layout.
pub(in crate::app) fn begin(
    ui: &mut Ui,
    lib: &mut Library,
    targets: &[UltimateTarget],
    page: Page,
    pinned: bool,
) -> (Ui, Nav) {
    let mut nav = Nav::Stay;
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(21., 21.), Sense::hover());
        icons::glyph(ui.painter(), rect, Glyph::Game, BLUE());
        ui.label(RichText::new("Game Library").font(semibold(16.)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            menubar::protection::transfer_status(ui, false);
            ui.add_space(10.);
            for (action, caption, key, go) in [
                (Action::ToggleQueue, "Queue", "Ctrl+J", Nav::Queue),
                (
                    Action::CommandFinder,
                    "Commands",
                    "Ctrl+P",
                    Nav::Page(Page::Finder),
                ),
            ] {
                let key = hotkeys::menu_key(&action, key);
                if ui
                    .button(
                        RichText::new(format!("{caption}   {key}"))
                            .strong()
                            .color(BLUE()),
                    )
                    .clicked()
                {
                    nav = go;
                }
            }
        });
    });
    ui.separator();
    let start = ui.next_widget_position();
    let width = ui.available_width();
    let side = (width * 0.27).clamp(190., 262.);
    let reserve = if page == Page::Results { 190. } else { 142. };
    let h = (ui.ctx().content_rect().height() - reserve).clamp(355., 609.);
    let rect = Rect::from_min_size(start, vec2(side, h));
    let mut left = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("library-rail")
            .max_rect(rect),
    );
    panels::surface().inner_margin(12).show(&mut left, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 5.;
        egui::ScrollArea::vertical()
            .id_salt("rail-scroll")
            .auto_shrink([false, false])
            .max_height(h - 26.)
            .show(ui, |ui| {
                rail(ui, lib, targets, page, pinned, &mut nav);
            });
    });
    let content = Rect::from_min_size(start + vec2(side + 20., 0.), vec2(width - side - 20., h));
    let mut body = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("library-review")
            .max_rect(content),
    );
    body.set_min_height(h);
    (body, nav)
}

pub(in crate::app) fn finish(ui: &mut Ui, body: Ui, targets: &[UltimateTarget], page: Page) {
    ui.advance_cursor_after_rect(body.min_rect());
    ui.separator();
    ui.horizontal(|ui| {
        ui.small(match page {
            Page::Set | Page::Play => "Read-only mounts",
            Page::Copy | Page::Results => "Original version stays selected",
            Page::Finder => "Command finder",
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.small(format!("{} online", targets.len()));
            let (r, _) = ui.allocate_exact_size(vec2(14., 14.), Sense::hover());
            icons::glyph(ui.painter(), r, Glyph::Microchip, TEXT_SOFT());
        });
    });
}
