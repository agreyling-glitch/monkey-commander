//! Transfer details are kept with the task. Reconnecting and comparing files is
//! background work, including while the retry review is open.
use super::*;
use monkey_commander_core::job::{FileResult, FileStatus as Status, Job};

fn endpoints(task: &Task) -> Option<(&[PathBuf], &Path)> {
    match &task.spec {
        OpSpec::Copy { sources, dest, .. } | OpSpec::Move { sources, dest, .. } => {
            Some((sources, dest))
        }
        _ => None,
    }
}

// Backup objects are internal SHA-256 keys, never a useful reveal target.
// Use the real device filename for backup and the recovered path for restore.
fn item_path(file: &FileResult, storage: bool) -> &Path {
    if storage
        && file
            .source
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|s| s == "objects")
        && file
            .source
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        &file.target
    } else {
        &file.source
    }
}

fn title(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn state(status: Status) -> (&'static str, Glyph, Color32) {
    match status {
        Status::Waiting => (tr!("Не начато", "Not started"), Glyph::Minus, MUTED()),
        Status::Staging => (tr!("Подготовка", "Staging"), Glyph::Copy, BLUE()),
        Status::Copying => (tr!("Копирование", "Copying"), Glyph::ArrowRight, BLUE()),
        Status::Verifying => (tr!("Проверка", "Verifying"), Glyph::Refresh, BLUE()),
        Status::Verified => (tr!("Проверено", "Verified"), Glyph::Check, GREEN),
        Status::Copied => (tr!("Скопировано", "Copied"), Glyph::Check, BLUE()),
        Status::Moved => (tr!("Перемещено", "Moved"), Glyph::Check, GREEN),
        Status::Skipped => (tr!("Пропущено", "Skipped"), Glyph::Minus, MUTED()),
        Status::Failed => (tr!("Ошибка", "Failed"), Glyph::Close, RED),
        Status::Mismatch => (tr!("Расхождение", "Mismatch"), Glyph::Close, RED),
        Status::Unconfirmed => (tr!("Нет ответа", "Unconfirmed"), Glyph::Info, ORANGE),
        Status::SourceKept => (tr!("Оригинал сохранён", "Source kept"), Glyph::Info, ORANGE),
    }
}

fn detail(file: &FileResult) -> &str {
    if !file.detail.is_empty() {
        return &file.detail;
    }
    match file.status {
        Status::Verified => tr!(
            "Контрольные суммы SHA-256 совпадают.",
            "The SHA-256 checksums match."
        ),
        Status::Copied if !file.folder => tr!(
            "Без сравнения SHA-256.",
            "Copied without a SHA-256 comparison."
        ),
        Status::Moved if !file.folder => tr!(
            "Проверены обе копии. Источник удалён.",
            "The destination matched and the source was unchanged before removal."
        ),
        Status::Skipped => tr!("Пропущено без изменений.", "Skipped without changes."),
        Status::Waiting => tr!("Файл ещё не отправлен.", "This file has not been sent."),
        Status::Staging => tr!("Запись временного файла.", "Writing a temporary file."),
        Status::Verifying => tr!("Сравнение SHA-256.", "Comparing SHA-256 checksums."),
        _ => state(file.status).0,
    }
}

fn path_line(ui: &mut Ui, f: &FileResult, storage: bool) {
    let text = if storage {
        remote::shown(item_path(f, true))
    } else {
        format!(
            "{}  →  {}",
            remote::shown(&f.source),
            remote::shown(&f.target)
        )
    };
    ui.add(
        egui::Label::new(RichText::new(text).size(11.5).color(TEXT_SOFT()))
            .wrap()
            .selectable(true),
    );
}

fn reveal_buttons(ui: &mut Ui, task: &Task, file: &FileResult, storage: bool, ops: &mut Vec<QueueOp>) {
    let problem = match file.status {
        Status::Waiting => task.is_finished(),
        Status::Failed
        | Status::Mismatch
        | Status::Unconfirmed
        | Status::SourceKept
        | Status::Skipped => true,
        _ => false,
    };
    if !problem {
        return;
    }
    let item = item_path(file, storage);
    let source = reveal::location(item);
    let target = (!storage && item != file.target)
        .then(|| reveal::location(&file.target))
        .flatten();
    if source.is_none() && target.is_none() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        for (location, label) in [
            (source, tr!("Показать в папке", "Show in folder")),
            (target, tr!("Показать назначение", "Show destination")),
        ] {
            if let Some((folder, name)) = location
                && small_btn(ui, label, BLUE())
                    .on_hover_text(remote::shown(&folder))
                    .clicked()
            {
                ops.push(QueueOp::ShowInFolder { folder, name });
            }
        }
    });
}

