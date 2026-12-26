//! Drive menus share the mount worker with the file pane. Read status on open.
use super::*;
use monkey_commander_infra::ultimate::{DriveModel, DriveStatus};

pub(super) fn key(target: &UltimateTarget, image: &str) -> String {
    format!(
        "{}:{}{}",
        target.site.host.to_ascii_lowercase(),
        target.http_port,
        image.to_ascii_lowercase()
    )
}

pub(super) fn label(mode: MountMode) -> &'static str {
    match mode {
        MountMode::ReadOnly => tr!("Только чтение", "Read-only"),
        MountMode::Temporary => tr!("Временно", "Temporary"),
        MountMode::ReadWrite => tr!("Чтение и запись", "Read/write"),
    }
}

pub(super) fn preference(
    settings: &config::Settings,
    target: &UltimateTarget,
    path: &str,
) -> MountMode {
    let key = key(target, path);
    if settings.temporary_images.contains(&key) {
        MountMode::Temporary
    } else if settings.writable_images.contains(&key) {
        MountMode::ReadWrite
    } else {
        MountMode::ReadOnly
    }
}

const MODES: [MountMode; 3] = [
    MountMode::ReadOnly,
    MountMode::ReadWrite,
    MountMode::Temporary,
];

fn eject_button() -> egui::Button<'static> {
    let fill = BLUE();
    let text = RichText::new(tr!("Извлечь", "Eject"))
        .font(semibold(13.))
        .color(crate::theme::on_accent(fill));
    egui::Button::new(text).fill(fill).min_size(vec2(72., 28.))
}

fn drive_controls(ui: &mut Ui, disk: &DriveStatus, ready: bool) -> Option<DriveControl> {
    if !disk.enabled {
        return None;
    }
    let mut change = None;
    let empty = disk.image_file.is_empty() && disk.image_path.is_empty();
    ui.add_enabled_ui(ready, |ui| {
        ui.horizontal(|ui| {
            if ui
                .button(tr!("Сброс дисковода", "Reset drive"))
                .on_hover_text(tr!(
                    "Дождитесь окончания записи.",
                    "Wait for disk activity to stop. Only this drive will reset."
                ))
                .clicked()
            {
                change = Some(DriveControl::Reset);
            }
            let current = disk.model.as_deref().unwrap_or("—");
            ui.add_enabled_ui(empty, |ui| {
                ui.menu_button(format!("{} {current}", tr!("Тип", "Type")), |ui| {
                    ui.set_width(218.);
                    ui.small(tr!(
                        "Смена типа заменит временное ПЗУ дисковода.",
                        "Changing type reloads the drive ROM and replaces any temporary ROM."
                    ));
                    ui.separator();
                    for model in [DriveModel::D1541, DriveModel::D1571, DriveModel::D1581] {
                        let selected = current == model.name();
                        if ui.selectable_label(selected, model.name()).clicked() && !selected {
                            change = Some(DriveControl::Model(model));
                            ui.close();
                        }
                    }
                });
            })
            .response
            .on_disabled_hover_text(tr!(
                "Сначала извлеките диск.",
                "Eject the disk before changing drive type."
            ));
        });
    });
    change
}

fn image_label(ui: &mut Ui, target: &UltimateTarget, disk: &DriveStatus, compact: bool) {
    let original = target.client.uploaded_disk_name(disk);
    let fallback = if compact {
        disk.image_file.rsplit('/').next().unwrap_or_default()
    } else {
        &disk.image_file
    };
    let name = original.as_deref().unwrap_or(fallback);
    let path = disk
        .device_image()
        .unwrap_or_else(|| disk.image_file.clone());
    let tip = if original.is_some() {
        format!("{name}\nUltimate: {path}")
    } else {
        path
    };
    ui.add(egui::Label::new(name).truncate()).on_hover_text(tip);
}

fn modes(ui: &mut Ui, mode: &mut MountMode) {
    let selected = MODES.iter().position(|m| m == mode).unwrap_or_default();
    if let Some(i) = segmented(ui, &MODES.map(label), selected) {
        *mode = MODES[i];
    }
}

