//! Copy one reviewed game edition. The queue owns a fixed source-to-target
//! mapping and in-memory SHA-256 receipts. There is no launch side effect.
use super::{Loc, Node, Reporter, err_msg, filenames, name_of, summary, transfer};
use crate::{assembly64, duplicates::hash_stream, ftp, net, safety, ultimate::UltimateClient};
use monkey_commander_core::job::{FileResult, FileStatus as Status, RetryPlan};
use monkey_commander_domain::{OpSpec, remote};
use std::collections::HashSet;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

#[cfg(test)]
mod tests;

const MAX_DOWNLOAD: u64 = 32 * 1024 * 1024;
const CHANGED: &str = "The Ultimate connection or device ID changed. Review the edition again.";
const INCOMPLETE: &str = "Every file in this edition must be verified before launch.";

#[derive(Clone)]
pub enum Source {
    File(PathBuf),
    Online(assembly64::Release, assembly64::File),
}

struct Device {
    site: remote::Site,
    client: Arc<UltimateClient>,
    id: String,
}

fn location(path: &Path) -> Result<(remote::Site, String), String> {
    let (site, raw) = remote::split(path).ok_or(CHANGED)?;
    if site.protocol != remote::Protocol::Ftp
        || site.path(&raw).as_os_str() != path.as_os_str()
        || raw.contains(['*', '?'])
        || raw[1..]
            .split('/')
            .any(|s| net::check_entry_name(s).is_err())
    {
        return Err("Invalid Ultimate path.".into());
    }
    Ok((site, raw))
}

impl Device {
    fn pin(path: &Path, client: Arc<UltimateClient>) -> Result<Self, String> {
        let (site, _) = location(path)?;
        let id = client.protection_details().id.ok_or(CHANGED)?;
        let device = Self { site, client, id };
        device.check()?;
        Ok(device)
    }

    // A new login can point at a different FTP root, even on the same hardware.
    fn check(&self) -> Result<(), String> {
        let d = self.client.protection_details();
        let route = if d.wifi { d.wireless } else { d.ethernet };
        if d.state != safety::Identity::Verified
            || d.id.as_deref() != Some(self.id.as_str())
            || !route.is_some_and(|r| r.online && r.host.eq_ignore_ascii_case(&self.site.host))
            || !ftp::ultimate_client(&self.site).is_some_and(|c| Arc::ptr_eq(&c, &self.client))
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }

    fn probe(&self, write: bool) -> Result<(), String> {
        self.check()?;
        self.client.check_reconnect(write)?;
        self.check()
    }

    fn open(&self, path: &Path) -> Result<ftp::Remote, String> {
        let (site, raw) = location(path)?;
        if site != self.site {
            return Err(CHANGED.into());
        }
        let remote = ftp::Remote::open(site, raw).map_err(|e| err_msg(e, path))?;
        if !remote
            .current_ultimate()
            .is_some_and(|c| Arc::ptr_eq(&c, &self.client))
        {
            return Err(CHANGED.into());
        }
        self.check()?;
        Ok(remote)
    }
}

#[derive(Clone)]
struct Item {
    source: Source,
    row: FileResult,
}

#[derive(Clone, Default)]
struct Receipt {
    digest: String,
    verified: bool,
}

struct Plan {
    folder: PathBuf,
    target: Device,
    source: Option<Device>,
    items: Vec<Item>,
    launch_only: bool,
    created: AtomicBool,
    receipts: Mutex<Vec<Receipt>>,
}

#[derive(Clone)]
pub struct Edition(Arc<Plan>);