fn result_row(ui: &mut Ui, f: &FileResult, open: bool, storage: bool, index: usize, height: f32) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    if r.hovered() || open {
        ui.painter().rect_filled(rect, rad(5.), INPUT_BG());
    }
    let p = ui.painter();
    let cy = rect.center().y;
    let square = |x: f32, side: f32| Rect::from_center_size(pos2(x, cy), vec2(side, side));
    let path = item_path(f, storage);
    let name = title(path);
    let tile = square(rect.left() + 12., 16.);
    let large = height > 28. && !f.folder;
    if large {
        let glyph = if monkey_commander_infra::safety::is_image(path) { Glyph::Drive } else { Glyph::Document };
        games::workspace::paint_tile(ui, square(rect.left()+22.,32.),glyph,index);
    } else if f.folder {
        icons::folder(p, tile);
    } else {
        let ext = monkey_commander_domain::kind::ext_of(&name);
        icons::file(p, tile, FileKind::from_ext(&ext), &ext);
    }
    let (status, glyph, color) = state(f.status);
    let end = rect.right() - 21.;
    let response = p.text(
        pos2(end, cy),
        Align2::RIGHT_CENTER,
        status,
        semibold(11.5),
        color,
    );
    icons::glyph(p, square(response.left() - 11., 14.), glyph, color);
    icons::glyph(
        p,
        square(rect.right() - 9., 12.),
        if open {
            Glyph::ChevronDown
        } else {
            Glyph::ChevronRight
        },
        MUTED(),
    );
    if large {
        p.text(pos2(rect.left()+51.,cy+9.), Align2::LEFT_CENTER, format_size(f.bytes), regular(11.5), TEXT_SOFT());
    } else if !f.folder && rect.width() > 345. {
        p.text(
            pos2(rect.right() - 160., cy),
            Align2::RIGHT_CENTER,
            format_size(f.bytes),
            regular(11.5),
            TEXT_SOFT(),
        );
    }
    let width = rect.width() - if rect.width() > 345. { 260. } else { 186. };
    p.text(
        if large { pos2(rect.left()+51.,cy-9.) } else { pos2(rect.left() + 26., cy) },
        Align2::LEFT_CENTER,
        elide_right(p, &name, &regular(12.5), width.max(22.)),
        if large {semibold(12.5)} else {regular(12.5)},
        TEXT(),
    );
    r.on_hover_text(remote::shown(path)).clicked()
}

fn counts(files: &[FileResult]) -> String {
    let mut parts = Vec::new();
    for status in [
        Status::Moved,
        Status::Verified,
        Status::Copied,
        Status::Skipped,
        Status::SourceKept,
    ] {
        let n = files.iter().filter(|f| f.status == status).count();
        if n > 0 {
            parts.push(format!("{} {}", n, state(status).0.to_lowercase()));
        }
    }
    let left = files.iter().filter(|f| f.status.incomplete()).count();
    if left > 0 {
        parts.push(trf!("{left} не завершено", "{left} incomplete"));
    }
    parts.join(" · ")
}