#[derive(Default)]
pub(super) struct Options {
    mode: Option<MountMode>,
    remount: Option<(String, MountMode)>,
    destination: String,
    browser: Option<(String, MenuSnapshot<Vec<String>>)>,
}

impl Options {
    fn browse(&mut self, ui: &Ui, target: &UltimateTarget, path: String) {
        let site = target.site.clone();
        let ctx = ui.ctx().clone();
        let result = MenuSnapshot::default();
        self.browser = Some((path.clone(), result.clone()));
        std::thread::spawn(move || {
            let list = monkey_commander_infra::ftp::Remote::open(site, path)
                .and_then(|dir| dir.list(&Default::default()))
                .map(|items| {
                    items
                        .into_iter()
                        .filter_map(|(name, stat)| {
                            (stat.is_dir && !stat.is_link && !matches!(name.as_str(), "." | ".."))
                                .then_some(name)
                        })
                        .collect::<Vec<_>>()
                })
                .map_err(|e| e.to_string());
            let _ = result.set(list);
            ctx.request_repaint();
        });
    }

    fn destination(&mut self, ui: &mut Ui, target: &UltimateTarget, local: &Path) {
        let filename = local.file_name().unwrap_or_default().to_string_lossy();
        if self.destination.is_empty() && self.mode != Some(MountMode::ReadWrite) {
            self.destination = format!("/SD/Monkey Commander/Disks/{filename}");
        }
        ui.small(tr!(
            "Изменения сохраняются в новой копии на Ultimate. Существующие файлы не заменяются.",
            "Writes go to a new copy on the Ultimate. Existing files will not be replaced."
        ));
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.destination)
                    .desired_width((ui.available_width() - 125.).max(120.)),
            );
            if ui.button(tr!("Обзор…", "Browse…")).clicked() {
                self.browse(ui, target, "/".into());
            }
        });
        if let Some((folder, listing)) = self.browser.clone() {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(folder != "/", egui::Button::new("↑"))
                    .clicked()
                {
                    let parent = folder
                        .rsplit_once('/')
                        .map(|p| p.0)
                        .filter(|p| !p.is_empty())
                        .unwrap_or("/");
                    self.browse(ui, target, parent.into());
                }
                ui.add(egui::Label::new(&folder).truncate())
                    .on_hover_text(&folder);
            });
            match listing.get() {
                None => {
                    ui.spinner();
                }
                Some(Err(e)) => {
                    ui.colored_label(RED, e);
                }
                Some(Ok(entries)) => {
                    egui::ScrollArea::vertical()
                        .max_height(108.)
                        .id_salt("copy-folders")
                        .show(ui, |ui| {
                            for name in entries {
                                if ui.selectable_label(false, name).clicked() {
                                    self.browse(
                                        ui,
                                        target,
                                        format!("{}/{}", folder.trim_end_matches('/'), name),
                                    );
                                }
                            }
                        });
                }
            }
            ui.horizontal(|ui| {
                let valid = folder != "/"
                    && !folder.to_ascii_lowercase().starts_with("/temp/")
                    && !folder.eq_ignore_ascii_case("/temp")
                    && matches!(listing.get(), Some(Ok(_)));
                if ui
                    .add_enabled(
                        valid,
                        egui::Button::new(tr!("Выбрать папку", "Use this folder")),
                    )
                    .clicked()
                {
                    let name = self
                        .destination
                        .rsplit('/')
                        .next()
                        .filter(|n| !n.is_empty())
                        .unwrap_or(&filename);
                    self.destination = format!("{folder}/{name}");
                    self.browser = None;
                }
                if ui.button(tr!("Отмена", "Cancel")).clicked() {
                    self.browser = None;
                }
            });
        }
    }

    pub(super) fn card(
        &mut self,
        ui: &mut Ui,
        target: &UltimateTarget,
        disk: &DriveStatus,
        source: Option<&MediaSource>,
        settings: &config::Settings,
    ) -> Option<Request> {
        let mut request = None;
        let mounted = !disk.image_file.is_empty();
        let drive = disk.drive;
        ui.horizontal(|ui| {
            let name = drive_name(drive);
            ui.strong(
                disk.bus_id
                    .map_or_else(|| name.to_string(), |id| format!("{name} ({id})")),
            );
            if !disk.enabled {
                ui.weak(tr!("Отключён", "Disabled"));
            } else if !mounted {
                ui.weak(tr!("Пусто", "Empty"));
            } else {
                badge(ui, target.client.last_mount_mode(disk));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if disk.enabled && mounted {
                    if ui.add(eject_button()).clicked() {
                        request = Some(Request::Eject(drive));
                    }
                } else if ui.button(power_label(disk.enabled)).clicked() {
                    request = Some(Request::DriveCommand(
                        drive,
                        DriveControl::Power(!disk.enabled),
                    ));
                }
            });
        });
        if let Some(control) = drive_controls(ui, disk, true) {
            request = Some(Request::DriveCommand(drive, control));
        }
        if !disk.enabled {
            return request;
        }
        if mounted {
            let path = disk.device_image();
            image_label(ui, target, disk, false);
            if target.client.last_mount_mode(disk) == Some(MountMode::Temporary) {
                ui.colored_label(
                    BLUE(),
                    tr!(
                        "Извлечение или замена удалит временные изменения.",
                        "Ejecting or remounting discards temporary writes."
                    ),
                );
            }
            if let Some(image) = path {
                if self.remount.as_ref().is_none_or(|(p, _)| *p != image) {
                    self.remount = Some((
                        image.clone(),
                        target.client.last_mount_mode(disk).unwrap_or_default(),
                    ));
                }
                ui.horizontal_wrapped(|ui| {
                    let mode = &mut self.remount.as_mut().unwrap().1;
                    modes(ui, mode);
                    if ui.button(tr!("Переподключить", "Remount")).clicked() {
                        request = Some(Request::Remount(drive, image, *mode));
                    }
                });
            }
        }
        if let Some(source) = source {
            if let MediaSource::Device(path) = source
                && disk.matches_image(path)
            {
                return request;
            }
            if mounted {
                ui.separator();
                ui.strong(tr!("Выбранный образ", "Selected image"));
            }
            let mut mode = self.mode.unwrap_or_else(|| match source {
                MediaSource::Device(path) => preference(settings, target, path),
                _ => MountMode::ReadOnly,
            });
            modes(ui, &mut mode);
            let copy = matches!(source, MediaSource::Local(_)) && mode == MountMode::ReadWrite;
            match (source, mode) {
                (MediaSource::Local(local), MountMode::ReadWrite) => {
                    self.destination(ui, target, local)
                }
                (_, MountMode::ReadWrite) => {
                    ui.small(tr!(
                        "Запись изменяет файл на Ultimate.",
                        "Writes change the image on the Ultimate."
                    ));
                }
                (_, MountMode::Temporary) => {
                    ui.small(tr!(
                        "Запись только в память до извлечения.",
                        "Writes stay in memory and are lost on eject or remount."
                    ));
                }
                _ => {
                    ui.small(tr!("Изменения запрещены.", "Disk writes are blocked."));
                }
            }
            self.mode = Some(mode);
            let text = if copy {
                tr!("Копировать и подключить", "Copy and mount")
            } else if mounted {
                tr!("Заменить диск", "Replace disk")
            } else {
                tr!("Подключить диск", "Mount disk")
            };
            if ui
                .add_enabled(
                    !copy || (self.browser.is_none() && !self.destination.is_empty()),
                    egui::Button::new(text),
                )
                .clicked()
            {
                request = Some(match (source, mode) {
                    (MediaSource::Local(path), MountMode::ReadWrite) => {
                        Request::CopyMount(disk.clone(), path.clone(), self.destination.clone())
                    }
                    _ => Request::Perform(MediaAction::Mount { drive, mode }, source.clone()),
                });
            }
        }
        request
    }
}