impl Edition {
    /// Validate an immutable plan using only the current login information.
    /// Live checks, directory creation and all file I/O run on the worker.
    pub fn new(
        folder: PathBuf,
        client: Arc<UltimateClient>,
        source_client: Option<Arc<UltimateClient>>,
        items: Vec<(Source, String)>,
    ) -> Result<Self, String> {
        let target = Device::pin(&folder, client)?;
        filenames::validate(&name_of(&folder))
            .map_err(|reason| format!("New folder · {reason}"))?;
        let first = &items.first().ok_or("Choose at least one file.")?.0;
        let source = match (first, source_client) {
            (Source::File(path), Some(client)) => Some(Device::pin(path, client)?),
            (Source::Online(..), Some(_)) => return Err(CHANGED.into()),
            (_, None) => None,
        };
        if source
            .as_ref()
            .is_some_and(|s| s.id == target.id || s.site == target.site)
        {
            return Err("Choose a different Ultimate for the copy.".into());
        }
        let release = match first {
            Source::Online(release, _) => Some(release.clone()),
            _ => None,
        };
        let mut names = HashSet::new();
        let mut ids = HashSet::new();
        let mut plan = Vec::with_capacity(items.len());
        for (input, name) in items {
            filenames::validate(&name).map_err(|reason| format!("{name} · {reason}"))?;
            if !names.insert(name.to_ascii_lowercase()) {
                return Err("Choose unique, valid destination filenames.".into());
            }
            let (label, bytes) = match &input {
                Source::Online(r, file) => {
                    if !release.as_ref().is_some_and(|first| first.same(r))
                        || !ids.insert(file.id)
                        || !(1..=MAX_DOWNLOAD).contains(&file.size)
                    {
                        return Err("Choose distinct files from one Assembly64 release (1 byte to 32 MiB each).".into());
                    }
                    (
                        PathBuf::from("Assembly64")
                            .join(file.id.to_string())
                            .join(file.basename()?),
                        file.size,
                    )
                }
                Source::File(path) if release.is_none() => {
                    if let Some(device) = &source {
                        device.open(path)?;
                    } else if remote::is_remote(path)
                        || remote::is_d64_view(path)
                        || !path.is_absolute()
                    {
                        return Err("Choose local files or files on one connected Ultimate.".into());
                    }
                    (path.clone(), 0)
                }
                _ => return Err("Choose files from a single source.".into()),
            };
            if !label
                .extension()
                .unwrap_or_default()
                .eq_ignore_ascii_case(Path::new(&name).extension().unwrap_or_default())
            {
                return Err("Keep each file's original extension.".into());
            }
            let target = remote::join(&folder, &name).ok_or(CHANGED)?;
            safety::check_file(&target, false)?;
            plan.push(Item {
                source: input,
                row: FileResult {
                    source: label,
                    target,
                    bytes,
                    folder: false,
                    status: Status::Waiting,
                    detail: String::new(),
                },
            });
        }
        Ok(Self(Arc::new(Plan {
            folder,
            target,
            source,
            launch_only: false,
            created: AtomicBool::new(false),
            receipts: Mutex::new(vec![Receipt::default(); plan.len()]),
            items: plan,
        })))
    }

    /// Bind the lengths seen in the review dialog so a changed source requires
    /// another review. The stream worker also enforces the length while sending.
    pub fn with_sizes(mut self, sizes: impl IntoIterator<Item = u64>) -> Result<Self, String> {
        let plan = Arc::get_mut(&mut self.0).ok_or("Edition already queued.")?;
        let mut sizes = sizes.into_iter();
        for item in &mut plan.items {
            let bytes = sizes.next().ok_or(INCOMPLETE)?;
            if bytes == 0 || (item.row.bytes != 0 && item.row.bytes != bytes) {
                return Err("Check the source file sizes before copying.".into());
            }
            item.row.bytes = bytes;
        }
        if sizes.next().is_some() {
            return Err(INCOMPLETE.into());
        }
        Ok(self)
    }

    pub fn spec(&self) -> OpSpec {
        OpSpec::Copy {
            sources: self.0.items.iter().map(|i| i.row.source.clone()).collect(),
            dest: self.0.folder.clone(),
            overwrite: false,
        }
    }

    pub fn targets(&self) -> Vec<PathBuf> {
        self.0.items.iter().map(|i| i.row.target.clone()).collect()
    }

