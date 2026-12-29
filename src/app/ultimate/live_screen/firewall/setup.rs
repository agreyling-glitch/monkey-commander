//! Setup stays in this viewer, even if video starts arriving during review.
use super::*;
use crate::live_firewall::{self, ApplyResult, Review};

type Task<T> = Receiver<Result<T, String>>;

fn background<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Task<T> {
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("live-firewall".into())
        .spawn(move || {
            let _ = tx.send(work());
        });
    rx
}

fn result<T>(task: &Task<T>) -> Option<Result<T, String>> {
    match task.try_recv() {
        Ok(reply) => Some(reply),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err(tr!(
            "Не удалось завершить настройку. Повторите попытку.",
            "Firewall setup was interrupted. Please try again."
        )
        .into())),
    }
}

enum Step {
    Address,
    Reading { task: Task<Review>, prefill: bool },
    Confirm(Review),
    Applying(Task<ApplyResult>),
    Done,
}

#[derive(PartialEq)]
pub(super) enum Outcome {
    Close,
    Restart,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum AfterSave {
    Restart,
    OfferStart,
    Done,
}

pub(in crate::app::ultimate::live_screen) struct Setup {
    stream_host: String,
    address: String,
    focus: bool,
    error: Option<String>,
    step: Step,
}

impl Setup {
    pub(super) fn new(host: String) -> Self {
        let mut setup = Self {
            stream_host: host.clone(),
            address: host,
            focus: true,
            error: None,
            step: Step::Address,
        };
        // A saved hostname can identify several addresses. Always let the user
        // inspect and edit the resolved IPv4 before reviewing the rules.
        if setup.address.parse::<Ipv4Addr>().is_err() {
            let host = std::mem::take(&mut setup.address);
            setup.read(host, true);
        }
        setup
    }

    fn read(&mut self, host: String, prefill: bool) {
        self.error = None;
        self.step = Step::Reading {
            task: background(move || live_firewall::review(&host)),
            prefill,
        };
    }

    fn edit(&mut self, error: Option<String>) {
        self.error = error;
        self.focus = true;
        self.step = Step::Address;
    }

    /// True only on the frame when the helper reports a successful save.
    fn poll(&mut self) -> bool {
        match &self.step {
            Step::Reading { task, prefill } => match result(task) {
                Some(Ok(scope)) => {
                    self.address = scope.address.to_string();
                    if *prefill {
                        self.stream_host.clone_from(&self.address);
                        self.edit(None);
                    } else {
                        self.step = Step::Confirm(scope);
                    }
                }
                Some(Err(err)) => self.edit(Some(err)),
                None => {}
            },
            Step::Applying(task) => match result(task) {
                Some(Ok(ApplyResult::Applied)) => {
                    self.step = Step::Done;
                    return true;
                }
                Some(Ok(ApplyResult::Cancelled)) => self.edit(Some(
                    tr!(
                        "Разрешение администратора не получено. Правила не изменены.",
                        "Administrator approval was cancelled. No rules were changed."
                    )
                    .into(),
                )),
                Some(Err(err)) => self.edit(Some(err)),
                None => {}
            },
            _ => {}
        }
        false
    }

    pub(super) fn applied(&self) -> bool {
        matches!(self.step, Step::Done)
    }

    #[cfg(test)]
    pub(in crate::app::ultimate::live_screen) fn simulate_apply(
        &mut self,
        reply: Result<ApplyResult, String>,
    ) {
        // Exercise the actual viewer's completion path without touching Windows Firewall.
        self.step = Step::Applying(background(move || reply));
    }

