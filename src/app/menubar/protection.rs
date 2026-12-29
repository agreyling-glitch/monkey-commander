//! The Safe Mode popup. Only the presentation state belongs to egui.
use super::*;
use crate::app::remote::UltimateTarget;
use monkey_commander_infra::safety::{self, DeviceDetails, Identity, Mode, Permission, Route};
use monkey_commander_infra::ultimate::UltimateClient;
use std::sync::Weak;

const LIST: f32 = 374.;
const PANEL: f32 = 274.;
const DETAILS: f32 = 324.;
const GAP: f32 = 12.;
const MODES: [Mode; 5] = [
    Mode::Normal,
    Mode::Images,
    Mode::Ultimate,
    Mode::Originals,
    Mode::ReadOnly,
];

pub(in crate::app) fn name(mode: Mode) -> &'static str {
    match mode {
        Mode::Normal => tr!("Обычный", "Normal"),
        Mode::Images => tr!("Защита образов", "Protect disk images"),
        Mode::Ultimate => tr!("Защита Ultimate", "Protect Ultimate"),
        Mode::Originals => tr!("Защита оригиналов", "Protect originals"),
        Mode::ReadOnly => tr!("Только чтение", "Read only"),
    }
}

fn hint(mode: Mode) -> &'static str {
    match mode {
        Mode::Normal => tr!("Разрешить обычные операции.", "Allow standard file operations."),
        Mode::Images => tr!(
            "Запретить запись в образы и их правку.",
            "Block image edits and writable mounts."
        ),
        Mode::Ultimate => tr!(
            "Запретить запись на Ultimate и во флеш.",
            "Block writes to Ultimate storage and flash."
        ),
        Mode::Originals => tr!(
            "Создавать копии без замены оригиналов.",
            "Create copies without replacing originals."
        ),
        Mode::ReadOnly => tr!(
            "Просматривать файлы без изменений.",
            "Browse and inspect without changing files."
        ),
    }
}

fn tint(mode: Mode) -> Color32 {
    use Color32 as C;
    match (mode, theme::is_dark()) {
        (Mode::Normal, true) => C::from_rgb(86, 210, 152),
        (Mode::Images, true) => C::from_rgb(245, 198, 90),
        (Mode::Ultimate, true) => ORANGE,
        (Mode::Originals, true) => C::from_rgb(122, 181, 255),
        (Mode::ReadOnly, true) => C::from_rgb(255, 126, 126),
        (Mode::Normal, false) => C::from_rgb(18, 117, 78),
        (Mode::Images, false) => C::from_rgb(143, 99, 0),
        (Mode::Ultimate, false) => C::from_rgb(172, 70, 11),
        (Mode::Originals, false) => C::from_rgb(38, 94, 178),
        (Mode::ReadOnly, false) => C::from_rgb(180, 47, 55),
    }
}

pub(in crate::app) fn shield(p: &egui::Painter, c: egui::Pos2, color: Color32) {
    let outline = [
        (0., -7.),
        (6., -5.),
        (5., 2.),
        (3., 5.),
        (0., 7.),
        (-3., 5.),
        (-5., 2.),
        (-6., -5.),
    ];
    p.add(egui::Shape::convex_polygon(
        outline.map(|(x, y)| c + vec2(x, y)).to_vec(),
        color.gamma_multiply(0.16),
        Stroke::new(1.4, color),
    ));
    p.add(egui::Shape::line(
        vec![c + vec2(-3., 0.), c + vec2(-1., 2.), c + vec2(3., -2.)],
        Stroke::new(1.5, color),
    ));
}

fn chip(p: &egui::Painter, c: egui::Pos2, mode: Mode) {
    let color = tint(mode);
    let stroke = Stroke::new(1.5, color);
    let tile = Rect::from_center_size(c, vec2(32., 32.));
    p.rect_filled(tile, 7., color.gamma_multiply(0.14));
    match mode {
        Mode::Normal => shield(p, c, color),
        Mode::Images => {
            let shape = [(-7., -7.), (4., -7.), (7., -4.), (7., 7.), (-7., 7.)];
            p.add(egui::Shape::closed_line(
                shape.map(|(x, y)| c + vec2(x, y)).to_vec(),
                stroke,
            ));
            for (y, h) in [(-5., 4.), (4., 6.)] {
                p.rect_stroke(
                    Rect::from_center_size(c + vec2(0., y), vec2(8., h)),
                    1.,
                    stroke,
                    egui::StrokeKind::Middle,
                );
            }
        }
        Mode::Ultimate => icons::glyph(p, tile.shrink(6.), Glyph::Microchip, color),
        Mode::Originals => icons::glyph(p, tile.shrink(7.), Glyph::Copy, color),
        Mode::ReadOnly => {
            p.rect_stroke(
                Rect::from_center_size(c + vec2(0., 2.5), vec2(13., 10.)),
                2.,
                stroke,
                egui::StrokeKind::Middle,
            );
            p.add(egui::Shape::line(
                (0..=12)
                    .map(|i| {
                        let a = i as f32 * std::f32::consts::PI / 12.;
                        c + vec2(4. * a.cos(), -2.5 - 5. * a.sin())
                    })
                    .collect(),
                stroke,
            ));
            p.circle_filled(c + vec2(0., 2.5), 1.3, color);
        }
    }
}

