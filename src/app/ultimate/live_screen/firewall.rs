//! Help on the standby picture and the in-viewer Windows Firewall setup.
mod setup;
use super::*;
use crate::live_firewall::{Finding, Status};
use std::net::Ipv4Addr;

const CARD_COLOR: Color32 = Color32::from_rgba_unmultiplied_const(19, 17, 40, 226);
const BODY: Color32 = Color32::from_rgb(226, 228, 245);

#[derive(Default)]
pub(super) struct Help {
    pub(super) status: Status,
    pub(super) dismissed: bool,
    pub(super) setup: Option<setup::Setup>,
    pub(super) restart_notice: bool,
    too_small: bool,
}

pub(super) fn action_label() -> &'static str {
    tr!("Настроить брандмауэр…", "Configure firewall…")
}

fn restart_label() -> &'static str {
    tr!("Перезапустить поток", "Restart stream")
}

#[derive(Clone, Copy, Debug, Hash)]
enum Action {
    Configure,
    Restart,
}

impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Configure => action_label(),
            Self::Restart => restart_label(),
        }
    }

    fn run(self, screen: &mut LiveScreen) {
        match self {
            Self::Configure => screen.configure_firewall(),
            Self::Restart => screen.request_stream_restart(),
        }
    }
}

fn button(ui: &mut Ui, label: &str, primary: bool, compact: bool) -> Response {
    let (font, bg, ink) = if primary {
        (semibold(13.), BLUE(), theme::on_accent(BLUE()))
    } else {
        (regular(13.), Color32::from_white_alpha(22), Color32::WHITE)
    };
    paint_btn(
        ui,
        label,
        font,
        bg,
        ink,
        Stroke::NONE,
        7.,
        vec2(0., 30.),
        vec2(if compact { 10. } else { 15. }, 4.),
    )
}

fn paint_card(p: &egui::Painter, card: Rect) {
    p.rect(
        card,
        13.,
        CARD_COLOR,
        Stroke::new(1., Color32::from_white_alpha(56)),
        egui::StrokeKind::Inside,
    );
}

/// Paint only in the viewer. This notice never takes focus or blocks clicks.
pub(super) fn restart_notice(ui: &Ui, area: Rect) {
    let p = ui.painter();
    let compact = area.width() < 400. || area.height() < 150.;
    let pad = if compact { 12. } else { 20. };
    let width = (area.width() - 2. * pad - 48.).max(1.);
    let title = p.layout(
        tr!("Брандмауэр успешно настроен", "Firewall configured successfully").into(),
        semibold(if compact { 14. } else { 17. }),
        Color32::WHITE,
        width,
    );
    let progress = p.layout(
        tr!("Перезапуск потока…", "Restarting stream…").into(),
        regular(if compact { 13. } else { 14. }),
        BODY,
        width,
    );
    let first = title.size().y.max(20.);
    let second = progress.size().y.max(16.);
    let size = vec2(title.size().x.max(progress.size().x) + 29., first + 8. + second);
    let content = Rect::from_center_size(area.center(), size);
    paint_card(p, content.expand(pad));
    let check = content.min + vec2(10., first / 2.);
    let spinner = content.left_bottom() + vec2(10., -second / 2.);
    icons::glyph(
        p,
        Rect::from_center_size(check, vec2(20., 20.)),
        Glyph::Check,
        TEAL,
    );
    egui::Spinner::new()
        .color(BODY)
        .paint_at(ui, Rect::from_center_size(spinner, vec2(16., 16.)));
    p.galley(check + vec2(19., -title.size().y / 2.), title, Color32::WHITE);
    p.galley(spinner + vec2(19., -progress.size().y / 2.), progress, BODY);
}

impl LiveScreen {
    fn firewall_message(&self) -> (&'static str, Option<Action>) {
        match self.firewall.status {
            Status::Idle | Status::Checking(..) => (
                tr!(
                    "Ultimate принял запрос. Проверяем правила брандмауэра Windows…",
                    "The Ultimate accepted the stream request. Checking Windows Firewall…"
                ),
                None,
            ),
            Status::Checked(Finding::Missing) => (
                tr!(
                    "В брандмауэре Windows не найдено подходящее правило для приёма видео в Monkey Commander.",
                    "We couldn’t find a matching video rule for this app in Windows Firewall."
                ),
                Some(Action::Configure),
            ),
            Status::Checked(Finding::Unknown) => (
                tr!(
                    "Возможно, брандмауэр Windows блокирует видео. Проверьте также подключение Ethernet.",
                    "Windows Firewall may be blocking video. Check the Ultimate’s Ethernet connection too."
                ),
                Some(Action::Configure),
            ),
            Status::Checked(Finding::Configured) => (
                tr!(
                    "Правило для видео уже есть. Проверьте подключение Ethernet и перезапустите поток.",
                    "A video rule is already in place. Check the Ultimate’s Ethernet connection and restart the stream."
                ),
                self.can_restart_stream().then_some(Action::Restart),
            ),
            Status::Checked(Finding::NotRequired) => (
                tr!(
                    "Проверьте Ethernet-подключение Ultimate и перезапустите поток.",
                    "Check the Ultimate’s Ethernet connection and restart the stream."
                ),
                self.can_restart_stream().then_some(Action::Restart),
            ),
            Status::Checked(Finding::Managed) => (
                tr!(
                    "Политика брандмауэра Windows может блокировать видео. Обратитесь к администратору сети.",
                    "Windows Firewall policy may block video. Ask your administrator to review the inbound rules."
                ),
                None,
            ),
        }
    }

