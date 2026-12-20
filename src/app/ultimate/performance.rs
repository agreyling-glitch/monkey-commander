//! Performance controls use only options advertised by this Ultimate.
use super::*;
use monkey_commander_infra::ultimate::{Performance, PerformanceOption};

pub(super) fn summary(settings: &Performance) -> String {
    let speed = settings.speed.current.trim();
    match settings.control.current.as_str() {
        "Off" => tr!("ЦП 1× · Турбо выкл.", "CPU 1× · Turbo off").into(),
        "Manual" => trf!("ЦП {speed}× · Вручную", "CPU {speed}× · Manual"),
        mode => trf!("{mode} · Выбрано {speed}×", "{mode} · Configured {speed}×"),
    }
}

fn choice(ui: &mut Ui, label: &str, width: f32, active: bool) -> Response {
    let color = if active {
        crate::theme::on_accent(BLUE())
    } else {
        TEXT()
    };
    ui.add(
        egui::Button::new(RichText::new(label).font(semibold(13.)).color(color))
            .fill(if active { BLUE() } else { INPUT_BG() })
            .stroke(Stroke::new(1., if active { BLUE() } else { BORDER() }))
            .min_size(vec2(width, 28.))
            .corner_radius(rad(5.)),
    )
}

fn toggle(
    ui: &mut Ui,
    title: &str,
    setting: Option<&PerformanceOption>,
    hint: &str,
) -> Option<bool> {
    let option = setting?;
    let mut enabled = option.current == "Enabled";
    let next = if enabled { "Disabled" } else { "Enabled" };
    let changeable = matches!(option.current.as_str(), "Enabled" | "Disabled")
        && option.values.iter().any(|v| v == next);
    ui.add_enabled(changeable, egui::Checkbox::new(&mut enabled, title))
        .on_hover_text(hint)
        .changed()
        .then_some(enabled)
}

fn controls(ui: &mut Ui, settings: &Performance) -> Option<PerformanceChange> {
    let mut change = None;
    let current = settings.control.current.as_str();
    menubar::group_heading(ui, tr!("Скорость ЦП", "CPU speed"));
    ui.label(
        RichText::new(summary(settings))
            .font(semibold(15.))
            .color(TEXT()),
    );
    ui.small(tr!(
        "Выбор скорости включает ручной режим. 1× отключает турбо.",
        "Choose a speed for manual control. 1× turns turbo off."
    ));
    let speeds: Vec<u16> = settings
        .speed
        .values
        .iter()
        .filter_map(|v| v.trim().parse().ok())
        .collect();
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
                    .add_enabled_ui(supported, |ui| {
                        choice(ui, &format!("{speed}×"), 74., active)
                    })
                    .inner
                    .clicked()
                {
                    change = Some(PerformanceChange::Speed(speed));
                }
            }
        });
    }
    context_group(ui, tr!("Управление турбо", "Turbo control"));
    for row in settings.control.values.chunks(2) {
        ui.horizontal(|ui| {
            for mode in row {
                if choice(ui, mode, 154., mode == current).clicked() && mode != current {
                    change = Some(PerformanceChange::Control(mode.clone()));
                }
            }
        });
    }
    ui.small(tr!(
        "В режимах регистров программа может менять скорость.",
        "Register modes let software control turbo."
    ));
    context_group(ui, tr!("Совместимость", "Compatibility"));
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
        314.,
        false,
    )
    .clicked()
    {
        change = Some(PerformanceChange::Defaults);
    }
    ui.small(tr!(
        "Изменения не записываются во флеш-память.",
        "Applies immediately without saving to flash."
    ));
    change
}

pub(super) fn menu(ui: &mut Ui, target: &UltimateTarget, ready: bool) -> Option<PaneCommand> {
    ui.set_width(314.);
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
