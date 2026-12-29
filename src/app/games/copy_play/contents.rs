//! Inspect metadata without downloading any release content or copying bytes.
use super::*;

pub(super) struct Contents {
    pub(super) items: Vec<Item>,
}

fn required_file(path: &Path) -> Result<Item, String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("Invalid source filename.")?;
    if validate_name(name).is_some() {
        return Err(format!("Unsupported source filename: {name}"));
    }
    let (regular, size) = if let Some((_, device)) = url::split(path) {
        if device
            .trim_start_matches('/')
            .split('/')
            .any(|s| validate_name(s).is_some())
        {
            return Err(format!("Unsupported Ultimate path for {name}."));
        }
        let stat = net::resolve(path)
            .and_then(|node| node.lstat())
            .map_err(|e| format!("{name}: {e}"))?
            .ok_or_else(|| format!("{name} is missing."))?;
        (!stat.is_link && !stat.is_dir, stat.len)
    } else {
        let stat = fs::symlink_metadata(path).map_err(|e| format!("{name}: {e}"))?;
        (stat.is_file(), stat.len())
    };
    if !regular {
        return Err(format!("{name} must be a regular file."));
    }
    if size == 0 {
        return Err(format!(
            "{name} is empty. An Ultimate cannot receive a zero-byte file."
        ));
    }
    Ok(Item {
        name: name.into(),
        path: path.into(),
        size,
        online: None,
        playable: true,
    })
}

// Match only an explicit side or disk number. Keep the entire remaining path,
// including its directory, extension, version tags and any "of N" suffix.
fn side(path: &str) -> Option<(String, u8, String)> {
    static SIDE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)(?:^|[ /._(\[-])(?:disk|disc|side)[ ._-]*([0-9]{1,2}|[a-z])(?:$|[ /._)\]-])",
        )
        .unwrap()
    });
    let mut key = path.replace('\\', "/").to_ascii_lowercase();
    let m = SIDE.captures(&key)?.get(1)?;
    let label = m.as_str().to_ascii_uppercase();
    let numeric = label.parse::<u8>().ok();
    let order = numeric.unwrap_or(label.as_bytes()[0]);
    key.replace_range(
        m.range(),
        if numeric.is_some() {
            "<number>"
        } else {
            "<letter>"
        },
    );
    Some((key, order, label))
}

const LIMIT: u64 = 32 * 1024 * 1024;

impl Contents {
    pub(super) fn load(game: &Game, title: &str) -> Result<Self, String> {
        if !eligible(game) {
            return Err("Choose a disk edition or one PRG.".into());
        }
        if let Some((release, selected)) = &game.release {
            if ext(&game.files[0]) != ext(Path::new(&selected.path)) {
                return Err("The saved release format changed. Select the file again.".into());
            }
            return Self::online(selected, assembly64::files(release)?, title);
        }
        let mut names = HashSet::new();
        let mut items = Vec::new();
        for path in &game.files {
            let item = required_file(path)?;
            if !names.insert(item.name.to_lowercase()) {
                return Err(format!(
                    "{} appears twice. Select an edition with distinct filenames.",
                    item.name
                ));
            }
            items.push(item);
        }
        Ok(Self { items })
    }

    pub(super) fn online(selected: &File, files: Vec<File>, title: &str) -> Result<Self, String> {
        if !files
            .iter()
            .any(|f| f.id == selected.id && f.path == selected.path && f.size == selected.size)
        {
            return Err("The Assembly64 file changed. Select the release again.".into());
        }
        let family = if disk_launch::image(Path::new(&selected.path)) {
            side(&selected.path).map(|s| s.0)
        } else if ext(Path::new(&selected.path)) == "PRG" {
            None
        } else {
            return Err("Choose a disk image or PRG from this release.".into());
        };
        let mut required = std::collections::BTreeMap::new();
        let mut extras = Vec::new();
        let mut ids = HashSet::new();
        for file in files {
            if !ids.insert(file.id) {
                return Err("Ambiguous Assembly64 file IDs. Select a different release.".into());
            }
            if matches!(
                ext(Path::new(&file.path)).as_str(),
                "TXT" | "NFO" | "PDF" | "MD" | "PNG" | "JPG" | "JPEG" | "WEBP"
            ) {
                if file.basename().is_ok() && (1..=LIMIT).contains(&file.size) {
                    extras.push(file);
                }
                continue;
            }
            let (order, label) = match &family {
                Some(key) => {
                    let Some((other, n, label)) = side(&file.path) else {
                        continue;
                    };
                    if &other != key {
                        continue;
                    }
                    (n, label)
                }
                None if file.id == selected.id => (0, String::new()),
                None => continue,
            };
            file.basename()?;
            if !(1..=LIMIT).contains(&file.size) {
                return Err(format!("{} must be between 1 byte and 32 MiB.", file.path));
            }
            if required.insert(order, (file, label)).is_some() {
                return Err(
                    "More than one file claims the same disk side. Choose another release.".into(),
                );
            }
        }
        if required.is_empty() {
            return Err("No playable files in this edition.".into());
        }
        let mut names = HashSet::new();
        let repeated = required
            .values()
            .any(|(f, _)| !names.insert(f.basename().unwrap().to_lowercase()));
        names.clear();
        let mut items = Vec::new();
        let title = folders::suggested_name(title);
        for (file, label) in required.into_values() {
            let original = file.basename()?;
            let name = if repeated {
                let (_, ext) = original.rsplit_once('.').ok_or("Missing disk extension.")?;
                format!("{title} {label}.{ext}")
            } else {
                original.to_owned()
            };
            if !names.insert(name.to_lowercase()) {
                return Err("Duplicate destination names.".into());
            }
            items.push(online_item(file, name, true)?);
        }
        for file in extras {
            let original = file.basename()?;
            let Some((stem, extension)) = original.rsplit_once('.') else {
                continue;
            };
            let mut name = original.to_owned();
            let mut n = 2;
            while !names.insert(name.to_lowercase()) {
                name = format!("{stem} ({n}).{extension}");
                n += 1;
            }
            if validate_name(&name).is_none() {
                items.push(online_item(file, name, false)?);
            }
        }
        Ok(Self { items })
    }
}

fn online_item(file: File, name: String, playable: bool) -> Result<Item, String> {
    let path = PathBuf::from("Assembly64")
        .join(file.id.to_string())
        .join(file.basename()?);
    Ok(Item {
        name,
        path,
        size: file.size,
        online: Some(file),
        playable,
    })
}