fn power_label(enabled: bool) -> &'static str {
    if enabled {
        tr!("Отключить дисковод", "Disable drive")
    } else {
        tr!("Включить дисковод", "Enable drive")
    }
}

pub(super) fn badge(ui: &mut Ui, mode: Option<MountMode>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.;
        let color = if mode == Some(MountMode::ReadWrite) {
            BLUE()
        } else {
            TEXT_SOFT()
        };
        if let Some(mode) = mode {
            let (r, _) = ui.allocate_exact_size(vec2(14., 16.), Sense::hover());
            let p = ui.painter();
            let c = r.center();
            let stroke = Stroke::new(1.5, color);
            p.rect_stroke(
                Rect::from_center_size(c + vec2(0., 3.), vec2(11., 8.)),
                2.,
                stroke,
                egui::StrokeKind::Inside,
            );
            let end = if mode == MountMode::ReadOnly {
                -1.
            } else {
                -4.
            };
            p.add(egui::Shape::line(
                vec![
                    c + vec2(-3., -1.),
                    c + vec2(-3., -5.),
                    c + vec2(-1., -7.),
                    c + vec2(1., -7.),
                    c + vec2(3., -5.),
                    c + vec2(3., end),
                ],
                stroke,
            ));
            ui.label(RichText::new(label(mode)).font(semibold(12.)).color(color));
            ui.small(tr!("при подключении", "at mount"));
        } else {
            ui.small(tr!("Защита неизвестна", "Protection unknown"));
        }
    })
    .response
    .on_hover_text(tr!(
        "Устройство не сообщает режим. Показан последний выбор в этом подключении.",
        "The Ultimate omits the current mode. This shows the last mount on this connection."
    ));
}