/// Right-aligned status in the transfer dialog, using the same colours as the shield.
pub(in crate::app) fn transfer_status(ui: &mut Ui, locked: bool) {
    let mode = safety::mode();
    let label = if locked {
        tr!("Защищено", "Device locked")
    } else {
        name(mode)
    };
    let color = tint(if locked { Mode::ReadOnly } else { mode });
    ui.label(RichText::new(label).font(semibold(12.)).color(color));
    let (rect, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
    shield(ui.painter(), rect.center(), color);
}

pub(super) enum Open {
    Command(Action),
    #[cfg(windows)]
    Drives(Weak<UltimateClient>),
}

#[derive(Clone, Default)]
enum Inspector {
    #[default]
    Hidden,
    Permissions,
    Device {
        client: Weak<UltimateClient>,
        review: Option<(String, bool)>,
    },
}

impl Inspector {
    fn selected(&self, target: &UltimateTarget) -> bool {
        matches!(self, Self::Device { client, .. } if client.as_ptr() == Arc::as_ptr(&target.client))
    }

    fn toggle(&mut self, target: &UltimateTarget) {
        *self = if self.selected(target) {
            Self::Hidden
        } else {
            Self::Device {
                client: Arc::downgrade(&target.client),
                review: None,
            }
        };
    }
}

/// F5 can hand the exact session back to the shield without exposing a new login
/// that happens to occupy the same address.
pub(in crate::app) fn request_device_details(ctx: &egui::Context, target: &UltimateTarget) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("open-safe-device"), Arc::downgrade(&target.client)));
    ctx.request_repaint();
}

pub(super) fn safety_menu(ui: &mut Ui, sessions: &[UltimateTarget], panes: [&Path; 2]) -> Option<Open> {
    let (mode, locks, error) = safety::menu_status();
    let color = if error.is_some() {
        tint(Mode::ReadOnly)
    } else if locks > 0 && mode == Mode::Normal {
        tint(Mode::Images)
    } else {
        tint(mode)
    };
    let mut title = if mode == Mode::Normal {
        tr!("Защита", "Safe Mode").to_owned()
    } else {
        name(mode).to_owned()
    };
    if locks > 0 {
        title.push_str(&trf!(" · Защищено {locks}", " · {locks} locked"));
    }
    if error.is_some() {
        title.insert_str(0, "! ");
    }
    let space = egui::Atom::custom(egui::IdSalt::new("safe-shield"), vec2(17., 16.));
    let arrow = egui::Atom::custom(egui::IdSalt::new("safe-arrow"), vec2(12., 16.));
    let button =
        egui::containers::menu::MenuButton::new((space, RichText::new(title).font(regular(13.5)).color(color), arrow));
    let panel_id = ui.make_persistent_id("safe-inspector");
    let confirm_id = ui.make_persistent_id("safe-unlock");
    let mut inspector = ui.data(|d| d.get_temp::<Inspector>(panel_id).unwrap_or_default());
    let requested = ui.data_mut(|d| d.remove_temp::<Weak<UltimateClient>>(Id::unique("open-safe-device")));
    let opening = requested.is_some();
    if let Some(client) = requested {
        inspector = Inspector::Device { client, review: None };
    }
    if matches!(inspector, Inspector::Device { .. }) && !sessions.iter().any(|t| inspector.selected(t)) {
        inspector = Inspector::Hidden;
    }
    let mut command = None;
    let mut confirm = ui.data(|d| d.get_temp::<bool>(confirm_id).unwrap_or_default());
    let config =
        egui::containers::menu::MenuConfig::default().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    let (r, popup) = button.config(config).ui(ui, |ui| {
        let available = ui.ctx().content_rect().width() - 32.;
        let panel_width = match inspector {
            Inspector::Hidden => 0.,
            Inspector::Permissions => PANEL,
            Inspector::Device { .. } => DETAILS,
        };
        let split = panel_width > 0. && available >= LIST + GAP + panel_width;
        let width = if split {
            LIST + GAP + panel_width
        } else {
            available.clamp(270., LIST)
        };
        menu_style(ui, width);
        ui.set_width(width);
        ui.spacing_mut().button_padding = vec2(8., 4.);
        menu_scroll(ui, |ui| {
            ui.horizontal_top(|ui| {
                let mut current = mode;
                ui.vertical(|ui| {
                    ui.set_width(width.min(LIST));
                    header(ui, &mut inspector);
                    if let Some(message) = error {
                        ui.colored_label(RED, message);
                    }
                    section(ui, tr!("ЗАЩИТА ФАЙЛОВ", "FILE PROTECTION"));
                    for value in MODES {
                        if choice(ui, value, value == mode).clicked() && value != mode {
                            current = value;
                            safety::set_mode(value);
                        }
                        ui.add_space(3.);
                    }
                    devices(ui, sessions, current, locks, &mut confirm, &mut inspector);
                    if !split {
                        command = inspect(ui, sessions, current, width, &mut inspector, panes);
                    }
                    ui.add_space(6.);
                    ui.separator();
                    ui.add_space(6.);
                    reminder(ui);
                    ui.add_space(4.);
                });
                if split {
                    ui.add_space(GAP);
                    command = inspect(ui, sessions, current, panel_width, &mut inspector, panes);
                }
            });
        });
        if command.is_some() {
            ui.close();
        }
    });
    if opening && popup.is_none() && matches!(inspector, Inspector::Device { .. }) {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&r));
        ui.ctx().request_repaint();
    } else if popup.is_none() && matches!(inspector, Inspector::Device { .. }) {
        // Never carry a pending migration or a device inspector across menu visits.
        inspector = Inspector::Hidden;
    }
    ui.data_mut(|d| d.insert_temp(panel_id, inspector));
    if confirm && locks > 0 && popup.is_some() {
        ui.data_mut(|d| d.insert_temp(confirm_id, true));
    } else {
        ui.data_mut(|d| d.remove::<bool>(confirm_id));
    }
    let pad = ui.spacing().button_padding.x;
    shield(ui.painter(), r.rect.left_center() + vec2(pad + 8., 0.), color);
    icons::glyph(
        ui.painter(),
        Rect::from_center_size(r.rect.right_center() - vec2(pad + 6., 0.), vec2(12., 12.)),
        Glyph::ChevronDown,
        color,
    );
    r.on_hover_text(tr!(
        "Режим защиты файлов",
        "Safe Mode · File protection and device locks"
    ));
    command
}

