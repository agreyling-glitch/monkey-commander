//! Endpoints are resolved once, with a pinned session. Never resolve an
//! imported or edited path as an arbitrary server during a job.
use super::{Loc, Options, cancelled, join};
use crate::{
    duplicates::hash_stream,
    ftp,
    net::Node,
    safe_write::check_target,
    safety, stdfs,
    xfer::backup::{Device, storage_path},
};
use monkey_commander_domain::{remote, rename::validate_name};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{self, Read},
    path::{Component, Path, PathBuf},
    sync::atomic::AtomicBool,
    time::SystemTime,
};

#[derive(Clone)]
pub(super) enum Endpoint {
    Pc(PathBuf),
    Ultimate(Device, String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Meta {
    pub folder: bool,
    pub bytes: u64,
    pub modified: Option<SystemTime>,
}

pub(super) type Tree = BTreeMap<String, Meta>;

fn ordinary(path: &Path) -> Result<fs::Metadata, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if stdfs::is_link(&meta) || (!meta.is_dir() && !meta.is_file()) {
        return Err(format!(
            "Cannot copy through a link or special file at {}.",
            path.display()
        ));
    }
    Ok(meta)
}

fn safe_pc(path: &Path) -> Result<(), String> {
    if !path.is_absolute()
        || remote::is_remote(path)
        || path.components().any(|c| match c {
            Component::ParentDir => true,
            Component::Normal(part) => part.to_str().is_none_or(invalid_name),
            #[cfg(windows)]
            Component::Prefix(p) => !matches!(p.kind(), std::path::Prefix::Disk(_)),
            _ => false,
        })
    {
        return Err(
            "Choose an absolute folder on a local PC drive without parent references.".into(),
        );
    }
    check_target(path).map_err(|e| format!("{}: {e}", path.display()))
}

pub(super) fn invalid_name(name: &str) -> bool {
    validate_name(name).is_some()
        || name.contains(char::REPLACEMENT_CHARACTER)
        || name.chars().any(char::is_control)
}

impl Endpoint {
    pub fn new(path: PathBuf, expected: Option<String>) -> Result<Self, String> {
        let Some((site, raw)) = remote::split(&path) else {
            if expected.is_some() {
                return Err("The saved Ultimate folder is no longer available.".into());
            }
            safe_pc(&path)?;
            return Ok(Self::Pc(path));
        };
        if !storage_path(&raw)
            || raw.split('/').skip(1).any(invalid_name)
            || site.path(&raw).to_str() != path.to_str().map(|s| s.replace('\\', "/")).as_deref()
        {
            return Err("Choose an unambiguous Ultimate storage folder on SD, USB or Temp.".into());
        }
        let client =
            ftp::ultimate_client(&site).ok_or("Connect the saved Ultimate before comparing.")?;
        let device = Device::new(site.clone(), client, site.host)?;
        if expected.as_ref() != Some(&device.id) {
            return Err(
                "The Ultimate ID differs from the saved one. Reconnect the original device.".into(),
            );
        }
        Ok(Self::Ultimate(device, raw))
    }

    pub fn id(&self) -> Option<&str> {
        match self {
            Self::Ultimate(device, _) => Some(&device.id),
            Self::Pc(_) => None,
        }
    }

    pub fn check(&self) -> Result<(), String> {
        if let Self::Ultimate(device, _) = self {
            device.check()?;
        }
        Ok(())
    }

    pub fn probe(&self, write: bool) -> Result<(), String> {
        if let Self::Ultimate(device, _) = self {
            device.probe(write)?;
        }
        Ok(())
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        match self {
            Self::Pc(root) => root.join(rel),
            Self::Ultimate(dev, root) => dev.site.path(&join(root, rel)),
        }
    }

    pub fn location(&self, rel: &str) -> Result<Loc, String> {
        match self {
            Self::Pc(root) => {
                let path = root.join(rel);
                safe_pc(&path)?;
                Ok(Loc::Local(path))
            }
            Self::Ultimate(device, root) => {
                Ok(Loc::Remote(Node::Ftp(device.open(&join(root, rel))?)))
            }
        }
    }

