//! Performance controls use only options advertised by this Ultimate.
use super::*;
use monkey_commander_infra::ultimate::{Performance, PerformanceOption};

const WIDTH: f32 = 314.;

pub(super) fn summary(settings: &Performance) -> String {
    let speed = settings.speed.current.trim();
    match settings.control.current.as_str() {
        "Off" => tr!("ЦП 1× · Турбо выкл.", "CPU 1× · Turbo off").into(),
        "Manual" => trf!("ЦП {speed}× · Вручную", "CPU {speed}× · Manual"),
        mode => trf!("{mode} · Выбрано {speed}×", "{mode} · Configured {speed}×"),
    }
}

fn readout(ui: &mut Ui, settings: &Performance, speeds: &[u16]) {
    let mode = settings.control.current.as_str();
    let speed = if mode == "Off" {
        "1"
    } else {
        settings.speed.current.trim()
    };
    let (title, status) = match mode {
        "Off" => (
            tr!("Скорость ЦП", "CPU speed"),
            tr!("Турбо выкл.", "Turbo off"),
        ),
        "Manual" => (
            tr!("Скорость ЦП", "CPU speed"),
            tr!("Ручной режим", "Manual turbo"),
        ),
        _ => (
            tr!("Задано", "Configured speed"),
            tr!("Программное управление", "Software controlled"),
        ),
    };
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, rad(9.), INPUT_BG());
    let center = r.left_center() + vec2(32., 4.);
    // The dial follows the available speed steps, not a measured clock rate.
    let index = speeds
        .iter()
        .position(|s| Ok(*s) == speed.parse::<u16>())
        .unwrap_or(0);
    let fraction = index as f32 / speeds.len().saturating_sub(1).max(1) as f32;
    let dial = |t: f32, radius: f32| {
        let angle = std::f32::consts::PI * (0.8 + t * 1.4);
        center + vec2(angle.cos(), angle.sin()) * radius
    };
    for i in 0..=20 {
        let t = i as f32 / 20.;
        let color = if t <= fraction {
            BLUE()
        } else {
            TEXT_SOFT().gamma_multiply(0.45)
        };
        p.line_segment([dial(t, 15.), dial(t, 20.)], Stroke::new(2., color));
    }
    p.line_segment([center, dial(fraction, 13.)], Stroke::new(2.5, BLUE()));
    p.circle_filled(center, 3., BLUE());
    p.text(
        r.left_center() + vec2(63., -9.),
        Align2::LEFT_CENTER,
        title,
        semibold(14.),
        TEXT(),
    );
    p.text(
        r.left_center() + vec2(63., 9.),
        Align2::LEFT_CENTER,
        status,
        regular(12.),
        TEXT_SOFT(),
    );
    p.text(
        r.right_center() - vec2(12., 0.),
        Align2::RIGHT_CENTER,
        format!("{speed}×"),
        semibold(26.),
        BLUE(),
    );
    response.on_hover_text(summary(settings));
}

fn heading(ui: &mut Ui, title: &str) {
    ui.add_space(3.);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 19.), Sense::hover());
    let label = ui.painter().text(
        r.left_center(),
        Align2::LEFT_CENTER,
        title,
        semibold(13.),
        TEXT(),
    );
    ui.painter().hline(
        label.right() + 10. ..=r.right(),
        r.center().y,
        Stroke::new(1., BORDER()),
    );
}

fn choice(ui: &mut Ui, label: &str, columns: usize, active: bool) -> Response {
    let gap = ui.spacing().item_spacing.x;
    let width = (WIDTH + gap) / columns as f32 - gap;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 30.), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), active, label)
    });
    let highlight = response.hovered() || response.has_focus();
    let solid = active && columns == 4;
    let (bg, fg) = if solid {
        (BLUE(), crate::theme::on_accent(BLUE()))
    } else if active || highlight {
        (BLUE_SOFT(), BLUE())
    } else {
        (INPUT_BG(), TEXT())
    };
    let p = ui.painter();
    p.rect_filled(rect, rad(6.), bg);
    p.rect_stroke(
        rect,
        rad(6.),
        Stroke::new(
            1.,
            if active || highlight {
                BLUE()
            } else {
                BORDER()
            },
        ),
        egui::StrokeKind::Inside,
    );
    let font = semibold(if columns == 4 { 13.5 } else { 12. });
    let galley = egui::WidgetText::from(RichText::new(label).font(font).color(fg)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        width - 8.,
        egui::TextStyle::Body,
    );
    let elided = galley.elided;
    p.galley(rect.center() - galley.size() * 0.5, galley, fg);
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if elided {
        response.on_hover_text(label)
    } else {
        response
    }
}

fn toggle(
    ui: &mut Ui,
    title: &str,
    setting: Option<&PerformanceOption>,
    hint: &str,
) -> Option<bool> {
    let option = setting?;
    let enabled = option.current == "Enabled";
    let next = if enabled { "Disabled" } else { "Enabled" };
    let changeable = matches!(option.current.as_str(), "Enabled" | "Disabled")
        && option.values.iter().any(|v| v == next);
    ui.add_enabled_ui(changeable, |ui| {
        let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 27.), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), enabled, title)
        });
        let p = ui.painter();
        if response.hovered() || response.has_focus() {
            p.rect_filled(r, rad(5.), BLUE_SOFT());
        }
        p.text(
            r.left_center() + vec2(4., 0.),
            Align2::LEFT_CENTER,
            title,
            regular(13.),
            TEXT(),
        );
        let track = Rect::from_center_size(r.right_center() - vec2(20., 0.), vec2(32., 18.));
        p.rect_filled(track, 9., if enabled { BLUE() } else { BORDER() });
        let x = if enabled { 7. } else { -7. };
        p.circle_filled(
            track.center() + vec2(x, 0.),
            6.,
            if enabled {
                crate::theme::on_accent(BLUE())
            } else {
                TEXT_SOFT()
            },
        );
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(hint)
            .clicked()
            .then_some(!enabled)
    })
    .inner
}

