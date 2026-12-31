//! Give discovery its own dialog so the connection editor never clips the results.
use super::*;
use std::net::Ipv4Addr;
use std::time::Duration;

pub(super) enum Scan {
    Searching(Receiver<std::io::Result<Vec<DiscoveredDevice>>>),
    Results(Vec<DiscoveredDevice>),
    Failed(String),
}

struct Choice {
    ethernet: Option<Ipv4Addr>,
    wifi: Option<Ipv4Addr>,
    wifi_mac: Option<String>,
}

impl ConnectDialog {
    pub(super) fn begin_discovery(&mut self, ctx: &egui::Context) {
        self.error = None;
        self.note = None;
        let Some(port) = self
            .http_port
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|p| *p != 0)
        else {
            self.error = Some(tr!("Неверный HTTP-порт", "Invalid HTTP port").into());
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.discovery = Some(Scan::Searching(rx));
        std::thread::spawn(move || {
            let _ = tx.send(monkey_commander_infra::ultimate::discover_on_port(port));
        });
        ctx.request_repaint();
    }

    pub(super) fn show_discovery(&mut self, ctx: &egui::Context, esc: bool) {
        if esc {
            self.discovery = None;
            return;
        }
        let Some(scan) = &mut self.discovery else {
            return;
        };
        let mut fresh = false;
        if let Scan::Searching(rx) = scan {
            match rx.try_recv() {
                Ok(Ok(devices)) => {
                    *scan = Scan::Results(devices);
                    fresh = true;
                }
                Ok(Err(error)) => *scan = Scan::Failed(error.to_string()),
                Err(mpsc::TryRecvError::Disconnected) => {
                    *scan = Scan::Failed(tr!("Поиск прерван", "Discovery interrupted").into());
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100))
                }
            }
        }
        let width = (ctx.content_rect().width() - 72.).clamp(240., 760.);
        let height = (ctx.content_rect().height() - 190.).clamp(90., 440.);
        let mut chosen = None;
        let mut cancel = false;
        let mut again = false;
        dialog(ctx, "ultimate-scan", width, |ui| {
            dialog_header(
                ui,
                Glyph::Search,
                BLUE(),
                tr!("Найти Ultimate", "Find Ultimate devices"),
                Some(tr!(
                    "Проверьте ID и выберите устройство для подключения.",
                    "Check the device ID and choose a C64 to fill in the connection details."
                )),
            );
            egui::ScrollArea::vertical().id_salt("ultimate-scan-list")
                .auto_shrink([false, false]).max_height(height)
                .show(ui, |ui| {
                    if fresh { ui.scroll_to_cursor(Some(Align::Min)); }
                    match &*scan {
                        Scan::Searching(_) => {
                            ui.add_space((height * 0.5 - 32.).max(0.));
                            ui.vertical_centered(|ui| {
                                ui.add(egui::Spinner::new().size(26.));
                                ui.label(tr!("Поиск устройств…", "Looking for devices…"));
                            });
                        }
                        Scan::Failed(error) => {
                            ui.colored_label(RED, error);
                        }
                        Scan::Results(devices) if devices.is_empty() => {
                            ui.strong(tr!("Устройства не найдены", "No devices found"));
                            ui.label(tr!(
                                "Проверьте, что C64 включён, находится в этой сети и служба Ultimate Ident включена. Адрес можно ввести вручную.",
                                "Check that the C64 is on this network and Ultimate Ident Service is enabled. You can also enter the address manually."
                            ));
                        }
                        Scan::Results(devices) => {
                            for device in devices {
                                device_row(ui, device, &mut chosen);
                                ui.add_space(4.);
                            }
                        }
                    }
                });
            ui.separator();
            buttons_row(ui, |ui| {
                cancel = btn(ui, tr!("Отмена", "Cancel"), INPUT_BG(), TEXT()).clicked();
                if !matches!(scan, Scan::Searching(_)) {
                    again =
                        btn(ui, tr!("Повторить поиск", "Scan again"), INPUT_BG(), TEXT()).clicked();
                }
                if let Scan::Results(devices) = scan {
                    let count = devices.len();
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.colored_label(
                            TEXT_SOFT(),
                            trf!("Найдено устройств · {count}", "Devices found · {count}"),
                        );
                    });
                }
            });
        });
        if cancel {
            self.discovery = None;
        } else if again {
            self.begin_discovery(ctx);
        } else if let Some(choice) = chosen {
            self.apply_discovery(choice.ethernet, choice.wifi, choice.wifi_mac);
        }
    }
}

