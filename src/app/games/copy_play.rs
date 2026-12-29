//! Read-only review of one edition. A plan names a new folder on one
//! particular Ultimate login. Creating it, rechecking every file and
//! verifying the copy all belong to the queue worker.
use super::*;
use monkey_commander_domain::rename::validate_name;
use monkey_commander_infra::{
    net,
    safety::{self, Identity},
    xfer::filenames,
};
use std::sync::OnceLock;

mod contents;
mod folders;
#[cfg(test)]
mod tests;
mod view;
use contents::Contents;
use folders::Folder;

#[derive(Clone)]
pub(in crate::app) struct Item {
    pub name: String,
    pub path: PathBuf,
    pub online: Option<File>,
    pub size: u64,
    pub playable: bool,
}

#[derive(Clone)]
pub(in crate::app) struct Plan {
    pub title: String,
    pub source: Option<UltimateTarget>,
    pub target: UltimateTarget,
    pub folder: String,
    pub files: Vec<Item>,
    pub release: Option<Release>,
}

pub(super) fn eligible(game: &Game) -> bool {
    match game.files.as_slice() {
        [] => false,
        [path] => delivery::playable(path),
        files => game.release.is_none() && files.iter().all(|p| disk_launch::image(p)),
    }
}

pub(in crate::app) fn same_session(a: &UltimateTarget, b: &UltimateTarget) -> bool {
    a.site == b.site && a.http_port == b.http_port && Arc::ptr_eq(&a.client, &b.client)
}

pub(super) fn same_machine(a: &UltimateTarget, b: &UltimateTarget) -> bool {
    a.site == b.site
        || Arc::ptr_eq(&a.client, &b.client)
        || a.client
            .protection_details()
            .id
            .is_some_and(|id| b.client.protection_details().id.as_ref() == Some(&id))
}

pub(super) fn verified(target: &UltimateTarget) -> Result<(), String> {
    let d = target.client.protection_details();
    let route = if d.wifi { d.wireless } else { d.ethernet };
    if d.state != Identity::Verified
        || d.id.is_none()
        || !route.is_some_and(|r| {
            r.online && r.host.eq_ignore_ascii_case(&target.site.host) && r.port == target.http_port
        })
    {
        return Err(format!(
            "Check the identity of {} in Device locks before copying.",
            target.name
        ));
    }
    Ok(())
}

pub(super) fn source_for(
    game: &Game,
    targets: &[UltimateTarget],
) -> Result<Option<UltimateTarget>, String> {
    if game.release.is_some() {
        return Ok(None);
    }
    if !game.files.iter().any(|p| is_remote(p)) {
        return Ok(None);
    }
    let (site, _) = url::split(&game.files[0]).ok_or("Choose a version on a single Ultimate.")?;
    if site.protocol != url::Protocol::Ftp
        || game
            .files
            .iter()
            .any(|p| url::split(p).is_none_or(|(s, _)| s != site))
    {
        return Err("All sides must belong to one Ultimate.".into());
    }
    targets
        .iter()
        .find(|t| t.site == site)
        .cloned()
        .map(Some)
        .ok_or_else(|| "Connect the Ultimate holding this version first.".into())
}

// Never let a worker for an old target supply paths for a new selection.
type Readout<T> = Arc<OnceLock<Result<T, String>>>;
fn inspect<T: Send + Sync + 'static>(
    ui: &Ui,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Readout<T> {
    let out = Readout::default();
    let fill = out.clone();
    let ctx = ui.ctx().clone();
    std::thread::spawn(move || {
        let _ = fill.set(work());
        ctx.request_repaint();
    });
    out
}

pub(super) struct Review {
    index: usize,
    game: Game,
    title: String,
    source: Option<UltimateTarget>,
    target: Option<UltimateTarget>,
    content: Option<Readout<Contents>>,
    extras: HashSet<u64>,
    // Keys are original paths, including the release file ID for online files.
    // The source metadata and the selected side order never change.
    replacements: HashMap<PathBuf, String>,
    names_approved: bool,
    show_names: bool,
    parent: Option<String>,
    directory: Option<Readout<Folder>>,
    name: String,
    browsing: bool,
}

impl Library {
    pub(in crate::app) fn can_copy_play(&self) -> bool {
        self.db.games.get(self.selected).is_some_and(eligible)
    }

    pub(in crate::app) fn open_copy_play(
        &mut self,
        targets: &[UltimateTarget],
        preferred: Option<&UltimateTarget>,
    ) {
        if !self.can_copy_play() {
            self.status = "Choose a disk edition or a PRG to copy and play.".into();
            return;
        }
        let game = self.db.games[self.selected].clone();
        let source = match source_for(&game, targets) {
            Ok(t) => t,
            Err(error) => {
                self.status = error;
                return;
            }
        };
        let available =
            |t: &&UltimateTarget| source.as_ref().is_none_or(|src| !same_machine(src, t));
        let target = preferred
            .filter(|p| available(p) && targets.iter().any(|t| same_session(t, p)))
            .or_else(|| targets.get(self.target).filter(available))
            .or_else(|| targets.iter().find(available))
            .cloned();
        let title = self.index.title(self.selected).name.clone();
        let review = Review {
            index: self.selected,
            game,
            title: title.clone(),
            source,
            target,
            content: None,
            extras: HashSet::new(),
            replacements: HashMap::new(),
            names_approved: false,
            show_names: true,
            parent: None,
            directory: None,
            name: folders::suggested_name(&title),
            browsing: false,
        };
        self.game_dialog = Some(actions::GameDialog::CopyPlay(Box::new(review)));
    }
}

