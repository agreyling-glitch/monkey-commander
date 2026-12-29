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

fn ordered_images(paths: &[PathBuf], site: &Site) -> Option<Vec<String>> {
    if site.protocol != Protocol::Ftp {
        return None;
    }
    let images = paths
        .iter()
        .map(|path| {
            let (source, image) = remote_path::split(path)?;
            (source == *site).then_some(image)
        })
        .collect::<Option<Vec<_>>>()?;
    valid(&images).then_some(images)
}

// The FTP session owns the set, even when Live View has a separate video route.
fn verified_site(target: &UltimateTarget) -> bool {
    let details = target.client.protection_details();
    let active = if details.wifi {
        details.wireless
    } else {
        details.ethernet
    };
    details.state == monkey_commander_infra::safety::Identity::Verified
        && details.id.is_some()
        && active.is_some_and(|r| {
            r.online && r.host.eq_ignore_ascii_case(&target.site.host) && r.port == target.http_port
        })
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
    /// Only accept a completed library action for its original login and drive.
    pub(in crate::app) fn accept_library_disk(
        &mut self,
        target: &UltimateTarget,
        drive: Drive,
        set: Option<DiskSet>,
    ) -> bool {
        if !self.ultimate_sessions.iter().any(|t| {
            Arc::ptr_eq(&t.client, &target.client)
                && t.site == target.site
                && t.http_port == target.http_port
        }) {
            return false;
        }
        if let Some(mut set) = set {
            if !set.for_drive(&target.client, drive) || !verified_site(target) {
                return false;
            }
            set.keep_saved_orders(&device_key(target), &self.settings.disk_sets);
            self.ultimate_disk_sets
                .retain(|s| !s.for_drive(&target.client, drive));
            self.ultimate_disk_sets.push(set);
            self.remember_disk_sets(target);
        } else if deactivate_drive(
            target,
            drive,
            &mut self.ultimate_disk_sets,
            &mut self.settings.disk_sets,
        ) {
            self.save_settings();
        }
        true
    }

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

// A standalone disk ends the active set without deleting its saved order. Clear
// the restore marker even when the initial drive-status request is still pending.
fn deactivate_drive(
    target: &UltimateTarget,
    drive: Drive,
    sets: &mut [DiskSet],
    saved: &mut [SavedDiskSet],
) -> bool {
    for set in sets
        .iter_mut()
        .filter(|s| s.for_drive(&target.client, drive))
    {
        set.invalidate();
    }
    let key = device_key(target);
    let mut changed = false;
    for s in saved
        .iter_mut()
        .filter(|s| s.device == key && s.drive_b == (drive == Drive::B))
    {
        changed |= s.active.take().is_some();
    }
    changed
}

#[derive(Clone)]
pub(in crate::app) struct DiskMount {
    pub reviewed_set: Option<Arc<[PathBuf]>>,
    pub program: Option<(usize, Arc<[u8]>)>,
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
    /// Unlike pane proposals, the order and selected side are explicit here.
    pub(in crate::app) fn from_library(
        target: &UltimateTarget,
        name: &str,
        drive: Drive,
        paths: &[PathBuf],
        selected: usize,
    ) -> Result<Self, String> {
        if !verified_site(target) {
            return Err(tr!(
                "Проверьте идентификатор Ultimate перед запуском набора дисков.",
                "Verify the Ultimate device ID before starting a disk set."
            )
            .into());
        }
        let name = name.trim();
        if name.is_empty() || selected >= paths.len() {
            return Err(tr!(
                "Укажите название набора и выберите диск.",
                "Name the disk set and select a disk."
            )
            .into());
        }
        let images = ordered_images(paths, &target.site).ok_or_else(|| {
            tr!(
                "Выберите не менее двух разных образов на подключённом Ultimate.",
                "Choose at least two distinct disk images on the connected Ultimate."
            )
            .to_owned()
        })?;
        Ok(Self {
            name: name.into(),
            owner: Arc::downgrade(&target.client),
            drive,
            images,
            confirmed: Some(selected),
        })
    }

    fn keep_saved_orders(&mut self, key: &str, saved: &[SavedDiskSet]) {
        let original = self.name.clone();
        let mut suffix = 2;
        while saved.iter().any(|s| {
            s.device == key
                && s.drive_b == (self.drive == Drive::B)
                && s.name.eq_ignore_ascii_case(&self.name)
                && s.images != self.images
        }) {
            self.name = format!("{original} ({suffix})");
            suffix += 1;
        }
    }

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
        let path = self.images.get(i)?;
        let file = path.rsplit('/').next().unwrap_or(path);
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
                .width(172.)
                .truncate()
                .selected_text(format!(
                    "{} · {}/{} · {}",
                    drive_name(self.drive),
                    i + 1,
                    self.images.len(),
                    file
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
                })
                .response
                .on_hover_text(format!(
                    "{} · {}\n{}",
                    self.name,
                    drive_name(self.drive),
                    path
                ));
        });
        mount
    }

    pub(super) fn switch(&self, i: usize) -> Option<DiskMount> {
        let current = self.confirmed?;
        if current == i {
            return None;
        }
        Some(DiskMount {
            reviewed_set: None,
            program: None,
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
            reviewed_set: None,
            program: None,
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

pub(in crate::app) struct SetEditor {
    panel: Option<Box<games::PaneReview>>,
    pub(in crate::app) name: String,
    pub(in crate::app) images: Vec<String>,
    pub(in crate::app) selected: usize,
    pub(in crate::app) drive: Drive,
}

impl SetEditor {
    pub(in crate::app) fn from_paths(paths: &[PathBuf], site: &Site) -> Option<Self> {
        let mut images = ordered_images(paths, site)?;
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
            panel: None,
            name,
            images,
            selected: 0,
            drive: Drive::A,
        })
    }

    fn load(s: &SavedDiskSet) -> Self {
        Self {
            panel: None,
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
                panel: None,
                name: String::new(),
                images: vec![],
                selected: 0,
                drive: Drive::A,
            })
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

    // The file manager's named sets belong to the connected device and drive.
    // Return false when the selection changes so the old review is dropped.
    pub(in crate::app) fn manage(
        &mut self,
        ui: &mut Ui,
        app: &mut MonkeyCommanderApp,
        target: &UltimateTarget,
    ) -> bool {
        let key = device_key(target);
        let mut replace = None;
        let mut changed = false;
        let mut conflict = false;
        ui.horizontal_wrapped(|ui| {
            let saved = &mut app.settings.disk_sets;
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
                            replace = Some(Self::load(s));
                        }
                    }
                });
            if self.images.is_empty() {
                return;
            }
            ui.label(tr!("Название", "Set name"));
            ui.add(
                egui::TextEdit::singleline(&mut self.name)
                    .desired_width((ui.available_width() - 132.).clamp(100., 285.)),
            );
            let name = self.name.trim();
            let existing = saved.iter().position(|s| {
                s.device == key
                    && s.drive_b == (self.drive == Drive::B)
                    && s.name.eq_ignore_ascii_case(name)
            });
            if let Some(i) = existing {
                conflict = saved[i].images != self.images;
                if !conflict
                    && ui
                        .button(tr!("Удалить набор", "Forget set"))
                        .on_hover_text("Keeps all files and leaves the mounted disk in place.")
                        .clicked()
                {
                    saved.remove(i);
                    app.ultimate_disk_sets.retain(|s| {
                        !(s.for_drive(&target.client, self.drive)
                            && s.name.eq_ignore_ascii_case(name))
                    });
                    replace = Some(Self::library(target, saved));
                    changed = true;
                }
            } else if ui
                .add_enabled(
                    !name.is_empty() && valid(&self.images),
                    egui::Button::new(tr!("Сохранить набор", "Save set")),
                )
                .clicked()
            {
                saved.push(SavedDiskSet {
                    device: key,
                    name: name.into(),
                    drive_b: self.drive == Drive::B,
                    images: self.images.clone(),
                    active: None,
                });
                changed = true;
            }
        });
        if changed {
            app.remember_disk_sets(target);
            app.save_settings();
        }
        if let Some(next) = replace {
            *self = next;
            return false;
        }
        if conflict {
            ui.colored_label(
                YELLOW,
                tr!(
                    "Введите новое название.",
                    "Choose another name to save a different disk order or set."
                ),
            );
        }
        true
    }

    pub(in crate::app) fn named(&self, app: &MonkeyCommanderApp, target: &UltimateTarget) -> bool {
        let key = device_key(target);
        let name = self.name.trim();
        !name.is_empty()
            && valid(&self.images)
            && !app.settings.disk_sets.iter().any(|s| {
                s.device == key
                    && s.drive_b == (self.drive == Drive::B)
                    && s.name.eq_ignore_ascii_case(name)
                    && s.images != self.images
            })
    }

    pub(in crate::app) fn active(
        &self,
        app: &MonkeyCommanderApp,
        target: &UltimateTarget,
        drive: &DriveStatus,
    ) -> Option<String> {
        let set = DiskSet::find(&app.ultimate_disk_sets, &target.client, self.drive)?;
        Some(set.images[set.position(drive)?].clone())
    }

    pub(in crate::app) fn is_current(
        &self,
        app: &MonkeyCommanderApp,
        target: &UltimateTarget,
        drive: &DriveStatus,
    ) -> bool {
        DiskSet::find(&app.ultimate_disk_sets, &target.client, self.drive).is_some_and(|s| {
            s.images == self.images
                && s.name.eq_ignore_ascii_case(self.name.trim())
                && s.position(drive).is_some()
        })
    }

    pub(in crate::app) fn join(
        &mut self,
        app: &mut MonkeyCommanderApp,
        target: &UltimateTarget,
        i: usize,
    ) {
        self.selected = i;
        app.ultimate_disk_sets
            .retain(|s| !s.for_drive(&target.client, self.drive));
        app.ultimate_disk_sets.push(DiskSet {
            owner: Arc::downgrade(&target.client),
            name: self.name.trim().into(),
            drive: self.drive,
            images: self.images.clone(),
            confirmed: Some(i),
        });
        app.remember_disk_sets(target);
        app.save_settings();
    }

    pub(super) fn controls(
        &mut self,
        ui: &mut Ui,
        app: &mut MonkeyCommanderApp,
        target: &UltimateTarget,
        close: &mut bool,
    ) -> Option<DiskMount> {
        if self.images.is_empty() {
            dialog_header(
                ui,
                Glyph::Drive,
                BLUE(),
                "Saved disk sets",
                Some(&target_label(target)),
            );
            self.manage(ui, app, target);
            ui.label(tr!("Выберите пронумерованный образ или отметьте несколько образов в FTP-панели.","Select a numbered disk or mark multiple images in the C64 FTP pane, then choose Create disk set…"));
            *close |= ui.button(tr!("Закрыть", "Close")).clicked();
            return None;
        }
        let mut panel = self
            .panel
            .take()
            .unwrap_or_else(|| Box::new(games::PaneReview::new(self, target, app)));
        let (keep, mount) = panel.show(ui, self, app, close);
        if keep {
            self.panel = Some(panel);
        }
        mount
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client() -> Arc<UltimateClient> {
        Arc::new(UltimateClient::new("ultimate", 80, "").unwrap())
    }

    fn library_target() -> UltimateTarget {
        let site = Site::parse_url("ftp://anonymous@set-wifi.test").unwrap();
        let lan = "set-lan.test";
        let info: DeviceInfo = serde_json::from_value(serde_json::json!({
            "product": "C64 Ultimate", "unique_id": "test-set-owner"
        }))
        .unwrap();
        let client = Arc::new(UltimateClient::new(&site.host, 80, "").unwrap());
        client
            .prepare_protection(
                Some(lan),
                Some(&site.host),
                80,
                true,
                Some(&info),
                Some(&info),
            )
            .unwrap();
        UltimateTarget {
            name: "Studio".into(),
            site,
            http_port: 80,
            client,
            live: remote::LiveRoute::Ethernet(
                lan.into(),
                Arc::new(UltimateClient::new(lan, 80, "").unwrap()),
            ),
            wake: None,
            accent: None,
        }
    }

    #[test]
    fn library_keeps_explicit_order_and_joined_side_on_the_ftp_session() {
        let target = library_target();
        let paths = [3, 1, 2].map(|n| target.site.path(&format!("/USB/Game disk {n}.d64")));
        let set = DiskSet::from_library(&target, " Game ", Drive::B, &paths, 1).unwrap();
        assert_eq!(set.name, "Game");
        assert!(set.for_drive(&target.client, Drive::B));
        assert!(!set.for_drive(&target.client, Drive::A));
        let remote::LiveRoute::Ethernet(_, video) = &target.live else {
            unreachable!()
        };
        assert!(!set.belongs_to(video));
        assert!(!set.belongs_to(&library_target().client));
        assert_eq!(set.step(false).unwrap().image, "/USB/Game disk 3.d64");
        let next = set.step(true).unwrap();
        assert_eq!(next.expected.as_deref(), Some("/USB/Game disk 1.d64"));
        assert_eq!(next.image, "/USB/Game disk 2.d64");
        assert_eq!(next.drive, Drive::B);
        assert!(next.program.is_none());
    }

    #[test]
    fn library_rejects_invalid_or_duplicate_sides_and_unverified_sessions() {
        let mut target = library_target();
        let first = target.site.path("/USB/1.d64");
        for other in [
            target.site.path("/USB/Sub/../1.D64"),
            target.site.path("/USB/2.prg"),
            PathBuf::from("/USB/2.d64"),
            PathBuf::from("ftp://anonymous@elsewhere/USB/2.d64"),
            PathBuf::from("ftp://other@set-wifi.test/USB/2.d64"),
        ] {
            let paths = [first.clone(), other];
            assert!(DiskSet::from_library(&target, "Game", Drive::A, &paths, 0).is_err());
        }
        let paths = [first, target.site.path("/USB/2.d64")];
        assert!(DiskSet::from_library(&target, "Game", Drive::A, &paths[..1], 0).is_err());
        assert!(DiskSet::from_library(&target, "Game", Drive::A, &paths, 2).is_err());
        target.http_port = 8080;
        assert!(DiskSet::from_library(&target, "Game", Drive::A, &paths, 0).is_err());
        target.http_port = 80;
        target.client = Arc::new(UltimateClient::new(&target.site.host, 80, "").unwrap());
        assert!(DiskSet::from_library(&target, "Game", Drive::A, &paths, 0).is_err());
    }

    #[test]
    fn library_protects_custom_orders_and_only_ends_the_replaced_drives_set() {
        let target = library_target();
        let paths = [1, 2].map(|n| target.site.path(&format!("/SD/{n}.d64")));
        let mut set = DiskSet::from_library(&target, "Game", Drive::A, &paths, 1).unwrap();
        let key = device_key(&target);
        let custom = SavedDiskSet {
            device: key.clone(),
            name: "GAME".into(),
            drive_b: false,
            images: set.images.iter().rev().cloned().collect(),
            active: Some(0),
        };
        let mut saved = [
            custom.clone(),
            SavedDiskSet {
                drive_b: true,
                ..custom.clone()
            },
            SavedDiskSet {
                device: "other:80".into(),
                ..custom.clone()
            },
        ];
        set.keep_saved_orders(&key, &saved);
        assert_eq!(set.name, "Game (2)");
        let mut sets = [
            set,
            DiskSet::from_library(&target, "Game", Drive::B, &paths, 1).unwrap(),
        ];
        assert!(deactivate_drive(&target, Drive::A, &mut sets, &mut saved));
        assert!(sets[0].confirmed.is_none());
        assert_eq!(sets[1].confirmed, Some(1));
        assert_eq!(saved[0].images, custom.images);
        assert!(saved[0].active.is_none());
        assert_eq!(saved[1].active, Some(0));
        assert_eq!(saved[2].active, Some(0));
        assert!(deactivate_drive(&target, Drive::B, &mut [], &mut saved));
        assert!(saved[1].active.is_none());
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
        reordered.images.swap(0,1);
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
