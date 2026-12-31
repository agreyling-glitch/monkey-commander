//! One library version and one pinned session. The preview only reads.
//! A set becomes active after the drive acknowledges the exact selected path.
use super::*;
use monkey_commander_infra::{
    d64::DiskFormat,
    net,
    safety::Identity,
    ultimate::{DriveStatus, LibraryDiskAction, is_disk_set_image},
};
#[cfg(test)]
mod hardware;
mod locate;
mod pane;
pub(in crate::app) use pane::PaneReview;
#[cfg(test)]
pub(in crate::app) use hardware::exercise_library_set;
#[cfg(test)]
mod tests;
mod view;

pub(super) fn image(path: &Path) -> bool {
    matches!(MediaAction::for_path(path), Some(MediaAction::Mount { .. }))
}

pub(super) fn grouped(game: &Game) -> bool {
    game.release.is_none()
        && game.files.len() >= 2
        && game.files.iter().all(|p| is_remote(p) && image(p))
}

fn device_path(target: &UltimateTarget, path: &Path) -> Result<String, String> {
    match ultimate::source_on(path, &target.site) {
        Some(MediaSource::Device(p)) if is_disk_set_image(&p) => Ok(p),
        _ => Err("Choose an image on the Ultimate holding this version.".into()),
    }
}

fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

struct Program {
    slot: usize,
    name: String,
    size: usize,
}

impl Program {
    fn display_name(&self) -> &str {
        if self.name.trim().is_empty() { "(unnamed)" } else { &self.name }
    }
}

struct Preview {
    source: MediaSource,
    bytes: Arc<[u8]>,
    programs: Vec<Program>,
}

fn preview(game: &Game, target: &UltimateTarget, path: &Path) -> Result<Preview, String> {
    let format =
        DiskFormat::for_path(path).ok_or("Program selection requires a D64, D71 or D81.")?;
    if is_remote(path) {
        device_path(target, path)?;
    }
    let source = game_source(game, path, target)?;
    let bytes: Arc<[u8]> = match &source {
        MediaSource::Memory { bytes, .. } => bytes.clone(),
        _ => read(path, format.max_bytes())?.into(),
    };
    let directory = format.directory(&bytes)?;
    let programs = directory
        .entries
        .into_iter()
        .filter(|e| e.runnable_prg())
        .filter_map(|e| {
            let data = format.extract_file(&bytes, e.slot).ok()?;
            let start = u16::from_le_bytes([*data.first()?, *data.get(1)?]) as usize;
            (start + data.len() - 2 <= 65536).then_some(Program {
                slot: e.slot,
                name: e.name,
                size: data.len(),
            })
        })
        .collect();
    Ok(Preview {
        source,
        bytes,
        programs,
    })
}

// Each directory is listed once even for a large set. Reject ambiguous
// paths before opening any of them. The same checks run again at submission.
pub(super) fn check_sides(target: &UltimateTarget, paths: &[PathBuf]) -> Vec<Option<String>> {
    let mut folders = HashMap::new();
    let mut seen = HashSet::new();
    paths
        .iter()
        .map(|path| {
            let Ok(p) = device_path(target, path) else {
                return Some("Wrong device or invalid path".into());
            };
            if !seen.insert(p.to_uppercase()) {
                return Some("Duplicate disk".into());
            }
            let (parent, name) = p.rsplit_once('/').unwrap();
            let files = folders.entry(parent.to_owned()).or_insert_with(|| {
                net::resolve(&target.site.path(parent))
                    .and_then(|node| node.list(&AtomicBool::new(false)))
                    .map(|entries| {
                        entries
                            .into_iter()
                            .filter(|(_, s)| !s.is_dir && !s.is_link)
                            .map(|(n, _)| n.to_uppercase())
                            .collect::<HashSet<_>>()
                    })
            });
            match files {
                Ok(names) if names.contains(&name.to_uppercase()) => None,
                Ok(_) => Some("Missing disk".into()),
                Err(e) => Some(format!("Cannot check folder · {e}")),
            }
        })
        .collect()
}

#[cfg(test)]
pub(in crate::app) fn inspect_library_disk(
    target: &UltimateTarget,
    path: &Path,
) -> Result<Vec<(usize, String)>, String> {
    device_path(target, path)?;
    if let Some(error) = check_sides(target, &[path.to_owned()]).pop().flatten() {
        return Err(error);
    }
    let data = preview(&Game::default(), target, path)?;
    Ok(data
        .programs
        .into_iter()
        .map(|p| (p.slot, p.name))
        .collect())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    Mount,
    Join,
    Run,
}

enum Bar {
    Stay,
    Cancel,
    Confirm,
    First,
}

pub(in crate::app) fn recheck_set(target: &UltimateTarget, paths: &[PathBuf]) -> Result<(), String> {
    for (disk, issue) in paths.iter().zip(check_sides(target, paths)) {
        if let Some(error) = issue {
            return Err(format!("{} · {error}", filename(disk)));
        }
    }
    Ok(())
}

