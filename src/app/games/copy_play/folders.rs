//! A destination is always a fresh leaf below an existing storage folder.
use super::*;

pub(super) struct Folder {
    pub(super) parent: String,
    pub(super) folders: Vec<String>,
    occupied: HashSet<String>,
}

pub(super) fn suggested_name(title: &str) -> String {
    let clean: String = title
        .chars()
        .filter(|c| !c.is_control() && !"\\/:*?\"<>|".contains(*c))
        .take(72)
        .collect();
    let name = clean.trim().trim_end_matches(['.', ' ']);
    if validate_name(name).is_none() {
        name.into()
    } else {
        "Game".into()
    }
}

impl Folder {
    pub(super) fn load(target: &UltimateTarget, parent: Option<String>) -> Result<Self, String> {
        let automatic = parent.is_none();
        let parent = parent.unwrap_or_else(|| "/".into());
        let entries = net::resolve(&target.site.path(&parent))
            .and_then(|node| node.list(&AtomicBool::new(false)))
            .map_err(|e| format!("Cannot read {parent} on {}. {e}", target.name))?;
        let here = Self::listing(parent, entries);
        if automatic {
            let mut dirs = here.folders.iter();
            let volume = dirs
                .clone()
                .find(|v| v.eq_ignore_ascii_case("SD"))
                .or_else(|| dirs.find(|v| v.to_ascii_uppercase().starts_with("USB")));
            if let Some(volume) = volume {
                return Self::load(target, Some(here.child(volume)));
            }
        }
        Ok(here)
    }

    pub(super) fn listing(parent: String, entries: Vec<(String, net::Stat)>) -> Self {
        let mut occupied = HashSet::new();
        let mut folders = Vec::new();
        for (name, meta) in entries {
            occupied.insert(name.to_lowercase());
            if meta.is_dir && !meta.is_link && validate_name(&name).is_none() {
                folders.push(name);
            }
        }
        folders.sort_by_cached_key(|n| n.to_lowercase());
        Self {
            parent,
            folders,
            occupied,
        }
    }

    pub(super) fn child(&self, name: &str) -> String {
        format!("{}/{}", self.parent.trim_end_matches('/'), name)
    }

    pub(super) fn conflict(&self, name: &str) -> bool {
        self.occupied.contains(&name.to_lowercase())
    }

    pub(super) fn check(&self, name: &str) -> Result<(), String> {
        if self.parent == "/" {
            return Err("Choose a storage volume or folder first.".into());
        }
        filenames::validate(name).map_err(|reason| format!("New folder · {reason}"))?;
        if self.conflict(name) {
            return Err(format!(
                "“{name}” already exists. Give the copy its own folder."
            ));
        }
        Ok(())
    }

    pub(super) fn fresh_name(&self, name: &str) -> String {
        let base = suggested_name(name);
        let mut n = 2;
        loop {
            let proposed = format!("{base} ({n})");
            if !self.conflict(&proposed) {
                return proposed;
            }
            n += 1;
        }
    }
}