fn reminder(ui: &mut Ui) {
    ui.horizontal_top(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
        icons::glyph(ui.painter(), rect, Glyph::Info, TEXT_SOFT());
        ui.add_space(7.);
        let text = tr!(
            "Защита действует на новые операции. Сначала извлеките диски, открытые для записи.",
            "Applies to new operations. Eject existing writable disks to protect them."
        );
        ui.add(egui::Label::new(RichText::new(text).font(regular(12.)).color(TEXT_SOFT())).wrap());
    });
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(6.);
    ui.label(RichText::new(title).font(semibold(10.5)).color(TEXT_SOFT()));
    ui.add_space(5.);
}

fn header(ui: &mut Ui, inspector: &mut Inspector) {
    let expanded = matches!(inspector, Inspector::Permissions);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr!("Защита", "Safe Mode"))
                .font(semibold(17.))
                .color(TEXT()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let label = tr!("Разрешения", "Permissions");
            let response = ui.add(
                egui::Button::new((
                    egui::Atom::custom(egui::IdSalt::new("preview-icon"), vec2(17., 15.)),
                    RichText::new(label).font(semibold(12.5)),
                ))
                .selected(expanded)
                .fill(if expanded { BLUE_SOFT() } else { INPUT_BG() })
                .stroke(Stroke::new(1., if expanded { BLUE() } else { BORDER() })),
            );
            let icon = Rect::from_center_size(response.rect.left_center() + vec2(15., 0.), vec2(14., 14.));
            icons::glyph(
                ui.painter(),
                icon,
                Glyph::Columns,
                if expanded { BLUE() } else { TEXT_SOFT() },
            );
            if response
                .on_hover_text(tr!(
                    "Показать или скрыть разрешения режима",
                    "Show or hide permissions for this mode"
                ))
                .clicked()
            {
                *inspector = if expanded {
                    Inspector::Hidden
                } else {
                    Inspector::Permissions
                };
            }
        });
    });
}

fn choice(ui: &mut Ui, mode: Mode, selected: bool) -> Response {
    let color = tint(mode);
    let width = ui.available_width();
    let text_width = width - 86.;
    let title = ui
        .painter()
        .layout(name(mode).into(), semibold(14.), TEXT(), text_width);
    let detail = ui
        .painter()
        .layout(hint(mode).into(), regular(12.5), TEXT_SOFT(), text_width);
    let height = title.size().y + 2. + detail.size().y;
    let (r, response) = ui.allocate_exact_size(vec2(width, (height + 14.).max(52.)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), selected, name(mode)));
    let p = ui.painter();
    let active = response.hovered() || response.has_focus();
    if selected || active {
        p.rect_filled(
            r,
            7.,
            if selected {
                color.gamma_multiply(if active { 0.18 } else { 0.10 })
            } else {
                HOVER()
            },
        );
        p.rect_stroke(
            r,
            7.,
            Stroke::new(1., if active { color } else { color.gamma_multiply(0.6) }),
            egui::StrokeKind::Inside,
        );
    }
    chip(p, r.left_center() + vec2(25., 0.), mode);
    let pos = r.left_center() + vec2(52., -height / 2.);
    let next = pos + vec2(0., title.size().y + 2.);
    p.galley(pos, title, TEXT());
    p.galley(next, detail, TEXT_SOFT());
    let dot = r.right_center() - vec2(18., 0.);
    if selected {
        p.circle_filled(dot, 9., color);
        icons::glyph(
            p,
            Rect::from_center_size(dot, vec2(13., 13.)),
            Glyph::Check,
            on_accent(color),
        );
    } else {
        p.circle_stroke(dot, 7., Stroke::new(1.4, if active { color } else { FIELD_BORDER() }));
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn permissions(ui: &mut Ui, mode: Mode, width: f32) {
    let rules = mode.permissions();
    egui::Frame::NONE
        .fill(INPUT_BG())
        .corner_radius(9.)
        .inner_margin(12.)
        .show(ui, |ui| {
            ui.set_width(width - 24.);
            ui.vertical(|ui| {
                section(ui, tr!("РАЗРЕШЕНИЯ", "PERMISSIONS"));
                ui.horizontal(|ui| {
                    let (tile, _) = ui.allocate_exact_size(vec2(32., 32.), Sense::hover());
                    chip(ui.painter(), tile.center(), mode);
                    ui.add_space(8.);
                    ui.label(RichText::new(name(mode)).font(semibold(15.)).color(TEXT()));
                });
                ui.add_space(10.);
                for (action, access) in [
                    (tr!("Править образ на ПК", "Edit a local disk image"), rules.edit_disk),
                    (tr!("Копировать текст на ПК", "Copy a text file to PC"), rules.copy_text),
                    (tr!("Запись на Ultimate", "Write to Ultimate"), rules.write_device),
                    (tr!("Диск для записи", "Mount read/write"), rules.mount_writable),
                ] {
                    use Permission::*;
                    let (value, color) = match access {
                        Yes => (tr!("Да", "Yes"), tint(Mode::Normal)),
                        No => (tr!("Нет", "No"), tint(Mode::ReadOnly)),
                        NewOnly => (tr!("Только новые", "New only"), tint(Mode::Images)),
                        OtherFiles => (tr!("Кроме образов", "Other files"), tint(Mode::Images)),
                        CopyOnly => (tr!("Только копия", "Copy only"), tint(Mode::Images)),
                    };
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.set_min_height(35.);
                        ui.label(RichText::new(action).font(regular(12.5)).color(TEXT()));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(value).font(semibold(12.5)).color(color));
                            ui.add_space(4.);
                            let (r, _) = ui.allocate_exact_size(vec2(13., 13.), Sense::hover());
                            match access {
                                Yes => icons::glyph(ui.painter(), r, Glyph::Check, color),
                                No => icons::glyph(ui.painter(), r, Glyph::Minus, color),
                                _ => {
                                    ui.painter().circle_filled(r.center(), 3., color);
                                }
                            }
                        });
                    });
                }
                ui.separator();
                ui.add_space(10.);
                let note = match mode {
                    Mode::Normal => tr!(
                        "Разрешена замена и удаление файлов.",
                        "You can overwrite or delete existing files."
                    ),
                    Mode::Images => tr!(
                        "Образы дисков доступны только для чтения. Другие файлы можно изменять.",
                        "You can read disk images and edit other files."
                    ),
                    Mode::Ultimate => tr!(
                        "Можно копировать с Ultimate на ПК. Запись на устройство запрещена.",
                        "You can copy files from an Ultimate to your PC. Its storage and flash are protected."
                    ),
                    Mode::Originals => tr!(
                        "Для записи выберите локальный образ и «Копировать и подключить».",
                        "For a writable disk, select a local image and use Copy and mount to make a verified copy."
                    ),
                    Mode::ReadOnly => tr!(
                        "Можно просматривать файлы и подключать диски для чтения.",
                        "You can browse files and mount disks read-only. Even new files are blocked."
                    ),
                };
                ui.label(RichText::new(note).font(regular(12.5)).color(TEXT()));
                ui.add_space(12.);
                ui.label(
                    RichText::new(tr!(
                        "Блокировки устройств действуют во всех режимах.",
                        "Individual device locks block writes in every mode."
                    ))
                    .font(regular(12.))
                    .color(TEXT_SOFT()),
                );
                ui.add_space(4.);
            });
        });
}

