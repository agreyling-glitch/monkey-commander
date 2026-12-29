pub(super) use self::storage::{Devices, Progress};
use super::*;
use monkey_commander_infra::xfer::backup::MediaNode;
use monkey_commander_infra::{search, zip::ZipReader};
use sha2::{Digest, Sha256};
use std::{io, sync::atomic::Ordering};
mod storage;

pub(super) const FIELDS: [&str; 4] = ["All disk fields", "Entry name", "Disk label", "Disk ID"];
pub(super) const TYPES: [&str; 8] = ["All types", "PRG", "SEQ", "USR", "REL", "DEL", "CBM", "???"];

#[derive(Clone, Default, PartialEq)]
pub(in crate::app) struct Query {
    pub roots: Vec<PathBuf>,
    pub hidden: bool,
    pub depth: Option<usize>,
    pub zip: bool,
    pub mask: String,
    pub field: usize,
    pub kind: usize,
}
#[derive(Clone, PartialEq)]
pub(super) struct Source {
    pub path: PathBuf,
    pub format: DiskFormat,
    member: Option<(usize, String)>,
    digest: Option<[u8; 32]>,
    media: Option<MediaNode>,
}

impl Source {
    pub(super) fn in_zip(&self) -> bool {
        self.member.is_some()
    }
    pub(super) fn check_session(&self) -> Result<(), String> {
        if let Some(node) = &self.media {
            node.check().map_err(|_| {
                "The Ultimate connection changed. Reconnect and rescan its folder.".to_owned()
            })?;
        }
        Ok(())
    }
    pub(super) fn copy_path(&self) -> Result<String, String> {
        let mut text =
            if let Some((site, path)) = monkey_commander_domain::remote::split(&self.path) {
                if site.user.contains(':') {
                    return Err("Copying an address with embedded credentials is blocked.".into());
                }
                site.path(&path).display().to_string()
            } else {
                self.path
                    .to_str()
                    .ok_or("The path cannot be copied as text.")?
                    .to_owned()
            };
        if let Some((_, member)) = &self.member {
            text.push_str(" › ");
            text.push_str(member);
        }
        Ok(text)
    }
    pub fn direct(path: &Path) -> Option<Self> {
        Some(Self {
            format: DiskFormat::for_path(path)?,
            path: path.into(),
            member: None,
            digest: None,
            media: None,
        })
    }
    pub(super) fn same_location(&self, other: &Self) -> bool {
        self.path == other.path && self.member == other.member
    }
    pub fn label(&self) -> String {
        if let Some(node) = &self.media {
            return node.label();
        }
        let mut name = storage::display(&self.path, &[]);
        if let Some((_, member)) = &self.member {
            name.push_str(" › ");
            name.push_str(member);
        }
        name
    }
    pub fn name(&self) -> String {
        match &self.member {
            Some((_, name)) => name.clone(),
            None => monkey_commander_domain::remote::file_name(&self.path).unwrap_or_else(|| {
                self.path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            }),
        }
    }
    pub fn read(&self, stop: &AtomicBool) -> Result<Vec<u8>, String> {
        if self.digest.is_some() && self.media.is_none() {
            games::check_portable_path(&self.path)?;
        }
        let bytes = if let Some(node) = &self.media {
            node.read_disk(stop, |_| {})?
        } else if self.member.is_some() {
            let mut zip = ZipReader::open_for_scan(&self.path).map_err(|e| e.to_string())?;
            self.extract(&mut zip, stop)?
        } else {
            preview::disk::image_bytes(self.format, &self.path, stop)?
        };
        if self
            .digest
            .is_some_and(|d| d != <[u8; 32]>::from(Sha256::digest(&bytes)))
        {
            return Err("Image changed since the search. Rescan to confirm the entry.".into());
        }
        Ok(bytes)
    }
    fn extract(&self, zip: &mut ZipReader, stop: &AtomicBool) -> Result<Vec<u8>, String> {
        let (index, name) = self.member.as_ref().unwrap();
        let e = zip
            .entries
            .get(*index)
            .filter(|e| e.name == *name && !e.dir && e.safe_path().is_some())
            .ok_or("ZIP member changed or has an unsafe path. Rescan.")?;
        let size = e.size;
        let max = self.format.max_bytes();
        if size > max as u64 {
            return Err(format!("Oversized {} member", self.format));
        }
        // The header size isn't a decompression limit. Cap the writer independently.
        let mut buf = vec![0; size as usize];
        let mut out = &mut buf[..];
        zip.extract(*index, &mut out, |_| {
            if stop.load(Ordering::Relaxed) {
                Err(io::ErrorKind::Interrupted.into())
            } else {
                Ok(())
            }
        })
        .map_err(|e| e.to_string())?;
        if !out.is_empty() {
            return Err("Short ZIP entry".into());
        }
        Ok(buf)
    }
}

