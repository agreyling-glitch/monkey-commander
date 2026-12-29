//! Pick one volume or subtree. Never use FTP root as a scan destination.
use super::*;

pub(super) fn volume(path: &str) -> Option<&str> {
    let raw = path.strip_prefix('/')?;
    let name = raw.split('/').next()?;
    (name.get(..3)?.eq_ignore_ascii_case("USB") && name[3..].bytes().all(|b| b.is_ascii_digit()))
        .then(|| &path[..name.len() + 1])
}

fn valid_path(path: &str) -> bool {
    volume(path).is_some()
        && path[1..].split('/').all(|part| {
            !part.is_empty()
                && !matches!(part, "." | "..")
                && !part.contains(['\\', '?', '*'])
                && !part.chars().any(char::is_control)
        })
}

fn start(site: &url::Site, folder: &Path) -> String {
    url::split(folder)
        .filter(|(s, p)| s == site && valid_path(p))
        .map(|(_, p)| p)
        .unwrap_or_else(|| "/".into())
}

fn folders(site: &url::Site, dir: &str) -> Result<Vec<String>, String> {
    if dir != "/" && !valid_path(dir) {
        return Err("Choose a USB folder on the selected Ultimate.".into());
    }
    let entries = ftp::Remote::open(site.clone(), dir.to_owned())
        .and_then(|r| r.list(&AtomicBool::new(false)))
        .map_err(|e| format!("Cannot read {dir}. Check the USB drive and refresh. {e}"))?;
    let mut dirs: Vec<_> = entries
        .into_iter()
        .filter(|(n, s)| s.is_dir && !s.is_link && !n.contains('/'))
        .map(|(n, _)| format!("{}/{n}", dir.trim_end_matches('/')))
        .filter(|p| valid_path(p))
        .collect();
    dirs.sort_by_cached_key(|s| s.to_lowercase());
    Ok(dirs)
}

pub(super) enum Choice {
    Browse,
    Close,
    Scan(PathBuf),
}

pub(super) struct Picker {
    target: UltimateTarget,
    dir: String,
    reading: Option<JoinHandle<Result<Vec<String>, String>>>,
    list: Result<Vec<String>, String>,
}

impl Picker {
    pub(super) fn new(target: &UltimateTarget, folder: &Path) -> Self {
        let mut this = Self {
            target: target.clone(),
            dir: String::new(),
            reading: None,
            list: Ok(Vec::new()),
        };
        this.open(start(&target.site, folder));
        this
    }
    fn open(&mut self, dir: String) {
        self.dir = dir.clone();
        let site = self.target.site.clone();
        self.reading = Some(std::thread::spawn(move || folders(&site, &dir)));
    }