fn device_row(ui: &mut Ui, device: &DiscoveredDevice, chosen: &mut Option<Choice>) {
    egui::Frame::NONE
        .fill(INPUT_BG())
        .stroke(Stroke::new(1., BORDER()))
        .corner_radius(rad(9.))
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut title = device.product.clone();
            if !device.firmware.is_empty() && !title.contains(&device.firmware) {
                title.push_str(&format!(" · v{}", device.firmware));
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(title).font(semibold(15.)).color(TEXT()));
                if !device.id.is_empty() {
                    ui.label(
                        RichText::new(format!("ID {}", device.id))
                            .font(semibold(13.))
                            .color(BLUE()),
                    );
                }
            });
            if !device.hostname.is_empty() {
                ui.label(
                    RichText::new(&device.hostname)
                        .font(regular(13.))
                        .color(TEXT_SOFT()),
                );
            }
            if device.ethernet.is_some() || device.wifi.is_some() {
                let wide = ui.available_width() >= 500.;
                ui.horizontal_wrapped(|ui| {
                    for (label, address) in [("Ethernet", device.ethernet), ("Wi-Fi", device.wifi)]
                    {
                        ui.vertical(|ui| {
                            ui.set_width(if wide { 156. } else { 142. });
                            ui.spacing_mut().item_spacing.y = 2.;
                            ui.label(RichText::new(label).font(regular(12.5)).color(TEXT_SOFT()));
                            if let Some(ip) = address {
                                ui.label(
                                    RichText::new(ip.to_string())
                                        .font(semibold(14.))
                                        .color(TEXT()),
                                );
                            } else {
                                ui.colored_label(MUTED(), tr!("Не найден", "Not found"));
                            }
                        });
                    }
                    let mut choose = |ui: &mut Ui| {
                        if btn(
                            ui,
                            tr!("Выбрать устройство", "Use this device"),
                            BLUE(),
                            Color32::WHITE,
                        )
                        .clicked()
                        {
                            *chosen = Some(Choice {
                                ethernet: device.ethernet,
                                wifi: device.wifi,
                                wifi_mac: device.wifi_mac.clone(),
                            });
                        }
                    };
                    if wide {
                        ui.with_layout(Layout::right_to_left(Align::Center), &mut choose);
                    } else {
                        choose(ui);
                    }
                });
            }
            for &ip in &device.unclassified {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(ip.to_string());
                    ui.label(tr!("Укажите тип", "Choose interface"));
                    if btn(ui, "Ethernet", CARD(), TEXT()).clicked() {
                        *chosen = Some(Choice {
                            ethernet: Some(ip),
                            wifi: None,
                            wifi_mac: None,
                        });
                    }
                    if btn(ui, "Wi-Fi", CARD(), TEXT()).clicked() {
                        *chosen = Some(Choice {
                            ethernet: None,
                            wifi: Some(ip),
                            wifi_mac: None,
                        });
                    }
                });
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(
        ctx: &egui::Context,
        form: &mut ConnectDialog,
        frame: usize,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(1152., 720.));
        let input = egui::RawInput {
            time: Some(frame as f64 * 0.15),
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        let mut split = 0.34;
        let mut out = ctx.run_ui(input, |_| {
            assert!(matches!(
                form.show(ctx, false, false, &[], 0, |_| false, &mut split),
                Outcome::Open
            ));
        });
        out.textures_delta.clear();
        out
    }

    fn visible(out: &egui::FullOutput, label: &str) -> Vec<Rect> {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == label => {
                    let bounds = t.visual_bounding_rect();
                    s.clip_rect.contains_rect(bounds).then_some(bounds)
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn dedicated_scan_shows_three_complete_devices_and_selects_the_second() {
        let ctx = egui::Context::default();
        let mut form = ConnectDialog::new();
        form.set_ultimate();
        form.name = "Desk".into();
        let (tx, rx) = mpsc::channel();
        form.discovery = Some(Scan::Searching(rx));
        for i in 0..3 {
            let _ = render(&ctx, &mut form, i, vec![]);
        }
        let searching = render(&ctx, &mut form, 3, vec![]);
        assert_eq!(
            visible(&searching, tr!("Поиск устройств…", "Looking for devices…")).len(),
            1
        );
        assert!(visible(&searching, tr!("Подключить", "Connect")).is_empty());
        tx.send(Ok((1..=6)
            .map(|n| DiscoveredDevice {
                product: "C64 Ultimate".into(),
                id: format!("ABC00{n}"),
                hostname: format!("C64-Ultimate-{n}"),
                ethernet: Some(Ipv4Addr::new(192, 0, 2, n)),
                wifi: Some(Ipv4Addr::new(192, 0, 2, n + 10)),
                wifi_mac: Some(format!("02:00:00:00:00:{n:02}")),
                ..Default::default()
            })
            .collect()))
            .unwrap();
        for i in 4..8 {
            let _ = render(&ctx, &mut form, i, vec![]);
        }
        let out = render(&ctx, &mut form, 8, vec![]);
        let buttons = visible(&out, tr!("Выбрать устройство", "Use this device"));
        assert!(buttons.len() >= 3, "{buttons:?}");
        for label in [
            "C64-Ultimate-1",
            "192.0.2.1",
            "192.0.2.13",
            tr!("Повторить поиск", "Scan again"),
        ] {
            assert_eq!(visible(&out, label).len(), 1, "{label}");
        }
        let pos = buttons[1].center();
        for (i, pressed) in [true, false].into_iter().enumerate() {
            let _ = render(
                &ctx,
                &mut form,
                i + 9,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert!(form.discovery.is_none() && form.busy.is_none());
        assert_eq!(form.name, "Desk");
        assert_eq!(form.host, "192.0.2.2");
        assert_eq!(form.wifi, "192.0.2.12");
        assert_eq!(form.wake_mac, "02:00:00:00:00:02");
    }

    #[test]
    fn manual_interface_choices_and_retries_remain_available() {
        let ctx = egui::Context::default();
        let mut form = ConnectDialog::new();
        form.set_ultimate();
        form.discovery = Some(Scan::Results(vec![DiscoveredDevice {
            product: "Ultimate".into(),
            unclassified: vec![Ipv4Addr::new(192, 0, 2, 8)],
            ..Default::default()
        }]));
        for i in 0..3 {
            let _ = render(&ctx, &mut form, i, vec![]);
        }
        let out = render(&ctx, &mut form, 3, vec![]);
        for label in [
            "192.0.2.8",
            "Ethernet",
            "Wi-Fi",
            tr!("Укажите тип", "Choose interface"),
        ] {
            assert_eq!(visible(&out, label).len(), 1, "{label}");
        }
        for state in [Scan::Results(vec![]), Scan::Failed("Offline".into())] {
            form.discovery = Some(state);
            let out = render(&ctx, &mut form, 4, vec![]);
            assert_eq!(visible(&out, tr!("Повторить поиск", "Scan again")).len(), 1);
        }
    }

    #[test]
    fn escape_dismisses_only_the_scan_and_ignores_late_replies() {
        let mut form = ConnectDialog::new();
        form.set_ultimate();
        form.host = "example".into();
        let (tx, rx) = mpsc::channel();
        form.discovery = Some(Scan::Searching(rx));
        let mut split = 0.34;
        let ctx = egui::Context::default();
        assert!(matches!(
            form.show(&ctx, true, true, &[], 0, |_| false, &mut split),
            Outcome::Open
        ));
        assert!(tx.send(Ok(Vec::new())).is_err());
        assert!(form.discovery.is_none() && form.busy.is_none());
        assert_eq!(form.host, "example");
    }
}
