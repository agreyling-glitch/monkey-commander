//! Ordered drive images for one live Ultimate connection.
use super::*;
use monkey_commander_infra::ultimate::{DriveStatus, is_disk_set_image};
use std::collections::HashSet;
use std::sync::Weak;

use crate::config::SavedDiskSet;

fn device_key(target: &UltimateTarget) -> String {
    if let Some(wake) = &target.wake {
        format!("wifi:{}", wake.mac().to_ascii_lowercase())
    } else {
        format!(
            "{}:{}",
            target.site.host.to_ascii_lowercase(),
            target.http_port
        )
    }
}

fn valid(images: &[String]) -> bool {
    let mut seen = HashSet::new();
    images.len() >= 2
        && images
            .iter()
            .all(|p| is_disk_set_image(p) && seen.insert(p.to_uppercase()))
}

// Match explicit side labels before falling back to a trailing number.
// Include the parent and file extension in the group identity.
fn numbered(path: &str) -> Option<(String, String, u32)> {
    let (parent, file) = path.rsplit_once('/')?;
    let (stem, ext) = file.rsplit_once('.')?;
    let pattern = static_number_pattern();
    let captures = pattern.captures(stem)?;
    let title = captures[1].trim_end_matches([' ', '.', '-', '_']);
    let index = &captures[3];
    let n = index.parse().ok().or_else(|| {
        (captures.get(2).is_some() && index.len() == 1 && index.as_bytes()[0].is_ascii_alphabetic())
            .then(|| (index.as_bytes()[0].to_ascii_uppercase() - b'A' + 1) as u32)
    })?;
    let group = format!(
        "{parent}/{title}|{}|{ext}",
        captures.get(2).map_or("", |m| m.as_str())
    )
    .to_lowercase();
    Some((group, title.to_string(), n))
}

fn static_number_pattern() -> &'static regex::Regex {
    static PATTERN: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    PATTERN.get_or_init(||regex::Regex::new(r"(?i)^(.*?)(?:(?:^|[ ._-]+)(side|disk|disc|part)[ ._-]*|[ ._-]+|\s*[\[(](?:disk|disc|side)?\s*)([0-9]+|[a-z])(?:\s*(?:of|/)\s*[0-9]+)?[\])]?$").unwrap())
}

pub(super) fn proposal(panel: &Panel, path: &Path) -> Option<Vec<PathBuf>> {
    if panel.marked.len() > 1 {
        return panel
            .marked
            .contains(path)
            .then(|| selected_disk_set(&panel.path, &panel.all, &panel.marked))
            .flatten();
    }
    siblings(panel, path)
}

pub(in crate::app) fn siblings(panel: &Panel, path: &Path) -> Option<Vec<PathBuf>> {
    let (site, image) = remote_path::split(path)?;
    if !is_disk_set_image(&image) {
        return None;
    }
    let (group, _, _) = numbered(&image)?;
    let mut found: Vec<_> = panel
        .all
        .iter()
        .filter_map(|entry| {
            if entry.is_dir || entry.is_parent {
                return None;
            }
            let (source, p) = remote_path::split(&entry.path)?;
            if source != site || !is_disk_set_image(&p) {
                return None;
            }
            let (key, _, n) = numbered(&p)?;
            (key == group).then_some((n, entry.path.clone()))
        })
        .collect();
    found.sort_by_key(|(n, _)| *n);
    (found.len() > 1 && found.windows(2).all(|w| w[0].0 != w[1].0))
        .then(|| found.into_iter().map(|(_, p)| p).collect())
}

pub(in crate::app) struct Restore {
    owner: Weak<UltimateClient>,
    saved: Vec<SavedDiskSet>,
    status: Receiver<Result<Vec<DriveStatus>, String>>,
}