pub(super) struct Outcome {
    index: usize,
    target: UltimateTarget,
    drive: Drive,
    set: Option<ultimate::DiskSet>,
    action: Action,
    ports: Option<joystick::Event>,
    warning: Option<String>,
}

impl Outcome {
    // A copied edition belongs to the queue. Do not record it as a play of
    // the original files or change the preferred version in the catalogue.
    pub(super) fn accept_copy(self, app: &mut MonkeyCommanderApp) -> Result<String, String> {
        let grouped = self.set.is_some();
        if !app.accept_library_disk(&self.target, self.drive, self.set) {
            return Err("The connection changed. Check the drive before continuing.".into());
        }
        let message = if grouped { DISK_SET_ACTIVE }
            else if self.action == Action::Run { "Program started" } else { "Mounted read-only" };
        Ok(format!("{message} · {} · Drive {:?}", self.target.name, self.drive))
    }
}

const DISK_SET_ACTIVE: &str = if cfg!(windows) {
    "Disk set active in Live View and the tray"
} else {
    "Disk set active in Live View"
};

impl MonkeyCommanderApp {
    pub(super) fn finish_library_disk(&mut self) {
        let Some(outcome) = self.games.pending_disk.take() else {
            return;
        };
        let Outcome {
            index,
            target,
            drive,
            set,
            action,
            ports,
            warning,
        } = outcome;
        let grouped = set.is_some();
        if !self.accept_library_disk(&target, drive, set) {
            self.games.status =
                "The Ultimate connection changed. Check the mounted disk before continuing.".into();
            return;
        }
        if action == Action::Join {
            self.games.status = format!(
                "Joined the mounted disk on {} · Drive {drive:?}",
                target.name
            );
        } else {
            self.games.record_play(
                index,
                action == Action::Mount,
                &target,
                false,
                ports,
                warning,
            );
        }
        if grouped {
            self.games.status.push_str(" · ");
            self.games.status.push_str(DISK_SET_ACTIVE);
        }
    }
}

struct Check {
    drive: Result<DriveStatus, String>,
    issues: Vec<Option<String>>,
    preview: Option<Result<Preview, String>>,
}

pub(super) struct Review {
    pub(super) edition: Option<xfer::edition::Edition>,
    index: usize,
    target: UltimateTarget,
    original: Vec<PathBuf>,
    // Keep the selection and any repaired paths attached to the original
    // side, including when the order is restored.
    paths: Vec<PathBuf>,
    order: Vec<usize>,
    selected: usize,
    drive: Drive,
    pub(super) editor: bool,
    set: bool,
    run: bool,
    slot: Option<usize>,
    locate: Option<locate::Picker>,
    checking: Option<JoinHandle<Check>>,
    check: Option<Check>,
    problem: Option<String>,
}

impl Library {
    pub(super) fn review_grouped_disks(&mut self, targets: &[UltimateTarget]) {
        let Some(game) = self.db.games.get(self.selected).filter(|g| grouped(g)) else {
            return;
        };
        let owner = url::split(&game.files[0])
            .and_then(|(site, _)| targets.iter().find(|t| t.site == site));
        if let Some(t) = owner {
            self.open_disk_review(t.clone(), true, false);
        } else {
            self.status = "Connect the Ultimate holding this disk set first.".into();
        }
    }

    pub(super) fn open_disk_review(&mut self, target: UltimateTarget, set: bool, run: bool) {
        let game = &self.db.games[self.selected];
        let paths = game.files.clone();
        let review = Review {
            edition: None,
            index: self.selected,
            target,
            original: paths.clone(),
            order: (0..paths.len()).collect(),
            paths,
            selected: self.disk,
            drive: Drive::A,
            editor: set,
            set,
            run,
            slot: None,
            locate: None,
            checking: None,
            check: None,
            problem: None,
        };
        self.game_dialog = Some(actions::GameDialog::Disk(Box::new(review)));
    }
}

impl Review {
    fn ordered(&self) -> Vec<PathBuf> {
        self.order.iter().map(|&i| self.paths[i].clone()).collect()
    }

    fn refresh(&mut self) {
        self.check = None;
        self.slot = None;
        self.problem = None;
    }

    pub(super) fn switch_page(&mut self, editor: bool, game: &Game) {
        if self.editor == editor || self.locate.is_some() || self.checking.is_some()
            || (editor && !self.set && !grouped(game)) {
            return;
        }
        self.set |= editor;
        self.editor = editor;
        self.run = !editor && DiskFormat::for_path(&self.paths[self.selected]).is_some();
        self.refresh();
    }