    pub(super) fn firewall_status(&mut self, ui: &mut Ui) {
        if self.firewall_open() {
            ui.weak(tr!("Настройка брандмауэра", "Firewall setup"));
        } else if self.firewall.dismissed {
            if ui
                .link(tr!("Нет видео · Показать справку", "No video · Show help"))
                .clicked()
            {
                self.firewall.dismissed = false;
            }
        } else if self.firewall.too_small {
            let (message, action) = self.firewall_message();
            if let Some(action) = action {
                if ui.link(action.label()).on_hover_text(message).clicked() {
                    action.run(self);
                }
            } else {
                ui.colored_label(YELLOW, message);
            }
        } else {
            ui.colored_label(YELLOW, tr!("Нет видеопакетов.", "No video packets."));
        }
    }

    pub(super) fn configure_firewall(&mut self) {
        if self.firewall_open() || self.restart_pending {
            return;
        }
        let host = self
            .session
            .as_ref()
            .ok()
            .and_then(LiveVideo::silent_video_peer)
            .map(|ip| ip.to_string())
            .unwrap_or_else(|| self.target.site.host.clone());
        self.firewall.setup = Some(setup::Setup::new(host));
        let mut keyboard = self.keyboard();
        keyboard.firewall_busy = true;
        keyboard.suspend_for_menu();
    }

    pub(super) fn firewall_setup(&mut self, ctx: &egui::Context, status: &VideoStatus) {
        use setup::AfterSave;
        let after_save = match status {
            _ if !self.can_restart_stream() => AfterSave::Done,
            VideoStatus::Waiting | VideoStatus::Starting => AfterSave::Restart,
            VideoStatus::Stopped | VideoStatus::Failed(_) => AfterSave::OfferStart,
            VideoStatus::Stopping => AfterSave::Done,
        };
        let Some(setup) = &mut self.firewall.setup else {
            return;
        };
        if let Some(outcome) = setup.show(ctx, after_save) {
            if setup.applied() {
                // The rule could be for a different address. Check this stream again.
                self.firewall.status = Status::Idle;
            }
            self.firewall.setup = None;
            self.keyboard().firewall_busy = false;
            if outcome == setup::Outcome::Restart {
                self.request_stream_restart();
                // Starting a previously stopped stream already had a separate Done screen.
                self.firewall.restart_notice = after_save == AfterSave::Restart && self.restart_pending;
            }
            ctx.request_repaint();
        }
    }

    /// Keep the card on the sunset, above the virtual keyboard. Return whether
    /// this click belongs to the card so dismissing it cannot capture input.
    pub(super) fn firewall_help(
        &mut self,
        ui: &mut Ui,
        canvas: Rect,
        keyboard: Option<Rect>,
        peer: Ipv4Addr,
    ) -> bool {
        let area = keyboard.map_or(canvas, |k| canvas.with_max_y(k.top()));
        let width = (area.width() - 20.).min(428.);
        let compact = width < 390. || area.height() < 205.;
        let pad = if compact { 12. } else { 20. };
        let (message, action) = self.firewall_message();
        let body = ui.painter().layout(
            message.into(),
            regular(if compact { 13. } else { 14. }),
            BODY,
            (width - 2. * pad).max(1.),
        );
        let height = 2. * pad + 28. + body.size().y + 12. + 30.;
        self.firewall.too_small = width < 300. || area.height() < height;
        if self.firewall.too_small {
            return false;
        }
        let card = Rect::from_center_size(area.center(), vec2(width, height));
        let inner = card.shrink(pad);
        let p = ui.painter();
        paint_card(p, card);
        let icon = Rect::from_min_size(inner.min, vec2(20., 20.));
        icons::glyph(p, icon, Glyph::NoFrame, YELLOW);
        p.text(
            icon.right_center() + vec2(9., 0.),
            Align2::LEFT_CENTER,
            trf!("Нет видео от {peer}", "No video from {peer}"),
            semibold(if compact { 15. } else { 17. }),
            Color32::WHITE,
        );
        p.galley(inner.min + vec2(0., 28.), body, Color32::WHITE);

        // Keep Dismiss on the right as the diagnostic completes. Never reuse a
        // button's focus or a pending pointer press for a different action.
        let mut row = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("firewall-help", action))
                .max_rect(inner.with_min_y(inner.bottom() - 30.))
                .layout(Layout::right_to_left(Align::Center)),
        );
        row.spacing_mut().item_spacing.x = 9.;
        if button(&mut row, tr!("Скрыть", "Dismiss"), false, compact).clicked() {
            self.firewall.dismissed = true;
        }
        if let Some(action) = action
            && button(&mut row, action.label(), true, compact).clicked()
        {
            action.run(self);
        }
        ui.input(|i| i.pointer.interact_pos().is_some_and(|pos| card.contains(pos)))
    }
}
