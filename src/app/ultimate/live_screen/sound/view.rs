use super::*;

impl Panel {
    pub(in super::super) fn show(
        &mut self,
        ctx: &egui::Context,
        target: &UltimateTarget,
        levels: [f32; 2],
        ready: bool,
    ) {
        self.poll();
        let Some(mut tab) = self.tab else { return };
        let size = ctx.content_rect().size();
        let width = (size.x - 50.).clamp(220., 666.);
        let small = size.y < 470. || width < 440.;
        let pad = if small { 9 } else { 16 };
        let busy = self.pending.is_some();
        let writing = self.pending.as_ref().is_some_and(|p| !p.reading);
        let mut close = false;
        let mut request = None;
        let name = if target.name.trim().is_empty() {
            &target.site.host
        } else {
            &target.name
        };
        let frame = egui::Frame::NONE
            .fill(CARD())
            .corner_radius(rad_u8(12))
            .stroke(Stroke::new(1., FIELD_BORDER()));
        let modal = egui::Modal::new(Id::unique(("ultimate-audio-panel", ctx.viewport_id())))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(width + 2. * f32::from(pad));
                ui.spacing_mut().item_spacing.y = 0.;
                let mut content = |ui: &mut Ui| {
                    header(ui, name, levels, pad, ready && !self.settings.is_empty());
                    ui.add_enabled_ui(!self.confirming && !writing, |ui| {
                        tabs(ui, &mut tab, &target.client);
                    });
                    let scroll_id = ("audio-settings", tab, self.other_sources);
                    let mut body = |ui: &mut Ui| {
                        ui.spacing_mut().item_spacing = vec2(8., 6.);
                        ui.spacing_mut().button_padding = vec2(9., 5.);
                        ui.spacing_mut().interact_size.y = 28.;
                        ui.set_width(ui.available_width());
                        self.content(
                            ui,
                            &mut tab,
                            &mut request,
                            ready && !busy && !self.confirming,
                        );
                    };
                    egui::Frame::NONE
                        .inner_margin(Margin::symmetric(pad, 12))
                        .show(ui, |ui| {
                            if small {
                                body(ui);
                            } else {
                                egui::ScrollArea::vertical()
                                    .id_salt(scroll_id)
                                    .auto_shrink([false, false])
                                    .max_height((size.y - 286.).min(362.))
                                    .show(ui, body);
                            }
                        });
                    egui::Frame::NONE
                        .fill(NAV_BG())
                        .corner_radius(bottom_corners())
                        .inner_margin(Margin::symmetric(pad, 10))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = vec2(8., 7.);
                            ui.spacing_mut().button_padding = vec2(10., 6.);
                            ui.set_width(ui.available_width());
                            ui.push_id(("audio-actions", self.confirming), |ui| {
                                if self.confirming {
                                    self.confirm(ui, ready, &mut request);
                                } else {
                                    close = self.footer(ui, ready, &mut request);
                                }
                            });
                        });
                };
                // A short viewport scrolls as one unit so every action remains reachable.
                if small {
                    egui::ScrollArea::vertical()
                        .max_height((size.y - 24.).max(75.))
                        .show(ui, content);
                } else {
                    content(ui);
                }
            });
        ctx.request_repaint_after(Duration::from_millis(40));
        if !writing && (close || modal.should_close()) {
            if self.confirming {
                self.confirming = false;
            } else {
                self.tab = None;
                self.pending = None;
                return;
            }
        } else if ready && let Some(request) = request {
            self.request(ctx, &target.client, request);
        }
        self.tab = Some(tab);
    }

    fn content(
        &mut self,
        ui: &mut Ui,
        tab: &mut Tab,
        request: &mut Option<Request>,
        enabled: bool,
    ) {
        for section in tab.sections() {
            if let Some(err) = self.errors.get(section) {
                let title = match section {
                    Section::Auto => tr!("Автонастройка SID", "Auto SID"),
                    Section::Mixer => tr!("Микшер", "Mixer"),
                    Section::UltiSid => "UltiSID",
                    Section::Address => tr!("Адреса SID", "SID addressing"),
                    Section::Sockets => tr!("Разъёмы", "Sockets"),
                };
                ui.colored_label(RED, format!("{title} · {err}"));
            }
        }
        if let Some(err) = &self.error {
            ui.colored_label(RED, err);
        }
        let mut edit = None;
        let mut go_to_routing = false;
        ui.add_enabled_ui(enabled, |ui| {
            match tab {
                Tab::Mixer => {
                    if let Some(settings) = self.settings.get(&Section::Mixer) {
                        let mut changes = Changes::new();
                        mixer::controls(
                            ui,
                            settings,
                            &mut changes,
                            &mut self.unmute,
                            &mut self.other_sources,
                        );
                        if !changes.is_empty() {
                            edit = Some((Section::Mixer, changes));
                        }
                    }
                }
                Tab::UltiSid => go_to_routing = routing::filters(ui, &self.settings, &mut edit),
                Tab::Routing => {
                    routing::routing(ui, &self.settings, &mut edit, &mut self.advanced);
                    return;
                }
            }
            let auto = self.settings.get(&Section::Auto).and_then(|s| s.get(AUTO));
            ui.horizontal_wrapped(|ui| {
                if *tab == Tab::Mixer
                    && let Some(settings) = self.settings.get(&Section::Mixer)
                {
                    mixer::switch(ui, settings, &mut self.other_sources);
                }
                if let Some(mode) = auto {
                    let text = match mode.current.trim() {
                        s if s.eq_ignore_ascii_case("enabled") => {
                            tr!("Авто SID вкл.", "Auto SID on").to_owned()
                        }
                        s if s.eq_ignore_ascii_case("disabled") => {
                            tr!("Авто SID выкл.", "Auto SID off").to_owned()
                        }
                        s => format!("Auto SID · {s}"),
                    };
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        glyph(ui, Glyph::ChevronRight, BLUE(), 13.);
                        go_to_routing |= ui.link(text).clicked();
                    });
                }
            });
            if auto.is_some_and(|s| s.current.trim().eq_ignore_ascii_case("enabled")) {
                ui.label(
                    RichText::new(tr!(
                        "Плеер SID может менять чипы, адреса и панораму.",
                        "The SID player can override chip selection, addresses and pan."
                    ))
                    .font(regular(13.))
                    .color(TEXT_SOFT()),
                );
            }
        });
        if let Some((section, changes)) = edit {
            *request = Some(Request::Edit(section, changes));
        } else if go_to_routing {
            *tab = Tab::Routing;
        }
    }

    fn footer(&mut self, ui: &mut Ui, ready: bool, request: &mut Option<Request>) -> bool {
        let mut close = false;
        let busy = self.pending.is_some();
        ui.horizontal(|ui| {
            let message = if let Some(task) = &self.pending {
                ui.add(egui::Spinner::new().size(15.));
                if task.reading {
                    tr!("Чтение настроек…", "Reading settings…")
                } else {
                    tr!("Сохранение настроек…", "Updating settings…")
                }
            } else if self.saved {
                glyph(ui, Glyph::Check, GREEN, 16.);
                tr!("Настройки записаны.", "Configuration saved.")
            } else {
                glyph(ui, Glyph::Info, BLUE(), 16.);
                tr!(
                    "Изменения сразу влияют на звук C64 и записи.",
                    "Changes apply immediately on the C64 and affect recordings."
                )
            };
            ui.add(
                egui::Label::new(RichText::new(message).font(regular(13.)).color(TEXT_SOFT()))
                    .wrap(),
            );
        });
        let mut save = |ui: &mut Ui| {
            ui.add_enabled_ui(ready && !busy, |ui| {
                glyph(ui, Glyph::Drive, PURPLE, 16.);
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(tr!(
                                "Записать все настройки во флеш-память…",
                                "Save all settings to flash…"
                            ))
                            .font(regular(13.)),
                        )
                        .frame(false),
                    )
                    .clicked()
                {
                    self.confirming = true;
                }
            });
        };
        let narrow = ui.available_width() < 510.;
        if narrow {
            ui.horizontal(&mut save);
        }
        ui.horizontal(|ui| {
            if !narrow {
                save(ui);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = ui
                    .add_enabled(
                        self.pending.as_ref().is_none_or(|p| p.reading),
                        egui::Button::new(
                            RichText::new(tr!("Закрыть", "Close"))
                                .color(BLUE())
                                .strong(),
                        )
                        .fill(BLUE_SOFT())
                        .stroke(Stroke::new(1., mix(BLUE(), CARD(), 0.5)))
                        .min_size(vec2(75., 30.)),
                    )
                    .clicked();
                if ui
                    .add_enabled(
                        ready && !busy,
                        egui::Button::new(tr!("Обновить", "Refresh")).frame(false),
                    )
                    .clicked()
                {
                    *request = Some(Request::Read);
                }
                glyph(ui, Glyph::Refresh, TEXT_SOFT(), 15.);
            });
        });
        close
    }

    fn confirm(&mut self, ui: &mut Ui, ready: bool, request: &mut Option<Request>) {
        ui.strong(tr!(
            "Записать все настройки Ultimate во флеш-память?",
            "Save all Ultimate settings to flash?"
        ));
        ui.label(tr!(
            "Будет сохранена вся конфигурация C64, включая изменения, не связанные со звуком.",
            "This saves the entire C64 configuration, including changes outside Audio."
        ));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr!("Отмена", "Cancel")).clicked() {
                self.confirming = false;
            }
            if ui
                .add_enabled(
                    ready,
                    egui::Button::new(tr!("Записать все настройки", "Save all settings to flash"))
                        .fill(BLUE_SOFT()),
                )
                .clicked()
            {
                self.confirming = false;
                *request = Some(Request::SaveAll);
            }
        });
    }
}

