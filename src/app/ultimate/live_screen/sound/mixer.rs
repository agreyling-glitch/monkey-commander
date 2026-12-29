//! Firmware-backed mixer channels. Only a completed edit reaches the Ultimate.
use super::*;
use monkey_commander_infra::ultimate::sound::{self, Changes, Preset, Setting, Settings};

type Control<'a> = (&'a String, &'a Setting);

fn control<'a>(settings: &'a Settings, kind: &str, source: &str) -> Option<Control<'a>> {
    settings.iter().find(|(key, _)| {
        key.split_once(' ')
            .is_some_and(|(k, s)| k == kind && s.eq_ignore_ascii_case(source))
    })
}

fn groups(settings: &Settings) -> (bool, bool) {
    let (main, other) = sound::SOURCES.split_at(5);
    let present = |group: &[&str]| {
        group.iter().any(|source| {
            control(settings, "Vol", source).is_some() || control(settings, "Pan", source).is_some()
        })
    };
    (present(main), present(other))
}

pub(super) fn switch(ui: &mut Ui, settings: &Settings, other: &mut bool) {
    if groups(settings) == (true, true) {
        let text = if *other {
            tr!("Основные каналы SID", "Master & SID channels")
        } else {
            tr!("Сэмплер, дисководы и лента", "Sampler, drives & tape")
        };
        let (icon, response) = ui.allocate_exact_size(vec2(13., 13.), Sense::click());
        icons::glyph(
            ui.painter(),
            icon,
            if *other {
                Glyph::ArrowLeft
            } else {
                Glyph::ChevronRight
            },
            BLUE(),
        );
        let link = ui.link(RichText::new(text).size(13.).color(BLUE()));
        if response.clicked() || link.clicked() {
            *other = !*other;
        }
    }
}

fn off(s: &str) -> bool {
    s.trim().eq_ignore_ascii_case("off")
}

// The firmware may list gain in descending order. Use numeric positions only
// to sort the stops, retaining every original string for the device request.
fn position(label: &str, pan: bool) -> Option<f32> {
    let label = label.trim().to_ascii_lowercase();
    if !pan {
        if off(&label) {
            return Some(f32::NEG_INFINITY);
        }
        return label
            .strip_suffix("db")?
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|n| n.is_finite());
    }
    if matches!(label.as_str(), "center" | "centre") {
        return Some(0.);
    }
    let (side, step) = label.split_once(' ')?;
    let step = step.trim().parse::<u16>().ok()? as f32;
    match side {
        "left" => Some(-step),
        "right" => Some(step),
        _ => None,
    }
}

fn stops(option: &Setting, pan: bool) -> Option<(usize, Vec<(f32, &str)>)> {
    let mut values = option
        .values
        .iter()
        .map(|s| Some((position(s, pan)?, s.as_str())))
        .collect::<Option<Vec<_>>>()?;
    values.sort_by(|a, b| a.0.total_cmp(&b.0));
    if values.len() < 2 || values.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return None;
    }
    let index = values
        .iter()
        .position(|(_, s)| s.trim() == option.current.trim())?;
    Some((index, values))
}

