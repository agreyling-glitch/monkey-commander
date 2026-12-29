//! Each collection change is reversible, including a restore itself.
use super::*;
use std::io::ErrorKind;

const STAMP: &str = "%Y-%m-%d_%H-%M-%S%.9f";

fn directory(path: &Path) -> PathBuf {
    path.with_file_name("Library backups")
}

fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

fn check_directory(dir: &Path) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(dir)?;
    if !meta.is_dir() || linked(&meta) {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "Library backups must be a regular folder without links or junctions.",
        ));
    }
    Ok(())
}

pub(in crate::app::games) fn list(path: &Path) -> Vec<PathBuf> {
    let dir = directory(path);
    if check_directory(&dir).is_err() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut backups = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if let Some(stamp) = p
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("game-library-"))
            .and_then(|s| s.strip_suffix(".json"))
            && chrono::NaiveDateTime::parse_from_str(stamp, STAMP).is_ok()
            && fs::symlink_metadata(&p).is_ok_and(|m| m.is_file() && !linked(&m))
        {
            backups.push(p);
        }
    }
    backups.sort_unstable_by(|a, b| b.cmp(a));
    backups
}

// Collection::load creates an empty catalogue for a missing file and can
// upgrade an old one on disk. A backup must instead be opened read-only.
fn validate(db: &Collection) -> Result<(), String> {
    if db.schema != 2 {
        return Err("This library uses an unsupported catalogue version.".into());
    }
    if db
        .games
        .iter()
        .any(|g| g.files.is_empty() || g.files.iter().any(|p| MediaAction::for_path(p).is_none()))
    {
        return Err("This library contains an invalid game or disk set.".into());
    }
    Ok(())
}

pub(in crate::app::games) fn decode(data: &[u8]) -> Result<Collection, String> {
    let db = serde_json::from_slice(data).map_err(|e| format!("Cannot read library: {e}"))?;
    validate(&db)?;
    Ok(db)
}

// Comparing raw JSON would report changes for re-ordered maps and sets, or
// older catalogues in which optional fields are absent. Keep game order,
// disk order and every persisted preference except the active view.
pub(super) fn comparable(db: &Collection) -> Result<serde_json::Value, String> {
    let mut value = serde_json::to_value(db).map_err(|e| e.to_string())?;
    if let Some(fields) = value.as_object_mut() {
        fields.remove("category");
        fields.remove("inspector");
    }
    for key in ["/prefer_downloaded", "/sources/ignore"] {
        if let Some(serde_json::Value::Array(set)) = value.pointer_mut(key) {
            set.sort_unstable_by(|a, b| a.as_str().cmp(&b.as_str()));
        }
    }
    Ok(value)
}