pub(super) struct Hit {
    pub source: Arc<Source>,
    pub title: String,
    pub id: String,
    pub entry: DirectoryEntry,
}
#[derive(Default)]
pub(super) struct Results {
    pub highlight: Option<regex::Regex>,
    pub hits: Vec<Hit>,
    pub images: usize,
    pub skipped: usize,
    pub problems: Vec<String>,
    pub limited: bool,
    pub cancelled: bool,
}
impl Results {
    fn skip(&mut self, path: impl std::fmt::Display, reason: impl std::fmt::Display) {
        self.skipped += 1;
        if self.problems.len() < 100 {
            self.problems
                .push(format!("{path} · {reason}").chars().take(1024).collect());
        }
    }
}
struct Scan<'a> {
    query: &'a Query,
    pattern: regex::Regex,
    out: Results,
    stop: &'a AtomicBool,
    progress: &'a Progress,
    attempted: usize,
    inspected: usize,
}
impl Scan<'_> {
    fn full(&mut self) -> bool {
        if self.stop.load(Ordering::Relaxed) {
            return true;
        }
        let limit =
            self.inspected >= 250_000 || self.out.hits.len() >= 25_000 || self.attempted >= 10_000;
        self.out.limited |= limit;
        limit
    }
    fn visit(&mut self, mut source: Source, bytes: Result<Vec<u8>, String>) {
        if self.stop.load(Ordering::Relaxed) {
            return;
        }
        self.attempted += 1;
        if source.media.is_none() {
            self.progress
                .local_image(&source.label(), self.attempted, &self.out);
        }
        let parsed = bytes.and_then(|b| inspect::catalogue(source.format, &b).map(|d| (b, d)));
        let (bytes, dir) = match parsed {
            Ok(d) => d,
            Err(e) => {
                self.out.skip(source.label(), e);
                return;
            }
        };
        self.out.images += 1;
        let q = self.query;
        let label = matches!(q.field, 0 | 2) && self.pattern.is_match(&dir.title);
        let id = matches!(q.field, 0 | 3) && self.pattern.is_match(&dir.id);
        let mut shared = None;
        for entry in dir.entries {
            if self.stop.load(Ordering::Relaxed) || self.out.hits.len() >= 25_000 {
                self.out.limited |= self.out.hits.len() >= 25_000;
                break;
            }
            if q.kind != 0 && TYPES[q.kind] != entry.file_type {
                continue;
            }
            if !label && !id && !(matches!(q.field, 0 | 1) && self.pattern.is_match(&entry.name)) {
                continue;
            }
            let source = shared.get_or_insert_with(|| {
                source.digest = Some(Sha256::digest(&bytes).into());
                Arc::new(source.clone())
            });
            self.out.hits.push(Hit {
                source: source.clone(),
                title: dir.title.clone(),
                id: dir.id.clone(),
                entry,
            });
        }
    }
    fn archive(&mut self, path: &Path) {
        let mut zip = match ZipReader::open_for_scan(path) {
            Ok(z) => z,
            Err(e) => {
                self.out.skip(path.display(), e);
                return;
            }
        };
        let mut remaining = 128u64 * 1024 * 1024;
        let mut seen = HashSet::new();
        let mut duplicates = HashSet::new();
        for e in &zip.entries {
            if !seen.insert(e.name.clone()) {
                duplicates.insert(e.name.clone());
            }
        }
        for i in 0..zip.entries.len() {
            if self.full() {
                break;
            }
            self.inspected += 1;
            let e = &zip.entries[i];
            if e.dir {
                continue;
            }
            let p = Path::new(&e.name);
            let Some(format) = DiskFormat::for_path(p) else {
                if p.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
                {
                    self.out
                        .skip(format!("{} › {}", path.display(), e.name), "Nested ZIP");
                }
                continue;
            };
            let source = Source {
                path: path.into(),
                format,
                member: Some((i, e.name.clone())),
                digest: None,
                media: None,
            };
            if duplicates.contains(&e.name) || e.name.len() > 2048 {
                self.out
                    .skip(source.label(), "Duplicate or oversized ZIP member name");
                continue;
            }
            if e.size > remaining {
                self.out.skip(
                    path.display(),
                    "128 MiB ZIP disk limit reached. Remaining members skipped.",
                );
                break;
            }
            remaining -= e.size;
            let data = source.extract(&mut zip, self.stop);
            self.visit(source, data);
        }
    }
}