    fn matches(&self, files: &[FileResult]) -> bool {
        files.len() == self.0.items.len()
            && self.0.items.iter().zip(files).all(|(i, f)| {
                !f.folder
                    && i.row.source == f.source
                    && i.row.target == f.target
                    && (i.row.bytes == 0 || i.row.bytes == f.bytes)
            })
    }

    pub fn verified(&self, files: &[FileResult]) -> bool {
        self.matches(files)
            && files.iter().all(|f| f.status == Status::Verified)
            && self.0.receipts.lock().unwrap().iter().all(|r| r.verified)
            && self.0.target.check().is_ok()
    }

    /// The original session alone can write to this folder. A deliberate
    /// re-login may recheck finished copies at the identical device and site.
    pub fn reconnect(&self, client: Arc<UltimateClient>) -> Result<Self, String> {
        let plan = &self.0;
        let target = Device::pin(&plan.folder, client)?;
        if target.site != plan.target.site || target.id != plan.target.id {
            return Err(CHANGED.into());
        }
        Ok(Self(Arc::new(Plan {
            folder: plan.folder.clone(),
            target,
            source: None,
            items: plan.items.clone(),
            launch_only: true,
            created: AtomicBool::new(true),
            receipts: Mutex::new(self.receipts()?),
        })))
    }

    fn receipts(&self) -> Result<Vec<Receipt>, String> {
        let receipts = self.0.receipts.lock().unwrap();
        if receipts.iter().any(|r| !r.verified) {
            return Err(INCOMPLETE.into());
        }
        Ok(receipts.clone())
    }

    fn destination(&self, index: usize) -> Result<ftp::Remote, String> {
        self.0.target.open(&self.0.items[index].row.target)
    }