    pub fn permit(&self, rel: &str, replace: bool) -> Result<(), String> {
        self.check()?;
        let path = self.path(rel);
        safety::check_file(&path, replace)?;
        match self {
            Self::Pc(_) => safe_pc(&path)?,
            Self::Ultimate(device, root) => {
                let raw = join(root, rel);
                if !storage_path(&raw) {
                    return Err(format!("Unsupported destination path {raw}."));
                }
                if safety::is_image(&path) {
                    device.client.ensure_restore_unmounted(&raw)?;
                }
            }
        }
        Ok(())
    }

    fn root_folder(
        &self,
        cancel: &AtomicBool,
        problem: &mut Option<PathBuf>,
    ) -> Result<(), String> {
        match self {
            Self::Pc(root) => {
                safe_pc(root)?;
                if !ordinary(root)?.is_dir() {
                    return Err(format!("{} is no longer a folder.", root.display()));
                }
            }
            Self::Ultimate(device, root) => {
                let mut parent = String::from("/");
                for leaf in root.split('/').skip(1) {
                    cancelled(cancel)?;
                    let rows = device.open(&parent)?.backup_list(&parent).map_err(|e| {
                        *problem = Some(device.site.path(&parent));
                        format!("{parent}: {e}")
                    })?;
                    if !leaf.is_ascii()
                        || !rows.iter().any(|r| {
                            r.name == leaf && r.wire == leaf && r.stat.is_dir && !r.stat.is_link
                        })
                    {
                        *problem = Some(device.site.path(&parent));
                        return Err(format!(
                            "Cannot verify the folder '{leaf}' in {parent}. Choose the exact folder name using printable ASCII characters."
                        ));
                    }
                    parent = format!("{}/{leaf}", parent.trim_end_matches('/'));
                }
            }
        }
        Ok(())
    }

    fn list(&self, folder: &str, cancel: &AtomicBool) -> Result<Vec<(String, Meta)>, String> {
        let mut entries = Vec::new();
        match self {
            Self::Pc(root) => {
                let dir = root.join(folder);
                safe_pc(&dir)?;
                for file in fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
                    cancelled(cancel)?;
                    let file = file.map_err(|e| e.to_string())?;
                    let name = file
                        .file_name()
                        .into_string()
                        .map_err(|_| format!("Unreadable filename in {}.", dir.display()))?;
                    let meta = ordinary(&file.path())?;
                    entries.push((
                        name,
                        Meta {
                            folder: meta.is_dir(),
                            bytes: meta.len(),
                            modified: meta.modified().ok(),
                        },
                    ));
                }
            }
            Self::Ultimate(device, root) => {
                let raw = join(root, folder);
                // Strict listing retains placeholder names and wire bytes for diagnosis.
                // The staged writer uses ordinary FTP names, so refuse ambiguous encodings.
                for item in device
                    .open(&raw)?
                    .backup_list(&raw)
                    .map_err(|e| format!("{raw}: {e}"))?
                {
                    cancelled(cancel)?;
                    if item.stat.is_link {
                        return Err(format!("Cannot follow the link {raw}/{}.", item.name));
                    }
                    if item.wire != item.name {
                        return Err(format!(
                            "Repeat copy requires printable ASCII names on the Ultimate. Rename '{}' ({} bytes) in {raw} using plain letters and numbers, then compare again.",
                            item.name, item.stat.len
                        ));
                    }
                    if invalid_name(&item.name) {
                        return Err(format!(
                            "The Ultimate reports an ambiguous name in {raw}: '{}' ({} bytes). Rename it on the device or from the PC, then compare again.",
                            item.name, item.stat.len
                        ));
                    }
                    entries.push((
                        item.name,
                        Meta {
                            folder: item.stat.is_dir,
                            bytes: item.stat.len,
                            modified: item.stat.modified,
                        },
                    ));
                }
            }
        }
        Ok(entries)
    }