impl Review {
    fn same_version(&self, lib: &Library) -> bool {
        if lib.selected != self.index {
            return false;
        }
        lib.db.games.get(self.index).is_some_and(|g| {
            g.files == self.game.files
                && match (&g.release, &self.game.release) {
                    (None, None) => true,
                    (Some((a, af)), Some((b, bf))) => {
                        a.same(b) && af.id == bf.id && af.path == bf.path && af.size == bf.size
                    }
                    _ => false,
                }
        })
    }

    fn sessions(&self, targets: &[UltimateTarget]) -> Result<(), String> {
        for endpoint in self.source.iter().chain(self.target.iter()) {
            if !targets.iter().any(|t| same_session(t, endpoint)) {
                return Err("An Ultimate connection changed. Reopen Copy to and play.".into());
            }
            verified(endpoint)?;
        }
        let dest = self
            .target
            .as_ref()
            .ok_or("Connect another Ultimate to receive this edition.")?;
        if self.source.as_ref().is_some_and(|t| same_machine(t, dest)) {
            return Err("Choose a different Ultimate for the copy.".into());
        }
        Ok(())
    }

    fn selected<'a>(&'a self, files: &'a Contents) -> impl Iterator<Item = &'a Item> {
        files.items.iter().filter(|f| self.included(f))
    }

    fn included(&self, item: &Item) -> bool {
        item.playable
            || item
                .online
                .as_ref()
                .is_some_and(|f| self.extras.contains(&f.id))
    }

    fn destination_name<'a>(&'a self, item: &'a Item) -> &'a str {
        self.replacements
            .get(&item.path)
            .map_or(item.name.as_str(), String::as_str)
    }

    fn writes_allowed(&self, dest: &UltimateTarget) -> Result<(), String> {
        if dest.client.protected() {
            return Err(format!(
                "{} is locked. Choose an unlocked destination or review Device locks.",
                dest.name
            ));
        }
        // Always a fresh copy. Protect originals permits this operation.
        dest.client
            .check_storage(self.game.files.iter().any(|p| disk_launch::image(p)), true)
    }

    fn ready(
        &self,
        targets: &[UltimateTarget],
        name: &str,
    ) -> Result<(&UltimateTarget, &Contents, &Folder), String> {
        self.sessions(targets)?;
        let dest = self
            .target
            .as_ref()
            .ok_or("Choose a destination Ultimate.")?;
        self.writes_allowed(dest)?;
        let files = self
            .content
            .as_ref()
            .and_then(|v| v.get())
            .ok_or("Checking source files…")?
            .as_ref()
            .map_err(Clone::clone)?;
        let listing = self
            .directory
            .as_ref()
            .and_then(|v| v.get())
            .ok_or("Checking the destination…")?
            .as_ref()
            .map_err(Clone::clone)?;
        listing.check(name)?;
        let mut seen = HashSet::new();
        let mut changed = false;
        for f in self.selected(files) {
            let filename = self.destination_name(f);
            filenames::validate(filename).map_err(|reason| format!("{} · {reason}", f.name))?;
            if !seen.insert(filename.to_ascii_lowercase()) {
                return Err(format!(
                    "Two files would use “{filename}”. Change one of the proposed names."
                ));
            }
            if !f
                .path
                .extension()
                .unwrap_or_default()
                .eq_ignore_ascii_case(Path::new(filename).extension().unwrap_or_default())
            {
                return Err(format!("Keep the original extension of “{}”.", f.name));
            }
            changed |= filename != f.name;
            let path = dest
                .site
                .path(&format!("{}/{}/{}", listing.parent, name, filename));
            safety::check_file(&path, false)?;
        }
        if changed && !self.names_approved {
            return Err("Confirm the proposed filenames before copying.".into());
        }
        Ok((dest, files, listing))
    }

    fn plan(&self, targets: &[UltimateTarget]) -> Result<Plan, String> {
        let (target, content, listing) = self.ready(targets, &self.name)?;
        Ok(Plan {
            title: self.title.clone(),
            source: self.source.clone(),
            target: target.clone(),
            folder: format!("{}/{}", listing.parent, self.name),
            files: self
                .selected(content)
                .map(|item| Item {
                    name: self.destination_name(item).to_owned(),
                    ..item.clone()
                })
                .collect(),
            release: self.game.release.as_ref().map(|(r, _)| r.clone()),
        })
    }
}