    pub(super) fn show(&mut self, ctx: &egui::Context, after_save: AfterSave) -> Option<Outcome> {
        let saved = self.poll();
        let same_device = self.address == self.stream_host;
        // A later change (e.g. ending a recording) must never trigger a deferred restart.
        let restart = same_device && after_save == AfterSave::Restart;
        if saved && restart {
            return Some(Outcome::Restart);
        }
        let offer_start = same_device && after_save == AfterSave::OfferStart;
        let size = ctx.content_rect().size();
        let compact = size.x < 500. || size.y < 360.;
        let pad = if compact { 13 } else { 20 };
        let width = (size.x - 2. * pad as f32 - 24.).clamp(240., 444.);
        let applying = matches!(self.step, Step::Applying(_));
        let busy = applying || matches!(self.step, Step::Reading { .. });
        let (glyph, title) = match self.step {
            Step::Confirm(_) => (Glyph::Windows, tr!("Проверка правил", "Review firewall rules")),
            Step::Done => (Glyph::Check, tr!("Правила сохранены", "Firewall rules saved")),
            _ => (Glyph::Windows, tr!("Настройка брандмауэра", "Configure firewall")),
        };
        // Separate widget IDs keep a press on Review from authorizing Apply.
        let id = Id::unique((
            "live-firewall",
            ctx.viewport_id(),
            std::mem::discriminant(&self.step),
        ));
        let mut back = false;
        let mut primary = false;
        let mut close = false;
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let card = egui::Frame::NONE
            .fill(CARD_COLOR)
            .inner_margin(pad)
            .stroke(Stroke::new(1., Color32::from_white_alpha(56)))
            .corner_radius(13.);
        egui::Modal::new(id).frame(card).backdrop_color(Color32::from_black_alpha(60)).show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = vec2(8., if compact { 7. } else { 11. });
            ui.visuals_mut().override_text_color = Some(BODY);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(20., 20.), Sense::hover());
                icons::glyph(ui.painter(), r, glyph, if self.applied() { TEAL } else { YELLOW });
                ui.label(RichText::new(title).font(semibold(if compact { 15. } else { 17. })).color(Color32::WHITE));
            });
            egui::ScrollArea::vertical().max_height((size.y - if compact { 119. } else { 148. }).max(70.))
                .show(ui, |ui| {
                    ui.set_max_width(width);
                    if matches!(self.step, Step::Confirm(_) | Step::Done) && !same_device {
                        let target = &self.stream_host;
                        ui.colored_label(YELLOW, trf!(
                            "Этот адрес используется только для правил. Экран C64 по-прежнему подключается к {target}.",
                            "This address is for the firewall only. Live View will still connect to {target}."));
                    }
                    match &self.step {
                        Step::Address => primary = self.address_field(ui),
                        Step::Reading { .. } => progress(ui, tr!(
                            "Проверяем сетевое подключение…", "Checking your network connection…")),
                        Step::Confirm(scope) => show_scope(ui, scope, compact, restart),
                        Step::Applying(_) => progress(ui, tr!(
                            "Подтвердите запрос Windows на изменение правил.",
                            "Approve the Windows administrator prompt to save the rules.")),
                        Step::Done => {
                            let address = &self.address;
                            ui.label(trf!("Сохранены правила для видео, звука и Native SID от {address}.",
                                "Video, audio and Native SID rules are ready for {address}."));
                        }
                    }
                    if let Some(message) = &self.error {
                        ui.colored_label(YELLOW, message);
                    }
                });
            if !applying {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let cancel = if self.applied() { tr!("Готово", "Done") } else { tr!("Отмена", "Cancel") };
                    close = button(ui, cancel, self.applied() && !offer_start, compact).clicked();
                    let next = match self.step {
                        Step::Address => Some(tr!("Проверить", "Review rules")),
                        Step::Confirm(_) => Some(tr!("Разрешить", "Allow streams")),
                        Step::Done if offer_start => Some(tr!("Запустить поток", "Start stream")),
                        _ => None,
                    };
                    if let Some(label) = next {
                        primary |= button(ui, label, true, compact).clicked();
                    }
                    if matches!(self.step, Step::Confirm(_)) {
                        back = button(ui, tr!("Назад", "Back"), false, compact).clicked();
                    }
                });
            }
        });
        if !applying && (escape || close) {
            return Some(Outcome::Close);
        }
        if back {
            self.edit(None);
        } else if primary {
            match &self.step {
                Step::Address => match live_firewall::parse_address(&self.address) {
                    Some(ip) => self.read(ip.to_string(), false),
                    None => self.edit(Some(
                        tr!(
                            "Введите IPv4-адрес Ultimate, например 192.168.1.64.",
                            "Enter the Ultimate’s IPv4 address, such as 192.168.1.64."
                        )
                        .into(),
                    )),
                },
                Step::Confirm(scope) => {
                    let approved = scope.clone();
                    self.step = Step::Applying(background(move || live_firewall::apply(&approved)));
                }
                Step::Done => return Some(Outcome::Restart),
                _ => {}
            }
        }
        if primary || back {
            ctx.request_repaint();
        } else if busy {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        None
    }

    fn address_field(&mut self, ui: &mut Ui) -> bool {
        let label = ui.label(tr!(
            "Проводной IPv4-адрес C64 Ultimate",
            "C64 Ultimate wired IPv4 address"
        ));
        let mut edit = egui::TextEdit::singleline(&mut self.address)
            .desired_width(f32::INFINITY)
            .font(mono(16.))
            .margin(vec2(10., 8.))
            .background_color(Color32::from_black_alpha(96))
            .text_color(Color32::WHITE)
            .hint_text("192.168.1.64")
            .show(ui);
        let response = edit.response.response.labelled_by(label.id);
        if std::mem::take(&mut self.focus) {
            response.request_focus();
            edit.state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::select_all_str(&self.address)));
            edit.state.store(ui.ctx(), response.id);
        }
        if response.changed() {
            self.error = None;
        }
        response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
    }
}

fn progress(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(text);
    });
}