    pub fn scan(
        &self,
        opts: &Options,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(usize, &str),
        problem: &mut Option<PathBuf>,
    ) -> Result<(Tree, usize), String> {
        cancelled(cancel)?;
        self.probe(false)?;
        self.root_folder(cancel, problem)?;
        let mut entries = Tree::new();
        let mut stack = vec![String::new()];
        let mut skipped = 0;
        while let Some(dir) = stack.pop() {
            cancelled(cancel)?;
            progress(entries.len(), &self.path(&dir).display().to_string());
            let mut seen = HashSet::new();
            for (name, meta) in self.list(&dir, cancel).inspect_err(|_| {
                if cancelled(cancel).is_ok() {
                    *problem = Some(self.path(&dir));
                }
            })? {
                cancelled(cancel)?;
                let path = join(&dir, &name);
                if invalid_name(&name) || !seen.insert(name.to_uppercase()) {
                    *problem = Some(self.path(&dir));
                    return Err(format!(
                        "Ambiguous or unsafe name at {path} ({} bytes). Resolve it before comparing.",
                        meta.bytes
                    ));
                }
                if entries.len() + skipped >= 100_000
                    || path.len() > 4096
                    || path.split('/').count() > 128
                {
                    return Err("Too many entries or a path is too deep. Choose a smaller source or destination folder.".into());
                }
                if meta.folder {
                    stack.push(path.clone());
                } else if opts.excludes(&name) {
                    skipped += 1;
                    continue;
                }
                entries.insert(path, meta);
                if entries.len().is_multiple_of(128) {
                    progress(entries.len(), &self.path(&dir).display().to_string());
                }
            }
        }
        progress(entries.len(), &self.path("").display().to_string());
        cancelled(cancel)?;
        self.check()?;
        Ok((entries, skipped))
    }

    pub fn hash(&self, rel: &str, bytes: u64, cancel: &AtomicBool) -> Result<String, String> {
        cancelled(cancel)?;
        let loc = self.location(rel)?;
        if let Loc::Local(path) = &loc
            && !ordinary(path)?.is_file()
        {
            return Err(format!("Expected a regular file at {rel}."));
        }
        let mut reader = loc
            .reader()
            .map_err(|e| format!("{rel}: {e}"))?
            .take(bytes.checked_add(1).ok_or("Unsupported file size.")?);
        let hash = hash_stream(&mut reader, cancel).map_err(|e| format!("{rel}: {e}"))?;
        if reader.limit() != 1 {
            return Err(format!("The size of {rel} changed. Compare again."));
        }
        self.check()?;
        Ok(hash)
    }

    pub fn current(&self, rel: &str) -> Result<Option<Meta>, String> {
        match self.location(rel)? {
            Loc::Local(path) => match fs::symlink_metadata(path) {
                Ok(m) if stdfs::is_link(&m) || !(m.is_file() || m.is_dir()) => Err(format!(
                    "Cannot copy through a link or special file at {rel}."
                )),
                Ok(m) => Ok(Some(Meta {
                    folder: m.is_dir(),
                    bytes: m.len(),
                    modified: m.modified().ok(),
                })),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(format!("{rel}: {e}")),
            },
            Loc::Remote(Node::Ftp(file)) => {
                match file.entry().map_err(|e| format!("{rel}: {e}"))? {
                    Some(s) if s.is_link => Err(format!("Cannot follow the link at {rel}.")),
                    item => Ok(item.map(|s| Meta {
                        folder: s.is_dir,
                        bytes: s.len,
                        modified: s.modified,
                    })),
                }
            }
            _ => Err("Unsupported destination.".into()),
        }
    }

    /// Create exactly one missing component. An unexpected existing folder may
    /// be a different tree, so never use create_dir_all or accept AlreadyExists.
    pub fn mkdir(&self, dir: &str) -> Result<(), String> {
        self.permit(dir, false)?;
        match self.location(dir)? {
            Loc::Local(path) => fs::create_dir(path),
            Loc::Remote(Node::Ftp(folder)) => folder.reserve_dir(),
            _ => Err(io::ErrorKind::InvalidInput.into()),
        }
        .map_err(|e| format!("Cannot create {dir}: {e}"))
    }
}