fn set_controls(ui: &mut Ui, set: &DiskSet, current: usize) -> Option<PaneCommand> {
    let mut command = None;
    let count = set.images.len();
    let position = trf!("Диск {} из {}", "Disk {} of {}", current + 1, count);
    let width = ui.available_width();
    ui.horizontal(|ui| {
        ui.add_sized(
            [width - 120., 24.],
            egui::Label::new(RichText::new(&set.name).font(semibold(13.)).color(BLUE()))
                .truncate()
                .halign(egui::Align::LEFT),
        )
        .on_hover_text(&set.name);
        ui.menu_button(position, |ui| {
            ui.set_width(242.);
            menu_scroll(ui, |ui| {
                for (i, (name, action)) in set.menu_items().enumerate() {
                    if ui
                        .add(egui::Button::selectable(action.is_none(), name).truncate())
                        .on_hover_text(&set.images[i])
                        .clicked()
                        && action.is_some()
                    {
                        command = action;
                        ui.close();
                    }
                }
            });
        });
    });
    ui.horizontal(|ui| {
        let w = (width - ui.spacing().item_spacing.x) * 0.5;
        for (next, title) in [
            (false, tr!("Предыдущий диск", "Previous disk")),
            (true, tr!("Следующий диск", "Next disk")),
        ] {
            let action = set.step(next);
            let highlighted = next && action.is_some();
            let mut text = RichText::new(title).font(semibold(13.));
            if highlighted {
                text = text.color(crate::theme::on_accent(BLUE()));
            }
            let button = egui::Button::new(text)
                .min_size(vec2(w, 30.))
                .fill(if highlighted { BLUE() } else { INPUT_BG() })
                .stroke(Stroke::new(
                    1.,
                    if highlighted {
                        BLUE()
                    } else {
                        crate::theme::FIELD_BORDER()
                    },
                ));
            if ui.add_enabled(action.is_some(), button).clicked()
                && let Some(mount) = action
            {
                command = Some(PaneCommand::SelectDisk(
                    set.drive,
                    set.images[current].clone(),
                    mount.image,
                ));
            }
        }
    });
    command
}