fn devices(
    ui: &mut Ui,
    sessions: &[UltimateTarget],
    mode: Mode,
    locks: usize,
    confirm: &mut bool,
    inspector: &mut Inspector,
) {
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr!("БЛОКИРОВКИ УСТРОЙСТВ", "DEVICE LOCKS"))
                .font(semibold(10.5))
                .color(TEXT_SOFT()),
        );
        if locks > 0 && !*confirm {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr!("Снять все…", "Unlock all…")).clicked() {
                    *confirm = true;
                }
            });
        }
    });
    if locks > 0 && *confirm {
        ui.label(tr!(
            "Снять защиту со всех устройств, включая отключённые?",
            "Remove all saved locks, including offline devices?"
        ));
        ui.horizontal(|ui| {
            if ui
                .button(RichText::new(tr!("Снять все", "Unlock all devices")).color(tint(Mode::ReadOnly)))
                .clicked()
            {
                safety::clear_locks();
                *confirm = false;
            }
            if ui.button(tr!("Отмена", "Cancel")).clicked() {
                *confirm = false;
            }
        });
    }
    if sessions.is_empty() {
        ui.label(
            RichText::new(tr!("Нет подключённых устройств", "No connected devices"))
                .font(regular(13.))
                .color(TEXT_SOFT()),
        );
    }
    for target in sessions {
        ui.push_id(&target.site, |ui| {
            let locked = target.client.protected();
            let details = target.client.protection_details();
            let (status, tone) = lock_status(details.state, locked, mode);
            let selected = inspector.selected(target);
            let interactive = !details.state.blocked() && details.state != Identity::AddressOnly;
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
            let (body, switch) = r.split_left_right_at_x(r.right() - 52.);
            let response = ui.interact(body, ui.scope_id().with("details"), Sense::click());
            let toggle = ui.interact(
                switch,
                ui.scope_id().with("lock"),
                if interactive { Sense::click() } else { Sense::hover() },
            );
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &target.name));
            toggle.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::Role::CheckBox,
                    interactive && ui.is_enabled(),
                    locked,
                    &target.name,
                )
            });
            let p = ui.painter();
            if selected || response.hovered() || response.has_focus() {
                p.rect_filled(r, 6., if selected { BLUE_SOFT() } else { HOVER() });
            }
            let color = accent(target);
            let tile = Rect::from_center_size(r.left_center() + vec2(21., 0.), vec2(28., 28.));
            p.rect_filled(tile, 6., color.gamma_multiply(0.15));
            icons::glyph(p, tile.shrink(5.), Glyph::Microchip, color);
            let center = switch.center();
            let track = Rect::from_center_size(center, vec2(34., 19.));
            let mut fill = if locked { BLUE() } else { FIELD_BORDER() };
            if !interactive {
                fill = mix(fill, CARD(), 0.45);
            }
            p.rect_filled(track, 10., fill);
            p.circle_filled(center + vec2(if locked { 7. } else { -7. }, 0.), 7., on_accent(fill));
            if interactive && (toggle.hovered() || toggle.has_focus()) {
                p.rect_stroke(
                    track.expand(2.),
                    12.,
                    Stroke::new(1., TEXT()),
                    egui::StrokeKind::Outside,
                );
            }
            let label = elide_right(p, &target.name, &semibold(13.), body.width() - 69.);
            p.text(
                r.left_center() + vec2(44., -9.),
                Align2::LEFT_CENTER,
                label,
                semibold(13.),
                TEXT(),
            );
            let iface = if details.wifi { "Wi-Fi" } else { "Ethernet" };
            let route = p.text(
                r.left_center() + vec2(44., 9.),
                Align2::LEFT_CENTER,
                format!("{iface} · "),
                regular(12.),
                TEXT_SOFT(),
            );
            p.text(route.right_center(), Align2::LEFT_CENTER, status, regular(12.), tone);
            let chevron = Rect::from_center_size(body.right_center() - vec2(11., 0.), vec2(14., 14.));
            icons::glyph(
                p,
                chevron,
                if selected {
                    Glyph::ChevronDown
                } else {
                    Glyph::ChevronRight
                },
                TEXT_SOFT(),
            );
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!(
                    "{} · {}\n{}",
                    target.name,
                    target.site.host,
                    tr!(
                        "Показать или скрыть сведения об устройстве",
                        "Show or hide device details"
                    )
                ))
                .clicked()
            {
                inspector.toggle(target);
                *confirm = false;
            }
            if !interactive {
                toggle.on_hover_text(tr!(
                    "Откройте сведения об устройстве для проверки.",
                    "Open device details to review this connection."
                ));
            } else if toggle
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(tr!(
                    "Блокировка сохраняется при смене режима.",
                    "Device locks stay on when you switch modes."
                ))
                .clicked()
            {
                target.client.protect(!locked);
                *confirm = false;
            }
        });
    }
}

