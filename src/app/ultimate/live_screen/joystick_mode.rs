use super::*;
use monkey_commander_infra::ultimate::JoystickSetting;

/// Cache only the device's reported setting. It is independent of PC input assignments.
#[derive(Default)]
pub(super) struct ModeStatus {
    current: Option<Result<JoystickSetting, String>>,
    pending: Option<Receiver<Result<JoystickSetting, String>>>,
    refreshed: Option<Instant>,
}

impl ModeStatus {
    pub(super) fn poll(&mut self, ctx: &egui::Context, client: &Arc<UltimateClient>) {
        if let Some(reason) = client.unsupported(Feature::Joystick) {
            self.pending = None;
            self.refreshed = None;
            if !matches!(&self.current, Some(Err(error)) if error == reason) {
                self.current = Some(Err(reason.into()));
            }
            return;
        }
        if let Some(rx) = &self.pending {
            self.current = Some(match rx.try_recv() {
                Ok(value) => value,
                Err(TryRecvError::Empty) => return,
                Err(_) => Err(tr!("Запрос прерван", "Mode query interrupted").into()),
            });
            self.pending = None;
            self.refreshed = Some(Instant::now());
        }
        if self
            .refreshed
            .is_some_and(|time| time.elapsed() < Duration::from_secs(10))
        {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let client = client.clone();
        let wake = waker(ctx);
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(client.joystick_mode());
            wake.wake();
        });
    }

    fn target(&self) -> Option<&'static str> {
        let mode = self.current.as_ref()?.as_ref().ok()?;
        let target = match mode.current.as_str() {
            "Normal" => "Swapped",
            "Swapped" => "Normal",
            _ => return None,
        };
        mode.values.iter().any(|v| v == target).then_some(target)
    }

    fn mode(&self) -> Option<&str> {
        self.current
            .as_ref()?
            .as_ref()
            .ok()
            .map(|s| s.current.as_str())
    }

    fn warning() -> Color32 {
        if crate::theme::is_dark() {
            YELLOW
        } else {
            Color32::from_rgb(137, 79, 0)
        }
    }

    pub(super) fn summary(&self, mut ports: String) -> RichText {
        let color = match self.mode() {
            Some("Normal") => TEXT_SOFT(),
            Some(mode) => {
                ports.push_str("  ·  ");
                ports.push_str(if mode == "Swapped" {
                    tr!("Поменяны", "Swapped")
                } else {
                    mode
                });
                Self::warning()
            }
            None => {
                ports.push_str(if self.current.is_some() {
                    "  ·  ?"
                } else {
                    "  ·  …"
                });
                MUTED()
            }
        };
        RichText::new(ports).font(semibold(12.)).color(color)
    }

    pub(super) fn quick_swap(&self, ui: &mut Ui, ready: bool, chosen: &mut Option<PaneCommand>) {
        let target = self.target();
        let swapped = self.mode() == Some("Swapped");
        let color = if swapped { Self::warning() } else { TEXT() };
        let tip = if swapped {
            tr!("Вернуть порты джойстиков Ultimate", "Restore joystick ports · Ultimate ports swapped")
        } else {
            tr!("Поменять порты джойстиков Ultimate", "Swap joystick ports · Ultimate ports normal")
        };
        let disabled = match &self.current {
            None => tr!("Проверка портов…", "Checking joystick ports…"),
            Some(Err(e)) => e.as_str(),
            _ if target.is_none() => tr!("Переключение недоступно", "Swap unavailable in this joystick mode"),
            _ => tr!("Ultimate занят", "Ultimate busy"),
        };
        ui.add_enabled_ui(ready && target.is_some(), |ui| {
            if icon_btn(ui, Glyph::Joystick, color, tip).on_disabled_hover_text(disabled).clicked()
                && let Some(mode) = target
            {
                *chosen = Some(PaneCommand::Joystick(mode));
            }
        });
    }

    pub(super) fn controls(&self, ui: &mut Ui, ready: bool, chosen: &mut Option<PaneCommand>) {
        let mode = self.mode();
        let warning = Self::warning();
        let (color, text) = match mode {
            Some("Swapped") => (warning, tr!("Порты поменяны", "Ports swapped")),
            Some("Normal") => (TEXT(), tr!("Порты обычные", "Ports normal")),
            Some(other) => (warning, other),
            None if self.current.is_some() => {
                (MUTED(), tr!("Режим неизвестен", "Port mode unavailable"))
            }
            None => (MUTED(), tr!("Проверка портов…", "Checking ports…")),
        };
        let hint = match &self.current {
            Some(Err(error)) => error.as_str(),
            _ => tr!(
                "Настройка Ultimate: C64 → Поменять порты джойстиков",
                "Ultimate hardware setting · C64 → Swap joystick ports"
            ),
        };
        ui.colored_label(color, text).on_hover_text(hint);
        let target = self.target();
        let label = if target == Some("Normal") {
            tr!("Вернуть порты", "Restore ports")
        } else {
            tr!("Поменять порты", "Swap ports")
        };
        let draw = |ui: &mut Ui| {
            ui.spacing_mut().button_padding = vec2(9., 6.);
            let button = egui::Button::new(RichText::new(label).font(semibold(12.5)).color(TEXT()))
                .wrap_mode(egui::TextWrapMode::Extend)
                .fill(BLUE_SOFT())
                .stroke(Stroke::new(1., BLUE()))
                .corner_radius(rad(5.));
            let response = ui
                .add_enabled(ready && target.is_some(), button)
                .on_hover_text(tr!(
                    "Меняет порты на Ultimate, сохраняя назначения ПК.",
                    "Switch the Ultimate’s ports and keep the PC assignments."
                ))
                .on_disabled_hover_text(hint);
            if response.clicked()
                && let Some(mode) = target
            {
                *chosen = Some(PaneCommand::Joystick(mode));
            }
        };
        ui.with_layout(Layout::right_to_left(Align::Center), draw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn swap_requires_supported_destination_and_preserves_wasd_modes() {
        let mut state = ModeStatus::default();
        assert_eq!(state.target(), None);
        for (current, values, target) in [
            ("Normal", vec!["Normal", "Swapped"], Some("Swapped")),
            ("Swapped", vec!["Normal", "Swapped"], Some("Normal")),
            ("Normal", vec!["Normal"], None),
            ("WASD Port 2", vec!["Normal", "Swapped"], None),
        ] {
            state.current = Some(Ok(JoystickSetting {
                current: current.into(),
                values: values.into_iter().map(String::from).collect(),
            }));
            assert_eq!(state.target(), target);
        }
    }
}