    fn confirm(&self, index: usize, expected: &str, cancel: &AtomicBool) -> io::Result<()> {
        let dst = self.destination(index).map_err(io::Error::other)?;
        if !dst.entry()?.is_some_and(|s| !s.is_dir && !s.is_link) {
            return Err(io::ErrorKind::NotFound.into());
        }
        if hash_stream(&mut dst.reader()?, cancel)? != expected {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                transfer::Mismatch,
            ));
        }
        self.0.target.check().map_err(io::Error::other)
    }

    /// Re-read every final name on the worker, including any selected extras.
    /// A queue label or a matching file length is never evidence of integrity.
    pub fn check_launch(&self) -> Result<(), String> {
        let receipts = self.receipts()?;
        // Protect Ultimate may have been enabled after copying. This is a
        // read-only check. Any launch remains subject to its own permissions.
        self.0.target.probe(false)?;
        for (i, r) in receipts.iter().enumerate() {
            self.confirm(i, &r.digest, &AtomicBool::new(false))
                .map_err(|e| err_msg(e, &self.0.items[i].row.target))?;
        }
        Ok(())
    }

    /// Hand off the exact bytes that were checked, never a second FTP read.
    pub fn launch_bytes(&self, path: &Path) -> Result<Arc<[u8]>, String> {
        let i = self
            .0
            .items
            .iter()
            .position(|item| item.row.target == path)
            .ok_or(INCOMPLETE)?;
        let receipts = self.receipts()?;
        let dst = self.destination(i)?;
        let mut bytes = Vec::new();
        dst.reader()
            .and_then(|reader| reader.take(MAX_DOWNLOAD + 1).read_to_end(&mut bytes))
            .map_err(|e| err_msg(e, path))?;
        self.0.target.check()?;
        if bytes.len() as u64 > MAX_DOWNLOAD
            || bytes.is_empty()
            || hash_stream(&mut bytes.as_slice(), &AtomicBool::new(false))
                .map_err(|e| err_msg(e, path))?
                != receipts[i].digest
        {
            return Err(format!(
                "{} no longer matches the verified copy.",
                name_of(path)
            ));
        }
        Ok(Arc::from(bytes))
    }

    fn folder(&self, create: bool, rep: &Reporter) -> Result<(), String> {
        let plan = &self.0;
        if plan.launch_only {
            return Err(CHANGED.into());
        }
        if let Some(source) = &plan.source {
            source.probe(false)?;
        }
        plan.target.probe(true)?;
        safety::check_file(&plan.folder, false)?;
        for item in &plan.items {
            safety::check_file(&item.row.target, false)?;
        }
        let dir = plan.target.open(&plan.folder)?;
        let entry = dir.entry().map_err(|e| err_msg(e, &plan.folder))?;
        if plan.created.load(Ordering::Acquire) {
            if !entry.is_some_and(|s| s.is_dir && !s.is_link) {
                return Err(
                    "The edition folder is missing or changed. Choose a new folder.".into(),
                );
            }
        } else if entry.is_some() {
            return Err(
                "The destination already exists. Choose a new folder for this edition.".into(),
            );
        } else if create {
            rep.check().map_err(|e| err_msg(e, &plan.folder))?;
            plan.target.check()?;
            dir.mkdir().map_err(|e| err_msg(e, &plan.folder))?;
            plan.created.store(true, Ordering::Release);
        }
        Ok(())
    }

    fn file_source(&self, path: &Path) -> io::Result<(Loc, u64)> {
        let (loc, bytes) = if let Some(device) = &self.0.source {
            let src = device.open(path).map_err(io::Error::other)?;
            let stat = src
                .entry()?
                .filter(|s| !s.is_dir && !s.is_link)
                .ok_or(io::ErrorKind::NotFound)?;
            (Loc::Remote(Node::Ftp(src)), stat.len)
        } else {
            let stat = std::fs::symlink_metadata(path)?;
            if !stat.is_file() || crate::stdfs::is_link(&stat) {
                return Err(io::Error::other("Choose a regular source file."));
            }
            (Loc::Local(path.to_owned()), stat.len())
        };
        if bytes == 0 {
            return Err(io::Error::other(
                "An Ultimate cannot receive a zero-byte file.",
            ));
        }
        Ok((loc, bytes))
    }

    /// An uncertain publication can be promoted only against the bytes
    /// actually sent. Do not re-download a release or overwrite a collision.
    fn reconcile(&self, index: usize, rep: &Reporter) -> io::Result<bool> {
        let digest = self.0.receipts.lock().unwrap()[index].digest.clone();
        if digest.is_empty() {
            return Err(io::Error::other(INCOMPLETE));
        }
        let dst = self.destination(index).map_err(io::Error::other)?;
        if dst.entry()?.is_none() {
            return Ok(false);
        }
        self.confirm(index, &digest, &rep.cancel)?;
        self.0.receipts.lock().unwrap()[index].verified = true;
        Ok(true)
    }

    fn existing(&self, files: &[FileResult], rep: &Reporter) -> Result<(), String> {
        for (i, f) in files
            .iter()
            .enumerate()
            .filter(|(_, f)| f.status == Status::Verified)
        {
            let receipt = self.0.receipts.lock().unwrap()[i].clone();
            if !receipt.verified {
                return Err(INCOMPLETE.into());
            }
            self.confirm(i, &receipt.digest, &rep.cancel)
                .map_err(|e| err_msg(e, &f.target))?;
        }
        Ok(())
    }

    pub fn review(&self, mut files: Vec<FileResult>, rep: &mut Reporter) -> Result<String, String> {
        if !self.matches(&files) {
            return Err(INCOMPLETE.into());
        }
        self.folder(false, rep)?;
        self.existing(&files, rep)?;
        for (index, f) in files
            .iter_mut()
            .enumerate()
            .filter(|(_, f)| f.status == Status::Unconfirmed)
        {
            if self
                .reconcile(index, rep)
                .map_err(|e| err_msg(e, &f.target))?
            {
                f.status = Status::Verified;
                f.detail = format!(
                    "Destination verified. No second upload was needed. {}",
                    f.detail
                );
            }
        }
        rep.plan(files);
        Ok(String::new())
    }

    fn send(
        &self,
        index: usize,
        row: &FileResult,
        rep: &mut Reporter,
        failure: &mut Status,
    ) -> io::Result<()> {
        if row.status == Status::Unconfirmed {
            *failure = Status::Unconfirmed;
            if self.reconcile(index, rep)? {
                return Ok(());
            }
            *failure = Status::Failed;
        }
        rep.file(index, Status::Copying, "");
        rep.tick(false);
        let loc;
        let input = match &self.0.items[index].source {
            Source::Online(release, file) => transfer::Input::Download(
                &row.source,
                assembly64::download(release, file).map_err(io::Error::other)?,
            ),
            Source::File(path) => {
                let size;
                (loc, size) = self.file_source(path)?;
                if row.bytes != size {
                    return Err(io::Error::other(
                        "The source file size changed. Review the edition again.",
                    ));
                }
                transfer::Input::File(&loc, size)
            }
        };
        let dst = Loc::Remote(Node::Ftp(
            self.destination(index).map_err(io::Error::other)?,
        ));
        let mut digest = String::new();
        let access = || {
            if let Some(device) = &self.0.source {
                device.check()?;
            }
            self.0.target.check()?;
            safety::check_file(&row.target, false)
        };
        access().map_err(io::Error::other)?;
        let result = transfer::copy_content(
            input,
            &dst,
            transfer::Policy::Edition(&access),
            index,
            rep,
            &mut digest,
        );
        if result.is_ok() || result.as_ref().is_err_and(ftp::publication_uncertain) {
            *failure = Status::Unconfirmed;
            self.0.receipts.lock().unwrap()[index] = Receipt {
                digest: digest.clone(),
                verified: false,
            };
        }
        result?;
        self.confirm(index, &digest, &rep.cancel)?;
        self.0.receipts.lock().unwrap()[index].verified = true;
        Ok(())
    }

    pub fn copy(&self, retry: Option<RetryPlan>, rep: &mut Reporter) -> Result<String, String> {
        let (mut files, selected) = match retry {
            Some(RetryPlan {
                files,
                mut selected,
            }) => {
                if !self.matches(&files) {
                    return Err(INCOMPLETE.into());
                }
                selected.sort_unstable();
                selected.dedup();
                selected.retain(|&i| files.get(i).is_some_and(|f| f.status.incomplete()));
                (files, selected)
            }
            None => {
                if self.0.created.load(Ordering::Acquire) {
                    return Err("Use Retry incomplete to resume this copy.".into());
                }
                (
                    self.0.items.iter().map(|i| i.row.clone()).collect(),
                    (0..self.0.items.len()).collect(),
                )
            }
        };
        if selected.is_empty() || self.0.launch_only {
            return Err(INCOMPLETE.into());
        }
        rep.plan(files.clone());
        self.folder(true, rep)?;
        self.existing(&files, rep)?;
        for &i in &selected {
            let f = &mut files[i];
            if f.bytes == 0 {
                f.bytes = self
                    .file_source(&f.source)
                    .map_err(|e| err_msg(e, &f.source))?
                    .1;
            }
            rep.total = rep.total.saturating_add(f.bytes);
        }
        rep.plan(files.clone());
        rep.tick(true);
        for &index in &selected {
            let f = &files[index];
            rep.check().map_err(|e| err_msg(e, &f.source))?;
            rep.current = name_of(&f.source);
            let before = rep.done;
            let mut failure = Status::Failed;
            if let Err(e) = self.send(index, f, rep, &mut failure) {
                if e.get_ref()
                    .is_some_and(|inner| inner.is::<transfer::Mismatch>())
                {
                    failure = Status::Mismatch;
                }
                let error = err_msg(e, &f.source);
                rep.file(index, failure, &error);
                return Err(error);
            }
            rep.file(index, Status::Verified, "");
            rep.done = before + f.bytes;
            rep.tick(false);
        }
        rep.tick(true);
        Ok(summary("Verified", selected.len(), 0))
    }
}