fn snapshot(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let dir = directory(path);
    fs::create_dir_all(&dir)?;
    check_directory(&dir)?;
    let now = chrono::Local::now();
    // The system clock may return the same value twice on a fast rollback.
    for i in 0..100 {
        let stamp = now + chrono::Duration::nanoseconds(i);
        let file = dir.join(format!("game-library-{}.json", stamp.format(STAMP)));
        match monkey_commander_infra::write_new_file(&file, data) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
            Ok(()) => return fs::OpenOptions::new().write(true).open(file)?.sync_all(),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

pub(in crate::app::games) fn apply(
    path: &Path,
    current: &Collection,
    next: &Collection,
) -> Result<(), String> {
    validate(next)?;
    let changed =
        "The library changed on disk. Reopen Monkey Commander and review the changes again.";
    match fs::read(path) {
        Ok(data) => {
            if comparable(&decode(&data)?)? != comparable(current)? {
                return Err(changed.into());
            }
            snapshot(path, &data).map_err(|e| format!("Cannot back up the library: {e}"))?;
            // A second instance may have saved a game while we made the backup.
            if fs::read(path).map_err(|e| e.to_string())? != data {
                return Err(changed.into());
            }
            next.save(path)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {
            validate(current)?;
            let data = serde_json::to_vec(current).map_err(|e| e.to_string())?;
            snapshot(path, &data).map_err(|e| format!("Cannot back up the library: {e}"))?;
            let bytes = serde_json::to_vec(next).map_err(|e| e.to_string())?;
            monkey_commander_infra::write_new_file(path, &bytes).map_err(|e| e.to_string())
        }
        Err(e) => Err(format!("Cannot read the library: {e}")),
    }
}

pub(super) fn restore(
    path: &Path,
    current: &Collection,
    backup: &Path,
) -> Result<Collection, String> {
    if !list(path).iter().any(|p| p == backup) {
        return Err("This library backup is unavailable.".into());
    }
    let data = fs::read(backup).map_err(|e| format!("Cannot read the backup: {e}"))?;
    let restored = decode(&data)?;
    apply(path, current, &restored)?;
    Ok(restored)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_library(test: impl FnOnce(&Path)) {
        let root = std::env::temp_dir().join(format!(
            "mc-source-backup-{:016x}",
            getrandom::u64().unwrap()
        ));
        fs::create_dir(&root).unwrap();
        test(&root.join("game-library.json"));
        fs::remove_dir_all(root).unwrap();
    }

    fn populated() -> Collection {
        let mut db = Collection {
            schema: 2,
            games: vec![Game {
                title: "Quest".into(),
                files: vec!["games/quest.crt".into()],
                plays: 7,
                favourite: true,
                digest: Some([42; 32]),
                ..Game::default()
            }],
            ..Collection::default()
        };
        db.prefer_downloaded
            .extend(["a", "b", "c"].map(str::to_owned));
        db
    }

    #[test]
    fn preserves_original_bytes_and_can_undo_a_restore() {
        with_library(|path| {
            let original = br#"{"schema":2, "inspector":false, "games":[]}"#;
            fs::write(path, original).unwrap();
            let mut current = Collection::load(path).unwrap();
            current.inspector = true;
            current.category = 2;
            let next = populated();
            apply(path, &current, &next).unwrap();
            let first = list(path).pop().unwrap();
            assert_eq!(fs::read(&first).unwrap(), original);
            let restored = restore(path, &next, &first).unwrap();
            assert!(restored.games.is_empty());
            assert!(!restored.inspector);
            let backups = list(path);
            assert_eq!(backups.len(), 2);
            assert_eq!(backups[1], first);
            let recovered = restore(path, &restored, &backups[0]).unwrap();
            assert_eq!(recovered.games[0].plays, 7);
            assert!(recovered.games[0].favourite);
            assert_eq!(recovered.prefer_downloaded, next.prefer_downloaded);
            assert_eq!(list(path).len(), 3);
        });
    }

    #[test]
    fn stale_or_failed_backup_leaves_the_library_untouched() {
        with_library(|path| {
            let mut db = populated();
            db.save(path).unwrap();
            let before = fs::read(path).unwrap();
            db.offline = true;
            assert!(apply(path, &db, &db).is_err());
            db.offline = false;
            db.games[0].plays += 1;
            assert!(apply(path, &db, &db).is_err());
            assert!(list(path).is_empty());
            db.games[0].plays -= 1;
            fs::write(directory(path), b"occupied").unwrap();
            let mut next = populated();
            next.games.clear();
            assert!(apply(path, &db, &next).is_err());
            assert_eq!(fs::read(path).unwrap(), before);
        });
    }

    #[cfg(any(windows, unix))]
    #[test]
    fn rejects_redirected_backup_folders_before_saving() {
        with_library(|path| {
            let db = populated();
            db.save(path).unwrap();
            let before = fs::read(path).unwrap();
            let target = path.with_file_name("redirect");
            fs::create_dir(&target).unwrap();
            #[cfg(windows)]
            if let Err(e) = std::os::windows::fs::symlink_dir(&target, directory(path)) {
                // Creating symbolic links requires Developer Mode or a privilege.
                if e.raw_os_error() == Some(1314) || e.kind() == ErrorKind::PermissionDenied {
                    return;
                }
                panic!("{e}");
            }
            #[cfg(unix)]
            std::os::unix::fs::symlink(&target, directory(path)).unwrap();
            let mut next = populated();
            next.games.clear();
            assert!(apply(path, &db, &next).is_err());
            assert!(list(path).is_empty());
            assert!(fs::read_dir(target).unwrap().next().is_none());
            assert_eq!(fs::read(path).unwrap(), before);
        });
    }

    #[test]
    fn first_import_can_be_reversed_and_bad_backups_are_read_only() {
        with_library(|path| {
            let empty = Collection::load(path).unwrap();
            let db = populated();
            apply(path, &empty, &db).unwrap();
            let before = fs::read(path).unwrap();
            let file = list(path).pop().unwrap();
            assert!(restore(path, &db, path).is_err());
            let original = fs::read(&file).unwrap();
            let mut invalid = populated();
            invalid.games[0].files.clear();
            for bad in [
                b"{".to_vec(),
                br#"{"schema":3,"inspector":true,"games":[]}"#.to_vec(),
                br#"{"schema":1,"inspector":true,"games":[]}"#.to_vec(),
                serde_json::to_vec(&invalid).unwrap(),
            ] {
                fs::write(&file, &bad).unwrap();
                assert!(restore(path, &db, &file).is_err());
                assert_eq!(fs::read(path).unwrap(), before);
                assert_eq!(fs::read(&file).unwrap(), bad);
                assert_eq!(list(path).len(), 1);
            }
            fs::write(&file, original).unwrap();
            assert!(restore(path, &db, &file).unwrap().games.is_empty());
        });
    }
}
