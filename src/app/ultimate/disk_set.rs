//! Ordered drive images for one live Ultimate connection.
use super::*;
use monkey_commander_infra::ultimate::{DriveStatus, is_disk_set_image};
use std::collections::HashSet;
use std::sync::Weak;

#[derive(Clone)]
pub(super) struct DiskMount {
    pub drive: Drive,
    pub expected: Option<String>,
    pub image: String,
}

pub(in crate::app) struct DiskSet {
    owner: Weak<UltimateClient>,
    drive: Drive,
    images: Vec<String>,
    confirmed: Option<usize>,
}

impl DiskSet {
    pub(in crate::app) fn belongs_to(&self, client: &Arc<UltimateClient>) -> bool {
        self.owner.ptr_eq(&Arc::downgrade(client))
    }

    pub(super) fn find<'a>(sets: &'a [Self], client: &Arc<UltimateClient>, drive: Drive) -> Option<&'a Self> {
        sets.iter().find(|set| set.for_drive(client, drive))
    }

    pub(super) fn for_drive(&self, client: &Arc<UltimateClient>, drive: Drive) -> bool {
        self.drive == drive && self.belongs_to(client)
    }

    pub(super) fn confirm_mount(&mut self, image: &str) {
        self.confirmed = self.images.iter().position(|path| path == image);
    }

    pub(super) fn invalidate(&mut self) {
        self.confirmed = None;
    }

    pub(super) fn observe(&mut self, drives: &[DriveStatus]) {
        if !drives.iter().any(|d| self.position(d).is_some()) { self.invalidate(); }
    }

    // A different member mounted outside the set may have unsaved writes.
    // Only offer to replace the last image we confirmed, checked by full path.
    fn position(&self, drive: &DriveStatus) -> Option<usize> {
        let index = self.confirmed?;
        (drive.drive == self.drive && drive.matches_image(&self.images[index])).then_some(index)
    }

    pub(super) fn controls(&self, ui: &mut Ui, drive: &DriveStatus) -> Option<DiskMount> {
        let current = self.position(drive);
        let count = self.images.len();
        let caption = match current {
            Some(index) => trf!("Диск {} из {}", "Disk {} of {}", index + 1, count),
            None => trf!("Набор дисков ({count}) неактивен.", "Disk set ({count}) is inactive."),
        };
        ui.label(caption);
        let previous = current.and_then(|i| i.checked_sub(1));
        let next = current.map(|i| i + 1).filter(|&i| i < count);
        let mut chosen = None;
        ui.horizontal_wrapped(|ui| {
            for (index, label) in [
                (previous, tr!("Предыдущий диск", "Previous disk")),
                (next, tr!("Следующий диск", "Next disk")),
            ] {
                if ui.add_enabled(index.is_some(), egui::Button::new(label)).clicked() {
                    chosen = index;
                }
            }
            if drive.enabled && drive.image_file.is_empty() && drive.image_path.is_empty()
                && ui.button(tr!("Подключить первый диск", "Mount first disk")).clicked()
            {
                chosen = Some(0);
            }
        });
        chosen.map(|index| DiskMount {
            drive: self.drive,
            expected: current.map(|i| self.images[i].clone()),
            image: self.images[index].clone(),
        })
    }
}

pub(super) struct SetEditor {
    images: Vec<String>,
    selected: usize,
    drive: Drive,
}

impl SetEditor {
    pub(super) fn from_paths(paths: &[PathBuf], site: &Site) -> Option<Self> {
        if paths.len() < 2 || site.protocol != Protocol::Ftp { return None; }
        let mut images = Vec::with_capacity(paths.len());
        let mut unique = HashSet::new();
        for path in paths {
            let (source, image) = remote_path::split(path)?;
            if source != *site || !is_disk_set_image(&image) || !unique.insert(image.to_uppercase())
            { return None; }
            images.push(image);
        }
        Some(Self { images, selected: 0, drive: Drive::A })
    }

    fn move_selected(&mut self, destination: usize) {
        self.images.swap(self.selected, destination);
        self.selected = destination;
    }

    pub(super) fn activate(self, client: &Arc<UltimateClient>, sets: &mut Vec<DiskSet>) {
        sets.retain(|s| !s.for_drive(client, self.drive));
        sets.push(DiskSet { owner: Arc::downgrade(client), drive: self.drive, images: self.images, confirmed: Some(0) });
    }