fn drive_card(
    ui: &mut Ui,
    target: &UltimateTarget,
    disk: &DriveStatus,
    ready: bool,
    sets: &[DiskSet],
) -> Option<PaneCommand> {
    let mut command = None;
    let mounted = disk.enabled && !disk.image_file.is_empty();
    let mut title = drive_name(disk.drive).to_string();
    if let Some(bus) = disk.bus_id {
        title.push_str(&format!(" ({bus})"));
    }
    ui.horizontal(|ui| {
        let (dot, _) = ui.allocate_exact_size(vec2(9., 12.), egui::Sense::hover());
        ui.painter().circle_filled(
            dot.center(),
            3.5,
            if disk.enabled { GREEN } else { TEXT_SOFT() },
        );
        ui.label(RichText::new(title).font(semibold(14.)));
        if !mounted {
            ui.weak(if disk.enabled {
                tr!("Пусто", "Empty")
            } else {
                tr!("Отключён", "Disabled")
            });
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if mounted {
                let eject = egui::Button::new(tr!("Извлечь", "Eject"))
                    .min_size(vec2(66., 26.))
                    .stroke(Stroke::new(1., crate::theme::FIELD_BORDER()));
                if ui
                    .add_enabled(ready, eject)
                    .on_hover_text(tr!(
                        "Дождитесь завершения записи. Временные изменения будут потеряны.",
                        "Wait for disk activity to stop. Ejecting discards temporary writes."
                    ))
                    .clicked()
                {
                    command = Some(PaneCommand::Eject(disk.drive));
                }
            } else if ui
                .add_enabled(ready, egui::Button::new(power_label(disk.enabled)))
                .clicked()
            {
                command = Some(PaneCommand::DriveCommand(
                    disk.drive,
                    DriveControl::Power(!disk.enabled),
                ));
            }
        });
    });
    if mounted {
        image_label(ui, target, disk, true);
        let mode = target.client.last_mount_mode(disk);
        badge(ui, mode);
        if let Some(set) = DiskSet::find(sets, &target.client, disk.drive)
            && let Some(current) = set.position(disk)
        {
            ui.separator();
            if let Some(action) = ui
                .add_enabled_ui(ready, |ui| set_controls(ui, set, current))
                .inner
            {
                command = Some(action);
            }
        }
        ui.separator();
        if let Some(image) = disk.device_image() {
            let width = ui.available_width();
            let half = (width - ui.spacing().item_spacing.x) / 2.;
            let mut remount = |ui: &mut Ui, next, title: &str, w| {
                let active = mode == Some(next);
                let button = egui::Button::new(RichText::new(title).font(semibold(12.)))
                    .min_size(vec2(w, 26.))
                    .fill(if active { BLUE_SOFT() } else { INPUT_BG() })
                    .stroke(Stroke::new(
                        1.,
                        if active {
                            BLUE()
                        } else {
                            crate::theme::FIELD_BORDER()
                        },
                    ));
                if ui.add_enabled(ready, button).clicked() {
                    command = Some(PaneCommand::Remount(disk.drive, image.clone(), next));
                }
            };
            ui.horizontal(|ui| {
                remount(
                    ui,
                    MountMode::ReadOnly,
                    tr!("Только чтение", "Remount read-only"),
                    half,
                );
                remount(
                    ui,
                    MountMode::ReadWrite,
                    tr!("Чтение и запись", "Remount read/write"),
                    half,
                );
            });
            remount(
                ui,
                MountMode::Temporary,
                tr!("Временно до извлечения", "Remount with temporary writes"),
                width,
            );
        } else {
            ui.small(tr!(
                "Нужен полный путь на Ultimate.",
                "Remount requires a full Ultimate image path."
            ));
        }
    }
    if let Some(control) = drive_controls(ui, disk, ready) {
        command = Some(PaneCommand::DriveCommand(disk.drive, control));
    }
    command
}

type Snapshot = MenuSnapshot<Vec<DriveStatus>>;

pub(super) const WIDTH: f32 = 318.;