fn accent(target: &UltimateTarget) -> Color32 {
    target
        .accent
        .map(|[r, g, b]| identity::ink(Color32::from_rgb(r, g, b)))
        .unwrap_or(BLUE())
}

/// Keep the sidebar and both pane footers in sync with the shield. Never
/// start an identity check during a paint pass.
pub(in crate::app) fn connection_label(target: &UltimateTarget) -> Option<String> {
    let details = target.client.protection_details();
    if details.state == Identity::Unchecked {
        return None;
    }
    let iface = if details.wifi { "Wi-Fi" } else { "Ethernet" };
    let (label, _) = lock_status(details.state, target.client.protected(), safety::mode());
    Some(format!("{iface} · {label}"))
}

pub(in crate::app) fn pane_status(p: &egui::Painter, target: &UltimateTarget, space: Rect) {
    let state = target.client.protection_details().state;
    if state == Identity::Unchecked {
        return;
    }
    let (label, tone) = lock_status(state, target.client.protected(), safety::mode());
    let text = p.layout_no_wrap(label.to_owned(), regular(12.), tone);
    if text.size().x + 28. <= space.width() {
        shield(p, space.left_center() + vec2(8., 0.), tone);
        p.galley(space.left_center() + vec2(21., -0.5 * text.size().y), text, tone);
    }
}

fn lock_status(state: Identity, locked: bool, mode: Mode) -> (&'static str, Color32) {
    match state {
        Identity::Conflict => (tr!("Конфликт ID", "ID conflict"), tint(Mode::ReadOnly)),
        Identity::Missing => (tr!("Нет ID", "ID unavailable"), tint(Mode::Images)),
        Identity::AddressOnly => (tr!("Адрес защищён", "Address locked"), tint(Mode::Images)),
        _ if locked => (tr!("Защищено", "Locked"), tint(Mode::Images)),
        _ if matches!(mode, Mode::ReadOnly | Mode::Ultimate) => (tr!("По режиму", "By mode"), tint(Mode::Ultimate)),
        _ => (tr!("Как в режиме", "Follow mode"), TEXT_SOFT()),
    }
}