fn glyph(ui: &mut Ui, icon: Glyph, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    icons::glyph(ui.painter(), rect, icon, color);
}

fn bottom_corners() -> CornerRadius {
    CornerRadius {
        sw: rad_u8(12),
        se: rad_u8(12),
        ..Default::default()
    }
}

fn header(ui: &mut Ui, name: &str, levels: [f32; 2], pad: i8, connected: bool) {
    let narrow = ui.available_width() < 475.;
    egui::Frame::NONE
        .fill(NAV_BG())
        .corner_radius(CornerRadius {
            nw: rad_u8(12),
            ne: rad_u8(12),
            ..Default::default()
        })
        .inner_margin(Margin::symmetric(pad, 10))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                glyph(ui, Glyph::Microchip, BLUE(), 21.);
                ui.label(
                    RichText::new(tr!("Настройки звука и SID", "Audio & SID settings"))
                        .font(semibold(17.)),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = ui
                        .add(egui::Label::new(RichText::new(name).font(semibold(13.))).truncate())
                        .on_hover_text(name);
                    if connected && ui.available_width() >= 8. {
                        ui.painter().circle_filled(
                            label.rect.left_center() - vec2(10., 0.),
                            4.,
                            GREEN,
                        );
                    }
                });
            });
        });
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(pad, 9))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if !narrow {
                    ui.vertical(|ui| {
                        ui.set_width(140.);
                        ui.label(
                            RichText::new(tr!("Микс Ultimate", "Ultimate mix")).font(semibold(13.)),
                        );
                        ui.label(
                            RichText::new(tr!("До настроек ПК", "Before PC playback"))
                                .font(regular(12.))
                                .color(TEXT_SOFT()),
                        );
                    });
                }
                ui.vertical(|ui| {
                    for (channel, level) in ["L", "R"].into_iter().zip(levels) {
                        meter(ui, channel, level);
                    }
                });
            });
        });
}