fn restored(
    s: &SavedDiskSet,
    client: &Arc<UltimateClient>,
    drives: &[DriveStatus],
) -> Option<DiskSet> {
    let drive = if s.drive_b { Drive::B } else { Drive::A };
    let image = s.images.get(s.active?)?;
    if !valid(&s.images)
        || !drives
            .iter()
            .any(|d| d.drive == drive && d.enabled && d.matches_image(image))
    {
        return None;
    }
    Some(DiskSet {
        owner: Arc::downgrade(client),
        drive,
        images: s.images.clone(),
        name: s.name.clone(),
        confirmed: s.active,
    })
}

impl MonkeyCommanderApp {
    pub(in crate::app) fn restore_disk_sets(&mut self, ctx: &egui::Context) {
        let Some(target) = self.ultimate_sessions.last() else {
            return;
        };
        let key = device_key(target);
        let saved: Vec<_> = self
            .settings
            .disk_sets
            .iter()
            .filter(|s| s.device == key && s.active.is_some())
            .cloned()
            .collect();
        if saved.is_empty() {
            return;
        }
        let client = target.client.clone();
        let owner = Arc::downgrade(&client);
        let (tx, status) = mpsc::channel();
        let wake = waker(ctx);
        if std::thread::Builder::new()
            .name("restore-disk-set".into())
            .spawn(move || {
                let _ = tx.send(client.drives());
                wake.wake();
            })
            .is_ok()
        {
            self.restoring_sets.push(Restore {
                owner,
                saved,
                status,
            });
        }
    }

    pub(in crate::app) fn poll_disk_restores(&mut self) {
        self.restoring_sets.retain(|r| {
            let Some(t) = self
                .ultimate_sessions
                .iter()
                .find(|t| r.owner.as_ptr() == Arc::as_ptr(&t.client))
            else {
                return false;
            };
            let drives = match r.status.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return true,
                Ok(Ok(drives)) => drives,
                _ => return false,
            };
            for s in &r.saved {
                if self.settings.disk_sets.contains(s)
                    && let Some(set) = restored(s, &t.client, &drives)
                    && DiskSet::find(&self.ultimate_disk_sets, &t.client, set.drive).is_none()
                {
                    self.ultimate_disk_sets.push(set);
                }
            }
            false
        });
    }

    pub(super) fn remember_disk_sets(&mut self, target: &UltimateTarget) {
        let mut changed = false;
        let key = device_key(target);
        for set in self
            .ultimate_disk_sets
            .iter()
            .filter(|s| s.belongs_to(&target.client))
        {
            let mut found = false;
            for saved in self
                .settings
                .disk_sets
                .iter_mut()
                .filter(|s| s.device == key && s.drive_b == (set.drive == Drive::B))
            {
                let same = saved.name.eq_ignore_ascii_case(&set.name) && saved.images == set.images;
                found |= same;
                let active = if same { set.confirmed } else { None };
                changed |= saved.active != active;
                saved.active = active;
            }
            if !found && set.confirmed.is_some() {
                self.settings.disk_sets.push(SavedDiskSet {
                    device: key.clone(),
                    name: set.name.clone(),
                    drive_b: set.drive == Drive::B,
                    images: set.images.clone(),
                    active: set.confirmed,
                });
                changed = true;
            }
        }
        if changed {
            self.save_settings();
        }
    }
}

#[derive(Clone)]
pub(super) struct DiskMount {
    pub run: bool,
    pub drive: Drive,
    pub expected: Option<String>,
    pub image: String,
}

#[derive(Clone)]
pub(in crate::app) struct DiskSet {
    pub(super) name: String,
    pub(super) owner: Weak<UltimateClient>,
    pub(super) drive: Drive,
    pub(super) images: Vec<String>,
    pub(super) confirmed: Option<usize>,
}