    pub(super) fn controls(
        &mut self, ui: &mut Ui, status: Option<Result<&PeripheralStatus, &String>>,
        sets: &[DiskSet], client: &Arc<UltimateClient>,
    ) -> Option<DiskMount> {
        ui.label(tr!("Порядок дисков", "Disk order"));
        egui::ScrollArea::vertical().id_salt("ultimate-set-order").max_height(160.0).show(ui, |ui| {
            for (index, image) in self.images.iter().enumerate() {
                let name = image.rsplit('/').next().unwrap_or(image);
                ui.selectable_value(&mut self.selected, index, format!("{}. {name}", index + 1)).on_hover_text(image);
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(self.selected > 0, egui::Button::new(tr!("Вверх", "Move up"))).clicked() {
                self.move_selected(self.selected - 1);
            }
            if ui.add_enabled(self.selected + 1 < self.images.len(), egui::Button::new(tr!("Вниз", "Move down"))).clicked() {
                self.move_selected(self.selected + 1);
            }
        });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            for drive in [Drive::A, Drive::B] {
                ui.radio_value(&mut self.drive, drive, drive_name(drive));
            }
        });
        ui.label(tr!("Образы подключаются только для чтения.", "Images mount read-only."));
        if let Some(Err(error)) = status {
            ui.colored_label(RED, trf!("Состояние дисководов недоступно: {error}", "Drive status unavailable: {error}"));
        }
        let selected = status.and_then(Result::ok)
            .and_then(|p| p.drives.iter().find(|d| d.drive == self.drive));
        let previous = DiskSet::find(sets, client, self.drive);
        let expected = selected.and_then(|d| previous.and_then(|set| set.position(d).map(|i| &set.images[i])));
        let ready = selected.is_some_and(|d| d.enabled && (expected.is_some() || (d.image_file.is_empty() && d.image_path.is_empty())));
        if !ready && status.is_some_and(|s| s.is_ok()) {
            let name = drive_name(self.drive);
            let reason = if selected.is_some_and(|d| d.enabled) {
                trf!("Сначала извлеките текущий образ из {name} в окне C64 Ultimate.", "Eject the current image from {name} in C64 Ultimate before starting this set.")
            } else {
                trf!("{name} отключён или недоступен.", "{name} is disabled or unavailable.")
            };
            ui.label(reason);
        }
        ui.add_enabled(ready, egui::Button::new(tr!("Подключить первый диск", "Mount first disk"))).clicked()
            .then(|| DiskMount { drive: self.drive, expected: expected.cloned(), image: self.images[0].clone() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client() -> Arc<UltimateClient> {
        Arc::new(UltimateClient::new("ultimate", 80, "").unwrap())
    }

    fn drive(folder: &str, file: &str) -> DriveStatus {
        DriveStatus {
            drive: Drive::A, enabled: true, bus_id: Some(8), model: None,
            image_path: folder.into(), image_file: file.into(),
        }
    }

    #[test]
    fn disk_sets_accept_distinct_images_from_one_ftp_site_and_track_the_live_drive() {
        let site = Site::parse_url("ftp://anonymous@ultimate").unwrap();
        let first = site.path("/SD/One.d64");
        let second = site.path("/SD/Two.g64");
        for paths in [
            vec![first.clone()],
            vec![first.clone(), site.path("/sd/ONE.D64")],
            vec![first.clone(), PathBuf::from("ftp://anonymous@different/SD/Two.d64")],
            vec![first.clone(), site.path("/SD/Folder./Two.d64")],
            vec![first.clone(), site.path("/SD/tune.sid")],
        ] {
            assert!(SetEditor::from_paths(&paths, &site).is_none());
        }
        let paths = [first, second];
        let connection = client();
        let mut sets = Vec::new();
        SetEditor::from_paths(&paths, &site).unwrap().activate(&connection, &mut sets);
        let mut b = SetEditor::from_paths(&paths, &site).unwrap();
        b.drive = Drive::B;
        b.activate(&connection, &mut sets);
        let mut reordered = SetEditor::from_paths(&paths, &site).unwrap();
        reordered.move_selected(1);
        reordered.activate(&connection, &mut sets);
        assert_eq!(sets.len(), 2);
        let set = DiskSet::find(&sets, &connection, Drive::A).unwrap();
        assert_eq!(set.position(&drive("/SD/", "Two.g64")), Some(0));
        assert_eq!(set.position(&drive("/SD/", "One.d64")), None);
        assert_eq!(set.position(&drive("/Other/", "One.d64")), None);
        assert!(DiskSet::find(&sets, &client(), Drive::A).is_none());
        assert_eq!(DiskSet::find(&sets, &connection, Drive::B).unwrap().images[0], "/SD/One.d64");
    }

    #[test]
    fn an_acknowledged_or_unconfirmed_power_off_invalidates_only_that_ultimates_disk_sets() {
        let active = client();
        let other = client();
        let target = UltimateTarget {
            live: Default::default(),
            wake: None,
            site: Site::parse_url("ftp://anonymous@ultimate").unwrap(), name: "C64".into(),
            http_port: 80, client: active.clone(),
        };
        for (command, invalidate) in [
            (Ok(Some(Notice::Acknowledged("Accepted".into()))), true),
            (Ok(Some(Notice::PowerOffUnconfirmed)), true),
            (Err("Unauthorized".into()), false),
        ] {
            let mut sets = Vec::from([(&active, Drive::A), (&active, Drive::B), (&other, Drive::A)]
                .map(|(owner, drive)| DiskSet {
                    owner: Arc::downgrade(owner), drive, images: vec!["/SD/One.d64".into()], confirmed: Some(0),
                }));
            let mut dialog = UltimateDialog::new(None, vec![target.clone()]);
            let (tx, receiver) = mpsc::channel();
            tx.send(Ok(Update { command, status: None, ports: None })).unwrap();
            dialog.pending = Some(Pending { replaces_game: true, receiver, changes_device: true, disk_change: Some(DiskChange::PowerOff), finish_on_exit: None });
            dialog.poll(&mut sets);
            assert!(dialog.pending.is_none());
            assert!(dialog.status.is_none());
            assert_eq!(dialog.error.is_none(), invalidate);
            assert_eq!(sets[0].confirmed.is_none(), invalidate);
            assert_eq!(sets[1].confirmed.is_none(), invalidate);
            assert_eq!(sets[2].confirmed, Some(0));
        }
    }

    #[test]
    fn disk_set_buttons_swap_both_ways_and_stop_at_ends_or_an_outside_mount() {
        let connection = client();
        let mut set = DiskSet {
            owner: Arc::downgrade(&connection), drive: Drive::A,
            images: vec!["/SD/One.d64".into(), "/SD/Two.d64".into()],
            confirmed: Some(0),
        };
        let ctx = egui::Context::default();
        let render = |set: &DiskSet, status: &DriveStatus, events| {
            let mut request = None;
            let mut out = ctx.run_ui(egui::RawInput {
                events, screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 400.0))),
                ..Default::default()
            }, |ui| { request = set.controls(ui, status); });
            out.textures_delta.clear();
            let text = out.shapes.into_iter().filter_map(|s| match s.shape {
                egui::Shape::Text(t) => Some((t.galley.job.text.clone(), t.pos + t.galley.size() * 0.5)),
                _ => None,
            }).collect::<std::collections::HashMap<_, _>>();
            (request, text)
        };
        let click = |set: &DiskSet, status: &DriveStatus, label: &str| {
            let pos = render(set, status, vec![]).1[label];
            let events = |pressed| vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
            }];
            assert!(render(set, status, events(true)).0.is_none());
            render(set, status, events(false)).0
        };
        let previous = tr!("Предыдущий диск", "Previous disk");
        let next = tr!("Следующий диск", "Next disk");
        let first = drive("/SD/", "One.d64");
        let second = drive("/SD/", "Two.d64");
        assert!(click(&set, &first, previous).is_none());
        let forward = click(&set, &first, next).unwrap();
        assert_eq!((forward.expected.as_deref(), forward.image.as_str()), (Some("/SD/One.d64"), "/SD/Two.d64"));
        assert!(click(&set, &second, previous).is_none());
        set.confirm_mount(&forward.image);
        assert!(click(&set, &second, next).is_none());
        let back = click(&set, &second, previous).unwrap();
        assert_eq!((back.expected.as_deref(), back.image.as_str()), (Some("/SD/Two.d64"), "/SD/One.d64"));
        let outside = drive("/Other/", "One.d64");
        set.observe(&[outside.clone()]);
        assert!(click(&set, &outside, previous).is_none());
        assert!(click(&set, &outside, next).is_none());
        assert!(click(&set, &second, previous).is_none());
    }
}
