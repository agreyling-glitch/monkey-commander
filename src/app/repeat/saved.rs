//! Saved comparisons deliberately have no network address, login, file
//! selection, scheduling state or authority to replace a file.
use super::*;
use serde::{Deserialize, Serialize};
use std::io::{self, Read};

const LIMIT: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) enum End {
    Pc(PathBuf),
    Ultimate {
        id: String,
        name: String,
        folder: String,
    },
}

impl End {
    pub(super) fn capture(path: &Path, sessions: &[UltimateTarget]) -> Result<Self, String> {
        if let Some((site, folder)) = url::split(path) {
            let target = sessions
                .iter()
                .find(|t| t.site == site)
                .ok_or("Choose a connected Ultimate or a local PC folder.")?;
            let pinned = backup::pin(target)?;
            return Ok(Self::Ultimate {
                id: pinned.id,
                name: pinned.name,
                folder,
            });
        }
        if !path.is_absolute()
            || is_remote(path)
            || url::is_d64_view(path)
            || path.to_str().is_none()
            || path.starts_with(r"\\")
        {
            return Err("Choose a folder on this PC or a connected Ultimate.".into());
        }
        Ok(Self::Pc(path.to_owned()))
    }
    pub(super) fn label(&self) -> &str {
        match self {
            Self::Pc(_) => "This PC",
            Self::Ultimate { name, .. } => name,
        }
    }
    pub(super) fn folder(&self) -> &str {
        match self {
            Self::Pc(p) => p.to_str().unwrap_or_default(),
            Self::Ultimate { folder, .. } => folder,
        }
    }
    fn check(&self) -> Result<(), String> {
        match self {
            Self::Pc(p) => {
                Self::capture(p, &[])?;
            }
            Self::Ultimate { id, name, folder } => {
                if !xfer::backup::storage_path(folder)
                    || !folder.is_ascii()
                    || [id, name].iter().any(|v| {
                        v.trim().is_empty() || v.len() > 512 || v.chars().any(char::is_control)
                    })
                {
                    return Err(
                        "Open a named folder on SD, USB or Temp in the Ultimate pane first.".into(),
                    );
                }
            }
        }
        Ok(())
    }
    pub(super) fn resolve(&self, sessions: &[UltimateTarget]) -> Result<Resolved, String> {
        self.check()?;
        match self {
            Self::Pc(p) => Ok(Resolved {
                path: p.clone(),
                target: None,
                id: None,
            }),
            Self::Ultimate { id, name, folder } => {
                let mut choices = sessions
                    .iter()
                    .filter(|t| backup::pin(t).is_ok_and(|d| d.id == *id));
                let Some(t) = choices.next() else {
                    return Err(format!(
                        "Cannot verify the saved device ID for {name}. Reconnect the original Ultimate before comparing."
                    ));
                };
                if choices.next().is_some() {
                    return Err(format!(
                        "More than one connection for {name}. Keep only the intended connection open."
                    ));
                }
                Ok(Resolved {
                    path: t.site.path(folder),
                    target: Some(t.clone()),
                    id: Some(id.clone()),
                })
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Pair {
    pub name: String,
    pub from: End,
    pub to: End,
    pub skip_tmp: bool,
    pub skip_txt: bool,
    pub names: BTreeMap<String, String>,
    pub approved: BTreeMap<String, String>,
}

impl Pair {
    pub(super) fn new(from: End, to: End) -> Self {
        let name = from
            .folder()
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .chars()
            .take(42)
            .collect();
        Self {
            name,
            from,
            to,
            skip_tmp: true,
            skip_txt: false,
            names: BTreeMap::new(),
            approved: BTreeMap::new(),
        }
    }
    pub(super) fn check(&self) -> Result<(), String> {
        if self.name.trim().is_empty()
            || self.name.chars().count() > 42
            || self.name.chars().any(char::is_control)
        {
            return Err("Enter a saved copy name of up to 42 characters.".into());
        }
        self.from.check()?;
        self.to.check()?;
        match (&self.from, &self.to) {
            (End::Pc(_), End::Pc(_)) => {
                return Err("Choose an Ultimate in at least one pane.".into());
            }
            (End::Ultimate { id: a, .. }, End::Ultimate { id: b, .. }) if a == b => {
                return Err("Choose two different Ultimates or a PC folder.".into());
            }
            _ => {}
        }
        let bad = |s: &str| {
            s.len() > 4096
                || s.contains('\\')
                || s.split('/').any(|part| {
                    part.is_empty()
                        || matches!(part, "." | "..")
                        || part.chars().any(char::is_control)
                })
        };
        if self
            .names
            .iter()
            .any(|(k, v)| bad(k) || filenames::validate(v).is_err())
            || self.approved.iter().any(|(k, v)| {
                bad(k)
                    || v.len() != 64
                    || !v.bytes().all(|b| b.is_ascii_hexdigit())
                    || !self.mapped(k)
            })
        {
            return Err("The saved filename mapping is invalid.".into());
        }
        Ok(())
    }
    pub(super) fn mapped(&self, key: &str) -> bool {
        self.names.contains_key(key)
            || key
                .match_indices('/')
                .any(|(n, _)| self.names.contains_key(&key[..n]))
    }
    pub(super) fn record(&mut self, values: BTreeMap<String, String>) {
        for (k, v) in values {
            if self.mapped(&k) {
                self.approved.insert(k, v);
            }
        }
    }
    pub(super) fn change(&mut self, key: &str, value: &str) {
        if self.names.get(key).is_none_or(|name| name != value) {
            self.names.insert(key.to_owned(), value.to_owned());
            self.approved.retain(|k, _| {
                k != key && !k.strip_prefix(key).is_some_and(|s| s.starts_with('/'))
            });
        }
    }
    pub(super) fn options(&self) -> engine::Options {
        engine::Options {
            skip_tmp: self.skip_tmp,
            skip_txt: self.skip_txt,
            names: self.names.clone(),
            approved: self.approved.clone(),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Book {
    version: u32,
    copies: Vec<Pair>,
}

pub(super) fn location() -> Result<PathBuf, String> {
    Ok(config::config_root()
        .ok_or("Settings folder unavailable.")?
        .join("Monkey Commander")
        .join("Repeat copies.json"))
}
pub(super) fn load(path: &Path) -> Result<Vec<Pair>, String> {
    let file = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.to_string()),
    };
    let mut raw = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut raw)
        .map_err(|e| e.to_string())?;
    if raw.len() as u64 > LIMIT {
        return Err("Saved copies exceed the size limit.".into());
    }
    let book: Book =
        serde_json::from_slice(&raw).map_err(|e| format!("Cannot read saved copies. {e}"))?;
    let mut names = HashSet::new();
    if book.version != 1
        || book
            .copies
            .iter()
            .any(|p| !names.insert(p.name.to_lowercase()))
    {
        return Err("Duplicate names or unsupported version in saved copies.".into());
    }
    for pair in &book.copies {
        pair.check()?;
    }
    Ok(book.copies)
}

/// Lock only the short update. A second window may edit another pair while
/// a queue job runs, but may not silently change the pair being saved.
pub(super) fn save(
    path: &Path,
    old: Option<&Pair>,
    new: Option<&Pair>,
) -> Result<Vec<Pair>, String> {
    fs::create_dir_all(path.parent().ok_or("Missing settings folder.")?)
        .map_err(|e| e.to_string())?;
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))
        .map_err(|e| e.to_string())?;
    lock.try_lock()
        .map_err(|_| "Another window is saving copies. Try again.")?;
    let mut copies = load(path)?;
    if let Some(old) = old {
        let i = copies
            .iter()
            .position(|p| p == old)
            .ok_or("Saved copy changed. Reopen Repeat copy and compare again.")?;
        copies.remove(i);
    }
    if let Some(new) = new {
        new.check()?;
        if copies
            .iter()
            .any(|p| p.name.to_lowercase() == new.name.to_lowercase())
        {
            return Err("Choose a different saved copy name.".into());
        }
        copies.push(new.clone());
    }
    let book = Book { version: 1, copies };
    let bytes = serde_json::to_vec_pretty(&book).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("Saved copies exceed the size limit.".into());
    }
    monkey_commander_infra::write_settings_file(path, &bytes).map_err(|e| e.to_string())?;
    Ok(book.copies)
}