    fn poll(&mut self, game: &Game, ctx: &egui::Context) {
        if self
            .checking
            .as_ref()
            .is_some_and(|worker| worker.is_finished())
        {
            match self.checking.take().unwrap().join() {
                Ok(check) => {
                    self.slot = check
                        .preview
                        .as_ref()
                        .and_then(|result| result.as_ref().ok())
                        .and_then(|p| p.programs.first())
                        .map(|p| p.slot);
                    if matches!(&check.preview, Some(Ok(_))) && self.slot.is_none() {
                        self.run = false;
                    }
                    self.check = Some(check);
                }
                Err(_) => self.problem = Some("Disk check stopped. Refresh to retry.".into()),
            }
        }
        if self.check.is_none() && self.checking.is_none() && self.problem.is_none() {
            let (drive, run, set, selected) = (self.drive, self.run, self.set, self.selected);
            let target = self.target.clone();
            let paths = self.paths.clone();
            let game = game.clone();
            self.checking = Some(std::thread::spawn(move || {
                let drive = target.client.library_drive(drive);
                let issues = if set {
                    check_sides(&target, &paths)
                } else {
                    vec![None; paths.len()]
                };
                let preview = (run && issues[selected].is_none())
                    .then(|| preview(&game, &target, &paths[selected]));
                Check {
                    drive,
                    issues,
                    preview,
                }
            }));
        }
        if self.checking.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(70));
        }
    }

    fn current(&self) -> Option<usize> {
        let drive = self.check.as_ref()?.drive.as_ref().ok()?;
        self.target.client.library_disk_ready(drive).ok()?;
        self.order.iter().copied().find(|&i| {
            device_path(&self.target, &self.paths[i]).is_ok_and(|p| drive.matches_image(&p))
        })
    }

    fn selected_program(&self) -> Option<&Program> {
        self.check
            .as_ref()?
            .preview
            .as_ref()?
            .as_ref()
            .ok()?
            .programs
            .iter()
            .find(|p| Some(p.slot) == self.slot)
    }

    fn ready(&self, action: Action) -> Result<&DriveStatus, String> {
        let check = self.check.as_ref().ok_or("Checking drive and disks…")?;
        let drive = check.drive.as_ref().map_err(Clone::clone)?;
        self.target.client.library_disk_ready(drive)?;
        if check.issues.iter().any(Option::is_some) {
            return Err(if self.edition.is_some() {
                "A verified side is missing or unavailable. Check the copy in the Operations Queue."
            } else {
                "Locate each missing or duplicate disk before starting."
            }.into());
        }
        if self.locate.is_some() {
            return Err("Finish locating the replacement disk.".into());
        }
        if action == Action::Join && (!self.editor || self.current() != Some(self.selected)) {
            return Err("No matching read-only disk in this drive.".into());
        }
        if action == Action::Run && (self.editor || !self.run || self.selected_program().is_none())
        {
            return Err("Select a readable program or choose Mount only.".into());
        }
        Ok(drive)
    }

    fn submit(&mut self, lib: &mut Library, action: Action) -> Result<(), String> {
        let expected = self.ready(action)?.clone();
        let selected = self.selected;
        let index = self.index;
        let target = self.target.clone();
        let drive = self.drive;
        let path = self.paths[selected].clone();
        let game = lib.db.games[index].clone();
        let title = lib.index.title(index);
        let paths = self.ordered();
        let set = if self.set {
            let first = self
                .order
                .iter()
                .position(|&i| i == selected)
                .ok_or("Select a disk.")?;
            Some(ultimate::DiskSet::from_library(
                &target,
                &title.name,
                drive,
                &paths,
                first,
            )?)
        } else {
            None
        };
        let run = if action == Action::Run {
            let slot = self.selected_program().ok_or("Choose a program.")?.slot;
            let p = self
                .check
                .as_mut()
                .and_then(|c| c.preview.take())
                .ok_or("Refresh the program list.")??;
            Some((slot, p))
        } else {
            None
        };
        let edition = self.edition.clone();
        let ports = run.as_ref().filter(|_| edition.is_none()).map(|_| lib.port_preference(index));
        let lights = run
            .as_ref()
            .and_then(|_| lib.db.lighting.selected(&title.key));
        lib.status = format!(
            "Checking {} · {} · Drive {drive:?}",
            filename(&path),
            target.name
        );
        lib.job = Some(std::thread::spawn(move || {
            if set.is_some() {
                recheck_set(&target, &paths)?;
            }
            if let Some(edition) = edition {
                edition.check_launch()?;
                if let Some((_, preview)) = &run
                    && preview.bytes.as_ref() != edition.launch_bytes(&path)?.as_ref()
                {
                    return Err("The program preview changed. Review the verified copy again.".into());
                }
            }
            let source;
            let (media, mode) = match &run {
                Some((slot, p)) => (
                    &p.source,
                    LibraryDiskAction::Run {
                        slot: *slot,
                        preview: &p.bytes,
                    },
                ),
                None => {
                    source = game_source(&game, &path, &target)?;
                    (
                        &source,
                        if action == Action::Join {
                            LibraryDiskAction::Join
                        } else {
                            LibraryDiskAction::Mount
                        },
                    )
                }
            };
            target
                .client
                .library_disk(&target.site, &expected, media, mode)?;
            let ports = ports.map(|p| p.apply(&target));
            let warning = lighting::apply(&target, lights);
            Ok(Reply::Disk(Outcome {
                index,
                target,
                drive,
                set,
                action,
                ports,
                warning,
            }))
        }));
        Ok(())
    }
}
