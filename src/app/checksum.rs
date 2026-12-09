use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

pub(super) struct Calculator {
    path: PathBuf,
    cancel: Arc<AtomicBool>,
    receiver: mpsc::Receiver<Result<String, String>>,
    result: Option<Result<String, String>>,
    published: String,
}

impl Calculator {
    pub(super) fn new(path: PathBuf, ctx: egui::Context) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let file = path.clone();
        let (sender, receiver) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("sha256".into())
            .spawn(move || {
                let hash =
                    monkey_commander_infra::xfer::sha256(&file, &flag).map_err(|e| e.to_string());
                let _ = sender.send(hash);
                ctx.request_repaint();
            });
        Self {
            path,
            cancel,
            receiver,
            result: worker.err().map(|e| Err(e.to_string())),
            published: String::new(),
        }
    }

    pub(super) fn show(&mut self, ctx: &egui::Context, esc: bool) -> bool {
        if self.result.is_none() {
            self.result = match self.receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err(tr!("Расчёт прерван", "Calculation interrupted").into()))
                }
            };
        }
        let mut close = esc;
        dialog(
            ctx,
            "sha256-calculator",
            660.0_f32.min(ctx.content_rect().width() - 36.0),
            |ui| {
                dialog_header(
                    ui,
                    Glyph::Document,
                    BLUE(),
                    tr!("Проверка SHA-256", "Verify SHA-256 checksum"),
                    None,
                );
                let name = self.path.file_name().unwrap_or_default().to_string_lossy();
                ui.label(RichText::new(name).font(semibold(16.0)));
                if let Some(folder) = self.path.parent() {
                    ui.add(
                        egui::Label::new(
                            RichText::new(folder.display().to_string()).color(TEXT_SOFT()),
                        )
                        .truncate(),
                    )
                    .on_hover_text(self.path.display().to_string());
                }
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);
                match &self.result {
                    None => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(tr!("Вычисление…", "Calculating…"));
                        });
                    }
                    Some(Err(e)) => {
                        ui.colored_label(RED, e);
                    }
                    Some(Ok(hash)) => {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(tr!("Вычисленный хеш", "Calculated hash")).strong(),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button(tr!("Копировать хеш", "Copy hash")).clicked()
                                {
                                    ctx.copy_text(hash.clone());
                                }
                            });
                        });
                        egui::Frame::new()
                            .fill(INPUT_BG())
                            .corner_radius(6)
                            .inner_margin(10)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.add(
                                    egui::Label::new(RichText::new(hash).font(mono(15.0))).wrap(),
                                );
                            });
                    }
                }
                ui.add_space(10.0);
                ui.label(
                    RichText::new(tr!(
                        "Опубликованная контрольная сумма",
                        "Published checksum"
                    ))
                    .strong(),
                );
                ui.add(
                    egui::TextEdit::multiline(&mut self.published)
                        .font(mono(14.0))
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .hint_text(tr!(
                            "Вставьте хеш или строку из файла .sha256",
                            "Paste a hash or a line from a .sha256 file"
                        )),
                );
                if !self.published.trim().is_empty() {
                    let status = match (published_hash(&self.published), &self.result) {
                        (None, _) => Some((
                            Glyph::Info,
                            ORANGE,
                            tr!(
                                "Введите один SHA-256: 64 шестнадцатеричные цифры.",
                                "Enter one SHA-256 checksum (64 hexadecimal digits)."
                            ),
                        )),
                        (Some(expected), Some(Ok(hash))) if expected.eq_ignore_ascii_case(hash) => {
                            Some((
                                Glyph::Check,
                                GREEN,
                                tr!("Контрольные суммы совпадают", "Checksums match"),
                            ))
                        }
                        (Some(_), Some(Ok(_))) => Some((
                            Glyph::Close,
                            RED,
                            tr!("Контрольные суммы не совпадают", "Checksums do not match"),
                        )),
                        _ => None,
                    };
                    if let Some((icon, color, message)) = status {
                        ui.add_space(5.0);
                        egui::Frame::new()
                            .fill(mix(color, CARD(), 0.88))
                            .inner_margin(10)
                            .corner_radius(6)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let (rect, _) =
                                        ui.allocate_exact_size(vec2(17.0, 17.0), Sense::hover());
                                    icons::glyph(ui.painter(), rect, icon, color);
                                    ui.label(RichText::new(message).strong().color(TEXT()));
                                });
                            });
                    }
                }
                ui.add_space(8.0);
                buttons_row(ui, |ui| {
                    close |= ui.button(tr!("Закрыть", "Close")).clicked();
                });
            },
        );
        !close
    }
}

impl Drop for Calculator {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn published_hash(input: &str) -> Option<&str> {
    let input = input.trim();
    if input.lines().count() != 1 {
        return None;
    }
    let hash = input.split_ascii_whitespace().next()?;
    (hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hash)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_release_checksum_for_known_file() {
        let digest = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let path = std::env::temp_dir().join(format!("monkey-sha256-{}.test", std::process::id()));
        std::fs::write(&path, b"abc").unwrap();
        let actual = monkey_commander_infra::xfer::sha256(&path, &AtomicBool::new(false)).unwrap();
        std::fs::remove_file(path).unwrap();
        for input in [
            digest.to_owned(),
            format!("{digest}  installer x64.msi\r\n"),
        ] {
            assert!(
                published_hash(&input)
                    .unwrap()
                    .eq_ignore_ascii_case(&actual)
            );
        }
        assert!(published_hash(&format!("{digest}\n{digest}")).is_none());
        assert!(published_hash("xyz").is_none());
    }
}