    fn entries(&self, ui: &mut Ui, root: bool) -> Option<String> {
        if self.reading.is_some() {
            ui.spinner();
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(70));
            return None;
        }
        let entries = match &self.list {
            Ok(entries) => entries,
            Err(e) => {
                ui.colored_label(YELLOW, e);
                return None;
            }
        };
        if entries.is_empty() {
            ui.weak(if root {
                "No USB drives found. Connect a drive and refresh."
            } else {
                "No subfolders"
            });
        }
        let mut next = None;
        egui::ScrollArea::vertical()
            .id_salt(&self.dir)
            .max_height((ui.ctx().content_rect().height() - 268.).clamp(90., 306.))
            .show(ui, |ui| {
                for path in entries {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(17., 17.), Sense::hover());
                        icons::glyph(
                            ui.painter(),
                            r,
                            if root { Glyph::Drive } else { Glyph::Folder },
                            YELLOW,
                        );
                        let button = egui::Button::new(path.rsplit('/').next().unwrap())
                            .truncate()
                            .min_size(vec2(ui.available_width(), 29.));
                        if ui.add(button).on_hover_text(path).clicked() {
                            next = Some(path.clone());
                        }
                    });
                }
            });
        next
    }

    pub(super) fn show(&mut self, ctx: &egui::Context, targets: &[UltimateTarget]) -> Choice {
        if self.reading.as_ref().is_some_and(|j| j.is_finished()) {
            self.list = self
                .reading
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Folder check stopped. Refresh to retry.".into()));
        }
        let mut choice = Choice::Browse;
        let modal = egui::Modal::new(Id::unique("library-usb")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 70.).clamp(290., 520.));
            ui.spacing_mut().item_spacing.y = 8.;
            if panels::header(ui, Glyph::Drive, "Scan USB folder", &ultimate::target_label(&self.target)) {
                choice = Choice::Close;
            }
            if !targets.iter().any(|t| copy_play::same_session(t, &self.target)) {
                ui.colored_label(YELLOW, "The connection changed. Reopen the folder picker.");
                if ui.button("Close").clicked() {
                    choice = Choice::Close;
                }
                return;
            }
            let root = self.dir == "/";
            let mut next = None;
            ui.horizontal(|ui| {
                if ui.add_enabled(!root, egui::Button::new("Up")).clicked() {
                    let parent = self.dir.rsplit_once('/').unwrap().0;
                    next = Some(if parent.is_empty() { "/".into() } else { parent.into() });
                }
                let name = if root { "USB drives" } else { &self.dir };
                ui.add_sized([ui.available_width() - 38., 26.], egui::Label::new(name).truncate().halign(Align::Min))
                    .on_hover_text(&self.dir);
                if icon_btn(ui, Glyph::Refresh, TEXT_SOFT(), "Refresh folders").clicked()
                    && self.reading.is_none() {
                    next = Some(self.dir.clone());
                }
            });
            panels::surface().inner_margin(9).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some(path) = self.entries(ui, root) {
                    next = Some(path);
                }
            });
            ui.small("Choose a drive or folder. Scanning includes subfolders and leaves the files in place.");
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    choice = Choice::Close;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let ready = self.reading.is_none() && self.list.is_ok() && valid_path(&self.dir) && next.is_none();
                    if ui.add_enabled_ui(ready, |ui| panels::primary(ui, "Scan folder")).inner {
                        choice = Choice::Scan(self.target.site.path(&self.dir));
                    }
                });
            });
            if let Some(path) = next {
                self.open(path);
            }
        });
        if modal.should_close() {
            Choice::Close
        } else {
            choice
        }
    }
}

#[cfg(test)]
pub(in crate::app) fn test_storage_scan(t: &UltimateTarget, path: &str) {
    let drives = folders(&t.site, "/").unwrap();
    assert!(drives.iter().all(|d| volume(d) == Some(d.as_str())));
    let root = t.site.path(path);
    if let Some(vol) = volume(path) {
        assert!(drives.iter().any(|d| d == vol));
        assert_eq!(start(&t.site, &root), path);
        let mut dir = vol.to_owned();
        for part in path[vol.len()..].split('/').skip(1) {
            let next = format!("{dir}/{part}");
            assert!(folders(&t.site, &dir).unwrap().contains(&next));
            dir = next;
        }
    } else {
        assert!(path.starts_with("/SD/"));
        assert_eq!(start(&t.site, &root), "/");
    }
    let (games, skipped) = scan(root, &AtomicBool::new(false)).unwrap();
    let set = games
        .iter()
        .find(|g| disk_launch::grouped(g))
        .expect("scan should group numbered disks");
    let issues = disk_launch::check_sides(t, &set.files);
    assert!(issues.iter().all(Option::is_none), "{issues:?}");
    let programs = disk_launch::inspect_library_disk(t, &set.files[0]).unwrap();
    eprintln!(
        "USB drives {drives:?}, {path}: {} games, {skipped} skipped, {} sides in {}, {} programs on first disk",
        games.len(),
        set.files.len(),
        set.title,
        programs.len()
    );
    assert_eq!(skipped, 0);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn usb_scan_requires_one_device_and_one_volume() {
        let a = url::Site::parse_url("ftp://anonymous@one.test").unwrap();
        let b = url::Site::parse_url("ftp://anonymous@two.test").unwrap();
        for path in ["/USB", "/USB1/DEMOS/1337", "/usb2/Two words", "/USB12"] {
            assert_eq!(start(&a, &a.path(path)), path);
            assert_eq!(start(&b, &a.path(path)), "/");
        }
        for path in [
            "/",
            "/Flash",
            "/Temp",
            "/SD",
            "/USBx",
            "/USB1/../Flash",
            "/USB3//a",
            "/USB1/*",
            "/USB2/a\\b",
        ] {
            assert!(!valid_path(path), "{path}");
        }
    }
}