fn fader(ui: &mut Ui, item: Option<Control<'_>>, changes: &mut Changes) {
    let Some((key, option)) = item else {
        ui.weak("—");
        return;
    };
    let pan = key.starts_with("Pan ");
    let Some((current, values)) = stops(option, pan) else {
        choice(ui, key, option, changes);
        return;
    };

    // Keep the local preview between drag events. Never write each pointer
    // movement, or a readback could interrupt the drag on a slow connection.
    let id = ui.make_persistent_id(("mixer-drag", key, ui.ctx().viewport_id()));
    let mut index = ui
        .data_mut(|d| d.remove_temp::<usize>(id))
        .filter(|&n| n < values.len())
        .unwrap_or(current);
    let accent = if off(values[index].1) {
        SLATE()
    } else {
        BLUE()
    };
    let width = ui.available_width();
    let slider = ui
        .scope(|ui| {
            let style = ui.style_mut();
            style.spacing.slider_width = (width - 68.).max(35.);
            style.spacing.slider_rail_height = 4.;
            style.spacing.interact_size.y = 18.;
            style.visuals.widgets.inactive.bg_fill = FIELD_BORDER();
            style.visuals.widgets.inactive.fg_stroke = Stroke::new(2., accent);
            style.visuals.selection.bg_fill = accent;
            ui.add(
                egui::Slider::new(&mut index, 0..=values.len() - 1)
                    .show_value(false)
                    .trailing_fill(!pan)
                    .smart_aim(false),
            )
        })
        .inner;
    let value = values[index].1;
    if slider.dragged() {
        ui.data_mut(|d| d.insert_temp(id, index));
    } else if (slider.drag_stopped() || slider.changed()) && index != current {
        changes.insert(key.clone(), value.to_owned());
    }
    // Pan is bipolar. Mark the actual centre stop, even for asymmetric ranges.
    if pan && let Some(centre) = values.iter().position(|(n, _)| *n == 0.) {
        let r = slider.rect;
        let radius = r.height() / 2.5;
        let x = |n: usize| {
            r.left() + radius + (r.width() - 2. * radius) * n as f32 / (values.len() - 1) as f32
        };
        let y = r.center().y;
        if centre != index {
            ui.painter().line_segment(
                [pos2(x(centre), y), pos2(x(index), y)],
                Stroke::new(4., accent),
            );
            ui.painter()
                .vline(x(centre), y - 6. ..=y + 6., Stroke::new(1., TEXT_SOFT()));
        }
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.label(RichText::new(value.trim()).size(12.5));
    });
    slider.on_hover_text(format!("{key} · {}", value.trim()));
}

fn unmute<'a>(key: &str, option: &'a Setting, memory: &'a Changes) -> Option<&'a String> {
    memory
        .get(key)
        .into_iter()
        .chain(option.default.as_ref())
        .find(|s| !off(s) && option.values.contains(s))
        .or_else(|| option.values.iter().find(|s| s.trim() == "0 dB"))
        .or_else(|| option.values.iter().find(|s| !off(s)))
}

fn mute(ui: &mut Ui, item: Option<Control<'_>>, changes: &mut Changes, memory: &Changes) {
    let Some((key, option)) = item else {
        ui.weak("—");
        return;
    };
    let muted = off(&option.current);
    let Some(target) = option.values.iter().find(|s| off(s)).and_then(|silent| {
        if muted {
            unmute(key, option, memory)
        } else {
            Some(silent)
        }
    }) else {
        ui.weak("—");
        return;
    };

    let tip = if muted {
        tr!("Включить звук", "Unmute")
    } else {
        tr!("Без звука", "Mute")
    };
    let button = egui::Button::new("").min_size(vec2(34., 29.));
    let response = ui.add(if muted {
        button.fill(DANGER_SOFT())
    } else {
        button
    });
    let tip = format!("{tip} · {}", key.trim_start_matches("Vol "));
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), muted, &tip)
    });
    let rect = Rect::from_center_size(response.rect.center(), vec2(17., 17.));
    if muted {
        icons::glyph(ui.painter(), rect, Glyph::Mute, RED);
    } else {
        let p = |x, y| rect.min + vec2(x, y);
        let stroke = Stroke::new(1.4, TEXT());
        ui.painter().add(egui::Shape::closed_line(
            vec![
                p(1., 6.),
                p(4., 6.),
                p(8., 3.),
                p(8., 14.),
                p(4., 11.),
                p(1., 11.),
            ],
            stroke,
        ));
        for (x, h) in [(11., 2.5), (14., 5.)] {
            ui.painter().add(egui::Shape::line(
                vec![p(x, 8.5 - h), p(x + h * 0.34, 8.5), p(x, 8.5 + h)],
                stroke,
            ));
        }
    }
    if response.on_hover_text(tip).clicked() {
        changes.insert(key.clone(), target.clone());
    }
}