fn inspect(
    ui: &mut Ui,
    sessions: &[UltimateTarget],
    mode: Mode,
    width: f32,
    inspector: &mut Inspector,
    panes: [&Path; 2],
) -> Option<Open> {
    let target = sessions.iter().find(|t| inspector.selected(t));
    let mut close = false;
    let mut action = None;
    match inspector {
        Inspector::Hidden => (),
        Inspector::Permissions => permissions(ui, mode, width),
        Inspector::Device { review, .. } => {
            let target = target?;
            let details = target.client.protection_details();
            let locked = target.client.protected();
            if !details.can_link || review.as_ref().is_some_and(|(id, _)| Some(id) != details.id.as_ref()) {
                *review = None;
            }
            egui::Frame::NONE
                .fill(INPUT_BG())
                .corner_radius(9.)
                .inner_margin(12.)
                .show(ui, |ui| {
                    ui.set_width(width - 24.);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6., 9.);
                        ui.horizontal(|ui| {
                            let (tile, _) = ui.allocate_exact_size(vec2(30., 30.), Sense::hover());
                            let color = accent(target);
                            ui.painter().rect_filled(tile, 7., color.gamma_multiply(0.14));
                            icons::glyph(ui.painter(), tile.shrink(5.), Glyph::Microchip, color);
                            let title =
                                elide_right(ui.painter(), &target.name, &semibold(14.), ui.available_width() - 40.);
                            ui.label(RichText::new(title).font(semibold(14.)).color(TEXT()))
                                .on_hover_text(&target.name);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                close = ui
                                    .button("×")
                                    .on_hover_text(tr!("Закрыть сведения", "Close device details"))
                                    .clicked();
                            });
                        });
                        let id = details
                            .id
                            .as_deref()
                            .map(safety::short_id)
                            .unwrap_or_else(|| "—".into());
                        let firmware = if details.firmware.is_empty() {
                            String::new()
                        } else {
                            trf!(" · Прошивка {}", " · Firmware {}", details.firmware)
                        };
                        note(
                            ui,
                            &trf!("ID устройства {id}{firmware}", "Device ID {id}{firmware}"),
                            TEXT_SOFT(),
                        );
                        let (title, body, tone) = explanation(&details, locked);
                        egui::Frame::NONE
                            .fill(mix(tone, INPUT_BG(), 0.90))
                            .corner_radius(8.)
                            .inner_margin(10.)
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 5.;
                                ui.label(RichText::new(title).font(semibold(13.)).color(tone));
                                note(ui, &body, TEXT());
                            });
                        for (label, route, current) in [
                            ("Ethernet", &details.ethernet, !details.wifi),
                            ("Wi-Fi", &details.wireless, details.wifi),
                        ] {
                            if let Some(route) = route {
                                route_row(ui, label, route, current, details.state);
                            }
                        }
                        ui.separator();
                        if review.is_none() {
                            let protection = if details.state.blocked() {
                                tr!(
                                    "История скрыта. Проверьте адреса в Ctrl+K.",
                                    "History hidden. Check the addresses in Ctrl+K."
                                )
                                .to_owned()
                            } else if locked || matches!(mode, Mode::Ultimate | Mode::ReadOnly) {
                                tr!(
                                    "Хранилище защищено. Запись заблокирована.",
                                    "Storage protected. Writes are blocked."
                                )
                                .to_owned()
                            } else {
                                match mode {
                                    Mode::Normal => {
                                        tr!("Разрешено менять файлы.", "Storage writable. File changes are allowed.")
                                    }
                                    Mode::Images => tr!(
                                        "Запись в образы дисков запрещена.",
                                        "Writes to disk images are blocked."
                                    ),
                                    Mode::Originals => {
                                        tr!("Можно добавлять только новые файлы.", "Only new files can be added.")
                                    }
                                    _ => unreachable!(),
                                }
                                .to_owned()
                            };
                            note(ui, &protection, TEXT_SOFT());
                        }
                        action = details_actions(ui, target, &details, review, panes);
                    });
                });
        }
    }
    if close {
        *inspector = Inspector::Hidden;
    }
    action
}

fn note(ui: &mut Ui, text: &str, color: Color32) {
    ui.add(egui::Label::new(RichText::new(text).font(regular(12.5)).color(color)).wrap());
}

fn explanation(details: &DeviceDetails, locked: bool) -> (&'static str, String, Color32) {
    let paired = details.ethernet.is_some() && details.wireless.is_some();
    match details.state {
        Identity::Verified => {
            let message = match (locked, paired) {
                (true, true) => tr!(
                    "Одна блокировка действует для Ethernet и Wi-Fi.",
                    "One lock covers Ethernet and Wi-Fi."
                ),
                (false, true) => tr!(
                    "Правила режима действуют для Ethernet и Wi-Fi.",
                    "Safe Mode applies on Ethernet and Wi-Fi."
                ),
                _ => tr!(
                    "Блокировки и недавние диски привязаны к ID устройства.",
                    "Device locks and recent mounts follow this ID."
                ),
            };
            (
                tr!("ID совпадает", "Device ID matches"),
                message.into(),
                tint(Mode::Normal),
            )
        }
        Identity::Missing => (
            tr!("Нет ID устройства", "Device ID unavailable"),
            tr!(
                "Правила адреса сохранены. Запись и недавние диски недоступны до проверки ID.",
                "Saved address rules still apply. Writes and recent mounts are on hold until the ID is verified."
            )
            .into(),
            tint(Mode::Images),
        ),
        Identity::Conflict => {
            let expected = details
                .expected
                .as_deref()
                .map(safety::short_id)
                .unwrap_or_else(|| "—".into());
            (
                tr!("По адресу другое устройство", "Different device at this address"),
                trf!(
                    "Ожидался ID {expected}. Подключение заблокировано. Блокировки и история сохранены.",
                    "Expected ID {expected}. Connection blocked. Saved locks and recent mounts stay with the original device."
                ),
                tint(Mode::ReadOnly),
            )
        }
        Identity::AddressOnly => (
            tr!("Защищён только адрес", "Address lock"),
            if !details.can_link {
                tr!(
                    "Для привязки все заданные адреса должны ответить с одним ID.",
                    "All configured addresses must respond with the same ID before linking."
                )
            } else if paired {
                tr!(
                    "Оба адреса сообщили один ID. Проверьте их перед привязкой.",
                    "Both addresses report the same ID. Review them before linking this lock."
                )
            } else {
                tr!(
                    "Проверьте, что сохранённая блокировка относится к этому Ultimate.",
                    "Check that the saved address lock belongs to this Ultimate."
                )
            }
            .into(),
            tint(Mode::Images),
        ),
        Identity::Unchecked => (
            tr!("ID не проверен", "Device ID not checked"),
            tr!("Действуют сохранённые правила адреса.", "Saved address rules apply.").into(),
            TEXT_SOFT(),
        ),
    }
}