impl DiskSet {
    pub(super) fn menu_items(&self) -> impl Iterator<Item = (String, Option<PaneCommand>)> + '_ {
        self.images.iter().enumerate().map(|(i, p)| {
            let label = format!("{}. {}", i + 1, p.rsplit('/').next().unwrap_or(p));
            (
                label,
                self.switch(i)
                    .map(|m| PaneCommand::SelectDisk(m.drive, m.expected.unwrap(), m.image)),
            )
        })
    }

    pub(super) fn selection(&self, expected: &str, image: &str) -> Option<DiskMount> {
        if self.images.get(self.confirmed?)? != expected {
            return None;
        }
        self.switch(self.images.iter().position(|p| p == image)?)
    }

    pub(in crate::app) fn belongs_to(&self, client: &Arc<UltimateClient>) -> bool {
        self.owner.ptr_eq(&Arc::downgrade(client))
    }

    pub(super) fn find<'a>(
        sets: &'a [Self],
        client: &Arc<UltimateClient>,
        drive: Drive,
    ) -> Option<&'a Self> {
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
        if !drives.iter().any(|d| self.position(d).is_some()) {
            self.invalidate();
        }
    }

    // A different member mounted outside the set may have unsaved writes.
    // Only offer to replace the last image we confirmed, checked by full path.
    pub(super) fn position(&self, drive: &DriveStatus) -> Option<usize> {
        let index = self.confirmed?;
        (drive.drive == self.drive && drive.matches_image(&self.images[index])).then_some(index)
    }

    pub(super) fn step(&self, next: bool) -> Option<DiskMount> {
        let i = self.confirmed?;
        self.switch(if next { i + 1 } else { i.checked_sub(1)? })
    }

    pub(super) fn live_controls(&self, ui: &mut Ui) -> Option<DiskMount> {
        let i = self.confirmed?;
        let mut mount = None;
        ui.horizontal(|ui| {
            for (next, label) in [
                (false, tr!("Предыдущий диск", "Previous disk")),
                (true, tr!("Следующий диск", "Next disk")),
            ] {
                let action = self.step(next);
                if ui
                    .add_enabled(action.is_some(), egui::Button::new(label))
                    .on_hover_text("Alt+Left / Alt+Right · Drive A first")
                    .clicked()
                {
                    mount = action;
                }
            }
            egui::ComboBox::from_id_salt(("disk", self.drive == Drive::B))
                .selected_text(format!(
                    "{} · {} · {}/{}",
                    drive_name(self.drive),
                    self.name,
                    i + 1,
                    self.images.len()
                ))
                .show_ui(ui, |ui| {
                    for (n, path) in self.images.iter().enumerate() {
                        if ui
                            .selectable_label(i == n, path.rsplit('/').next().unwrap_or(path))
                            .on_hover_text(path)
                            .clicked()
                        {
                            mount = self.switch(n);
                        }
                    }
                });
        });
        mount
    }

    pub(super) fn switch(&self, i: usize) -> Option<DiskMount> {
        let current = self.confirmed?;
        if current == i {
            return None;
        }
        Some(DiskMount {
            run: false,
            drive: self.drive,
            expected: Some(self.images.get(current)?.clone()),
            image: self.images.get(i)?.clone(),
        })
    }

    pub(super) fn controls(&self, ui: &mut Ui, drive: &DriveStatus) -> Option<DiskMount> {
        let current = self.position(drive);
        let count = self.images.len();
        let caption = match current {
            Some(index) => trf!("Диск {} из {}", "Disk {} of {}", index + 1, count),
            None => trf!(
                "Набор дисков ({count}) неактивен.",
                "Disk set ({count}) is inactive."
            ),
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
                if ui
                    .add_enabled(index.is_some(), egui::Button::new(label))
                    .clicked()
                {
                    chosen = index;
                }
            }
            if drive.enabled
                && drive.image_file.is_empty()
                && drive.image_path.is_empty()
                && ui
                    .button(tr!("Подключить первый диск", "Mount first disk"))
                    .clicked()
            {
                chosen = Some(0);
            }
        });
        chosen.map(|index| DiskMount {
            run: false,
            drive: self.drive,
            expected: current.map(|i| self.images[i].clone()),
            image: self.images[index].clone(),
        })
    }
}

impl PartialEq for DiskSet {
    fn eq(&self, other: &Self) -> bool {
        self.owner.ptr_eq(&other.owner)
            && self.drive == other.drive
            && self.confirmed == other.confirmed
            && self.name == other.name
            && self.images == other.images
    }
}

