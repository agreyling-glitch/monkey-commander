//! Device-reported UltiSID settings, SID routing and read-only socket information.
use super::*;
use std::collections::BTreeMap;

type Sections = BTreeMap<Section, Settings>;
type Edit = Option<(Section, Changes)>;

const ADDRESSES: [&str; 4] = [
    "UltiSID 1 Address",
    "UltiSID 2 Address",
    "SID Socket 1 Address",
    "SID Socket 2 Address",
];
const DETECTED: [&str; 2] = ["SID Detected Socket 1", "SID Detected Socket 2"];

fn caption(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(semibold(12.)).color(TEXT_SOFT()));
}

fn field(ui: &mut Ui, label: &str) {
    ui.horizontal(|ui| {
        ui.add(egui::Label::new(label).wrap());
    });
}

// Keep the two chip columns side by side even at narrow Live View widths.
fn pair(ui: &mut Ui, label: &str, mut cell: impl FnMut(&mut Ui, usize)) {
    ui.separator();
    if ui.available_width() < 450. {
        ui.label(label);
        ui.columns_const(|[a, b]| {
            cell(a, 0);
            cell(b, 1);
        });
    } else {
        ui.columns_const(|[name, a, b]| {
            field(name, label);
            cell(a, 0);
            cell(b, 1);
        });
    }
}

/// The two address links navigate to Routing without writing anything.
pub(super) fn filters(ui: &mut Ui, settings: &Sections, changes: &mut Edit) -> bool {
    let Some(filters) = settings.get(&Section::UltiSid) else {
        return false;
    };
    let mut edit = Changes::new();
    let narrow = ui.available_width() < 450.;
    ui.columns(if narrow { 2 } else { 3 }, |cols| {
        if !narrow {
            caption(&mut cols[0], tr!("Эмуляция", "Emulation"));
        }
        let offset = usize::from(!narrow);
        caption(&mut cols[offset], "UltiSID 1");
        caption(&mut cols[offset + 1], "UltiSID 2");
    });
    let labels = [
        tr!("Кривая фильтра", "Filter curve"),
        tr!("Резонанс", "Resonance"),
        tr!("Комбинированные волны", "Combined waveforms"),
        tr!("Уровень сэмплов", "Digital sample level"),
    ];
    for (name, label) in sound::FILTERS.into_iter().zip(labels) {
        let keys = [format!("UltiSID 1 {name}"), format!("UltiSID 2 {name}")];
        if keys.iter().any(|key| filters.contains_key(key)) {
            pair(ui, label, |ui, i| {
                if let Some(option) = filters.get(&keys[i]) {
                    choice(ui, &keys[i], option, &mut edit);
                } else {
                    ui.weak("—");
                }
            });
        }
    }
    if !edit.is_empty() {
        *changes = Some((Section::UltiSid, edit));
    }
    let mut go_to_routing = false;
    if let Some(addresses) = settings.get(&Section::Address)
        && ADDRESSES[..2]
            .iter()
            .any(|key| addresses.contains_key(*key))
    {
        pair(ui, tr!("Адрес SID", "SID address"), |ui, i| {
            if let Some(setting) = addresses.get(ADDRESSES[i]) {
                go_to_routing |= ui
                    .link(format!("{}  ›", setting.current.trim()))
                    .on_hover_text(tr!("Изменить адрес SID", "Edit SID address"))
                    .clicked();
            } else {
                ui.weak("—");
            }
        });
    }
    go_to_routing
}

// Only offer a checkbox for an actual two-state option. Preserve the exact
// firmware spelling and spacing of the value sent when switching it.
fn auto_switch(setting: &Setting) -> Option<(bool, &str)> {
    let state = |value: &str| match value.trim() {
        s if s.eq_ignore_ascii_case("enabled") => Some(true),
        s if s.eq_ignore_ascii_case("disabled") => Some(false),
        _ => None,
    };
    let [a, b] = setting.values.as_slice() else {
        return None;
    };
    let current = state(&setting.current)?;
    match (state(a)? == current, state(b)? == current) {
        (true, false) => Some((current, b)),
        (false, true) => Some((current, a)),
        _ => None,
    }
}

fn automatic(ui: &mut Ui, setting: &Setting, changes: &mut Edit) {
    let mut edit = Changes::new();
    let label = tr!("Автонастройка SID", "Automatic SID configuration");
    if let Some((mut enabled, next)) = auto_switch(setting) {
        if ui
            .checkbox(&mut enabled, RichText::new(label).strong())
            .changed()
        {
            edit.insert(AUTO.into(), next.into());
        }
    } else {
        ui.columns_const(|[name, control]| {
            field(name, label);
            choice(control, AUTO, setting, &mut edit);
        });
    }
    let hint = if setting.current.trim().eq_ignore_ascii_case("disabled") {
        tr!(
            "Плеер сохраняет ручные настройки SID.",
            "The player keeps your manual SID settings."
        )
    } else {
        tr!(
            "Плеер может выбирать чипы, адреса и панораму для каждой мелодии.",
            "The player can choose chips, addresses and pan for each tune."
        )
    };
    ui.label(RichText::new(hint).font(regular(13.)).color(TEXT_SOFT()));
    if !edit.is_empty() {
        *changes = Some((Section::Auto, edit));
    }
}