fn route_row(ui: &mut Ui, label: &str, route: &Route, current: bool, state: Identity) {
    let (status, color) = if current && state.blocked() {
        lock_status(state, false, Mode::Normal)
    } else if !route.online {
        (tr!("Нет связи", "Offline"), TEXT_SOFT())
    } else if current {
        (tr!("Активно", "Active"), tint(Mode::Normal))
    } else {
        (tr!("Резерв", "Standby"), TEXT_SOFT())
    };
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.;
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).font(semibold(12.5)).color(TEXT()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(status).font(semibold(12.)).color(color));
                if current && route.online && !state.blocked() {
                    let (r, _) = ui.allocate_exact_size(vec2(14., 14.), Sense::hover());
                    icons::glyph(ui.painter(), r, Glyph::Check, color);
                }
            });
        });
        note(ui, &format!("{} · HTTP {}", route.host, route.port), TEXT_SOFT());
    });
}

#[derive(Clone)]
struct DeviceJob {
    client: Weak<UltimateClient>,
    result: Option<Result<(), String>>,
}

fn check_in_background(ctx: &egui::Context, key: Id, target: &UltimateTarget, link: bool) {
    let client = Arc::clone(&target.client);
    let ctx = ctx.clone();
    ctx.data_mut(|d| {
        d.insert_temp(
            key,
            DeviceJob {
                client: Arc::downgrade(&client),
                result: None,
            },
        )
    });
    std::thread::spawn(move || {
        let result = if link {
            client.link_protection()
        } else {
            client.recheck_protection()
        };
        ctx.data_mut(|d| {
            if let Some(mut job) = d.get_temp::<DeviceJob>(key)
                && job.client.as_ptr() == Arc::as_ptr(&client)
            {
                job.result = Some(result);
                d.insert_temp(key, job);
            }
        });
        ctx.request_repaint();
    });
}