fn meter(ui: &mut Ui, channel: &str, level: f32) {
    let db = (20. * level.max(0.001).log10()).min(0.);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.), Sense::hover());
    let p = ui.painter();
    p.text(
        r.left_center(),
        Align2::LEFT_CENTER,
        channel,
        mono(12.),
        TEXT(),
    );
    let reading = if db <= -60. {
        "−∞ dB".to_owned()
    } else {
        format!("{db:.1} dB")
    };
    p.text(
        r.right_center(),
        Align2::RIGHT_CENTER,
        reading,
        mono(12.),
        TEXT(),
    );
    let span = (r.width() - 86.).max(7.);
    let segments = (span / 7.).floor() as usize;
    let step = span / segments as f32;
    for i in 0..segments {
        let start = i as f32 * 60. / segments as f32 - 60.;
        let color = if start >= db {
            TRACK()
        } else if start < -12. {
            GREEN
        } else if start < -3. {
            YELLOW
        } else {
            RED
        };
        let origin = r.left_center() + vec2(16. + i as f32 * step, -4.);
        p.rect_filled(Rect::from_min_size(origin, vec2(step - 2., 8.)), 0., color);
    }
}

fn tabs(ui: &mut Ui, selected: &mut Tab, client: &UltimateClient) {
    let narrow = ui.available_width() < 510.;
    let width = ui.available_width() / 3.;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        for tab in Tab::ALL {
            let (icon, title) = match tab {
                Tab::Mixer => (Glyph::Music, tr!("Микшер", "Mixer")),
                Tab::UltiSid => (Glyph::Microchip, "UltiSID"),
                Tab::Routing if narrow => (Glyph::Columns, tr!("Маршруты", "Routing")),
                Tab::Routing => (Glyph::Columns, tr!("Адреса и разъёмы", "Routing & sockets")),
            };
            let active = *selected == tab;
            let supported = tab
                .sections()
                .iter()
                .any(|&s| client.unsupported(feature(s)).is_none());
            let color = if !supported {
                MUTED()
            } else if active {
                BLUE()
            } else {
                TEXT_SOFT()
            };
            let text = RichText::new(title).color(color).font(if active {
                semibold(14.)
            } else {
                regular(14.)
            });
            let response = ui.add_enabled(
                supported,
                egui::Button::new(text)
                    .frame(false)
                    .min_size(vec2(width, 40.)),
            );
            if response.clicked() {
                *selected = tab;
            }
            let r = response.rect;
            if !narrow {
                let w = ui
                    .painter()
                    .layout_no_wrap(title.into(), semibold(14.), color)
                    .size()
                    .x;
                icons::glyph(
                    ui.painter(),
                    Rect::from_center_size(r.center() - vec2(w * 0.5 + 16., 0.), vec2(15., 15.)),
                    icon,
                    color,
                );
            }
            let line = if active {
                Stroke::new(2., BLUE())
            } else {
                Stroke::new(1., BORDER())
            };
            ui.painter().hline(r.x_range(), r.bottom() - 1., line);
            if !supported && let Some(reason) = client.unsupported(feature(tab.sections()[0])) {
                response.on_disabled_hover_text(reason);
            }
        }
    });
}
