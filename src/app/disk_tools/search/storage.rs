//! Discovery and inspection share a pinned, read-only Ultimate session.
//! Never turn an address typed in Find into a new network connection.
use super::*;
use monkey_commander_domain::remote as paths;
use monkey_commander_infra::xfer::backup::{Activity, Device, storage_path};
use std::{collections::VecDeque, sync::Mutex};

#[derive(Default, Clone)]
pub(in crate::app::disk_tools) struct Devices(pub(in crate::app::disk_tools) Vec<Arc<Device>>);

pub(super) fn display(path: &Path, devices: &[Arc<Device>]) -> String {
    if let Some((site, folder)) = paths::split(path) {
        let name = devices
            .iter()
            .find(|d| d.site == site)
            .map_or(site.host.as_str(), |d| d.name.as_str());
        format!("{name} · {folder}")
    } else if is_remote(path) {
        "Unknown remote folder".into()
    } else {
        remote::shown(path)
    }
}

impl Devices {
    pub(in crate::app::disk_tools) fn connected(targets: &[remote::UltimateTarget]) -> Self {
        Self(
            targets
                .iter()
                .filter_map(|t| {
                    Device::new(t.site.clone(), t.client.clone(), t.name.clone())
                        .ok()
                        .map(Arc::new)
                })
                .collect(),
        )
    }

    pub(in crate::app::disk_tools) fn label(&self, path: &Path) -> String {
        display(path, &self.0)
    }

    pub(in crate::app::disk_tools) fn resolve(
        &self,
        path: &Path,
    ) -> Result<(Arc<Device>, String), String> {
        let (site, folder) =
            paths::split(path).ok_or("Choose a PC folder or a connected Ultimate.")?;
        let device = self
            .0
            .iter()
            .find(|d| d.site == site)
            .ok_or("Connect and verify this Ultimate first, or choose a PC folder.")?;
        if folder != "/" && !storage_path(&folder) {
            return Err("Choose the Ultimate root, an SD, USB or Temp folder.".into());
        }
        Ok((device.clone(), folder))
    }
}

#[derive(Clone, Default)]
pub(in crate::app::disk_tools) struct Status {
    pub activity: Activity,
    pub folders: usize,
    pub images: usize,
    pub hits: usize,
    pub skipped: usize,
}

#[derive(Default)]
pub(in crate::app::disk_tools) struct Progress(Mutex<Status>);

impl Progress {
    pub(in crate::app::disk_tools) fn status(&self) -> Status {
        self.0.lock().unwrap().clone()
    }

    pub(super) fn folder(&self, path: &str, found: usize, out: &Results) {
        let mut p = self.0.lock().unwrap();
        p.folders += 1;
        p.activity = Activity {
            phase: "Scanning folders",
            path: path.into(),
            files_done: found,
            ..Default::default()
        };
        p.counts(out);
    }

    pub(super) fn local_image(&self, path: &str, images: usize, out: &Results) {
        let mut p = self.0.lock().unwrap();
        p.activity = Activity {
            phase: "Checking disk directories",
            path: path.into(),
            files_done: images,
            ..Default::default()
        };
        p.counts(out);
    }

    pub(super) fn finish(&self, out: &Results) {
        self.0.lock().unwrap().counts(out);
    }
}

impl Status {
    fn counts(&mut self, out: &Results) {
        self.images = out.images;
        self.hits = out.hits.len();
        self.skipped = out.skipped;
    }
}

impl Scan<'_> {
    pub(super) fn ultimates(&mut self, roots: Vec<(Arc<Device>, String)>) -> Result<(), String> {
        let mut pending = VecDeque::new();
        let mut seen = HashSet::new();
        let mut disks = Vec::new();
        for (device, path) in roots {
            if self.stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            let label = format!("{} · {path}", device.name);
            self.progress.0.lock().unwrap().activity = Activity {
                phase: "Checking connection",
                path: label.clone(),
                ..Default::default()
            };
            match device.media_folder(&path, self.stop) {
                Ok(folder) => pending.push_back((folder, 0)),
                Err(_) if self.stop.load(Ordering::Relaxed) => return Ok(()),
                Err(e) => self.out.skip(label, e),
            }
        }
        // Breadth first so an explicitly selected subfolder gets its full
        // depth even if an ancestor is in the same selection.
        'walk: while let Some((folder, depth)) = pending.pop_front() {
            if self.stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            if !seen.insert(folder.location()) {
                continue;
            }
            self.progress
                .folder(&folder.label(), disks.len(), &self.out);
            let rows = match folder.children(self.stop) {
                Ok(rows) => rows,
                Err(_) if self.stop.load(Ordering::Relaxed) => return Ok(()),
                Err(e) => {
                    folder.check()?;
                    self.out.skip(folder.label(), e);
                    continue;
                }
            };
            for row in rows {
                if self.stop.load(Ordering::Relaxed) {
                    return Ok(());
                }
                if self.inspected >= 250_000 || disks.len() + self.attempted >= 10_000 {
                    self.out.limited = true;
                    break 'walk;
                }
                self.inspected += 1;
                let node = match row {
                    Ok(node) => node,
                    Err(reason) => {
                        self.out.skip(folder.label(), reason);
                        continue;
                    }
                };
                if !self.query.hidden
                    && node
                        .path()
                        .rsplit('/')
                        .next()
                        .is_some_and(|name| name.starts_with('.'))
                {
                    continue;
                }
                if node.is_dir() {
                    if self.query.depth.is_none_or(|limit| depth < limit) {
                        pending.push_back((node, depth + 1));
                    }
                } else if DiskFormat::for_path(Path::new(node.path())).is_some() {
                    disks.push(node);
                }
            }
        }
        let total = disks.len();
        for (index, node) in disks.into_iter().enumerate() {
            if self.stop.load(Ordering::Relaxed) {
                break;
            }
            if self.out.hits.len() >= 25_000 {
                self.out.limited = true;
                break;
            }
            {
                let mut p = self.progress.0.lock().unwrap();
                p.counts(&self.out);
                p.activity = Activity {
                    phase: "Reading disk images",
                    path: node.label(),
                    files_done: index,
                    files_total: total,
                    ..Default::default()
                };
            }
            let data = node.read_disk(self.stop, |fraction| {
                self.progress.0.lock().unwrap().activity.file_fraction = fraction;
            });
            if self.stop.load(Ordering::Relaxed) {
                break;
            }
            node.check()?;
            if let Some(mut src) = Source::direct(&node.location()) {
                src.media = Some(node);
                self.visit(src, data);
            }
        }
        Ok(())
    }
}