impl Query {
    // A wildcard can match the whole name. Emphasize its literal parts only.
    fn highlight(&self) -> Option<regex::Regex> {
        if self.mask.trim() == "*.*" {
            return None;
        }
        let parts = self
            .mask
            .trim()
            .split(['*', '?'])
            .filter(|s| !s.is_empty())
            .map(regex::escape)
            .collect::<Vec<_>>();
        if parts.is_empty() {
            return None;
        }
        regex::RegexBuilder::new(&parts.join("|"))
            .case_insensitive(true)
            .build()
            .ok()
    }

    pub(super) fn run(
        &self,
        stop: &AtomicBool,
        progress: &Progress,
        devices: &Devices,
    ) -> Result<Results, String> {
        let pattern = regex::RegexBuilder::new(&search::wildcard(self.mask.trim()))
            .case_insensitive(true)
            .build()
            .map_err(|e| e.to_string())?;
        let mut scan = Scan {
            query: self,
            pattern,
            out: Results {
                highlight: self.highlight(),
                ..Default::default()
            },
            stop,
            progress,
            attempted: 0,
            inspected: 0,
        };
        let mut pending = vec![];
        let mut remote_roots = Vec::new();
        for root in &self.roots {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            if is_remote(root) {
                remote_roots.push(devices.resolve(root)?);
                continue;
            }
            match games::check_portable_path(root) {
                Ok(()) => pending.push((root.clone(), 0)),
                Err(e) => scan.out.skip(remote::shown(root), e),
            }
        }
        let mut seen = HashSet::new();
        while let Some((dir, depth)) = pending.pop() {
            if scan.full() {
                break;
            }
            if !seen.insert(dir.clone()) {
                continue;
            }
            scan.progress
                .folder(&dir.display().to_string(), scan.attempted, &scan.out);
            let files = match fs::read_dir(&dir) {
                Ok(d) => d,
                Err(e) => {
                    scan.out.skip(dir.display(), e);
                    continue;
                }
            };
            for item in files {
                if scan.full() {
                    break;
                }
                scan.inspected += 1;
                let item = match item {
                    Ok(f) => f,
                    Err(e) => {
                        scan.out.skip(dir.display(), e);
                        continue;
                    }
                };
                let path = item.path();
                let meta = match item.metadata() {
                    Ok(m) => m,
                    Err(e) => {
                        scan.out.skip(path.display(), e);
                        continue;
                    }
                };
                if !self.hidden && search::is_hidden(&item.file_name().to_string_lossy(), &meta) {
                    continue;
                }
                #[cfg(windows)]
                let link = {
                    use std::os::windows::fs::MetadataExt;
                    meta.file_attributes() & 0x400 != 0
                };
                #[cfg(not(windows))]
                let link = meta.is_symlink();
                if link {
                    scan.out.skip(path.display(), "Link or junction");
                    continue;
                }
                if meta.is_dir() {
                    if self.depth.is_none_or(|d| depth < d) {
                        pending.push((path, depth + 1));
                    }
                } else if meta.is_file() {
                    if let Some(source) = Source::direct(&path) {
                        let data = source.read(stop);
                        scan.visit(source, data);
                    } else if self.zip
                        && path
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
                    {
                        scan.archive(&path);
                    }
                }
            }
        }
        if !remote_roots.is_empty() && !scan.full() {
            scan.ultimates(remote_roots)?;
        }
        scan.out.cancelled = stop.load(Ordering::Relaxed);
        scan.progress.finish(&scan.out);
        Ok(scan.out)
    }
}