pub(super) struct SetEditor {
    name: String,
    images: Vec<String>,
    selected: usize,
    drive: Drive,
}

impl SetEditor {
    pub(super) fn from_paths(paths: &[PathBuf], site: &Site) -> Option<Self> {
        if paths.len() < 2 || site.protocol != Protocol::Ftp {
            return None;
        }
        let mut images = Vec::with_capacity(paths.len());
        let mut unique = HashSet::new();
        for path in paths {
            let (source, image) = remote_path::split(path)?;
            if source != *site || !is_disk_set_image(&image) || !unique.insert(image.to_uppercase())
            {
                return None;
            }
            images.push(image);
        }
        let mut name = images[0].rsplit('/').next()?.rsplit_once('.')?.0.to_owned();
        if let Some((group, title, _)) = numbered(&images[0])
            && images
                .iter()
                .all(|p| numbered(p).is_some_and(|(g, _, _)| g == group))
        {
            images.sort_by_cached_key(|p| numbered(p).unwrap().2);
            if !title.is_empty() {
                name = title;
            }
        }
        Some(Self {
            name,
            images,
            selected: 0,
            drive: Drive::A,
        })
    }

    fn load(s: &SavedDiskSet) -> Self {
        Self {
            name: s.name.clone(),
            images: s.images.clone(),
            selected: s.active.filter(|i| *i < s.images.len()).unwrap_or(0),
            drive: if s.drive_b { Drive::B } else { Drive::A },
        }
    }
    pub(super) fn library(target: &UltimateTarget, saved: &[SavedDiskSet]) -> Self {
        let key = device_key(target);
        saved
            .iter()
            .filter(|s| s.device == key && valid(&s.images))
            .max_by_key(|s| (s.active.is_some(), !s.drive_b))
            .map(Self::load)
            .unwrap_or(Self {
                name: String::new(),
                images: vec![],
                selected: 0,
                drive: Drive::A,
            })
    }

    fn move_selected(&mut self, destination: usize) {
        self.images.swap(self.selected, destination);
        self.selected = destination;
    }

    pub(super) fn activate(self, client: &Arc<UltimateClient>, sets: &mut Vec<DiskSet>) {
        sets.retain(|s| !s.for_drive(client, self.drive));
        sets.push(DiskSet {
            name: self.name.trim().into(),
            owner: Arc::downgrade(client),
            drive: self.drive,
            images: self.images,
            confirmed: Some(0),
        });
    }