pub(super) fn results(
    ui: &mut Ui,
    task: &Task,
    storage: bool,
    devices: identity::Directory<'_>,
    ops: &mut Vec<QueueOp>,
) {
    let Some((sources, dest)) = endpoints(task) else {
        return;
    };
    let files = task.results();
    if files.is_empty() {
        return;
    }
    ui.spacing_mut().item_spacing.y = 4.;
    transfer_dialog::route(ui, devices, sources, dest, None);
    let n = files.len();
    let done = files
        .iter()
        .filter(|f| !f.status.incomplete() && !f.status.active())
        .count();
    let incomplete = done < n && task.is_finished();
    if task.is_finished() {
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.), Sense::hover());
        let ink = if incomplete || files.iter().any(|f| f.status == Status::SourceKept) {
            ORANGE
        } else {
            GREEN
        };
        icons::bar(ui.painter(), bar, done as f32 / n as f32, ink);
        ui.label(RichText::new(counts(files)).color(ink).size(12.));
        if let State::Failed(msg) = &task.state {
            ui.add(
                egui::Label::new(RichText::new(msg).color(RED).size(12.))
                    .wrap()
                    .selectable(true),
            );
        }
    }
    let key = ui.scope_id().with("files");
    let mut expanded = ui.ctx().data(|d| d.get_temp::<bool>(key)).unwrap_or(true);
    let label = tr!("Результаты по файлам", "File results");
    let tally = trf!("{done} из {n} обработано", "{done} of {n} processed");
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::click());
    if resp.clicked() {
        expanded = !expanded;
        ui.ctx().data_mut(|d| d.insert_temp(key, expanded));
    }
    let p = ui.painter();
    let center = rect.left_center();
    icons::glyph(
        p,
        Rect::from_center_size(center + vec2(9., 0.), vec2(14., 14.)),
        if expanded {
            Glyph::ChevronDown
        } else {
            Glyph::ChevronRight
        },
        TEXT_SOFT(),
    );
    p.text(
        center + vec2(22., 0.),
        Align2::LEFT_CENTER,
        label,
        semibold(12.5),
        TEXT(),
    );
    p.text(
        rect.right_center() - vec2(5., 0.),
        Align2::RIGHT_CENTER,
        tally,
        regular(12.),
        TEXT_SOFT(),
    );
    if expanded {
        let detail_key = key.with("detail");
        let mut selected = ui.ctx().data(|d| d.get_temp::<usize>(detail_key));
        egui::Frame::NONE
            .fill(mix(INPUT_BG(), CARD(), 0.28))
            .corner_radius(rad(7.))
            .inner_margin(4)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                let height = if ui.available_width() > 460. { 47. } else { 28. };
                egui::ScrollArea::vertical()
                    .id_salt("file-states")
                    .auto_shrink([false, true])
                    .max_height(240.)
                    .show_rows(ui, height, n, |ui, visible| {
                        for i in visible {
                            if result_row(ui, &files[i], selected == Some(i), storage, i, height)
                            {
                                selected = if selected == Some(i) { None } else { Some(i) };
                                ui.ctx().data_mut(|d| {
                                    if let Some(index) = selected {
                                        d.insert_temp(detail_key, index);
                                    } else {
                                        d.remove::<usize>(detail_key)
                                    }
                                });
                            }
                        }
                    });
                if let Some(f) = selected.and_then(|i| files.get(i)) {
                    ui.separator();
                    path_line(ui, f, storage);
                    ui.add(
                        egui::Label::new(RichText::new(detail(f)).size(12.).color(TEXT()))
                            .wrap()
                            .selectable(true),
                    );
                    reveal_buttons(ui, task, f, storage, ops);
                }
            });
    }
    if task.is_finished() && !task.review_required {
        ui.add_space(3.);
        ui.horizontal(|ui| {
            if small_btn(ui, tr!("Открыть папку", "Open destination"), TEXT_SOFT()).clicked()
            {
                let path =
                    if sources.len() == 1 && files.iter().any(|f| !f.folder && f.target == dest) {
                        parent_of(dest).unwrap_or_else(|| dest.to_owned())
                    } else {
                        dest.to_owned()
                    };
                ops.push(QueueOp::Destination(path));
            }
            if incomplete {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if btn(
                        ui,
                        tr!("Повторить незавершённые…", "Retry incomplete…"),
                        BLUE(),
                        on_accent(BLUE()),
                    )
                    .clicked()
                    {
                        ops.push(QueueOp::Review(task.id));
                    }
                });
            }
        });
    }
}

pub(super) struct Review {
    id: u64,
    job: Job,
    selected: Vec<(usize, bool)>,
    matched: Vec<usize>,
}