fn sources(ui: &mut Ui, addresses: &Settings, sockets: &Settings, edit: &mut Changes) {
    let names = [
        "UltiSID 1",
        "UltiSID 2",
        tr!("Разъём 1", "Socket 1"),
        tr!("Разъём 2", "Socket 2"),
    ];
    let detected = DETECTED.map(|key| sockets.get(key).map(|v| v.current.trim()));
    let narrow = ui.available_width() < 430.;
    let mut header = true;
    for (i, key) in ADDRESSES.into_iter().enumerate() {
        let address = addresses.get(key);
        let physical = i >= 2;
        let chip = if physical { detected[i - 2] } else { None };
        if address.is_none() && chip.is_none() {
            continue;
        }
        if header {
            ui.add_space(4.);
            ui.columns(if narrow { 2 } else { 3 }, |cols| {
                caption(&mut cols[0], tr!("Источник", "Source"));
                caption(&mut cols[1], tr!("Адрес", "Base address"));
                if !narrow {
                    caption(&mut cols[2], tr!("Чип · только чтение", "Chip · read only"));
                }
            });
            header = false;
        }
        ui.separator();
        ui.columns(if narrow { 2 } else { 3 }, |cols| {
            cols[0].horizontal(|ui| {
                let (icon, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
                let glyph = if physical {
                    Glyph::Microchip
                } else {
                    Glyph::Performance
                };
                icons::glyph(ui.painter(), icon, glyph, BLUE());
                ui.label(RichText::new(names[i]).font(semibold(13.)));
            });
            if let Some(option) = address {
                choice(&mut cols[1], key, option, edit);
            } else {
                cols[1].weak("—");
            }
            let value = if physical {
                chip.unwrap_or("—")
            } else {
                tr!("Эмуляция", "Emulated")
            };
            if narrow {
                cols[0].label(RichText::new(value).font(regular(12.)).color(TEXT_SOFT()));
            } else {
                field(&mut cols[2], value);
            }
        });
    }
}

fn split_options(ui: &mut Ui, addresses: &Settings, edit: &mut Changes, advanced: &mut bool) {
    let controls = [
        (
            "UltiSID Range Split",
            tr!("Разделение UltiSID", "UltiSID split"),
        ),
        (
            "Ext DualSID Range Split",
            tr!("Разделение DualSID", "External DualSID split"),
        ),
        (
            "Auto Address Mirroring",
            tr!("Автоотражение адресов", "Auto address mirroring"),
        ),
    ];
    if !controls.iter().any(|(key, _)| addresses.contains_key(*key)) {
        return;
    }
    ui.separator();
    ui.horizontal(|ui| {
        let (rect, response) = ui.allocate_exact_size(vec2(14., 14.), Sense::click());
        let glyph = if *advanced {
            Glyph::ChevronDown
        } else {
            Glyph::ChevronRight
        };
        icons::glyph(ui.painter(), rect, glyph, BLUE());
        let link = ui.link(tr!(
            "Разделение и отражение адресов",
            "Split & mirror settings"
        ));
        if response.clicked() || link.clicked() {
            *advanced = !*advanced;
        }
    });
    if *advanced {
        for (key, label) in controls {
            if let Some(option) = addresses.get(key) {
                ui.columns_const(|[name, control]| {
                    field(name, label);
                    choice(control, key, option, edit);
                });
            }
        }
    }
}

pub(super) fn routing(ui: &mut Ui, settings: &Sections, changes: &mut Edit, advanced: &mut bool) {
    if let Some(setting) = settings.get(&Section::Auto).and_then(|s| s.get(AUTO)) {
        automatic(ui, setting, changes);
    }
    let empty = Settings::new();
    let addresses = settings.get(&Section::Address).unwrap_or(&empty);
    let sockets = settings.get(&Section::Sockets).unwrap_or(&empty);
    let mut edit = Changes::new();
    sources(ui, addresses, sockets, &mut edit);
    split_options(ui, addresses, &mut edit, advanced);
    if !edit.is_empty() {
        *changes = Some((Section::Address, edit));
    }
    // Firmware may add socket diagnostics. Show every remaining field verbatim,
    // even if the device reports editable values for it.
    let details = sockets
        .iter()
        .filter(|(key, _)| !DETECTED.contains(&key.as_str()));
    if details.clone().next().is_some() {
        ui.collapsing(
            tr!("Разъёмы · только чтение", "Socket details · read only"),
            |ui| {
                for (key, value) in details {
                    ui.columns_const(|[name, info]| {
                        name.label(key);
                        info.label(value.current.trim());
                    });
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_toggle_preserves_exact_firmware_choices_and_falls_back_for_other_modes() {
        let mut setting = Setting {
            current: "Enabled".into(),
            values: vec![" Disabled".into(), "ENABLED".into()],
            default: None,
        };
        assert_eq!(auto_switch(&setting), Some((true, " Disabled")));
        setting.current = "disabled".into();
        assert_eq!(auto_switch(&setting), Some((false, "ENABLED")));
        setting.values.push("Other".into());
        assert_eq!(auto_switch(&setting), None);
        setting.values.clear();
        assert_eq!(auto_switch(&setting), None);
    }
}