    pub(super) fn controls(
        &mut self,
        ui: &mut Ui,
        status: Option<Result<&PeripheralStatus, &String>>,
        sets: &mut Vec<DiskSet>,
        target: &UltimateTarget,
        saved: &mut Vec<SavedDiskSet>,
        changed: &mut bool,
    ) -> Option<DiskMount> {
        let client = &target.client;
        let key = device_key(target);
        egui::ComboBox::from_id_salt("saved-disk-sets")
            .selected_text(tr!("Наборы дисков", "Saved disk sets"))
            .show_ui(ui, |ui| {
                for s in saved.iter().filter(|s| s.device == key && valid(&s.images)) {
                    let label = format!("{} · {}", s.name, if s.drive_b { "B" } else { "A" });
                    if ui
                        .selectable_label(
                            self.name == s.name && (self.drive == Drive::B) == s.drive_b,
                            label,
                        )
                        .clicked()
                    {
                        *self = Self::load(s);
                    }
                }
            });
        if self.images.is_empty() {
            ui.label(tr!("Выберите пронумерованный образ или отметьте несколько образов в FTP-панели.","Select a numbered disk or mark multiple images in the C64 FTP pane, then choose Create disk set…"));
            return None;
        }
        ui.horizontal(|ui| {
            ui.label(tr!("Название", "Set name"));
            ui.text_edit_singleline(&mut self.name);
        });
        ui.label(tr!("Порядок дисков", "Disk order"));
        egui::ScrollArea::vertical()
            .id_salt("ultimate-set-order")
            .max_height(160.0)
            .show(ui, |ui| {
                for (index, image) in self.images.iter().enumerate() {
                    let name = image.rsplit('/').next().unwrap_or(image);
                    ui.selectable_value(
                        &mut self.selected,
                        index,
                        format!("{}. {name}", index + 1),
                    )
                    .on_hover_text(image);
                }
            });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    self.selected > 0,
                    egui::Button::new(tr!("Вверх", "Move up")),
                )
                .clicked()
            {
                self.move_selected(self.selected - 1);
            }
            if ui
                .add_enabled(
                    self.selected + 1 < self.images.len(),
                    egui::Button::new(tr!("Вниз", "Move down")),
                )
                .clicked()
            {
                self.move_selected(self.selected + 1);
            }
        });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            for drive in [Drive::A, Drive::B] {
                ui.radio_value(&mut self.drive, drive, drive_name(drive));
            }
        });
        ui.label(tr!(
            "Образы подключаются только для чтения.",
            "Images mount read-only."
        ));
        if let Some(Err(error)) = status {
            ui.colored_label(
                RED,
                trf!(
                    "Состояние дисководов недоступно: {error}",
                    "Drive status unavailable: {error}"
                ),
            );
        }
        let selected = status
            .and_then(Result::ok)
            .and_then(|p| p.drives.iter().find(|d| d.drive == self.drive));
        let name = self.name.trim();
        let existing = saved.iter().position(|s| {
            s.device == key
                && s.drive_b == (self.drive == Drive::B)
                && s.name.eq_ignore_ascii_case(name)
        });
        if name.is_empty() {
            return None;
        }
        if let Some(i) = existing {
            if saved[i].images != self.images {
                ui.label(tr!(
                    "Введите новое название.",
                    "Choose another name to save a different disk order or set."
                ));
                return None;
            }
            if ui
                .button(tr!("Удалить набор", "Forget set"))
                .on_hover_text("Keeps all files and leaves the mounted disk in place.")
                .clicked()
            {
                saved.remove(i);
                sets.retain(|s| {
                    !(s.for_drive(client, self.drive) && s.name.eq_ignore_ascii_case(name))
                });
                *self = Self::library(target, saved);
                *changed = true;
                return None;
            }
        } else if ui.button(tr!("Сохранить набор", "Save set")).clicked() {
            saved.push(SavedDiskSet {
                device: key,
                name: name.into(),
                drive_b: self.drive == Drive::B,
                images: self.images.clone(),
                active: None,
            });
            *changed = true;
        }
        // Allow a user who started a demo outside the set to join it in place.
        // No mount or program launch is sent for this operation.
        if let Some(d) = selected
            && let Some(i) = self.images.iter().position(|p| d.matches_image(p))
            && !DiskSet::find(sets, client, self.drive).is_some_and(|s| {
                s.images == self.images
                    && s.name.eq_ignore_ascii_case(name)
                    && s.position(d) == Some(i)
            })
        {
            ui.label(tr!(
                "Сохраните изменения перед сменой диска.",
                "Save any disk changes before swapping. The current disk will stay mounted."
            ));
            let label = trf!("Использовать диск {}", "Use mounted disk {}", i + 1);
            if ui.button(label).clicked() {
                sets.retain(|s| !s.for_drive(client, self.drive));
                sets.push(DiskSet {
                    owner: Arc::downgrade(client),
                    name: name.into(),
                    drive: self.drive,
                    images: self.images.clone(),
                    confirmed: Some(i),
                });
                self.selected = i;
                *changed = true;
            }
            return None;
        }
        let previous = DiskSet::find(sets, client, self.drive);
        let expected =
            selected.and_then(|d| previous.and_then(|set| set.position(d).map(|i| &set.images[i])));
        if let (Some(d), Some(set)) = (selected, previous)
            && set.images == self.images
            && set.name.eq_ignore_ascii_case(name)
            && set.position(d).is_some()
            && let Some(m) = set.controls(ui, d)
        {
            return Some(m);
        }
        let ready = selected.is_some_and(|d| {
            d.enabled
                && (expected.is_some() || (d.image_file.is_empty() && d.image_path.is_empty()))
        });
        if !ready && status.is_some_and(|s| s.is_ok()) {
            let name = drive_name(self.drive);
            let reason = if selected.is_some_and(|d| d.enabled) {
                trf!(
                    "Сначала извлеките текущий образ из {name} в окне C64 Ultimate.",
                    "Eject the current image from {name} in C64 Ultimate before starting this set."
                )
            } else {
                trf!(
                    "{name} отключён или недоступен.",
                    "{name} is disabled or unavailable."
                )
            };
            ui.label(reason);
        }
        let mount = |index: usize, run| DiskMount {
            run,
            drive: self.drive,
            expected: expected.cloned(),
            image: self.images[index].clone(),
        };
        ui.add_enabled_ui(ready, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(tr!("Подключить первый диск", "Mount first disk"))
                    .clicked()
                {
                    return Some(mount(0, false));
                }
                if ui
                    .add_enabled(
                        self.selected != 0,
                        egui::Button::new(tr!("Подключить выбранный", "Mount selected")),
                    )
                    .clicked()
                {
                    return Some(mount(self.selected, false));
                }
                if matches!(
                    self.images[0]
                        .rsplit('.')
                        .next()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .as_str(),
                    "d64" | "d71" | "d81"
                ) && ui
                    .button(tr!("Подключить и запустить", "Mount & Run"))
                    .on_hover_text("Replaces the running program with the first PRG on disk 1.")
                    .clicked()
                {
                    return Some(mount(0, true));
                }
                None
            })
            .inner
        })
        .inner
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
            drive: Drive::A,
            enabled: true,
            bus_id: Some(8),
            model: None,
            image_path: folder.into(),
            image_file: file.into(),
        }
    }

    #[test]
    fn ordered_sides_restore_only_on_the_confirmed_disk_and_reject_stale_commands() {
        let site = Site::parse_url("ftp://anonymous@ultimate").unwrap();
        let paths = [10, 2, 1].map(|n| site.path(&format!("/USB1/1337 - side {n}.d64")));
        let editor = SetEditor::from_paths(&paths, &site).unwrap();
        assert_eq!(editor.name, "1337");
        assert_eq!(editor.images[1], "/USB1/1337 - side 2.d64");
        assert_eq!(numbered("/USB1/Demo Disk B.d64").unwrap().2, 2);
        assert!(numbered("/USB1/Demo.d64").is_none());
        let s = SavedDiskSet {
            device: "demo".into(),
            name: editor.name,
            drive_b: false,
            images: editor.images,
            active: Some(1),
        };
        let owner = client();
        assert!(restored(&s, &owner, &[drive("/USB2", "1337 - side 2.d64")]).is_none());
        assert!(restored(&s, &owner, &[drive("/USB1", "1337 - side 1.d64")]).is_none());
        let mut set = restored(&s, &owner, &[drive("/USB1", "1337 - side 2.d64")]).unwrap();
        assert!(!set.belongs_to(&client()));
        assert_eq!(set.step(false).unwrap().image, s.images[0]);
        assert_eq!(set.step(true).unwrap().image, s.images[2]);
        assert!(set.menu_items().nth(1).unwrap().1.is_none());
        assert!(set.selection(&s.images[1], &s.images[2]).is_some());
        set.confirm_mount(&s.images[2]);
        assert!(set.selection(&s.images[1], &s.images[0]).is_none());
        assert!(set.step(true).is_none());
    }

    #[test]
    fn disk_sets_accept_distinct_images_from_one_ftp_site_and_track_the_live_drive() {
        let site = Site::parse_url("ftp://anonymous@ultimate").unwrap();
        let first = site.path("/SD/One.d64");
        let second = site.path("/SD/Two.g64");
        for paths in [
            vec![first.clone()],
            vec![first.clone(), site.path("/sd/ONE.D64")],
            vec![
                first.clone(),
                PathBuf::from("ftp://anonymous@different/SD/Two.d64"),
            ],
            vec![first.clone(), site.path("/SD/Folder./Two.d64")],
            vec![first.clone(), site.path("/SD/tune.sid")],
        ] {
            assert!(SetEditor::from_paths(&paths, &site).is_none());
        }
        let paths = [first, second];
        let connection = client();
        let mut sets = Vec::new();
        SetEditor::from_paths(&paths, &site)
            .unwrap()
            .activate(&connection, &mut sets);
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
        assert_eq!(
            DiskSet::find(&sets, &connection, Drive::B).unwrap().images[0],
            "/SD/One.d64"
        );
    }

    #[test]
    fn an_acknowledged_or_unconfirmed_power_off_invalidates_only_that_ultimates_disk_sets() {
        let active = client();
        let other = client();
        let target = UltimateTarget {
            accent: None,
            live: Default::default(),
            wake: None,
            site: Site::parse_url("ftp://anonymous@ultimate").unwrap(),
            name: "C64".into(),
            http_port: 80,
            client: active.clone(),
        };
        for (command, invalidate) in [
            (Ok(Some(Notice::Acknowledged("Accepted".into()))), true),
            (Ok(Some(Notice::PowerOffUnconfirmed)), true),
            (Err("Unauthorized".into()), false),
        ] {
            let mut sets = Vec::from(
                [(&active, Drive::A), (&active, Drive::B), (&other, Drive::A)].map(
                    |(owner, drive)| DiskSet {
                        name: "test".into(),
                        owner: Arc::downgrade(owner),
                        drive,
                        images: vec!["/SD/One.d64".into()],
                        confirmed: Some(0),
                    },
                ),
            );
            let mut dialog = UltimateDialog::new(None, vec![target.clone()]);
            let (tx, receiver) = mpsc::channel();
            tx.send(Ok(Update {
                command,
                status: None,
                ports: None,
            }))
            .unwrap();
            dialog.pending = Some(Pending {
                replaces_game: true,
                receiver,
                changes_device: true,
                disk_change: Some(DiskChange::PowerOff),
                finish_on_exit: None,
            });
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
            name: "test".into(),
            owner: Arc::downgrade(&connection),
            drive: Drive::A,
            images: vec!["/SD/One.d64".into(), "/SD/Two.d64".into()],
            confirmed: Some(0),
        };
        let ctx = egui::Context::default();
        let render = |set: &DiskSet, status: &DriveStatus, events| {
            let mut request = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 400.0))),
                    ..Default::default()
                },
                |ui| {
                    request = set.controls(ui, status);
                },
            );
            out.textures_delta.clear();
            let text = out
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => {
                        Some((t.galley.job.text.clone(), t.pos + t.galley.size() * 0.5))
                    }
                    _ => None,
                })
                .collect::<std::collections::HashMap<_, _>>();
            (request, text)
        };
        let click = |set: &DiskSet, status: &DriveStatus, label: &str| {
            let pos = render(set, status, vec![]).1[label];
            let events = |pressed| {
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]
            };
            assert!(render(set, status, events(true)).0.is_none());
            render(set, status, events(false)).0
        };
        let previous = tr!("Предыдущий диск", "Previous disk");
        let next = tr!("Следующий диск", "Next disk");
        let first = drive("/SD/", "One.d64");
        let second = drive("/SD/", "Two.d64");
        assert!(click(&set, &first, previous).is_none());
        let forward = click(&set, &first, next).unwrap();
        assert_eq!(
            (forward.expected.as_deref(), forward.image.as_str()),
            (Some("/SD/One.d64"), "/SD/Two.d64")
        );
        assert!(click(&set, &second, previous).is_none());
        set.confirm_mount(&forward.image);
        assert!(click(&set, &second, next).is_none());
        let back = click(&set, &second, previous).unwrap();
        assert_eq!(
            (back.expected.as_deref(), back.image.as_str()),
            (Some("/SD/Two.d64"), "/SD/One.d64")
        );
        let outside = drive("/Other/", "One.d64");
        set.observe(&[outside.clone()]);
        assert!(click(&set, &outside, previous).is_none());
        assert!(click(&set, &outside, next).is_none());
        assert!(click(&set, &second, previous).is_none());
    }
}