pub(super) fn menu(
    ui: &mut Ui,
    target: &UltimateTarget,
    ready: bool,
    sets: &[DiskSet],
) -> Option<PaneCommand> {
    ui.set_width(WIDTH);
    menu_style(ui, WIDTH);
    ui.spacing_mut().button_padding = vec2(5., 4.);
    ui.spacing_mut().item_spacing = vec2(6., 5.);
    let id = ui.make_persistent_id((
        "mounted-images",
        &target.site,
        target.http_port,
        Arc::as_ptr(&target.client),
    ));
    let snapshot = menu_snapshot(ui, target, id, UltimateClient::drives);
    let mut command = None;
    match snapshot.get() {
        None => {
            ui.spinner();
        }
        Some(Err(error)) => {
            ui.colored_label(RED, error);
        }
        Some(Ok(drives)) => {
            if drives.is_empty() {
                ui.weak(tr!("Нет дисководов", "No drives reported"));
            }
            for disk in drives {
                ui.push_id(disk.drive as u8, |ui| {
                    egui::Frame::new()
                        .corner_radius(8)
                        .inner_margin(9)
                        .stroke(Stroke::new(1., crate::theme::FIELD_BORDER()))
                        .fill(INPUT_BG().gamma_multiply(0.45))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            if let Some(action) = drive_card(ui, target, disk, ready, sets) {
                                command = Some(action);
                            }
                        });
                });
            }
            if drives.iter().any(|d| d.device_image().is_some()) {
                ui.add(egui::Label::new(RichText::new(tr!(
                    "Дождитесь конца записи. Режим запоминается. При записи изменяется файл образа.",
                    "Wait for disk activity to stop. Read/write changes the file. Remounting discards temporary writes."
                )).small()).wrap());
            }
        }
    }
    if command.is_some() {
        ui.data_mut(|d| d.remove::<(u64, Snapshot)>(id));
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_card_offers_a_verified_copy_or_temporary_upload() {
        let ctx = egui::Context::default();
        let target = UltimateTarget {
            accent: None,
            live: Default::default(),
            wake: None,
            site: Site::parse_url("ftp://anonymous@ultimate").unwrap(),
            name: "Test".into(),
            http_port: 80,
            client: Arc::new(UltimateClient::new("ultimate", 80, "").unwrap()),
        };
        let disk = DriveStatus {
            drive: Drive::A,
            enabled: true,
            bus_id: Some(8),
            model: None,
            image_file: String::new(),
            image_path: String::new(),
        };
        let mut options = Options::default();
        let source = MediaSource::Local("GEOS Boot Disk.d64".into());
        let settings = config::Settings::default();
        let mut frame = |events| {
            let mut command = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(560., 500.))),
                    ..Default::default()
                },
                |ui| {
                    command = options.card(ui, &target, &disk, Some(&source), &settings);
                },
            );
            output.textures_delta.clear();
            let labels = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => {
                        Some((t.galley.job.text.clone(), t.pos + t.galley.size() * 0.5))
                    }
                    _ => None,
                })
                .collect::<std::collections::HashMap<_, _>>();
            (command, labels)
        };
        let mut click = |title: &str| {
            let pos = frame(vec![]).1[title];
            let mut result = None;
            for pressed in [true, false] {
                result = frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ])
                .0;
            }
            result
        };
        assert!(matches!(
            click(tr!("Сброс дисковода", "Reset drive")),
            Some(Request::DriveCommand(Drive::A, DriveControl::Reset))
        ));
        assert!(click(label(MountMode::ReadWrite)).is_none());
        assert!(
            matches!(click(tr!("Копировать и подключить","Copy and mount")),
            Some(Request::CopyMount(_, _, dest)) if dest == "/SD/Monkey Commander/Disks/GEOS Boot Disk.d64")
        );
        assert!(click(label(MountMode::Temporary)).is_none());
        assert!(matches!(
            click(tr!("Подключить диск", "Mount disk")),
            Some(Request::Perform(
                MediaAction::Mount {
                    drive: Drive::A,
                    mode: MountMode::Temporary
                },
                MediaSource::Local(_)
            ))
        ));
    }
}