fn show_scope(ui: &mut Ui, scope: &Review, compact: bool, restart: bool) {
    let address = scope.address;
    let question = if compact && restart {
        trf!(
            "Разрешить {address} и перезапустить?",
            "Allow streams from {address} and restart?"
        )
    } else {
        trf!(
            "Разрешить потоки от {address}?",
            "Allow incoming streams from {address}?"
        )
    };
    ui.label(RichText::new(question).font(regular(if compact { 13. } else { 14. })));
    let network = format!("{} ({})", scope.interface, scope.profile);
    let ports = tr!(
        "Видео 53248  ·  Звук 54272  ·  Native SID 6510",
        "Video 53248  ·  Audio 54272  ·  Native SID 6510"
    );
    egui::Frame::NONE
        .fill(Color32::from_white_alpha(14))
        .corner_radius(8.)
        .inner_margin(if compact { 8 } else { 12 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = if compact { 3. } else { 7. };
            for (label, value) in [
                (tr!("Сеть", "Network"), network.as_str()),
                (tr!("Программа", "Program"), scope.program.as_str()),
                (tr!("Порты UDP источника", "UDP source ports"), ports),
            ] {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.;
                    ui.label(
                        RichText::new(label)
                            .font(semibold(12.))
                            .color(Color32::from_rgb(185, 182, 209)),
                    );
                    ui.add(
                        egui::Label::new(RichText::new(value).font(regular(13.)).color(Color32::WHITE))
                            .wrap(),
                    );
                });
            }
        });
    if !compact {
        let note = if restart {
            tr!(
                "После подтверждения администратором правила сохранятся, а поток перезапустится автоматически.",
                "After administrator approval, Live View saves the rules and restarts the stream automatically."
            )
        } else {
            tr!(
                "Для сохранения правил нужны права администратора.",
                "Saving these rules requires administrator approval."
            )
        };
        ui.label(RichText::new(note).font(regular(13.)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready<T>(value: Result<T, String>) -> Task<T> {
        let (tx, rx) = mpsc::channel();
        tx.send(value).unwrap();
        rx
    }

    #[test]
    fn firewall_prefill_and_confirmation_are_separate_from_applying_rules() {
        let mut setup = Setup::new("192.168.1.64".into());
        let mut scope = Review {
            address: "192.168.1.64".parse().unwrap(),
            index: 1,
            interface: "Ethernet".into(),
            profile: "Private".into(),
            program: "monkey-commander.exe".into(),
        };
        setup.stream_host = "ultimate.local".into();
        setup.step = Step::Reading {
            task: ready(Ok(scope.clone())),
            prefill: true,
        };
        setup.poll();
        assert!(matches!(setup.step, Step::Address));
        assert_eq!(setup.address, setup.stream_host);
        scope.address = "192.168.1.65".parse().unwrap();
        setup.step = Step::Reading {
            task: ready(Ok(scope)),
            prefill: false,
        };
        setup.poll();
        setup.poll();
        assert!(matches!(setup.step, Step::Confirm(_)));
        assert_eq!(setup.stream_host, "192.168.1.64");
        assert_eq!(setup.address, "192.168.1.65");
        setup.edit(None);
        assert!(matches!(setup.step, Step::Address) && setup.focus);
        assert_eq!(setup.address, "192.168.1.65");
    }

    #[test]
    fn firewall_cancellation_and_errors_keep_the_address_for_retry() {
        let mut setup = Setup::new("192.168.1.64".into());
        for reply in [Ok(ApplyResult::Cancelled), Err("Network changed".into())] {
            setup.step = Step::Applying(ready(reply));
            assert!(!setup.poll());
            assert!(matches!(setup.step, Step::Address) && setup.error.is_some());
            assert_eq!(setup.address, "192.168.1.64");
        }
        setup.step = Step::Reading {
            task: ready(Err("No route".into())),
            prefill: false,
        };
        assert!(!setup.poll());
        assert_eq!(setup.error.as_deref(), Some("No route"));
        setup.edit(None);
        setup.step = Step::Applying(ready(Ok(ApplyResult::Applied)));
        assert!(setup.poll());
        assert!(setup.applied() && setup.error.is_none());
        assert!(!setup.poll());
    }

    #[test]
    fn firewall_save_for_another_device_or_during_capture_never_restarts_later() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, &Default::default());
        for (address, after_save) in [
            ("192.168.1.65", AfterSave::Restart),
            ("192.168.1.64", AfterSave::Done),
        ] {
            let mut setup = Setup::new("192.168.1.64".into());
            setup.address = address.into();
            setup.step = Step::Applying(ready(Ok(ApplyResult::Applied)));
            for action in [after_save, AfterSave::Restart] {
                let mut output = ctx.run_ui(Default::default(), |_| {
                    assert!(setup.show(&ctx, action).is_none());
                });
                output.textures_delta.clear();
                assert!(setup.applied());
            }
        }
    }
}