fn details_actions(
    ui: &mut Ui,
    target: &UltimateTarget,
    details: &DeviceDetails,
    review: &mut Option<(String, bool)>,
    panes: [&Path; 2],
) -> Option<Open> {
    let key = Id::unique(("shield-check", &target.site));
    let job = ui
        .data(|d| d.get_temp::<DeviceJob>(key))
        .filter(|j| j.client.as_ptr() == Arc::as_ptr(&target.client));
    if let Some(job) = job {
        match job.result {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr!("Проверка устройства…", "Checking device…"));
                });
                return None;
            }
            Some(Err(error)) => note(ui, &error, tint(Mode::ReadOnly)),
            Some(Ok(())) => {}
        }
    }
    if let Some((_, checked)) = review {
        let paired = details.ethernet.is_some() && details.wireless.is_some();
        let label = if paired {
            tr!("Связать оба адреса", "Link both routes")
        } else {
            tr!("Привязать блокировку", "Link device lock")
        };
        note(
            ui,
            tr!(
                "Блокировка будет привязана к ID устройства. Прежняя история дисков останется отдельной.",
                "This moves the lock to the device ID. Older disk histories stay separate."
            ),
            TEXT(),
        );
        ui.checkbox(
            checked,
            tr!(
                "Я узнаю устройство и его адреса.",
                "I recognize this device and its addresses."
            ),
        );
        let mut cancel = false;
        ui.horizontal_wrapped(|ui| {
            cancel = ui.button(tr!("Отмена", "Cancel")).clicked();
            if ui
                .add_enabled(
                    *checked,
                    egui::Button::new(RichText::new(label).color(on_accent(BLUE()))).fill(BLUE()),
                )
                .clicked()
            {
                check_in_background(ui.ctx(), key, target, true);
                cancel = true;
            }
        });
        if cancel {
            *review = None;
        }
        return None;
    }
    if !matches!(details.state, Identity::AddressOnly | Identity::Verified) {
        if ui.button(tr!("Проверить снова", "Check again")).clicked() {
            check_in_background(ui.ctx(), key, target, false);
        }
        return None;
    }
    let mut open = None;
    ui.horizontal_wrapped(|ui| {
        let involved = panes.iter().any(|p| remote::site_for(p).as_ref() == Some(&target.site));
        if ui
            .add_enabled(
                involved,
                egui::Button::new(RichText::new(tr!("F5 Копировать", "F5 Copy")).color(BLUE())),
            )
            .on_hover_text(tr!(
                "Копировать выделенное в активной панели",
                "Copy the selection from the active pane"
            ))
            .on_disabled_hover_text(tr!(
                "Сначала откройте устройство в одной из панелей.",
                "Open this Ultimate in a pane first."
            ))
            .clicked()
        {
            open = Some(Open::Command(Action::Copy));
        }
        if details.state == Identity::AddressOnly {
            if let Some(id) = details.id.as_ref().filter(|_| details.can_link) {
                if btn(
                    ui,
                    tr!("Проверить привязку…", "Review link…"),
                    BLUE(),
                    on_accent(BLUE()),
                )
                .clicked()
                {
                    *review = Some((id.clone(), false));
                }
            } else if ui.button(tr!("Проверить снова", "Check again")).clicked() {
                check_in_background(ui.ctx(), key, target, false);
            }
            return;
        }
        let label = tr!("Недавние диски", "Recent mounts");
        #[cfg(windows)]
        if ui.button(label).clicked() {
            open = Some(Open::Drives(Arc::downgrade(&target.client)));
        }
        #[cfg(not(windows))]
        ui.menu_button(label, |ui| {
            if let Some(cmd) = ultimate::drives::recent_menu(ui, target) {
                open = Some(Open::Command(Action::UltimatePane(target.site.clone(), cmd)));
            }
        });
    });
    open
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_matches_all_five_modes() {
        use Permission::*;
        for (mode, expected) in [
            (Mode::Normal, [Yes, Yes, Yes, Yes]),
            (Mode::Images, [No, Yes, OtherFiles, No]),
            (Mode::Ultimate, [Yes, Yes, No, No]),
            (Mode::Originals, [No, NewOnly, NewOnly, CopyOnly]),
            (Mode::ReadOnly, [No, No, No, No]),
        ] {
            let p = mode.permissions();
            assert_eq!(
                [p.edit_disk, p.copy_text, p.write_device, p.mount_writable],
                expected,
                "{mode:?}"
            );
        }
    }

    fn target() -> UltimateTarget {
        UltimateTarget {
            accent: None,
            live: Default::default(),
            wake: None,
            site: monkey_commander_domain::remote::Site::parse_url("ftp://anonymous@ultimate").unwrap(),
            name: "Test Ultimate".into(),
            http_port: 80,
            client: std::sync::Arc::new(
                monkey_commander_infra::ultimate::UltimateClient::new("ultimate", 80, "").unwrap(),
            ),
        }
    }

    fn render(
        ctx: &egui::Context,
        sessions: &[UltimateTarget],
        width: f32,
        events: Vec<egui::Event>,
    ) -> std::collections::HashMap<String, Rect> {
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(width, 950.))),
                ..Default::default()
            },
            |ui| {
                ui.horizontal(|ui| safety_menu(ui, sessions, [Path::new(""); 2]));
            },
        );
        output.textures_delta.clear();
        output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((t.galley.job.text.clone(), Rect::from_min_size(t.pos, t.galley.size()))),
                _ => None,
            })
            .collect::<std::collections::HashMap<_, _>>()
    }

    #[test]
    fn paired_details_show_active_route_and_do_not_change_protection() {
        let ctx = egui::Context::default();
        let sessions = [target()];
        let device = &sessions[0];
        let info = serde_json::from_value(serde_json::json!({
            "product": "C64 Ultimate", "firmware_version": "1.2.1", "unique_id": "test-device-5412"
        })).unwrap();
        device.client.prepare_protection(Some("lan.test"), Some("ultimate"), 80, true,
            Some(&info), Some(&info)).unwrap();
        assert_eq!(connection_label(device).unwrap(), format!("Wi-Fi · {}", tr!("Как в режиме", "Follow mode")));
        request_device_details(&ctx, device);
        for width in [1100., 480.] {
            for _ in 0..3 {
                render(&ctx, &sessions, width, vec![]);
            }
            let view = render(&ctx, &sessions, width, vec![]);
            for label in [tr!("ID совпадает", "Device ID matches"), tr!("Активно", "Active"),
                tr!("Резерв", "Standby"), tr!("Недавние диски", "Recent mounts")] {
                assert!(view[label].right() <= width, "{label} exceeds window");
            }
            assert!(view.keys().any(|text| text.contains("…5412") && text.contains("1.2.1")));
        }
        assert!(!device.client.protected());
    }

    #[test]
    fn transfer_handoff_only_opens_details_for_the_original_session() {
        let ctx = egui::Context::default();
        let sessions = [target()];
        let view = |sessions: &[UltimateTarget]| {
            for _ in 0..3 {
                render(&ctx, sessions, 1100., vec![]);
            }
            render(&ctx, sessions, 1100., vec![])
        };
        let details = tr!("ID не проверен", "Device ID not checked");
        request_device_details(&ctx, &sessions[0]);
        assert!(view(&sessions).contains_key(details));
        let replacement = [target()];
        assert_eq!(replacement[0].site, sessions[0].site);
        assert!(!view(&replacement).contains_key(details));
        assert!(!view(&sessions).contains_key(details));
    }

    #[test]
    fn optional_inspectors_leave_protection_unchanged_and_fit_narrow_windows() {
        let ctx = egui::Context::default();
        let sessions = [target()];
        let frame = |width, events| render(&ctx, &sessions, width, events);
        let click = |width: f32, label: &str| {
            let _ = frame(width, vec![]);
            let pos = frame(width, vec![])[label].center();
            for pressed in [true, false] {
                frame(
                    width,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
            for _ in 0..3 {
                frame(width, vec![]);
            }
            frame(width, vec![])
        };
        let toggle = tr!("Разрешения", "Permissions");
        let action = tr!("Править образ на ПК", "Edit a local disk image");
        let details = tr!("ID не проверен", "Device ID not checked");
        let list = click(1100., tr!("Защита", "Safe Mode"));
        assert!(!list.contains_key(action));
        assert!(!list.contains_key(details));
        assert!(list.contains_key("Test Ultimate"));
        assert!(list.contains_key(tr!("Как в режиме", "Follow mode")));
        for mode in MODES {
            assert!(list.contains_key(hint(mode)));
        }
        let device = click(1100., "Test Ultimate");
        assert!(device[details].left() > device[hint(Mode::Normal)].right());
        assert!(!device.contains_key(action));
        let split = click(1100., toggle);
        assert!(!split.contains_key(details));
        assert!(split[action].left() > split[hint(Mode::Normal)].right());
        assert!(split[action].left() - split[toggle].right() < 55.);
        let hidden = click(1100., toggle);
        assert!(!hidden.contains_key(action));
        let narrow = click(480., toggle);
        assert!(narrow[action].top() > narrow[hint(Mode::ReadOnly)].bottom());
        assert!(narrow[action].right() < 480.);
        let narrow_device = click(480., "Test Ultimate");
        assert!(!narrow_device.contains_key(action));
        assert!(narrow_device[details].top() > narrow_device[hint(Mode::ReadOnly)].bottom());
        assert!(narrow_device[details].right() < 480.);
        assert!(!sessions[0].client.protected());
        assert_eq!(safety::mode(), Mode::Normal);
    }
}