fn cell(ui: &mut Ui, width: f32, contents: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        vec2(width, 30.),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_width(width);
            contents(ui);
        },
    );
}

pub(super) fn controls(
    ui: &mut Ui,
    settings: &Settings,
    changes: &mut Changes,
    memory: &mut Changes,
    other: &mut bool,
) {
    ui.horizontal_wrapped(|ui| {
        let presets = [
            (Preset::Stereo, "Stereo SID"),
            (Preset::Mono, "Mono SID"),
            (Preset::Music, tr!("Только музыка", "Music only")),
            (Preset::Real, tr!("Только реальные SID", "Real SID only")),
            (Preset::Emulated, tr!("Только UltiSID", "UltiSID only")),
            (Preset::Defaults, tr!("По умолчанию", "Default")),
        ]
        .map(|(preset, label)| {
            let width = ui
                .painter()
                .layout_no_wrap(label.into(), regular(12.5), TEXT())
                .size()
                .x;
            (preset, label, width)
        });
        // Spread the buttons across the row when they fit. Longer translations
        // and smaller windows can wrap without shrinking the hit targets.
        let text_width: f32 = presets.iter().map(|(_, _, width)| width).sum();
        let gap = 6.;
        let count = presets.len() as f32;
        let extra = ((ui.available_width() - text_width - gap * (count - 1.)) / count).max(10.);
        ui.spacing_mut().button_padding.x = 4.;
        ui.spacing_mut().item_spacing.x = gap;
        for (preset, label, width) in presets {
            let action = sound::preset(settings, preset);
            let button = ui.add_enabled(
                action.is_ok(),
                egui::Button::new(RichText::new(label).font(regular(12.5)))
                    .min_size(vec2((width + extra).floor(), 32.))
                    .stroke(Stroke::new(1., FIELD_BORDER())),
            );
            match action {
                Ok(values) if button.clicked() => *changes = values,
                Err(error) => {
                    button.on_disabled_hover_text(error);
                }
                _ => {}
            }
        }
    });

    let (main, secondary) = groups(settings);
    *other = secondary && (*other || !main);
    let sources = if *other {
        &sound::SOURCES[5..]
    } else {
        &sound::SOURCES[..5]
    };
    let width = ui.available_width();
    let narrow = width < 440.;
    let gap = 9.;
    let name_width = (width * 0.20).clamp(105., 135.);
    let controls = width - name_width - 3. * gap - tr!(66., 42.);
    let volume = (controls * 0.55).floor();
    let pan = controls - volume;
    let gain_label = tr!("Громкость", "Volume");
    let pan_label = tr!("Панорама", "Pan");
    if !narrow {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (size, label) in [
                (name_width, tr!("Источник", "Source")),
                (volume, gain_label),
                (pan, pan_label),
            ] {
                cell(ui, size, |ui| {
                    ui.label(RichText::new(label).size(12.).color(TEXT_SOFT()));
                });
            }
            ui.label(
                RichText::new(tr!("Без звука", "Mute"))
                    .size(12.)
                    .color(TEXT_SOFT()),
            );
        });
    }
    let extra = if narrow || *other {
        0.
    } else {
        ((ui.ctx().content_rect().height() - 600.) / 5.).clamp(0., 9.)
    };
    for &name in sources {
        let gain = control(settings, "Vol", name);
        let balance = control(settings, "Pan", name);
        if gain.is_none() && balance.is_none() {
            continue;
        }
        ui.add_space(extra);
        let row = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            cell(
                ui,
                if narrow {
                    width - gap - 42.
                } else {
                    name_width
                },
                |ui| {
                    let (icon, color) = if name.starts_with("Socket") {
                        (Glyph::Microchip, PURPLE)
                    } else if name.starts_with("Drive") {
                        (Glyph::Drive, BLUE())
                    } else if name == "Master" {
                        (Glyph::Performance, BLUE())
                    } else {
                        (Glyph::Music, BLUE())
                    };
                    let (r, _) = ui.allocate_exact_size(vec2(15., 15.), Sense::hover());
                    icons::glyph(ui.painter(), r, icon, color);
                    ui.label(RichText::new(name).font(semibold(12.5)));
                },
            );
            if !narrow {
                cell(ui, volume, |ui| fader(ui, gain, changes));
                cell(ui, pan, |ui| fader(ui, balance, changes));
            }
            mute(ui, gain, changes, memory);
        });
        ui.painter().hline(
            row.response.rect.x_range(),
            row.response.rect.top() - (ui.spacing().item_spacing.y + extra) * 0.5,
            Stroke::new(1., BORDER()),
        );
        if narrow {
            for (item, label) in [(gain, gain_label), (balance, pan_label)] {
                if item.is_some() {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            vec2(80., 24.),
                            egui::Label::new(RichText::new(label).size(12.)),
                        );
                        cell(ui, ui.available_width(), |ui| fader(ui, item, changes));
                    });
                }
            }
        }
    }
    // Preserve levels for mute actions, presets and moving a fader to OFF.
    for (key, value) in changes.iter() {
        if off(value)
            && let Some(option) = settings.get(key)
            && !off(&option.current)
        {
            memory.insert(key.clone(), option.current.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixer_drag_previews_locally_and_only_writes_once_on_release() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &Default::default());
        let key = "Vol UltiSid 1".to_owned();
        let option = Setting {
            current: "OFF".into(),
            values: [" 0 dB", "-6 dB", "OFF"].map(String::from).to_vec(),
            default: None,
        };
        let frame = |events| {
            let mut changes = Changes::new();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    cell(ui, 260., |ui| {
                        fader(ui, Some((&key, &option)), &mut changes)
                    });
                },
            );
            out.textures_delta.clear();
            let track = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.rect.width() > 90. && r.rect.height() == 4. => {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .unwrap();
            (track, changes)
        };
        let track = frame(vec![]).0;
        let from = track.center();
        let to = track.right_center() - vec2(1., 0.);
        let pointer = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        assert!(
            frame(vec![egui::Event::PointerMoved(from), pointer(from, true)])
                .1
                .is_empty()
        );
        assert!(frame(vec![egui::Event::PointerMoved(to)]).1.is_empty());
        assert_eq!(frame(vec![pointer(to, false)]).1[&key], " 0 dB");
        assert!(frame(vec![]).1.is_empty());
    }

    #[test]
    fn faders_sort_exact_labels_and_keep_unknown_choices_editable() {
        let mut option = Setting {
            current: "0 dB".into(),
            values: ["+3 dB", " 0 dB", "-12 dB", "OFF", "-3 dB"]
                .map(String::from)
                .to_vec(),
            default: None,
        };
        let (index, gain) = stops(&option, false).unwrap();
        assert_eq!(gain[index].1, " 0 dB");
        assert_eq!(
            gain.iter().map(|v| v.1).collect::<Vec<_>>(),
            ["OFF", "-12 dB", "-3 dB", " 0 dB", "+3 dB"]
        );
        option.current = "Center".into();
        option.values = ["Right 5", "Left 3", "Center", "Left 5"]
            .map(String::from)
            .to_vec();
        let (index, pan) = stops(&option, true).unwrap();
        assert_eq!(index, 2);
        assert_eq!(pan[0].1, "Left 5");
        option.values.push("Unknown".into());
        assert!(stops(&option, true).is_none());
    }

    #[test]
    fn unmute_remembers_the_last_level_and_rejects_stale_values() {
        let option = Setting {
            current: "OFF".into(),
            values: ["OFF", "-3 dB", " 0 dB"].map(String::from).to_vec(),
            default: Some("OFF".into()),
        };
        let mut memory = Changes::from([("Vol Drive 1".into(), "-3 dB".into())]);
        assert_eq!(unmute("Vol Drive 1", &option, &memory).unwrap(), "-3 dB");
        memory.insert("Vol Drive 1".into(), "-6 dB".into());
        assert_eq!(unmute("Vol Drive 1", &option, &memory).unwrap(), " 0 dB");
    }
}