impl Drop for Review {
    fn drop(&mut self) {
        self.job
            .cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

impl Review {
    pub(super) fn start(
        task: &Task,
        ctx: &egui::Context,
        delivery: Option<&games::delivery::Delivery>,
    ) -> Self {
        let files = task.files.clone();
        let spec = task.spec.clone();
        let edition = delivery.map(|d| d.edition.clone());
        let job = Job::spawn(
            task.title.clone(),
            false,
            waker(ctx),
            move |rep| match edition {
                Some(edition) => edition.review(files, rep),
                None => xfer::review(&spec, files, rep),
            },
        );
        Self {
            id: task.id,
            job,
            selected: vec![],
            matched: vec![],
        }
    }
    pub(super) fn poll(&mut self, q: &mut Queue) {
        if self.job.finished.is_some() {
            return;
        }
        self.job.poll();
        if !matches!(self.job.finished, Some(Ok(_))) {
            return;
        }
        let Some(task) = q
            .tasks
            .iter_mut()
            .find(|t| t.id == self.id && t.is_finished())
        else {
            return;
        };
        for (i, (f, next)) in task
            .files
            .iter_mut()
            .zip(self.job.files.drain(..))
            .enumerate()
        {
            if f.status == Status::Unconfirmed && !next.status.incomplete() {
                *f = next;
                self.matched.push(i);
            }
            if f.status.incomplete() {
                self.selected.push((i, true));
            }
        }
        if self.selected.is_empty() && !self.matched.is_empty() {
            task.state = State::Done(counts(&task.files));
        } else if !self.matched.is_empty() {
            task.state = State::Failed(
                tr!(
                    "Остались незавершённые файлы",
                    "Some files are still incomplete"
                )
                .into(),
            );
        }
    }
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        q: &Queue,
        devices: identity::Directory<'_>,
        ops: &mut Vec<QueueOp>,
    ) {
        let Some(task) = q.tasks.iter().find(|t| t.id == self.id) else {
            ops.push(QueueOp::Back);
            return;
        };
        ui.separator();
        ui.label(
            RichText::new(tr!(
                "Повторить незавершённые файлы",
                "Retry incomplete files"
            ))
            .font(semibold(14.)),
        );
        if let Some((sources, dest)) = endpoints(task) {
            transfer_dialog::route(ui, devices, sources, dest, None);
        }
        let mv = matches!(task.spec, OpSpec::Move { .. });
        match &self.job.finished {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr!("Проверка назначения…", "Checking destination…"));
                });
            }
            Some(Err(e)) => {
                ui.label(RichText::new(e).color(RED).size(12.5));
            }
            Some(Ok(_)) => {
                let height = (ui.ctx().content_rect().height() - 345.).clamp(100., 340.);
                egui::ScrollArea::vertical()
                    .id_salt("review")
                    .auto_shrink([false, true])
                    .max_height(height)
                    .show(ui, |ui| {
                        for &i in &self.matched {
                            let f = &task.files[i];
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("{} · {}", title(&f.source), detail(f)))
                                        .size(12.)
                                        .color(GREEN),
                                )
                                .wrap()
                                .selectable(true),
                            );
                        }
                        let kept = task.files.len() - self.selected.len();
                        ui.label(
                            RichText::new(trf!(
                                "Останутся без изменений: {kept}",
                                "{kept} files will stay untouched."
                            ))
                            .size(12.)
                            .color(TEXT_SOFT()),
                        );
                        let action = if mv {
                            tr!("Переместить с проверкой", "Move and verify")
                        } else if task.verify {
                            tr!("Копировать с проверкой", "Copy and verify")
                        } else {
                            tr!("Копировать", "Copy")
                        };
                        for (i, include) in &mut self.selected {
                            let file = &task.files[*i];
                            let action = if file.status == Status::Mismatch && !mv {
                                tr!("Повторить с проверкой", "Retry and verify")
                            } else {
                                action
                            };
                            ui.horizontal(|ui| {
                                let label = elide_right(
                                    ui.painter(),
                                    &title(&file.source),
                                    &regular(13.),
                                    (ui.available_width() - 200.).max(65.),
                                );
                                ui.checkbox(include, RichText::new(label).font(regular(13.)))
                                    .on_hover_text(format!(
                                        "{} → {}",
                                        remote::shown(&file.source),
                                        remote::shown(&file.target)
                                    ));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(action).color(TEXT_SOFT()).size(11.5));
                                });
                            });
                        }
                    });
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            let back = if self.selected.is_empty() {
                tr!("Назад", "Back")
            } else {
                tr!("Отмена", "Cancel")
            };
            if small_btn(ui, back, TEXT()).clicked() {
                ops.push(QueueOp::Back);
            }
            if !self.selected.is_empty() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let n = self.selected.iter().filter(|(_, on)| *on).count();
                    let text = if n == 1 {
                        tr!("Повторить 1 файл", "Retry 1 file").to_owned()
                    } else {
                        trf!("Повторить файлов: {n}", "Retry {n} files")
                    };
                    if ui
                        .add_enabled_ui(n > 0, |ui| btn(ui, &text, BLUE(), on_accent(BLUE())))
                        .inner
                        .clicked()
                    {
                        ops.push(QueueOp::RetryFiles(
                            self.id,
                            self.selected
                                .iter()
                                .filter_map(|&(i, on)| on.then_some(i))
                                .collect(),
                        ));
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Queue {
        let mut q = Queue::default();
        let rows: Vec<_> = [
            ("Launch.prg", Status::Verified),
            ("Demo.sid", Status::Skipped),
            ("Game.crt", Status::Unconfirmed),
            ("Side B.d64", Status::Waiting),
        ]
        .into_iter()
        .map(|(name, status)| FileResult {
            source: PathBuf::from("ftp://a@one/SD").join(name),
            target: PathBuf::from("ftp://b@two/SD").join(name),
            bytes: 256,
            status,
            folder: false,
            detail: String::new(),
        })
        .collect();
        q.push(OpSpec::Move {
            sources: rows.iter().map(|r| r.source.clone()).collect(),
            dest: "ftp://b@two/SD".into(),
            overwrite: false,
        });
        q.tasks[0].state = State::Failed("Disconnected".into());
        q.tasks[0].files = rows;
        q
    }

    #[test]
    fn file_results_expand_and_collapse_without_losing_rows() {
        let q = sample();
        let ctx = egui::Context::default();
        theme::apply(&ctx, &theme::Appearance::default());
        let mut ops = Vec::new();
        let mut time = 0.;
        let mut frame = |events| {
            time += 0.25;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(480., 800.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(438.);
                    queue_full(
                        ui,
                        &q,
                        identity::Directory {
                            saved: &[],
                            live: &[],
                        },
                        None,
                        &HashMap::new(),
                        &HashMap::new(),
                        &repeat::History::default(),
                        &mut ops,
                    );
                },
            );
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => {
                        Some((t.galley.job.text.clone(), t.pos + t.galley.size() / 2.))
                    }
                    _ => None,
                })
                .collect::<HashMap<_, _>>()
        };
        frame(vec![]);
        let group = tr!("Результаты по файлам", "File results");
        for (visible, label) in [
            (true, group),
            (false, group),
            (true, "Game.crt"),
            (true, tr!("Показать в папке", "Show in folder")),
            (true, tr!("Показать назначение", "Show destination")),
        ] {
            let text = frame(vec![]);
            assert_eq!(text.contains_key("Game.crt"), visible, "{:?}", text.keys());
            assert!(text.contains_key(tr!("Повторить незавершённые…", "Retry incomplete…")));
            let pos = text[label];
            for pressed in [true, false] {
                frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    },
                ]);
            }
        }
        assert_eq!(ops.len(), 2);
        for (op, expected) in ops.iter().zip(["ftp://a@one/SD", "ftp://b@two/SD"]) {
            assert!(
                matches!(op, QueueOp::ShowInFolder { folder, name: Some(name) }
                if folder == Path::new(expected) && name == "Game.crt")
            );
        }
    }

    #[test]
    fn backup_and_restore_reveal_the_real_item_instead_of_the_stored_object() {
        let mut q = sample();
        let file = &mut q.tasks[0].files[2];
        let path = file.source.clone();
        let hash = std::env::temp_dir().join("objects").join("A".repeat(64));
        file.target = hash.clone();
        assert_eq!(item_path(file, true), path);
        file.source = hash.clone();
        file.target = path.clone();
        assert_eq!(item_path(file, true), path);
        assert_eq!(item_path(file, false), hash);
    }

    #[test]
    fn move_review_only_selects_missing_data_and_never_removes_the_source() {
        let mut q = sample();
        let root = std::env::temp_dir().join(format!("mc-review-{}", getrandom::u64().unwrap()));
        fs::create_dir(&root).unwrap();
        let src = root.join("game.crt");
        let dst = root.join("copied.crt");
        fs::write(&src, b"equal").unwrap();
        fs::write(&dst, b"equal").unwrap();
        let f = &mut q.tasks[0].files[2];
        f.source = src.clone();
        f.target = dst.clone();
        f.detail = "recovery.bak".into();
        q.tasks[0].files[3].target = root.join("missing");
        let mut review = Review::start(&q.tasks[0], &egui::Context::default(), None);
        for _ in 0..500 {
            review.poll(&mut q);
            if review.job.finished.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(review.selected, [(3, true)]);
        assert_eq!(review.matched, [2]);
        assert_eq!(q.tasks[0].files[2].status, Status::SourceKept);
        assert!(q.tasks[0].files[2].detail.contains("recovery.bak"));
        assert_eq!(fs::read(&src).unwrap(), b"equal");
        assert_eq!(fs::read(&dst).unwrap(), b"equal");
        fs::remove_file(src).unwrap();
        fs::remove_file(dst).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