fn controls(ui: &mut Ui, settings: &Performance) -> Option<PerformanceChange> {
    let mut change = None;
    let current = settings.control.current.as_str();
    let speeds: Vec<u16> = settings
        .speed
        .values
        .iter()
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    readout(ui, settings, &speeds);
    ui.add_space(2.);
    for row in speeds.chunks(4) {
        ui.horizontal(|ui| {
            for &speed in row {
                let active = match current {
                    "Off" => speed == 1,
                    "Manual" => settings.speed.current.trim().parse() == Ok(speed),
                    _ => false,
                };
                let required = if speed == 1 { "Off" } else { "Manual" };
                let supported = settings.control.values.iter().any(|v| v == required);
                if ui
                    .add_enabled_ui(supported, |ui| choice(ui, &format!("{speed}×"), 4, active))
                    .inner
                    .clicked()
                {
                    change = Some(PerformanceChange::Speed(speed));
                }
            }
        });
    }
    heading(ui, tr!("Управление турбо", "Turbo control"));
    for row in settings.control.values.chunks(2) {
        ui.horizontal(|ui| {
            for mode in row {
                if choice(ui, mode, 2, mode == current).clicked() && mode != current {
                    change = Some(PerformanceChange::Control(mode.clone()));
                }
            }
        });
    }
    ui.small(match current {
        "Off" | "Manual" => tr!(
            "1× отключает турбо, выше — ручной режим.",
            "1× turns turbo off. Higher speeds select Manual."
        ),
        _ => tr!(
            "Скорость задаёт программа через регистры.",
            "Software controls turbo through registers."
        ),
    });
    if settings.badlines.is_some() || settings.detect.is_some() {
        heading(ui, tr!("Совместимость", "Compatibility"));
    }
    if let Some(on) = toggle(
        ui,
        tr!("Тайминги Badline", "Badline timing"),
        settings.badlines.as_ref(),
        tr!(
            "Оставьте включённым для совместимости с видео.",
            "Keep enabled for C64 video timing compatibility."
        ),
    ) {
        change = Some(PerformanceChange::Badlines(on));
    }
    if let Some(on) = toggle(
        ui,
        tr!("Обнаружение SuperCPU ($D0BC)", "SuperCPU detection ($D0BC)"),
        settings.detect.as_ref(),
        tr!(
            "Регистр обнаружения режима SuperCPU.",
            "Expose the SuperCPU detection register to software."
        ),
    ) {
        change = Some(PerformanceChange::Detect(on));
    }
    ui.separator();
    if choice(
        ui,
        tr!("Настройки ЦП по умолчанию", "Restore CPU defaults"),
        1,
        false,
    )
    .clicked()
    {
        change = Some(PerformanceChange::Defaults);
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 17.), Sense::hover());
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        tr!(
            "Изменения не записываются во флеш-память.",
            "Changes apply immediately, without saving to flash."
        ),
        regular(11.),
        TEXT_SOFT(),
    );
    change
}

pub(super) fn menu(ui: &mut Ui, target: &UltimateTarget, ready: bool) -> Option<PaneCommand> {
    ui.set_width(WIDTH);
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
    ui.spacing_mut().button_padding = vec2(4., 4.);
    ui.spacing_mut().item_spacing = vec2(6., 5.);
    let id = ui.make_persistent_id(("performance", &target.site, target.http_port));
    let snapshot = menu_snapshot(ui, target, id, UltimateClient::performance);
    match snapshot.get() {
        None => {
            ui.spinner();
        }
        Some(Err(error)) => {
            ui.add(egui::Label::new(error).wrap());
        }
        Some(Ok(settings)) => {
            if let Some(change) = ui.add_enabled_ui(ready, |ui| controls(ui, settings)).inner {
                ui.data_mut(|d| d.remove::<(u64, MenuSnapshot<Performance>)>(id));
                return Some(PaneCommand::Performance(change));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_performance_panel_fits_the_machine_menu() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &Default::default());
        let option = |current: &str, values: &[&str]| PerformanceOption {
            current: current.into(),
            values: values.iter().map(|s| s.to_string()).collect(),
            default: None,
        };
        let settings = Performance {
            control: option(
                "Manual",
                &["Off", "Manual", "C64U Turbo Registers", "TurboEnable Bit"],
            ),
            speed: option(
                " 8",
                &[
                    " 1", " 2", " 3", " 4", " 6", " 8", "10", "12", "14", "16", "20", "24", "32",
                    "40", "48", "64",
                ],
            ),
            badlines: Some(option("Enabled", &["Enabled", "Disabled"])),
            detect: Some(option("Disabled", &["Enabled", "Disabled"])),
        };
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(WIDTH, 500.))),
                ..Default::default()
            },
            |ui| {
                menu_style(ui, WIDTH);
                ui.spacing_mut().item_spacing = vec2(6., 5.);
                controls(ui, &settings);
            },
        );
        out.textures_delta.clear();
        for shape in &out.shapes {
            if let egui::Shape::Text(t) = &shape.shape {
                assert!(
                    !t.galley.elided && shape.clip_rect.contains_rect(t.visual_bounding_rect()),
                    "clipped {} at {:?}",
                    t.galley.job.text,
                    t.visual_bounding_rect()
                );
            }
        }
    }
}
